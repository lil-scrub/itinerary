//! Exchange rates from Frankfurter, which blends the reference rates central banks publish.
//! It's free and needs no key. Rates change a few times a day at most, so each one is kept for a while.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use chrono::NaiveDate;
use metrics::counter;
use serde::{Deserialize, Serialize};

const KEEP: Duration = Duration::from_secs(60 * 60);

type Cache = HashMap<(String, String), (Instant, Rate)>;

#[derive(Clone)]
pub struct Rates {
    http: reqwest::Client,
    api_url: String,
    cache: Arc<Mutex<Cache>>,
}

/// One `base` buys `rate` of `quote`.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Rate {
    base: String,
    quote: String,
    rate: f64,
    date: NaiveDate,
}

impl Rates {
    pub fn new(api_url: String) -> Self {
        Self {
            http: reqwest::Client::builder()
                // Usually a second or two, sometimes more. The rest of the page doesn't wait for it.
                .timeout(Duration::from_secs(10))
                .build()
                .expect("static client settings"),
            api_url,
            cache: Arc::default(),
        }
    }

    /// The latest rate. If it can't be refreshed, the last one we had, which carries its own date.
    pub async fn latest(&self, base: &str, quote: &str) -> anyhow::Result<Rate> {
        let pair = (base.to_owned(), quote.to_owned());
        let known = self.cache.lock().unwrap().get(&pair).cloned();
        if let Some((fetched, rate)) = &known {
            if fetched.elapsed() < KEEP {
                lookup("cached");
                return Ok(rate.clone());
            }
        }
        match self.fetch(base, quote).await {
            Ok(rate) => {
                let entry = (Instant::now(), rate.clone());
                self.cache.lock().unwrap().insert(pair, entry);
                lookup("fetched");
                Ok(rate)
            }
            Err(e) => match known {
                Some((_, rate)) => {
                    tracing::warn!("exchange rate refresh failed, using the last one: {e:#}");
                    lookup("stale");
                    Ok(rate)
                }
                None => {
                    lookup("failed");
                    Err(e)
                }
            },
        }
    }

    async fn fetch(&self, base: &str, quote: &str) -> anyhow::Result<Rate> {
        let rate: Rate = self
            .http
            .get(format!("{}/rate/{base}/{quote}", self.api_url))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        anyhow::ensure!(rate.rate > 0.0, "got a rate of {}", rate.rate);
        Ok(rate)
    }
}

fn lookup(result: &'static str) {
    counter!("exchange_rate_lookups_total", "result" => result).increment(1);
}

/// Codes go into a URL. Whether the currency exists is up to the rate source.
pub fn is_code(code: &str) -> bool {
    code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase())
}
