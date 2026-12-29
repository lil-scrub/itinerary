use std::{net::SocketAddr, time::Duration};

use axum::{
    extract::State,
    http::{header, HeaderName, HeaderValue, Method, StatusCode},
    middleware,
    routing::get,
    Json, Router,
};
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool};
use tower_http::{
    cors::CorsLayer,
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};

mod account;
mod auth;
mod changes;
#[cfg(debug_assertions)]
mod dev;
mod error;
mod google;
mod invites;
mod maps;
mod native;
mod places;
mod rates;
mod telemetry;
#[cfg(test)]
mod tests;
mod trips;

use error::AppError;

#[derive(Clone)]
struct AppState {
    db: PgPool,
    attempts: auth::Attempts,
    secure_cookies: bool,
    google: Option<google::Google>,
    /// Checks sign-ins from the mobile apps.
    id_tokens: native::IdTokens,
    /// For following short Google Maps links.
    places: places::Places,
    rates: rates::Rates,
    /// Addresses and travel times, from whichever map service is set up.
    maps: maps::SharedMaps,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let database_url = std::env::var("DATABASE_URL")?;
    let db = PgPoolOptions::new()
        .max_connections(5)
        .connect(&database_url)
        .await?;
    sqlx::migrate!("./migrations").run(&db).await?;
    telemetry::start(db.clone()).await?;

    // In production the built frontend is baked into the image; in dev Vite serves it.
    let static_dir = std::env::var("STATIC_DIR").unwrap_or_else(|_| "../frontend/dist".into());
    // Secure unless explicitly turned off, which only local http development does.
    let secure_cookies = std::env::var("COOKIE_SECURE").as_deref() != Ok("false");
    let google = google::Google::from_env()?;
    let id_tokens = native::IdTokens::from_env(google.as_ref().map(|g| g.client_id.as_str()))?;
    let rates = rates::Rates::new("https://api.frankfurter.dev/v2".into());
    let maps = maps::from_env(db.clone());
    let app = router(
        db,
        &static_dir,
        secure_cookies,
        google,
        id_tokens,
        rates,
        maps,
    )
    .layer(TraceLayer::new_for_http());

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(3000);
    let host = [0, 0, 0, 0];
    // Passwordless switching must not be reachable from the rest of the network.
    #[cfg(debug_assertions)]
    let host = if dev::enabled() { [127, 0, 0, 1] } else { host };
    let addr = SocketAddr::from((host, port));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("listening on {addr}");
    axum::serve(listener, app).await?;
    Ok(())
}

fn router(
    db: PgPool,
    static_dir: &str,
    secure_cookies: bool,
    google: Option<google::Google>,
    id_tokens: native::IdTokens,
    rates: rates::Rates,
    maps: maps::SharedMaps,
) -> Router {
    // Client-side routes such as /login get index.html with a 200.
    let spa =
        ServeDir::new(static_dir).fallback(ServeFile::new(format!("{static_dir}/index.html")));

    let api = Router::new()
        .route("/health", get(health))
        .nest(
            "/auth",
            auth::routes()
                .merge(google::routes())
                .merge(native::routes()),
        )
        .nest("/account", account::routes())
        .nest("/trips", trips::routes())
        .nest("/invites", invites::routes())
        .nest("/changes", changes::routes())
        .nest("/places", places::routes())
        .fallback(|| async { AppError::Client(StatusCode::NOT_FOUND, "Not found.") });

    #[cfg(debug_assertions)]
    let api = if dev::enabled() {
        api.nest("/dev", dev::routes())
    } else {
        api
    };

    Router::new()
        .nest("/api", api.layer(app_cors()))
        .route_layer(middleware::from_fn(telemetry::track))
        .fallback_service(spa)
        .with_state(AppState {
            db,
            attempts: auth::Attempts::default(),
            secure_cookies,
            google,
            id_tokens,
            places: places::Places::new(),
            rates,
            maps,
        })
}

/// The mobile apps load the frontend from their own origin, iOS's and Android's, and call the API
/// with a bearer token. Credentials aren't allowed, and session cookies are SameSite=Lax, so pages
/// on these origins can't use someone's browser session.
fn app_cors() -> CorsLayer {
    CorsLayer::new()
        .allow_origin([
            HeaderValue::from_static("capacitor://localhost"),
            HeaderValue::from_static("https://localhost"),
        ])
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            HeaderName::from_static(auth::CLIENT_HEADER),
        ])
        .max_age(Duration::from_secs(60 * 60))
}

async fn health(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    sqlx::query("SELECT 1").execute(&state.db).await?;
    Ok(Json(json!({ "status": "ok" })))
}
