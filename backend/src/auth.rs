use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

use argon2::{
    password_hash::{
        rand_core::{OsRng, RngCore},
        PasswordHash, PasswordHasher, PasswordVerifier, SaltString,
    },
    Argon2,
};
use axum::{
    extract::{FromRequestParts, State},
    http::{header::AUTHORIZATION, request::Parts, HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{postgres::PgRow, FromRow, PgPool, Row};
use tokio::sync::Semaphore;

use crate::{account::currency_of, error::AppError, AppState};

const COOKIE: &str = "session";
/// The mobile apps send `X-Client: app`. They get the session token in the response body and send
/// it back as a bearer token, since their pages can't share the site's cookies.
pub const CLIENT_HEADER: &str = "x-client";
const SESSION_DAYS: i32 = 30;
const MAX_ATTEMPTS: u32 = 20;
const ATTEMPT_WINDOW: Duration = Duration::from_secs(10 * 60);

/// Each hash uses about 19 MB and a full core, so cap how many run at once.
static HASHING: Semaphore = Semaphore::const_new(4);

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/signup", post(signup))
        .route("/login", post(login))
        .route("/logout", post(logout))
        .route("/me", get(me))
}

/// Queries for this need id, email, name, home_country and show_transit.
#[derive(Serialize)]
pub struct User {
    pub id: i64,
    pub email: String,
    pub name: String,
    pub home_country: Option<String>,
    /// Follows from the country.
    pub home_currency: Option<&'static str>,
    /// Also see public transport times between stops.
    pub show_transit: bool,
}

impl FromRow<'_, PgRow> for User {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        let home_country: Option<String> = row.try_get("home_country")?;
        Ok(Self {
            id: row.try_get("id")?,
            email: row.try_get("email")?,
            name: row.try_get("name")?,
            home_currency: home_country.as_deref().and_then(currency_of),
            home_country,
            show_transit: row.try_get("show_transit")?,
        })
    }
}

/// Add `user: User` to a handler's arguments to require a signed-in user.
impl FromRequestParts<AppState> for User {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let signed_out = AppError::Client(StatusCode::UNAUTHORIZED, "Please log in.");
        let Some(token) = session_token(&parts.headers) else {
            return Err(signed_out);
        };
        sqlx::query_as(
            "SELECT u.id, u.email, u.name, u.home_country, u.show_transit
             FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = $1 AND s.expires_at > now()",
        )
        .bind(token_hash(&token))
        .fetch_optional(&state.db)
        .await?
        .ok_or(signed_out)
    }
}

/// The apps' bearer token, or else the browser's cookie.
fn session_token(headers: &HeaderMap) -> Option<String> {
    let bearer = headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    match bearer {
        Some(token) => Some(token.trim().to_owned()),
        None => CookieJar::from_headers(headers)
            .get(COOKIE)
            .map(|c| c.value().to_owned()),
    }
}

/// What signing in returns. Only the apps get `token`, so page scripts never see a session.
#[derive(Serialize)]
pub struct SignedIn {
    #[serde(flatten)]
    pub user: User,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

#[derive(Deserialize)]
struct Signup {
    name: String,
    email: String,
    password: String,
}

#[derive(Deserialize)]
struct Login {
    email: String,
    password: String,
}

async fn signup(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(body): Json<Signup>,
) -> Result<(StatusCode, CookieJar, Json<SignedIn>), AppError> {
    let bad = |message| AppError::Client(StatusCode::UNPROCESSABLE_ENTITY, message);
    let name = body.name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(bad("Enter a name of up to 60 characters."));
    }
    let email = normalize_email(&body.email).ok_or(bad("Enter a valid email address."))?;
    if !(8..=128).contains(&body.password.chars().count()) {
        return Err(bad("Use a password of 8 to 128 characters."));
    }
    state.attempts.check(&headers)?;

    let hash = hash_password(body.password).await?;
    let user: User = sqlx::query_as(
        "INSERT INTO users (email, name, password_hash) VALUES ($1, $2, $3)
         ON CONFLICT (email) DO NOTHING RETURNING id, email, name, home_country, show_transit",
    )
    .bind(email)
    .bind(name)
    .bind(hash)
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::Client(
        StatusCode::CONFLICT,
        "That email already has an account. Log in instead.",
    ))?;

    let (jar, body) = sign_in(&state, &headers, jar, user).await?;
    Ok((StatusCode::CREATED, jar, body))
}

async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(body): Json<Login>,
) -> Result<(CookieJar, Json<SignedIn>), AppError> {
    state.attempts.check(&headers)?;
    let row = sqlx::query(
        "SELECT id, email, name, home_country, show_transit, password_hash FROM users WHERE email = $1",
    )
    .bind(normalize_email(&body.email).unwrap_or_default())
    .fetch_optional(&state.db)
    .await?;

    // Unknown emails and Google-only accounts still pay for a hash, so timing reveals nothing.
    let hash = match &row {
        Some(row) => row.try_get("password_hash")?,
        None => None,
    };
    let matches = verify_password(body.password, hash).await?;
    let user = match row {
        Some(row) if matches => User::from_row(&row)?,
        _ => {
            return Err(AppError::Client(
                StatusCode::UNAUTHORIZED,
                "That email and password don't match.",
            ))
        }
    };
    sign_in(&state, &headers, jar, user).await
}

async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Result<(CookieJar, StatusCode), AppError> {
    if let Some(token) = session_token(&headers) {
        delete_session(&state.db, &token).await?;
    }
    Ok((clear_cookie(jar), StatusCode::NO_CONTENT))
}

pub fn clear_cookie(jar: CookieJar) -> CookieJar {
    jar.remove(Cookie::build(COOKIE).path("/"))
}

async fn me(user: User) -> Json<User> {
    Json(user)
}

/// Starts a session as a cookie for browsers, or as a token in the body for the apps.
pub async fn sign_in(
    state: &AppState,
    headers: &HeaderMap,
    jar: CookieJar,
    user: User,
) -> Result<(CookieJar, Json<SignedIn>), AppError> {
    if headers.get(CLIENT_HEADER).is_some_and(|v| v == "app") {
        let token = new_session(&state.db, user.id).await?;
        return Ok((
            jar,
            Json(SignedIn {
                user,
                token: Some(token),
            }),
        ));
    }
    let jar = start_session(state, jar, user.id).await?;
    Ok((jar, Json(SignedIn { user, token: None })))
}

pub async fn start_session(
    state: &AppState,
    jar: CookieJar,
    user_id: i64,
) -> Result<CookieJar, AppError> {
    // Replace whatever session this browser had.
    if let Some(old) = jar.get(COOKIE) {
        delete_session(&state.db, old.value()).await?;
    }
    let token = new_session(&state.db, user_id).await?;

    let mut cookie = Cookie::new(COOKIE, token);
    cookie.set_path("/");
    cookie.set_http_only(true);
    cookie.set_same_site(SameSite::Lax);
    cookie.set_secure(state.secure_cookies);
    cookie.set_max_age(time::Duration::days(SESSION_DAYS.into()));
    Ok(jar.add(cookie))
}

/// Also clears out expired sessions.
async fn new_session(db: &PgPool, user_id: i64) -> sqlx::Result<String> {
    sqlx::query("DELETE FROM sessions WHERE expires_at < now()")
        .execute(db)
        .await?;
    let token = random_token();
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, expires_at)
         VALUES ($1, $2, now() + make_interval(days => $3))",
    )
    .bind(token_hash(&token))
    .bind(user_id)
    .bind(SESSION_DAYS)
    .execute(db)
    .await?;
    Ok(token)
}

pub async fn find_user(db: &PgPool, id: i64) -> sqlx::Result<User> {
    sqlx::query_as("SELECT id, email, name, home_country, show_transit FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(db)
        .await
}

/// Services that can sign people in. Each keeps its own permanent ID for the account.
#[derive(Clone, Copy)]
pub enum Provider {
    Google,
    Apple,
}

impl Provider {
    fn column(self) -> &'static str {
        match self {
            Self::Google => "google_sub",
            Self::Apple => "apple_sub",
        }
    }
}

/// Someone a provider vouches for, having checked that they own the email.
pub struct Identity {
    pub sub: String,
    pub email: String,
    pub name: Option<String>,
}

/// None when the email's account is already linked to someone else at this provider.
pub async fn find_or_create_user(
    db: &PgPool,
    provider: Provider,
    identity: Identity,
) -> anyhow::Result<Option<i64>> {
    let column = provider.column();
    let known = sqlx::query_scalar(&format!("SELECT id FROM users WHERE {column} = $1"))
        .bind(&identity.sub)
        .fetch_optional(db)
        .await?;
    if let Some(id) = known {
        return Ok(Some(id));
    }

    let Some(email) = normalize_email(&identity.email) else {
        anyhow::bail!("unusable email from the provider");
    };
    let name: String = identity
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| email.split('@').next().unwrap_or_default())
        .chars()
        .take(60)
        .collect();

    // Password signups never prove they own the email, but the provider does. So when a password
    // account already has this email, drop its password and sessions: otherwise someone could
    // register your address first and keep access after you sign in with Google or Apple.
    let mut tx = db.begin().await?;
    let id: Option<i64> = sqlx::query_scalar(&format!(
        "INSERT INTO users (email, name, {column}) VALUES ($1, $2, $3)
         ON CONFLICT (email) DO UPDATE SET {column} = EXCLUDED.{column}, password_hash = NULL
         WHERE users.{column} IS NULL OR users.{column} = EXCLUDED.{column}
         RETURNING id"
    ))
    .bind(email)
    .bind(name)
    .bind(&identity.sub)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(id) = id else {
        return Ok(None);
    };
    sqlx::query("DELETE FROM sessions WHERE user_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Some(id))
}

async fn delete_session(db: &PgPool, token: &str) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
        .bind(token_hash(token))
        .execute(db)
        .await?;
    Ok(())
}

fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

pub fn normalize_email(raw: &str) -> Option<String> {
    let email = raw.trim().to_lowercase();
    let (local, domain) = email.split_once('@')?;
    let valid = !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains('@')
        && !email.contains(|c: char| c.is_whitespace() || c.is_control())
        && email.len() <= 254;
    valid.then_some(email)
}

async fn hash_password(password: String) -> anyhow::Result<String> {
    let _permit = HASHING.acquire().await?;
    tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut OsRng);
        let hash = Argon2::default().hash_password(password.as_bytes(), &salt)?;
        Ok(hash.to_string())
    })
    .await?
}

async fn verify_password(password: String, hash: Option<String>) -> anyhow::Result<bool> {
    static DUMMY: LazyLock<String> = LazyLock::new(|| {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(b"no such user", &salt)
            .expect("default argon2 parameters are valid")
            .to_string()
    });
    let _permit = HASHING.acquire().await?;
    tokio::task::spawn_blocking(move || {
        let known = hash.is_some();
        let hash = hash.unwrap_or_else(|| DUMMY.clone());
        let parsed = PasswordHash::new(&hash)?;
        let matches = Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok();
        Ok(known && matches)
    })
    .await?
}

/// Limits signup and login attempts per client IP. In memory, so it resets on deploy.
#[derive(Clone, Default)]
pub struct Attempts(Arc<Mutex<HashMap<String, (u32, Instant)>>>);

impl Attempts {
    fn check(&self, headers: &HeaderMap) -> Result<(), AppError> {
        // Caddy sets X-Forwarded-For. The last entry is the one it added itself.
        let ip = headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit(',').next())
            .map_or("direct", str::trim);

        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, (_, since)| since.elapsed() < ATTEMPT_WINDOW);
        let entry = map.entry(ip.to_owned()).or_insert((0, Instant::now()));
        entry.0 += 1;
        if entry.0 > MAX_ATTEMPTS {
            return Err(AppError::Client(
                StatusCode::TOO_MANY_REQUESTS,
                "Too many attempts. Wait 10 minutes and try again.",
            ));
        }
        Ok(())
    }
}

/// 256 random bits, for anything where knowing the value grants access.
pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}
