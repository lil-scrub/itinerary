//! Tells people when someone else moves a stop they're going to.

use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use chrono::{NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;

use crate::{auth::User, error::AppError, trips::hours_minutes, AppState};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(list))
        .route("/seen", post(mark_seen))
}

#[derive(Serialize, sqlx::FromRow)]
struct Change {
    id: i64,
    trip_id: i64,
    trip_name: String,
    stop_id: i64,
    title: String,
    old_day: NaiveDate,
    #[serde(serialize_with = "hours_minutes")]
    old_start_time: Option<NaiveTime>,
    day: NaiveDate,
    #[serde(serialize_with = "hours_minutes")]
    start_time: Option<NaiveTime>,
    changed_by: Option<String>,
}

/// Leaves out stops they've since been taken off, and trips they've left.
async fn list(user: User, State(state): State<AppState>) -> Result<Json<Vec<Change>>, AppError> {
    let changes = sqlx::query_as(
        "SELECT c.id, t.id AS trip_id, t.name AS trip_name, s.id AS stop_id, s.title,
                c.old_day, c.old_start_time, s.day, s.start_time,
                COALESCE(editor.name, u.name) AS changed_by
         FROM stop_changes c
         JOIN stops s ON s.id = c.stop_id
         JOIN trips t ON t.id = s.trip_id
         JOIN travelers me ON me.trip_id = t.id AND me.user_id = c.user_id
         LEFT JOIN travelers editor ON editor.trip_id = t.id AND editor.user_id = c.changed_by
         LEFT JOIN users u ON u.id = c.changed_by
         WHERE c.user_id = $1 AND (s.for_everyone OR EXISTS (
             SELECT 1 FROM stop_travelers st WHERE st.stop_id = s.id AND st.traveler_id = me.id
         ))
         ORDER BY c.id",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(changes))
}

#[derive(Deserialize)]
struct Seen {
    ids: Vec<i64>,
}

async fn mark_seen(
    user: User,
    State(state): State<AppState>,
    Json(seen): Json<Seen>,
) -> Result<StatusCode, AppError> {
    sqlx::query("DELETE FROM stop_changes WHERE user_id = $1 AND id = ANY($2)")
        .bind(user.id)
        .bind(&seen.ids)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Call after the stop and its people are saved, with where the stop was before.
pub async fn record(
    tx: &mut PgConnection,
    stop: i64,
    editor: i64,
    (old_day, old_time): (NaiveDate, Option<NaiveTime>),
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO stop_changes AS c (user_id, stop_id, old_day, old_start_time, changed_by)
         SELECT p.user_id, s.id, $3, $4, $2
         FROM stops s JOIN travelers p ON p.trip_id = s.trip_id
         WHERE s.id = $1 AND p.user_id <> $2 AND (s.for_everyone OR EXISTS (
             SELECT 1 FROM stop_travelers st WHERE st.stop_id = s.id AND st.traveler_id = p.id
         ))
         ON CONFLICT (user_id, stop_id)
         DO UPDATE SET id = EXCLUDED.id, changed_by = EXCLUDED.changed_by",
    )
    .bind(stop)
    .bind(editor)
    .bind(old_day)
    .bind(old_time)
    .execute(&mut *tx)
    .await?;
    // Nothing to tell the editor, or anyone for whom the stop is back where they last knew it.
    sqlx::query(
        "DELETE FROM stop_changes c USING stops s
         WHERE c.stop_id = $1 AND s.id = c.stop_id AND (c.user_id = $2 OR (
             c.old_day = s.day AND c.old_start_time IS NOT DISTINCT FROM s.start_time
         ))",
    )
    .bind(stop)
    .bind(editor)
    .execute(&mut *tx)
    .await?;
    Ok(())
}
