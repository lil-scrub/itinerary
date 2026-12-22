//! Switch between local accounts without a password. Compiled out of release builds, which is
//! what production runs, and off in debug builds too unless DEV_LOGIN=true (set in mise.toml).

use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use axum_extra::extract::cookie::CookieJar;
use serde::Deserialize;

use crate::{
    auth::{start_session, User},
    error::AppError,
    AppState,
};

pub fn enabled() -> bool {
    std::env::var("DEV_LOGIN").as_deref() == Ok("true")
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/accounts", get(accounts))
        .route("/login", post(login))
}

async fn accounts(State(state): State<AppState>) -> Result<Json<Vec<User>>, AppError> {
    let users = sqlx::query_as("SELECT id, email, name, home_country FROM users ORDER BY name, id")
        .fetch_all(&state.db)
        .await?;
    Ok(Json(users))
}

#[derive(Deserialize)]
struct DevLogin {
    user_id: i64,
}

async fn login(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(body): Json<DevLogin>,
) -> Result<(CookieJar, Json<User>), AppError> {
    let user: User =
        sqlx::query_as("SELECT id, email, name, home_country FROM users WHERE id = $1")
            .bind(body.user_id)
            .fetch_optional(&state.db)
            .await?
            .ok_or(AppError::Client(
                StatusCode::NOT_FOUND,
                "That account no longer exists.",
            ))?;
    let jar = start_session(&state, jar, user.id).await?;
    Ok((jar, Json(user)))
}
