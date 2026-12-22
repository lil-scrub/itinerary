//! Joining a trip through its invite link. Whoever holds the token can join, so it's unguessable.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::{
    auth::User,
    error::AppError,
    trips::{name_taken, Traveler, TravelerInput},
    AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/{token}", get(preview))
        .route("/{token}/people", get(people))
        .route("/{token}/join", post(join))
}

/// What someone sees before logging in: enough to recognize the trip, and no names but the owner's.
#[derive(Serialize, sqlx::FromRow)]
struct Preview {
    #[serde(skip)]
    trip_id: i64,
    name: String,
    destination: String,
    start_date: NaiveDate,
    end_date: NaiveDate,
    owner: String,
}

async fn preview(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Json<Preview>, AppError> {
    Ok(Json(find(&state.db, &token).await?))
}

#[derive(Serialize)]
struct Choices {
    /// Set when this user is already on the trip.
    joined_trip: Option<i64>,
    /// People on the trip who aren't linked to an account yet.
    unclaimed: Vec<Traveler>,
}

async fn people(
    user: User,
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Json<Choices>, AppError> {
    let trip = find(&state.db, &token).await?.trip_id;
    let joined_trip =
        sqlx::query_scalar("SELECT trip_id FROM trip_members WHERE trip_id = $1 AND user_id = $2")
            .bind(trip)
            .bind(user.id)
            .fetch_optional(&state.db)
            .await?;
    let unclaimed = sqlx::query_as(
        "SELECT id, name, user_id FROM travelers
         WHERE trip_id = $1 AND user_id IS NULL ORDER BY id",
    )
    .bind(trip)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(Choices {
        joined_trip,
        unclaimed,
    }))
}

/// Either take over a name already on the trip, or add a new one.
#[derive(Deserialize)]
#[serde(untagged)]
enum JoinInput {
    Existing { traveler_id: i64 },
    New(TravelerInput),
}

#[derive(Serialize)]
struct Joined {
    trip_id: i64,
}

async fn join(
    user: User,
    State(state): State<AppState>,
    Path(token): Path<String>,
    Json(input): Json<JoinInput>,
) -> Result<Json<Joined>, AppError> {
    let mut tx = state.db.begin().await?;
    // Locking the trip means a link cancelled at this moment either works or doesn't, never half.
    let trip_id: i64 =
        sqlx::query_scalar("SELECT id FROM trips WHERE invite_token = $1 FOR UPDATE")
            .bind(&token)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(bad_link)?;
    let new_member = sqlx::query(
        "INSERT INTO trip_members (trip_id, user_id, role) VALUES ($1, $2, 'member')
         ON CONFLICT DO NOTHING",
    )
    .bind(trip_id)
    .bind(user.id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if !new_member {
        return Ok(Json(Joined { trip_id }));
    }
    match input {
        JoinInput::Existing { traveler_id } => {
            let claimed = sqlx::query(
                "UPDATE travelers SET user_id = $3
                 WHERE id = $1 AND trip_id = $2 AND user_id IS NULL",
            )
            .bind(traveler_id)
            .bind(trip_id)
            .bind(user.id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            if claimed == 0 {
                return Err(AppError::Client(
                    StatusCode::CONFLICT,
                    "That name was just taken or removed. Pick another.",
                ));
            }
        }
        JoinInput::New(input) => {
            let added = sqlx::query(
                "INSERT INTO travelers (trip_id, name, user_id) VALUES ($1, $2, $3)
                 ON CONFLICT (trip_id, lower(name)) DO NOTHING",
            )
            .bind(trip_id)
            .bind(input.cleaned()?)
            .bind(user.id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            if added == 0 {
                return Err(name_taken());
            }
        }
    }
    tx.commit().await?;
    Ok(Json(Joined { trip_id }))
}

async fn find(db: &PgPool, token: &str) -> Result<Preview, AppError> {
    sqlx::query_as(
        "SELECT t.id AS trip_id, t.name, t.destination, t.start_date, t.end_date, u.name AS owner
         FROM trips t
         JOIN trip_members m ON m.trip_id = t.id AND m.role = 'owner'
         JOIN users u ON u.id = m.user_id
         WHERE t.invite_token = $1",
    )
    .bind(token)
    .fetch_optional(db)
    .await?
    .ok_or_else(bad_link)
}

fn bad_link() -> AppError {
    AppError::Client(
        StatusCode::NOT_FOUND,
        "This invite link doesn't work any more. Ask whoever sent it for a new one.",
    )
}
