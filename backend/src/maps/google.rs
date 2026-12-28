//! Google Maps: the Places API for place IDs and addresses, and the Routes API for travel times.
//!
//! Google's terms allow storing a place's ID but not its address or travel times, so those are
//! looked up whenever they're shown. Each API's first 10,000 requests a month are free, so each
//! has a daily limit that keeps it under that, counted in `google_usage`.

use std::{sync::Arc, time::Duration};

use anyhow::bail;
use async_trait::async_trait;
use axum::http::StatusCode;
use metrics::{counter, gauge};
use reqwest::Url;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use tokio::{
    sync::{Semaphore, SemaphorePermit},
    time::timeout,
};

use super::{Location, Maps, Mode, Place};

/// How far Google's match can be from the pin in the link and still be the same place.
const MAX_METERS: f64 = 500.0;
/// Billable requests a day for the whole site, for each API. Even a 31-day month comes to 9,300.
const DAILY_LIMIT: i32 = 300;
/// Requests running at once. The rest queue, and give up after a while without costing anything.
const AT_ONCE: usize = 4;
const MAX_WAIT: Duration = Duration::from_secs(15);

pub struct GoogleMaps {
    db: PgPool,
    http: reqwest::Client,
    key: String,
    places_url: String,
    routes_url: String,
    queue: Arc<Semaphore>,
}

/// Which allowance a request counts against, and the metrics it's reported under.
#[derive(Clone, Copy)]
enum Api {
    Places,
    Routes,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Details {
    location: Option<Location>,
    formatted_address: Option<String>,
}

impl GoogleMaps {
    pub fn new(db: PgPool, key: String, places_url: String, routes_url: String) -> Self {
        Self {
            db,
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(5))
                .build()
                .expect("static client settings"),
            key,
            places_url,
            routes_url,
            queue: Arc::new(Semaphore::new(AT_ONCE)),
        }
    }

    /// A place in the queue of requests, or an error after waiting too long. The metrics keep
    /// their Places names, which the Grafana dashboard uses, though Routes requests queue too.
    async fn turn(&self) -> anyhow::Result<SemaphorePermit<'_>> {
        let waiting = gauge!("google_places_queue_waiting");
        waiting.increment(1);
        let turn = timeout(MAX_WAIT, self.queue.acquire()).await;
        waiting.decrement(1);
        let Ok(turn) = turn else {
            counter!("google_places_queue_timeouts_total").increment(1);
            bail!("queue is too long");
        };
        Ok(turn?)
    }

    /// Every billable request is counted first, even if it then fails.
    async fn count(&self, api: Api) -> anyhow::Result<()> {
        let (column, metric, first) = match api {
            Api::Places => ("requests", "google_places_requests_total", (1, 0)),
            Api::Routes => ("routes", "google_routes_requests_total", (0, 1)),
        };
        let counted = sqlx::query(&format!(
            "INSERT INTO google_usage AS u (day, requests, routes)
             VALUES ((now() AT TIME ZONE 'utc')::date, $2, $3)
             ON CONFLICT (day) DO UPDATE SET {column} = u.{column} + 1 WHERE u.{column} < $1"
        ))
        .bind(DAILY_LIMIT)
        .bind(first.0)
        .bind(first.1)
        .execute(&self.db)
        .await?
        .rows_affected();
        if counted == 0 {
            counter!(metric, "result" => "over_limit").increment(1);
            bail!("reached today's limit of {DAILY_LIMIT} requests");
        }
        Ok(())
    }

    fn report<T>(api: Api, result: &anyhow::Result<T>) {
        let metric = match api {
            Api::Places => "google_places_requests_total",
            Api::Routes => "google_routes_requests_total",
        };
        let result = if result.is_ok() { "ok" } else { "failed" };
        counter!(metric, "result" => result).increment(1);
    }

    /// The only billable Places request.
    async fn details(&self, id: &str, fields: &str) -> anyhow::Result<Details> {
        self.count(Api::Places).await?;
        let details = async {
            let res = self
                .http
                .get(format!("{}/places/{id}", self.places_url))
                .header("X-Goog-Api-Key", &self.key)
                .header("X-Goog-FieldMask", fields)
                .send()
                .await?;
            // IDs stop working when a place closes or moves.
            if res.status() == StatusCode::NOT_FOUND {
                return Ok(Details::default());
            }
            anyhow::Ok(res.error_for_status()?.json().await?)
        }
        .await;
        Self::report(Api::Places, &details);
        details
    }
}

#[async_trait]
impl Maps for GoogleMaps {
    fn name(&self) -> &'static str {
        "google"
    }

    fn credit(&self) -> Option<&'static str> {
        Some("Google Maps")
    }

    /// IDs go into a URL, so nothing but the characters Google uses.
    fn is_place_id(&self, id: &str) -> bool {
        (1..=1000).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    }

    /// Asking only for IDs keeps the search free. The ID alone can't show whether it's the right
    /// place, so its location is checked against the pin.
    async fn find_place(&self, name: &str, pin: Location) -> anyhow::Result<Option<String>> {
        #[derive(Deserialize)]
        struct Found {
            #[serde(default)]
            places: Vec<Id>,
        }
        #[derive(Deserialize)]
        struct Id {
            id: String,
        }
        let _turn = self.turn().await?;
        let found: Found = self
            .http
            .post(format!("{}/places:searchText", self.places_url))
            .header("X-Goog-Api-Key", &self.key)
            .header("X-Goog-FieldMask", "places.id")
            .json(&json!({
                "textQuery": name,
                "pageSize": 1,
                "locationBias": { "circle": { "center": pin, "radius": MAX_METERS } },
            }))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let Some(Id { id }) = found
            .places
            .into_iter()
            .next()
            .filter(|p| self.is_place_id(&p.id))
        else {
            return Ok(None);
        };
        let location = self.details(&id, "location").await?.location;
        Ok(location
            .is_some_and(|l| meters(l, pin) <= MAX_METERS)
            .then_some(id))
    }

    async fn address(&self, id: &str) -> anyhow::Result<Option<String>> {
        let _turn = self.turn().await?;
        Ok(self
            .details(id, "formattedAddress")
            .await?
            .formatted_address)
    }

    /// Only asking for the duration keeps it on the cheapest tier. Transit leaves now, since stop
    /// times have no time zone.
    async fn travel_time(
        &self,
        from: Place<'_>,
        to: Place<'_>,
        mode: Mode,
    ) -> anyhow::Result<Option<u64>> {
        #[derive(Deserialize)]
        struct Found {
            #[serde(default)]
            routes: Vec<Route>,
        }
        #[derive(Deserialize)]
        struct Route {
            duration: Option<String>,
        }
        let _turn = self.turn().await?;
        self.count(Api::Routes).await?;
        let found = async {
            let res = self
                .http
                .post(format!("{}:computeRoutes", self.routes_url))
                .header("X-Goog-Api-Key", &self.key)
                .header("X-Goog-FieldMask", "routes.duration")
                .json(&json!({
                    "origin": waypoint(from),
                    "destination": waypoint(to),
                    "travelMode": match mode {
                        Mode::Walk => "WALK",
                        Mode::Drive => "DRIVE",
                        Mode::Transit => "TRANSIT",
                    },
                }))
                .send()
                .await?;
            // Google can't find one of the places, such as an address that's too vague.
            if res.status() == StatusCode::NOT_FOUND {
                return Ok(Found { routes: vec![] });
            }
            anyhow::Ok(res.error_for_status()?.json::<Found>().await?)
        }
        .await;
        Self::report(Api::Routes, &found);
        // No routes at all means there's no way to get there like this, such as across a sea.
        Ok(found?
            .routes
            .into_iter()
            .next()
            .and_then(|r| r.duration?.strip_suffix('s')?.parse::<f64>().ok())
            .map(|s| s.ceil() as u64))
    }

    fn place_url(&self, id: &str, name: &str) -> Option<String> {
        let params = [("api", "1"), ("query", name), ("query_place_id", id)];
        Some(link("search", &params))
    }

    fn directions_url(&self, from: Place<'_>, to: Place<'_>, mode: Mode) -> Option<String> {
        let mut params = vec![("api", "1")];
        for (end, place) in [("origin", from), ("destination", to)] {
            match place {
                Place::Address(address) => params.push((end, address)),
                Place::Id { id, name } => {
                    params.push((end, name));
                    let id_param = if end == "origin" {
                        "origin_place_id"
                    } else {
                        "destination_place_id"
                    };
                    params.push((id_param, id));
                }
            }
        }
        params.push((
            "travelmode",
            match mode {
                Mode::Walk => "walking",
                Mode::Drive => "driving",
                Mode::Transit => "transit",
            },
        ));
        Some(link("dir", &params))
    }
}

fn waypoint(place: Place<'_>) -> Value {
    match place {
        Place::Address(address) => json!({ "address": address }),
        Place::Id { id, .. } => json!({ "placeId": id }),
    }
}

/// A Maps URL, which opens the app on phones that have it.
fn link(path: &str, params: &[(&str, &str)]) -> String {
    Url::parse_with_params(&format!("https://www.google.com/maps/{path}/"), params)
        .expect("static base URL")
        .into()
}

/// Close enough over short distances, which is all it's for.
fn meters(a: Location, b: Location) -> f64 {
    let north = (a.latitude - b.latitude).to_radians();
    // The short way around, for places either side of the date line.
    let east = (a.longitude - b.longitude + 540.0).rem_euclid(360.0) - 180.0;
    let east = east.to_radians() * a.latitude.to_radians().cos();
    north.hypot(east) * 6_371_000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_short_distances() {
        let at = |latitude, longitude| Location {
            latitude,
            longitude,
        };
        // A thousandth of a degree north is 111 m, and east at 60° is half that.
        assert!((meters(at(60.001, 0.0), at(60.0, 0.0)) - 111.2).abs() < 1.0);
        assert!((meters(at(60.0, 0.001), at(60.0, 0.0)) - 55.6).abs() < 1.0);
        assert!(meters(at(0.0, 179.9999), at(0.0, -179.9999)) < 30.0);
    }
}
