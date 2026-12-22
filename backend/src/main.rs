use std::net::SocketAddr;

use axum::{extract::State, http::StatusCode, routing::get, Json, Router};
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool};
use tower_http::{
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};

mod auth;
mod error;
mod google;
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

    // In production the built frontend is baked into the image; in dev Vite serves it.
    let static_dir = std::env::var("STATIC_DIR").unwrap_or_else(|_| "../frontend/dist".into());
    // Secure unless explicitly turned off, which only local http development does.
    let secure_cookies = std::env::var("COOKIE_SECURE").as_deref() != Ok("false");
    let app = router(db, &static_dir, secure_cookies, google::Google::from_env()?)
        .layer(TraceLayer::new_for_http());

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(3000);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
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
) -> Router {
    // Client-side routes such as /login get index.html with a 200.
    let spa =
        ServeDir::new(static_dir).fallback(ServeFile::new(format!("{static_dir}/index.html")));

    let api = Router::new()
        .route("/health", get(health))
        .nest("/auth", auth::routes().merge(google::routes()))
        .nest("/trips", trips::routes())
        .fallback(|| async { AppError::Client(StatusCode::NOT_FOUND, "Not found.") });

    Router::new()
        .nest("/api", api)
        .fallback_service(spa)
        .with_state(AppState {
            db,
            attempts: auth::Attempts::default(),
            secure_cookies,
            google,
        })
}

async fn health(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    sqlx::query("SELECT 1").execute(&state.db).await?;
    Ok(Json(json!({ "status": "ok" })))
}
