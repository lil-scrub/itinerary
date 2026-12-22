//! Sign in with Google: OAuth authorization code flow with state and PKCE.

use std::time::Duration;

use anyhow::{bail, Context};
use argon2::password_hash::rand_core::{OsRng, RngCore};
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::Redirect,
    routing::get,
    Json, Router,
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use base64::{prelude::BASE64_URL_SAFE_NO_PAD, Engine};
use reqwest::Url;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::{
    auth::{normalize_email, start_session},
    error::AppError,
    AppState,
};

const COOKIE: &str = "google_flow";
const COOKIE_PATH: &str = "/api/auth/google";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/providers", get(providers))
        .route("/google", get(start))
        .route("/google/callback", get(callback))
}

#[derive(Clone)]
pub struct Google {
    pub client_id: String,
    pub client_secret: String,
    pub redirect_uri: String,
    pub auth_url: String,
    pub token_url: String,
    pub userinfo_url: String,
    pub http: reqwest::Client,
}

impl Google {
    /// None when the credentials aren't set, which hides the button.
    pub fn from_env() -> anyhow::Result<Option<Self>> {
        let var = |name| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
        let (client_id, client_secret) =
            match (var("GOOGLE_CLIENT_ID"), var("GOOGLE_CLIENT_SECRET")) {
                (Some(id), Some(secret)) => (id, secret),
                (None, None) => return Ok(None),
                _ => bail!("set both GOOGLE_CLIENT_ID and GOOGLE_CLIENT_SECRET, or neither"),
            };
        let public_url = var("PUBLIC_URL").context("Google sign-in needs PUBLIC_URL")?;
        Ok(Some(Self {
            client_id,
            client_secret,
            redirect_uri: format!("{}{COOKIE_PATH}/callback", public_url.trim_end_matches('/')),
            auth_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token_url: "https://oauth2.googleapis.com/token".into(),
            userinfo_url: "https://openidconnect.googleapis.com/v1/userinfo".into(),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .build()?,
        }))
    }

    async fn fetch_profile(&self, code: &str, verifier: &str) -> anyhow::Result<Profile> {
        let token: Token = self
            .http
            .post(&self.token_url)
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("client_id", &self.client_id),
                ("client_secret", &self.client_secret),
                ("redirect_uri", &self.redirect_uri),
                ("code_verifier", verifier),
            ])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let profile = self
            .http
            .get(&self.userinfo_url)
            .bearer_auth(token.access_token)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(profile)
    }
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
}

#[derive(Deserialize)]
struct Profile {
    sub: String,
    email: String,
    #[serde(default)]
    email_verified: bool,
    name: Option<String>,
}

async fn providers(State(state): State<AppState>) -> Json<Value> {
    Json(json!({ "google": state.google.is_some() }))
}

async fn start(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<(CookieJar, Redirect), AppError> {
    let google = configured(&state)?;
    let csrf = random_token();
    let verifier = random_token();
    let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let url = Url::parse_with_params(
        &google.auth_url,
        [
            ("response_type", "code"),
            ("client_id", &google.client_id),
            ("redirect_uri", &google.redirect_uri),
            ("scope", "openid email profile"),
            ("state", &csrf),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("prompt", "select_account"),
        ],
    )?;

    let mut cookie = Cookie::new(COOKIE, format!("{csrf}.{verifier}"));
    cookie.set_path(COOKIE_PATH);
    cookie.set_http_only(true);
    // Lax, not Strict: Google sends the browser back from another site.
    cookie.set_same_site(SameSite::Lax);
    cookie.set_secure(state.secure_cookies);
    cookie.set_max_age(time::Duration::minutes(10));
    Ok((jar.add(cookie), Redirect::to(url.as_str())))
}

#[derive(Deserialize)]
struct CallbackParams {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

/// The browser lands here from Google, so failures redirect to a page instead of returning JSON.
async fn callback(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(params): Query<CallbackParams>,
) -> Result<(CookieJar, Redirect), AppError> {
    let google = configured(&state)?;
    let flow = jar.get(COOKIE).map(|c| c.value().to_owned());
    let jar = jar.remove(Cookie::build(COOKIE).path(COOKIE_PATH));

    if params.error.as_deref() == Some("access_denied") {
        return Ok((jar, Redirect::to("/login")));
    }
    match sign_in(&state.db, google, flow, params).await {
        Ok(user_id) => {
            let jar = start_session(&state, jar, user_id).await?;
            Ok((jar, Redirect::to("/trips")))
        }
        Err(e) => {
            tracing::warn!("Google sign-in failed: {e:#}");
            Ok((jar, Redirect::to("/login?error=google")))
        }
    }
}

async fn sign_in(
    db: &PgPool,
    google: &Google,
    flow: Option<String>,
    params: CallbackParams,
) -> anyhow::Result<i64> {
    let flow = flow.context("no flow cookie")?;
    let (csrf, verifier) = flow.split_once('.').context("malformed flow cookie")?;
    if params.state.as_deref() != Some(csrf) {
        bail!("state mismatch");
    }
    let code = params.code.context("no code")?;
    let profile = google.fetch_profile(&code, verifier).await?;
    if !profile.email_verified {
        bail!("Google hasn't verified this email");
    }
    find_or_create_user(db, profile).await
}

async fn find_or_create_user(db: &PgPool, profile: Profile) -> anyhow::Result<i64> {
    let known = sqlx::query_scalar("SELECT id FROM users WHERE google_sub = $1")
        .bind(&profile.sub)
        .fetch_optional(db)
        .await?;
    if let Some(id) = known {
        return Ok(id);
    }

    let email = normalize_email(&profile.email).context("unusable email from Google")?;
    let name: String = profile
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| email.split('@').next().unwrap_or_default())
        .chars()
        .take(60)
        .collect();

    // Password signups never prove they own the email, but Google does. So when a password
    // account already has this email, drop its password and sessions: otherwise someone could
    // register your address first and keep access after you sign in with Google.
    let mut tx = db.begin().await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO users (email, name, google_sub) VALUES ($1, $2, $3)
         ON CONFLICT (email) DO UPDATE SET google_sub = EXCLUDED.google_sub, password_hash = NULL
         WHERE users.google_sub IS NULL OR users.google_sub = EXCLUDED.google_sub
         RETURNING id",
    )
    .bind(email)
    .bind(name)
    .bind(&profile.sub)
    .fetch_optional(&mut *tx)
    .await?
    .context("email belongs to a different Google account")?;
    sqlx::query("DELETE FROM sessions WHERE user_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(id)
}

fn configured(state: &AppState) -> Result<&Google, AppError> {
    state.google.as_ref().ok_or(AppError::Client(
        StatusCode::NOT_FOUND,
        "Google sign-in isn't set up.",
    ))
}

fn random_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}
