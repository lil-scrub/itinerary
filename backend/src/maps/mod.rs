//! Everything the app asks of a map service, behind one trait so the service can be swapped.
//!
//! Google is the only real one so far. Without its key the app runs on [`NoMaps`], which knows
//! nothing, and stops just show what people typed. To add another service, implement [`Maps`] in
//! its own file here and pick it in [`from_env`].
//!
//! Place IDs only mean something to the service that issued them, so stops record which one that
//! was ([`Maps::name`]) and IDs from any other are left out.

use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

pub mod google;

pub type SharedMaps = Arc<dyn Maps>;

/// Shorter walks than this are shown instead of driving.
const WALK_UNDER: u64 = 15 * 60;

#[async_trait]
pub trait Maps: Send + Sync {
    /// Stored with each place ID. Changing it hides every ID saved under the old one.
    fn name(&self) -> &'static str;

    /// Shown beside anything the service supplied, where its terms ask for credit.
    fn credit(&self) -> Option<&'static str>;

    /// Whether this could be one of the service's place IDs. They come from the browser.
    fn is_place_id(&self, id: &str) -> bool;

    /// The ID of the place called `name` at `pin`, or None if the service can't be sure it's the
    /// same place. Only used when a link has no address, so the address can be shown instead.
    async fn find_place(&self, name: &str, pin: Location) -> anyhow::Result<Option<String>>;

    /// The place's current address. Looked up each time, since services tend not to let us keep it.
    async fn address(&self, id: &str) -> anyhow::Result<Option<String>>;

    /// Seconds to get from one place to the other, or None if there's no way to like this.
    async fn travel_time(
        &self,
        from: Place<'_>,
        to: Place<'_>,
        mode: Mode,
    ) -> anyhow::Result<Option<u64>>;

    /// Where to see the place on the service's own map.
    fn place_url(&self, id: &str, name: &str) -> Option<String>;

    /// Where to get directions on the service's own map.
    fn directions_url(&self, from: Place<'_>, to: Place<'_>, mode: Mode) -> Option<String>;
}

/// Google with the key in GOOGLE_MAPS_API_KEY, or nothing without one.
pub fn from_env(db: PgPool) -> SharedMaps {
    let key = std::env::var("GOOGLE_MAPS_API_KEY")
        .ok()
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty());
    match key {
        Some(key) => Arc::new(google::GoogleMaps::new(
            db,
            key,
            "https://places.googleapis.com/v1".into(),
            "https://routes.googleapis.com/directions/v2".into(),
        )),
        None => Arc::new(NoMaps),
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Location {
    pub latitude: f64,
    pub longitude: f64,
}

/// Where a stop is: what someone typed, or else a place ID from the service.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place<'a> {
    Address(&'a str),
    /// The name is for services that need text alongside the ID, such as in a link.
    Id {
        id: &'a str,
        name: &'a str,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Walk,
    Drive,
    Transit,
}

/// Minutes each way of getting from one stop to the next, or None when it wasn't looked up or
/// there's no route.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Leg {
    pub walk: Option<u64>,
    pub drive: Option<u64>,
    pub transit: Option<u64>,
    /// Directions for whichever of walking or driving is shown.
    pub url: Option<String>,
    pub credit: Option<&'static str>,
}

/// Walking first. Only when that takes 15 minutes or more do we also ask for driving, and public
/// transport for people who've turned it on, so short hops cost one request.
pub async fn leg(
    maps: &dyn Maps,
    from: Place<'_>,
    to: Place<'_>,
    transit: bool,
) -> anyhow::Result<Leg> {
    let walk = maps.travel_time(from, to, Mode::Walk).await?;
    let mut leg = Leg {
        walk: walk.map(minutes),
        ..Leg::default()
    };
    if !walk.is_some_and(|s| s < WALK_UNDER) {
        leg.drive = maps.travel_time(from, to, Mode::Drive).await?.map(minutes);
        if transit {
            leg.transit = maps
                .travel_time(from, to, Mode::Transit)
                .await?
                .map(minutes);
        }
    }
    if leg != Leg::default() {
        let shown = if leg.drive.is_some() {
            Mode::Drive
        } else {
            Mode::Walk
        };
        leg.url = maps.directions_url(from, to, shown);
        leg.credit = maps.credit();
    }
    Ok(leg)
}

/// Rounded up, so a short hop isn't "0 min".
fn minutes(seconds: u64) -> u64 {
    seconds.div_ceil(60).max(1)
}

/// For running without a map service: links still import, and nothing is looked up.
pub struct NoMaps;

#[async_trait]
impl Maps for NoMaps {
    fn name(&self) -> &'static str {
        "none"
    }

    fn credit(&self) -> Option<&'static str> {
        None
    }

    fn is_place_id(&self, _id: &str) -> bool {
        false
    }

    async fn find_place(&self, _name: &str, _pin: Location) -> anyhow::Result<Option<String>> {
        Ok(None)
    }

    async fn address(&self, _id: &str) -> anyhow::Result<Option<String>> {
        Ok(None)
    }

    async fn travel_time(
        &self,
        _from: Place<'_>,
        _to: Place<'_>,
        _mode: Mode,
    ) -> anyhow::Result<Option<u64>> {
        Ok(None)
    }

    fn place_url(&self, _id: &str, _name: &str) -> Option<String> {
        None
    }

    fn directions_url(&self, _from: Place<'_>, _to: Place<'_>, _mode: Mode) -> Option<String> {
        None
    }
}
