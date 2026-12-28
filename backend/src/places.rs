//! Reads a place's name and address out of a Google Maps link, to fill in a new stop.
//!
//! Short share links are followed first, and only to hosts Google owns. Many links have no
//! address. For those, the map service may find the place's ID from its name and pin, and the
//! address is looked up whenever it's shown.

use std::{future::Future, time::Duration};

use anyhow::Context;
use axum::{extract::State, http::StatusCode, routing::post, Json, Router};
use percent_encoding::percent_decode_str;
use reqwest::{header::LOCATION, redirect::Policy, Url};
use serde::{Deserialize, Serialize};

use crate::{auth::User, error::AppError, maps::Location, AppState};

const MAX_HOPS: usize = 5;
const NOT_A_PLACE: AppError = AppError::Client(
    StatusCode::UNPROCESSABLE_ENTITY,
    "Couldn't find a place in that link. In Google Maps, open the place, tap Share and copy the link.",
);

pub fn routes() -> Router<AppState> {
    Router::new().route("/", post(import))
}

/// Follows short links.
#[derive(Clone)]
pub struct Places {
    http: reqwest::Client,
}

impl Places {
    pub fn new() -> Self {
        Self {
            // Redirects are off so each hop can be checked before it's requested.
            http: reqwest::Client::builder()
                .redirect(Policy::none())
                .timeout(Duration::from_secs(5))
                .build()
                .expect("static client settings"),
        }
    }
}

#[derive(Deserialize)]
struct Input {
    link: String,
}

/// Either text can be empty: many links have no address, and dropped pins have no name.
#[derive(Debug, PartialEq, Serialize)]
struct Place {
    title: String,
    address: String,
    link: String,
    /// Set when the link has no address but the map service can supply one.
    place_id: Option<String>,
    #[serde(skip)]
    pin: Option<Location>,
}

async fn import(
    _user: User,
    State(state): State<AppState>,
    Json(input): Json<Input>,
) -> Result<Json<Place>, AppError> {
    let mut place = resolve(&input.link, |url| next_hop(&state.places.http, url)).await?;
    if let (true, Some(pin)) = (place.address.is_empty(), place.pin) {
        // The import is still useful without this, so don't fail over it.
        place.place_id = state
            .maps
            .find_place(&place.title, pin)
            .await
            .unwrap_or_else(|e| {
                tracing::warn!("place search failed: {e:#}");
                None
            });
    }
    Ok(Json(place))
}

async fn next_hop(http: &reqwest::Client, url: Url) -> anyhow::Result<Option<Url>> {
    let res = http.get(url.clone()).send().await?;
    if res.status().is_server_error() || res.status() == StatusCode::TOO_MANY_REQUESTS {
        res.error_for_status()?;
        return Ok(None);
    }
    res.headers()
        .get(LOCATION)
        .map(|to| {
            let to = to.to_str().context("unreadable redirect")?;
            url.join(to).context("bad redirect")
        })
        .transpose()
}

async fn resolve<F, Fut>(raw: &str, next_hop: F) -> Result<Place, AppError>
where
    F: Fn(Url) -> Fut,
    Fut: Future<Output = anyhow::Result<Option<Url>>>,
{
    let start = find_link(raw).ok_or(NOT_A_PLACE)?;
    let mut url = start.clone();
    for _ in 0..=MAX_HOPS {
        // Consent and "unusual traffic" pages carry the page we wanted.
        if is_google(&url) {
            if let Some(inner) = param(&url, "continue").and_then(|u| Url::parse(&u).ok()) {
                url = inner;
            }
        }
        if let Some((title, address)) = read_place(&url) {
            return Ok(Place {
                title: title.chars().take(150).collect(),
                address: address.chars().take(300).collect(),
                link: start.into(),
                place_id: None,
                pin: read_pin(&url),
            });
        }
        if !can_request(&url) {
            break;
        }
        url = match next_hop(url).await {
            Ok(Some(next)) => next,
            Ok(None) => break,
            Err(e) => {
                tracing::warn!("Google link lookup failed: {e:#}");
                return Err(AppError::Client(
                    StatusCode::BAD_GATEWAY,
                    "Google didn't answer. Try again, or fill in the stop yourself.",
                ));
            }
        };
    }
    Err(NOT_A_PLACE)
}

/// Phones often copy the place's name along with the link, so look for the link in the text.
fn find_link(raw: &str) -> Option<Url> {
    let raw = raw.trim();
    let link = match raw.find("https://").or_else(|| raw.find("http://")) {
        Some(at) => raw[at..].split_whitespace().next()?.to_owned(),
        None => format!("https://{raw}"),
    };
    // Stops can't hold longer links than this.
    Url::parse(&link).ok().filter(|u| u.as_str().len() <= 1000)
}

/// The server only ever requests these, so a link can't point it at anything else.
fn can_request(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && matches!(
            url.host_str(),
            Some(
                "maps.app.goo.gl"
                    | "goo.gl"
                    | "share.google"
                    | "google.com"
                    | "www.google.com"
                    | "maps.google.com"
            )
        )
}

/// google.com and its country versions, such as www.google.co.uk and maps.google.de.
fn is_google(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    let host = ["www.", "maps.", "consent."]
        .iter()
        .find_map(|sub| host.strip_prefix(sub))
        .unwrap_or(host);
    let Some(tld) = host.strip_prefix("google.") else {
        return false;
    };
    let country = tld
        .strip_prefix("com.")
        .or_else(|| tld.strip_prefix("co."))
        .unwrap_or(tld);
    tld == "com" || country.len() == 2
}

/// The name and address in a full Google link, or None if it isn't for one place.
fn read_place(url: &Url) -> Option<(String, String)> {
    if !is_google(url) {
        return None;
    }
    let path: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    let text = match path[..] {
        ["maps", "place" | "search", place, ..] if !place.starts_with('@') => {
            percent_decode_str(&place.replace('+', " "))
                .decode_utf8()
                .ok()?
                .into_owned()
        }
        [] | ["maps"] | ["maps", "search"] | ["search"] => {
            param(url, "query").or_else(|| param(url, "q"))?
        }
        _ => return None,
    };
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.strip_prefix("loc:").unwrap_or(&text);
    if text.is_empty() || text.starts_with("place_id:") {
        return None;
    }
    if is_coordinates(text) {
        return Some((String::new(), text.into()));
    }
    Some(match text.split_once(", ") {
        // Starts with a house number, so it's all address.
        Some((street, _)) if text.starts_with(|c: char| c.is_ascii_digit()) => {
            (street.into(), text.into())
        }
        Some((name, address)) => (name.into(), address.into()),
        None => (text.into(), String::new()),
    })
}

/// The place's own position, `!3d<lat>!4d<lng>`. The one after `@` is only where the map was looking.
fn read_pin(url: &Url) -> Option<Location> {
    let (_, rest) = url.path().rsplit_once("!3d")?;
    let (latitude, rest) = rest.split_once("!4d")?;
    let longitude = rest.split(['!', '/']).next()?;
    let pin = Location {
        latitude: latitude.parse().ok()?,
        longitude: longitude.parse().ok()?,
    };
    ((-90.0..=90.0).contains(&pin.latitude) && (-180.0..=180.0).contains(&pin.longitude))
        .then_some(pin)
}

/// Such as `48.8583,2.2944` or `48°51'30.1"N 2°17'40.1"E`.
fn is_coordinates(text: &str) -> bool {
    let decimal = text.split_once(',').is_some_and(|(lat, lng)| {
        lat.trim().parse::<f64>().is_ok() && lng.trim().parse::<f64>().is_ok()
    });
    decimal
        || (text.contains('°')
            && text
                .chars()
                .all(|c| c.is_ascii_digit() || " .,°'\"′″NSEW".contains(c)))
}

fn param(url: &Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn read(link: &str) -> Option<(String, String)> {
        // Google leading nowhere: only what's in the link counts.
        let place = resolve(link, |_| async { Ok(None) }).await.ok()?;
        Some((place.title, place.address))
    }

    #[tokio::test]
    async fn reads_full_links() {
        for (link, title, address) in [
            ("https://www.google.com/maps/place/Eiffel+Tower/@48.8583701,2.2944813,17z/data=!3m1!4b1?entry=ttu", "Eiffel Tower", ""),
            ("https://www.google.co.uk/maps/place/Caf%C3%A9+A+%26+B,+1+High+St,+London/data=!4m2", "Café A & B", "1 High St, London"),
            ("https://www.google.com/maps/place/221B+Baker+St,+London/", "221B Baker St", "221B Baker St, London"),
            ("https://www.google.com/maps/search/?api=1&query=Time+Out+Market%2C+Lisbon", "Time Out Market", "Lisbon"),
            ("https://maps.google.com?q=Belem+Tower,+Av.+Brasilia,+Lisboa&ftid=0x1:0x2", "Belem Tower", "Av. Brasilia, Lisboa"),
            ("https://www.google.com/maps/search/48.858370,+2.294481?entry=tts", "", "48.858370, 2.294481"),
            ("https://www.google.com/maps/place/48%C2%B051'30.1%22N+2%C2%B017'40.1%22E/@48.8,2.2,17z", "", "48°51'30.1\"N 2°17'40.1\"E"),
            ("google.com/maps/place/Louvre", "Louvre", ""),
            ("Look at this Louvre https://www.google.com/maps/place/Louvre thanks", "Louvre", ""),
        ] {
            assert_eq!(read(link).await, Some((title.into(), address.into())), "{link}");
        }
    }

    #[tokio::test]
    async fn rejects_links_without_a_place() {
        for link in [
            "",
            "not a link",
            "https://example.com/maps/place/Louvre",
            "https://google.com.evil.example/maps/place/Louvre",
            "https://www.google.com/maps/@48.8,2.2,17z",
            "https://www.google.com/maps/dir/Paris/Lyon/",
            "https://www.google.com/share.google?q=AbC123",
        ] {
            assert_eq!(read(link).await, None, "{link}");
        }
    }

    #[tokio::test]
    async fn follows_short_links_and_keeps_the_original() {
        let place = resolve("https://maps.app.goo.gl/abc", |url| async move {
            assert_eq!(url.as_str(), "https://maps.app.goo.gl/abc");
            Ok(Some(Url::parse("https://consent.google.com/m?continue=https%3A%2F%2Fwww.google.com%2Fmaps%2Fplace%2FLouvre%2C%2BParis&gl=FR")?))
        })
        .await
        .ok()
        .unwrap();
        assert_eq!(
            place,
            Place {
                title: "Louvre".into(),
                address: "Paris".into(),
                link: "https://maps.app.goo.gl/abc".into(),
                place_id: None,
                pin: None,
            }
        );
    }

    #[test]
    fn reads_the_pin() {
        let pin = |link| read_pin(&Url::parse(link).unwrap());
        let found = pin("https://www.google.com/maps/place/teamLab+Planets/@35.6493088,139.7899867,18z/data=!4m6!3m5!1s0x60:0x6d!8m2!3d35.6491207!4d139.7897739!16s%2Fg%2F11!18m1!1e1?entry=tts").unwrap();
        assert_eq!((found.latitude, found.longitude), (35.6491207, 139.7897739));
        assert_eq!(
            pin("https://www.google.com/maps/place/Louvre/@48.8,2.3,17z"),
            None
        );
        assert_eq!(
            pin("https://www.google.com/maps/place/X/data=!3d95!4d2"),
            None
        );
    }

    #[tokio::test]
    async fn only_requests_google() {
        for link in [
            "http://127.0.0.1:5432/",
            "https://example.com/",
            "http://goo.gl/maps/abc",
            "https://goo.gl:8443/maps/abc",
            "https://www.google.com/m?continue=http%3A%2F%2F169.254.169.254%2F",
        ] {
            let result = resolve(link, |url| async move { panic!("requested {url}") }).await;
            assert!(result.is_err(), "{link}");
        }
        // Nor does it follow a short link that leads elsewhere, or loop forever.
        let result = resolve("https://goo.gl/abc", |url| async move {
            assert_eq!(url.host_str(), Some("goo.gl"));
            Ok(Some(Url::parse("http://169.254.169.254/")?))
        })
        .await;
        assert!(result.is_err());
        let result = resolve("https://goo.gl/abc", |url| async { Ok(Some(url)) }).await;
        assert!(result.is_err());
    }
}
