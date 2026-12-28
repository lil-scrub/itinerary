//! Prometheus metrics, served on their own port so Caddy never routes the public to them.
//! Off unless METRICS_ADDR is set, which only production does.

use std::{net::SocketAddr, time::Duration};

use axum::{
    extract::{MatchedPath, Request},
    http::Method,
    middleware::Next,
    response::Response,
    routing::get,
    Router,
};
use metrics::{counter, gauge, histogram};
use metrics_exporter_prometheus::{Matcher, PrometheusBuilder};
use sqlx::PgPool;
use tokio::time::{interval, Instant};

/// Seconds. Most API calls take a few milliseconds; Google and Frankfurter lookups take seconds.
const BUCKETS: &[f64] = &[
    0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 20.0,
];

/// Installs the recorder and serves /metrics, if METRICS_ADDR is set.
pub async fn start(db: PgPool) -> anyhow::Result<()> {
    let Ok(addr) = std::env::var("METRICS_ADDR") else {
        return Ok(());
    };
    let addr: SocketAddr = addr.parse()?;
    let handle = PrometheusBuilder::new()
        .set_buckets_for_metric(
            Matcher::Full("http_request_duration_seconds".into()),
            BUCKETS,
        )?
        .install_recorder()?;

    let upkeep = handle.clone();
    tokio::spawn(async move {
        let mut tick = interval(Duration::from_secs(5));
        loop {
            tick.tick().await;
            upkeep.run_upkeep();
        }
    });
    tokio::spawn(count_rows(db));

    let app = Router::new().route("/metrics", get(move || async move { handle.render() }));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("metrics on {addr}");
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            tracing::error!("metrics server stopped: {e:#}");
        }
    });
    Ok(())
}

/// Totals that only the database knows. Google's count is per UTC day, like the limit.
async fn count_rows(db: PgPool) {
    let mut tick = interval(Duration::from_secs(60));
    loop {
        tick.tick().await;
        let counts = sqlx::query_as::<_, (i64, i64, i64, i32, i32)>(
            "SELECT (SELECT count(*) FROM users),
                    (SELECT count(*) FROM trips),
                    (SELECT count(*) FROM stops),
                    COALESCE(u.requests, 0), COALESCE(u.routes, 0)
             FROM (SELECT 1) one
             LEFT JOIN google_usage u ON u.day = (now() AT TIME ZONE 'utc')::date",
        )
        .fetch_one(&db)
        .await;
        match counts {
            Ok((users, trips, stops, places, routes)) => {
                gauge!("itinerary_users").set(users as f64);
                gauge!("itinerary_trips").set(trips as f64);
                gauge!("itinerary_stops").set(stops as f64);
                gauge!("google_places_requests_today").set(places as f64);
                gauge!("google_routes_requests_today").set(routes as f64);
            }
            Err(e) => tracing::warn!("counting rows for metrics failed: {e:#}"),
        }
    }
}

/// Labels requests by route template, such as /api/trips/{trip}, so IDs don't each make a series.
/// As a route layer it only sees matched routes: static files and unknown paths aren't counted.
pub async fn track(path: MatchedPath, req: Request, next: Next) -> Response {
    let method = match *req.method() {
        Method::GET | Method::POST | Method::PUT | Method::DELETE | Method::PATCH => {
            req.method().as_str().to_owned()
        }
        _ => "OTHER".to_owned(),
    };
    let route = path.as_str().to_owned();
    let start = Instant::now();
    let res = next.run(req).await;
    let status = res.status().as_u16().to_string();
    histogram!("http_request_duration_seconds", "method" => method.clone(), "route" => route.clone())
        .record(start.elapsed().as_secs_f64());
    counter!("http_requests_total", "method" => method, "route" => route, "status" => status)
        .increment(1);
    res
}
