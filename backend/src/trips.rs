use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post, put},
    Json, Router,
};
use chrono::{NaiveDate, NaiveTime};
use reqwest::Url;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};

use crate::{
    auth::{random_token, User},
    changes,
    error::AppError,
    maps::{self, Leg, Maps, Place},
    rates::{self, Rate},
    AppState,
};

const MAX_DAYS: i64 = 90;
const MAX_PEOPLE: i64 = 50;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{trip}", get(show).put(update).delete(remove))
        .route("/{trip}/rate", get(exchange_rate))
        .route("/{trip}/invite", post(create_invite).delete(cancel_invite))
        .route("/{trip}/people", post(add_person))
        .route(
            "/{trip}/people/{person}",
            put(rename_person).delete(remove_person),
        )
        .route("/{trip}/stops", post(create_stop))
        .route("/{trip}/stops/{stop}", put(update_stop).delete(remove_stop))
        .route("/{trip}/stops/{stop}/address", get(place_address))
        .route("/{trip}/travel/{from}/{to}", get(travel_time))
}

#[derive(Serialize, sqlx::FromRow)]
struct Trip {
    id: i64,
    name: String,
    destination: String,
    start_date: NaiveDate,
    end_date: NaiveDate,
    /// Both are set when the trip shows an exchange rate, otherwise neither.
    local_currency: Option<String>,
    /// For people who haven't set a home country.
    home_currency: Option<String>,
    role: String,
    /// Only filled in for the owner.
    invite_token: Option<String>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Stop {
    id: i64,
    day: NaiveDate,
    #[serde(serialize_with = "hours_minutes")]
    start_time: Option<NaiveTime>,
    duration_minutes: Option<i32>,
    title: String,
    address: String,
    notes: String,
    link: String,
    /// From the current map service. Ones from another service are left out.
    place_id: Option<String>,
    added_by_id: Option<i64>,
    added_by: Option<String>,
    version: i32,
    /// Traveler IDs, or null when the whole group is going.
    people: Option<Vec<i64>>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Traveler {
    pub id: i64,
    pub name: String,
    pub user_id: Option<i64>,
}

#[derive(Deserialize)]
pub struct TravelerInput {
    name: String,
}

#[derive(Serialize)]
struct TripDetail {
    #[serde(flatten)]
    trip: Trip,
    people: Vec<Traveler>,
    stops: Vec<Stop>,
}

#[derive(Deserialize)]
struct TripInput {
    name: String,
    #[serde(default)]
    destination: String,
    start_date: NaiveDate,
    end_date: NaiveDate,
    local_currency: Option<String>,
    home_currency: Option<String>,
}

#[derive(Deserialize)]
struct StopInput {
    day: NaiveDate,
    start_time: Option<NaiveTime>,
    duration_minutes: Option<i32>,
    title: String,
    #[serde(default)]
    address: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    link: String,
    place_id: Option<String>,
    /// Traveler IDs, or null for the whole group.
    people: Option<Vec<i64>>,
}

#[derive(Deserialize)]
struct StopUpdate {
    /// The version the editor started from.
    version: i32,
    #[serde(flatten)]
    stop: StopInput,
}

async fn list(user: User, State(state): State<AppState>) -> Result<Json<Vec<Trip>>, AppError> {
    let trips = sqlx::query_as(
        "SELECT t.id, t.name, t.destination, t.start_date, t.end_date,
                t.local_currency, t.home_currency, m.role,
                CASE WHEN m.role = 'owner' THEN t.invite_token END AS invite_token
         FROM trips t JOIN trip_members m ON m.trip_id = t.id
         WHERE m.user_id = $1 ORDER BY t.start_date, t.id",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(trips))
}

async fn create(
    user: User,
    State(state): State<AppState>,
    Json(input): Json<TripInput>,
) -> Result<(StatusCode, Json<Trip>), AppError> {
    let input = input.cleaned()?;
    let mut tx = state.db.begin().await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO trips (name, destination, start_date, end_date, local_currency, home_currency)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(&input.name)
    .bind(&input.destination)
    .bind(input.start_date)
    .bind(input.end_date)
    .bind(&input.local_currency)
    .bind(&input.home_currency)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO trip_members (trip_id, user_id, role) VALUES ($1, $2, 'owner')")
        .bind(id)
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO travelers (trip_id, name, user_id) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(&user.name)
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    let trip = find_trip(&state.db, id, user.id).await?;
    Ok((StatusCode::CREATED, Json(trip)))
}

async fn show(
    user: User,
    State(state): State<AppState>,
    Path(trip): Path<i64>,
) -> Result<Json<TripDetail>, AppError> {
    let trip = find_trip(&state.db, trip, user.id).await?;
    let stops = sqlx::query_as(
        "SELECT s.id, s.day, s.start_time, s.duration_minutes, s.title, s.address, s.notes, s.link,
                CASE WHEN s.place_provider = $2 THEN s.place_id END AS place_id,
                s.created_by AS added_by_id, u.name AS added_by, s.version,
                CASE WHEN NOT s.for_everyone THEN ARRAY(
                    SELECT traveler_id FROM stop_travelers WHERE stop_id = s.id ORDER BY 1
                ) END AS people
         FROM stops s LEFT JOIN users u ON u.id = s.created_by
         WHERE s.trip_id = $1 ORDER BY s.day, s.start_time NULLS LAST, s.id",
    )
    .bind(trip.id)
    .bind(state.maps.name())
    .fetch_all(&state.db)
    .await?;
    let people =
        sqlx::query_as("SELECT id, name, user_id FROM travelers WHERE trip_id = $1 ORDER BY id")
            .bind(trip.id)
            .fetch_all(&state.db)
            .await?;
    Ok(Json(TripDetail {
        trip,
        people,
        stops,
    }))
}

async fn update(
    user: User,
    State(state): State<AppState>,
    Path(trip): Path<i64>,
    Json(input): Json<TripInput>,
) -> Result<Json<Trip>, AppError> {
    find_trip(&state.db, trip, user.id).await?;
    let input = input.cleaned()?;
    let mut tx = state.db.begin().await?;
    // Updating locks the trip row, so no stop can be added to a removed day meanwhile.
    sqlx::query(
        "UPDATE trips SET name = $2, destination = $3, start_date = $4, end_date = $5,
                local_currency = $6, home_currency = $7
         WHERE id = $1",
    )
    .bind(trip)
    .bind(&input.name)
    .bind(&input.destination)
    .bind(input.start_date)
    .bind(input.end_date)
    .bind(&input.local_currency)
    .bind(&input.home_currency)
    .execute(&mut *tx)
    .await?;
    let stranded: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM stops WHERE trip_id = $1 AND day NOT BETWEEN $2 AND $3)",
    )
    .bind(trip)
    .bind(input.start_date)
    .bind(input.end_date)
    .fetch_one(&mut *tx)
    .await?;
    if stranded {
        return Err(AppError::Client(
            StatusCode::CONFLICT,
            "Some stops are on days outside the new dates. Move or delete those stops first.",
        ));
    }
    tx.commit().await?;
    Ok(Json(find_trip(&state.db, trip, user.id).await?))
}

async fn remove(
    user: User,
    State(state): State<AppState>,
    Path(trip): Path<i64>,
) -> Result<StatusCode, AppError> {
    if find_trip(&state.db, trip, user.id).await?.role != "owner" {
        return Err(AppError::Client(
            StatusCode::FORBIDDEN,
            "Only the trip's owner can delete it.",
        ));
    }
    sqlx::query("DELETE FROM trips WHERE id = $1")
        .bind(trip)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn create_stop(
    user: User,
    State(state): State<AppState>,
    Path(trip): Path<i64>,
    Json(input): Json<StopInput>,
) -> Result<StatusCode, AppError> {
    find_trip(&state.db, trip, user.id).await?;
    let input = input.cleaned(&*state.maps)?;
    let mut tx = state.db.begin().await?;
    check_day(&mut tx, trip, input.day).await?;
    let stop: i64 = sqlx::query_scalar(
        "INSERT INTO stops (trip_id, day, start_time, title, address, notes, link, created_by, duration_minutes, place_id, place_provider)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
    )
    .bind(trip)
    .bind(input.day)
    .bind(input.start_time)
    .bind(&input.title)
    .bind(&input.address)
    .bind(&input.notes)
    .bind(&input.link)
    .bind(user.id)
    .bind(input.duration_minutes)
    .bind(&input.place_id)
    .bind(input.place_id.as_ref().map(|_| state.maps.name()))
    .fetch_one(&mut *tx)
    .await?;
    set_people(&mut tx, trip, stop, input.people).await?;
    tx.commit().await?;
    Ok(StatusCode::CREATED)
}

async fn update_stop(
    user: User,
    State(state): State<AppState>,
    Path((trip, stop)): Path<(i64, i64)>,
    Json(input): Json<StopUpdate>,
) -> Result<StatusCode, AppError> {
    find_trip(&state.db, trip, user.id).await?;
    let version = input.version;
    let input = input.stop.cleaned(&*state.maps)?;
    let mut tx = state.db.begin().await?;
    check_day(&mut tx, trip, input.day).await?;
    let before: Option<(NaiveDate, Option<NaiveTime>)> = sqlx::query_as(
        "SELECT day, start_time FROM stops WHERE id = $1 AND trip_id = $2 FOR UPDATE",
    )
    .bind(stop)
    .bind(trip)
    .fetch_optional(&mut *tx)
    .await?;
    let updated = sqlx::query(
        "UPDATE stops SET day = $4, start_time = $5, title = $6, address = $7, notes = $8,
                link = $9, duration_minutes = $10, place_id = $11,
                place_provider = $12, version = version + 1
         WHERE id = $1 AND trip_id = $2 AND version = $3",
    )
    .bind(stop)
    .bind(trip)
    .bind(version)
    .bind(input.day)
    .bind(input.start_time)
    .bind(&input.title)
    .bind(&input.address)
    .bind(&input.notes)
    .bind(&input.link)
    .bind(input.duration_minutes)
    .bind(&input.place_id)
    .bind(input.place_id.as_ref().map(|_| state.maps.name()))
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if updated == 0 {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM stops WHERE id = $1 AND trip_id = $2)",
        )
        .bind(stop)
        .bind(trip)
        .fetch_one(&mut *tx)
        .await?;
        return Err(if exists {
            AppError::Client(
                StatusCode::CONFLICT,
                "This stop was changed while you were editing. Save again to keep your version, or cancel to see the other one.",
            )
        } else {
            AppError::Client(StatusCode::NOT_FOUND, "This stop has been deleted.")
        });
    }
    set_people(&mut tx, trip, stop, input.people).await?;
    if let Some(before) = before.filter(|b| *b != (input.day, input.start_time)) {
        changes::record(&mut tx, stop, user.id, before).await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_stop(
    user: User,
    State(state): State<AppState>,
    Path((trip, stop)): Path<(i64, i64)>,
) -> Result<StatusCode, AppError> {
    find_trip(&state.db, trip, user.id).await?;
    // Deleting something already gone is fine: the result is what they asked for.
    sqlx::query("DELETE FROM stops WHERE id = $1 AND trip_id = $2")
        .bind(stop)
        .bind(trip)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The map service's address for a stop that has none of its own. Fetched every time, because
/// services tend not to let us store it.
async fn place_address(
    user: User,
    State(state): State<AppState>,
    Path((trip, stop)): Path<(i64, i64)>,
) -> Result<Json<Value>, AppError> {
    find_trip(&state.db, trip, user.id).await?;
    let place: Option<(String, String)> = sqlx::query_as(
        "SELECT place_id, title FROM stops
         WHERE id = $1 AND trip_id = $2 AND address = '' AND place_provider = $3",
    )
    .bind(stop)
    .bind(trip)
    .bind(state.maps.name())
    .fetch_optional(&state.db)
    .await?;
    let Some((id, title)) = place else {
        return Ok(Json(json!({ "address": null })));
    };
    let address = state.maps.address(&id).await.unwrap_or_else(|e| {
        tracing::warn!("address lookup failed: {e:#}");
        None
    });
    Ok(Json(match address {
        Some(address) => json!({
            "address": address,
            "url": state.maps.place_url(&id, &title),
            "credit": state.maps.credit(),
        }),
        None => json!({ "address": null }),
    }))
}

/// How long it takes to get from one stop to the next. Fetched every time, because services tend
/// not to let us store it. Empty when either stop has no address or there's no route.
async fn travel_time(
    user: User,
    State(state): State<AppState>,
    Path((trip, from, to)): Path<(i64, i64, i64)>,
) -> Result<Json<Leg>, AppError> {
    find_trip(&state.db, trip, user.id).await?;
    let found: Vec<(i64, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, title, address, CASE WHEN place_provider = $4 THEN place_id END
         FROM stops WHERE trip_id = $1 AND id IN ($2, $3)",
    )
    .bind(trip)
    .bind(from)
    .bind(to)
    .bind(state.maps.name())
    .fetch_all(&state.db)
    .await?;
    let place = |stop| {
        let (_, name, address, id) = found.iter().find(|s| s.0 == stop)?;
        match (address.as_str(), id) {
            ("", Some(id)) => Some(Place::Id { id, name }),
            ("", None) => None,
            (address, _) => Some(Place::Address(address)),
        }
    };
    let (Some(from), Some(to)) = (place(from), place(to)) else {
        return Ok(Json(Leg::default()));
    };
    let same = match (from, to) {
        (Place::Id { id: a, .. }, Place::Id { id: b, .. }) => a == b,
        _ => from == to,
    };
    if same {
        return Ok(Json(Leg::default()));
    }
    let leg = maps::leg(&*state.maps, from, to, user.show_transit)
        .await
        .unwrap_or_else(|e| {
            tracing::warn!("travel time lookup failed: {e:#}");
            Leg::default()
        });
    Ok(Json(leg))
}

/// The rate between the trip's currency and the person's own, or the trip's home currency if they
/// haven't set a country. Null if it's turned off, unavailable, or they're the same.
async fn exchange_rate(
    user: User,
    State(state): State<AppState>,
    Path(trip): Path<i64>,
) -> Result<Json<Option<Rate>>, AppError> {
    let trip = find_trip(&state.db, trip, user.id).await?;
    let (Some(local), Some(home)) = (trip.local_currency, trip.home_currency) else {
        return Ok(Json(None));
    };
    let home = user.home_currency.unwrap_or(&home);
    if home == local {
        return Ok(Json(None));
    }
    let rate = state.rates.latest(&local, home).await;
    Ok(Json(
        rate.inspect_err(|e| tracing::warn!("exchange rate lookup failed: {e:#}"))
            .ok(),
    ))
}

async fn add_person(
    user: User,
    State(state): State<AppState>,
    Path(trip): Path<i64>,
    Json(input): Json<TravelerInput>,
) -> Result<StatusCode, AppError> {
    find_trip(&state.db, trip, user.id).await?;
    let name = input.cleaned()?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM travelers WHERE trip_id = $1")
        .bind(trip)
        .fetch_one(&state.db)
        .await?;
    if count >= MAX_PEOPLE {
        return Err(invalid("A trip can have up to 50 people."));
    }
    let added = sqlx::query(
        "INSERT INTO travelers (trip_id, name) VALUES ($1, $2)
         ON CONFLICT (trip_id, lower(name)) DO NOTHING",
    )
    .bind(trip)
    .bind(name)
    .execute(&state.db)
    .await?
    .rows_affected();
    if added == 0 {
        return Err(name_taken());
    }
    Ok(StatusCode::CREATED)
}

async fn rename_person(
    user: User,
    State(state): State<AppState>,
    Path((trip, person)): Path<(i64, i64)>,
    Json(input): Json<TravelerInput>,
) -> Result<StatusCode, AppError> {
    find_trip(&state.db, trip, user.id).await?;
    let name = input.cleaned()?;
    let result = sqlx::query("UPDATE travelers SET name = $3 WHERE id = $1 AND trip_id = $2")
        .bind(person)
        .bind(trip)
        .bind(name)
        .execute(&state.db)
        .await;
    match result {
        Ok(done) if done.rows_affected() == 0 => Err(AppError::Client(
            StatusCode::NOT_FOUND,
            "This person is no longer on the trip.",
        )),
        Ok(_) => Ok(StatusCode::NO_CONTENT),
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Err(name_taken()),
        Err(e) => Err(e.into()),
    }
}

async fn remove_person(
    user: User,
    State(state): State<AppState>,
    Path((trip, person)): Path<(i64, i64)>,
) -> Result<StatusCode, AppError> {
    let role = find_trip(&state.db, trip, user.id).await?.role;
    let mut tx = state.db.begin().await?;
    let account: Option<Option<i64>> = sqlx::query_scalar(
        "SELECT user_id FROM travelers WHERE id = $1 AND trip_id = $2 FOR UPDATE",
    )
    .bind(person)
    .bind(trip)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(Some(account)) = account {
        let is_self = account == user.id;
        if role == "owner" && is_self {
            return Err(AppError::Client(
                StatusCode::CONFLICT,
                "You own this trip, so you can't leave it. You can delete it instead.",
            ));
        }
        if role != "owner" && !is_self {
            return Err(AppError::Client(
                StatusCode::FORBIDDEN,
                "Only the trip's owner can remove someone who has joined.",
            ));
        }
        sqlx::query("DELETE FROM trip_members WHERE trip_id = $1 AND user_id = $2")
            .bind(trip)
            .bind(account)
            .execute(&mut *tx)
            .await?;
        if !is_self {
            // They have the invite link too, so it has to stop working or they could rejoin.
            sqlx::query("UPDATE trips SET invite_token = NULL WHERE id = $1")
                .bind(trip)
                .execute(&mut *tx)
                .await?;
        }
    }
    sqlx::query("DELETE FROM travelers WHERE id = $1 AND trip_id = $2")
        .bind(person)
        .bind(trip)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Makes a link, replacing any earlier one.
async fn create_invite(
    user: User,
    State(state): State<AppState>,
    Path(trip): Path<i64>,
) -> Result<StatusCode, AppError> {
    set_invite(&state.db, trip, user.id, Some(random_token())).await
}

async fn cancel_invite(
    user: User,
    State(state): State<AppState>,
    Path(trip): Path<i64>,
) -> Result<StatusCode, AppError> {
    set_invite(&state.db, trip, user.id, None).await
}

async fn set_invite(
    db: &PgPool,
    trip: i64,
    user: i64,
    token: Option<String>,
) -> Result<StatusCode, AppError> {
    if find_trip(db, trip, user).await?.role != "owner" {
        return Err(AppError::Client(
            StatusCode::FORBIDDEN,
            "Only the trip's owner can manage the invite link.",
        ));
    }
    sqlx::query("UPDATE trips SET invite_token = $2 WHERE id = $1")
        .bind(trip)
        .bind(token)
        .execute(db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn set_people(
    tx: &mut PgConnection,
    trip: i64,
    stop: i64,
    people: Option<Vec<i64>>,
) -> Result<(), AppError> {
    sqlx::query("UPDATE stops SET for_everyone = $2 WHERE id = $1")
        .bind(stop)
        .bind(people.is_none())
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM stop_travelers WHERE stop_id = $1")
        .bind(stop)
        .execute(&mut *tx)
        .await?;
    let Some(mut people) = people else {
        return Ok(());
    };
    people.sort_unstable();
    people.dedup();
    // Selecting from this trip's travelers keeps out IDs from other trips.
    let added = sqlx::query(
        "INSERT INTO stop_travelers (stop_id, traveler_id)
         SELECT $1, id FROM travelers WHERE trip_id = $2 AND id = ANY($3)",
    )
    .bind(stop)
    .bind(trip)
    .bind(&people)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if added != people.len() as u64 {
        return Err(invalid(
            "Someone you picked is no longer on the trip. Check who's going and save again.",
        ));
    }
    Ok(())
}

/// Every trip route goes through this. Non-members get the same 404 as a missing trip.
async fn find_trip(db: &PgPool, trip: i64, user: i64) -> Result<Trip, AppError> {
    sqlx::query_as(
        "SELECT t.id, t.name, t.destination, t.start_date, t.end_date,
                t.local_currency, t.home_currency, m.role,
                CASE WHEN m.role = 'owner' THEN t.invite_token END AS invite_token
         FROM trips t JOIN trip_members m ON m.trip_id = t.id
         WHERE t.id = $1 AND m.user_id = $2",
    )
    .bind(trip)
    .bind(user)
    .fetch_optional(db)
    .await?
    .ok_or(AppError::Client(
        StatusCode::NOT_FOUND,
        "This trip doesn't exist, or you're not on it.",
    ))
}

/// Locks the trip's dates until the transaction ends.
async fn check_day(tx: &mut PgConnection, trip: i64, day: NaiveDate) -> Result<(), AppError> {
    let inside: Option<bool> = sqlx::query_scalar(
        "SELECT $2 BETWEEN start_date AND end_date FROM trips WHERE id = $1 FOR SHARE",
    )
    .bind(trip)
    .bind(day)
    .fetch_optional(tx)
    .await?;
    match inside {
        Some(true) => Ok(()),
        _ => Err(invalid("Pick a day within the trip's dates.")),
    }
}

impl TripInput {
    fn cleaned(self) -> Result<Self, AppError> {
        let name = text(&self.name, 100, "Keep the trip name under 100 characters.")?;
        if name.is_empty() {
            return Err(invalid("Give the trip a name."));
        }
        let destination = text(
            &self.destination,
            100,
            "Keep the destination under 100 characters.",
        )?;
        let days = (self.end_date - self.start_date).num_days() + 1;
        if days < 1 {
            return Err(invalid("The last day can't be before the first day."));
        }
        if days > MAX_DAYS {
            return Err(invalid("Trips can be up to 90 days long."));
        }
        match (&self.local_currency, &self.home_currency) {
            (None, None) => {}
            (Some(local), Some(home)) if rates::is_code(local) && rates::is_code(home) => {
                if local == home {
                    return Err(invalid("Pick two different currencies."));
                }
            }
            _ => return Err(invalid("Pick both currencies to show an exchange rate.")),
        }
        Ok(Self {
            name,
            destination,
            ..self
        })
    }
}

impl TravelerInput {
    pub fn cleaned(&self) -> Result<String, AppError> {
        let name = text(&self.name, 60, "Keep the name under 60 characters.")?;
        if name.is_empty() {
            return Err(invalid("Enter a name."));
        }
        Ok(name)
    }
}

pub fn name_taken() -> AppError {
    AppError::Client(
        StatusCode::CONFLICT,
        "Someone on this trip already has that name. Add an initial or nickname.",
    )
}

impl StopInput {
    fn cleaned(self, maps: &dyn Maps) -> Result<Self, AppError> {
        let title = text(&self.title, 150, "Keep the title under 150 characters.")?;
        if title.is_empty() {
            return Err(invalid("Give the stop a title."));
        }
        if self
            .duration_minutes
            .is_some_and(|m| !(1..=1440).contains(&m))
        {
            return Err(invalid("Durations can be from 1 minute to 24 hours."));
        }
        if self
            .place_id
            .as_deref()
            .is_some_and(|id| !maps.is_place_id(id))
        {
            return Err(invalid("That place didn't import properly. Try again."));
        }
        if self.people.as_ref().is_some_and(Vec::is_empty) {
            return Err(invalid("Pick at least one person."));
        }
        Ok(Self {
            title,
            address: text(&self.address, 300, "Keep the address under 300 characters.")?,
            notes: text(&self.notes, 2000, "Keep the notes under 2,000 characters.")?,
            link: clean_link(&self.link)?,
            ..self
        })
    }
}

fn text(raw: &str, max: usize, too_long: &'static str) -> Result<String, AppError> {
    let value = raw.trim();
    if value.chars().count() > max {
        return Err(invalid(too_long));
    }
    // Postgres text can't hold NUL.
    Ok(value.replace('\0', ""))
}

/// Only web links: a `javascript:` link would run code for everyone on the trip.
fn clean_link(raw: &str) -> Result<String, AppError> {
    let raw = text(raw, 1000, "That link is too long.")?;
    if raw.is_empty() {
        return Ok(raw);
    }
    let full = if raw.contains("://") {
        raw
    } else {
        format!("https://{raw}")
    };
    match Url::parse(&full) {
        Ok(url) if matches!(url.scheme(), "http" | "https") => Ok(url.into()),
        _ => Err(invalid("Enter a web link, like https://example.com.")),
    }
}

fn invalid(message: &'static str) -> AppError {
    AppError::Client(StatusCode::UNPROCESSABLE_ENTITY, message)
}

pub fn hours_minutes<S: Serializer>(time: &Option<NaiveTime>, s: S) -> Result<S::Ok, S::Error> {
    match time {
        Some(t) => s.serialize_some(&t.format("%H:%M").to_string()),
        None => s.serialize_none(),
    }
}
