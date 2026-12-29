//! Sign-in from the mobile apps. Google blocks its sign-in page inside apps' web views, so the apps
//! sign in with Google, or Apple on iOS, through the phone itself. They send us the resulting ID
//! token, a JWT the provider signed, which we check against the provider's published keys.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::Context;
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::post,
    Json, Router,
};
use axum_extra::extract::cookie::CookieJar;
use jsonwebtoken::{jwk::JwkSet, Algorithm, DecodingKey, Validation};
use serde::{Deserialize, Deserializer};
use tokio::sync::Mutex;

use crate::{
    auth::{find_or_create_user, find_user, sign_in, Identity, Provider, SignedIn},
    error::AppError,
    AppState,
};

/// Providers publish new keys well before signing with them, so an hour-old copy is fine.
const KEYS_FRESH_FOR: Duration = Duration::from_secs(60 * 60);
/// A token naming a key we don't have also refetches, but not more often than this.
const REFETCH_AFTER: Duration = Duration::from_secs(60);

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/native/google", post(google))
        .route("/native/apple", post(apple))
}

/// Each is None when that sign-in isn't set up.
#[derive(Clone, Default)]
pub struct IdTokens {
    pub google: Option<Verifier>,
    pub apple: Option<Verifier>,
}

impl IdTokens {
    /// Google's tokens are for the website's OAuth client, because the apps name it as their
    /// server. Apple's are for the iOS app's bundle ID, from `APPLE_APP_ID`.
    pub fn from_env(google_client_id: Option<&str>) -> anyhow::Result<Self> {
        let apple = std::env::var("APPLE_APP_ID")
            .ok()
            .filter(|v| !v.trim().is_empty());
        Ok(Self {
            google: google_client_id
                .map(|id| {
                    Verifier::new(
                        &["https://accounts.google.com", "accounts.google.com"],
                        id,
                        "https://www.googleapis.com/oauth2/v3/certs",
                    )
                })
                .transpose()?,
            apple: apple
                .map(|id| {
                    Verifier::new(
                        &["https://appleid.apple.com"],
                        &id,
                        "https://appleid.apple.com/auth/keys",
                    )
                })
                .transpose()?,
        })
    }
}

#[derive(Clone)]
pub struct Verifier {
    issuers: Vec<String>,
    audience: String,
    keys_url: String,
    http: reqwest::Client,
    keys: Arc<Mutex<Option<(Instant, JwkSet)>>>,
}

impl Verifier {
    pub fn new(issuers: &[&str], audience: &str, keys_url: &str) -> anyhow::Result<Self> {
        Ok(Self {
            issuers: issuers.iter().map(|&i| i.into()).collect(),
            audience: audience.into(),
            keys_url: keys_url.into(),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .build()?,
            keys: Arc::default(),
        })
    }

    /// Checks the signature, issuer, audience and expiry.
    async fn verify(&self, token: &str) -> anyhow::Result<Claims> {
        let kid = jsonwebtoken::decode_header(token)?
            .kid
            .context("token names no key")?;
        let key = self.key(&kid).await?;
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_issuer(&self.issuers);
        validation.set_audience(&[&self.audience]);
        Ok(jsonwebtoken::decode(token, &key, &validation)?.claims)
    }

    async fn key(&self, kid: &str) -> anyhow::Result<DecodingKey> {
        let mut cached = self.keys.lock().await;
        let refetch = match &*cached {
            None => true,
            Some((at, keys)) => {
                at.elapsed() > KEYS_FRESH_FOR
                    || (keys.find(kid).is_none() && at.elapsed() > REFETCH_AFTER)
            }
        };
        if refetch {
            let keys: JwkSet = self
                .http
                .get(&self.keys_url)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            *cached = Some((Instant::now(), keys));
        }
        let (_, keys) = cached.as_ref().context("no keys")?;
        let jwk = keys.find(kid).context("token signed with an unknown key")?;
        Ok(DecodingKey::from_jwk(jwk)?)
    }
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    email: Option<String>,
    #[serde(default, deserialize_with = "flag")]
    email_verified: bool,
    /// Google includes the name. Apple never does, so the app sends it.
    name: Option<String>,
}

/// Apple has sent `email_verified` as both `true` and `"true"`.
fn flag<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Flag {
        Bool(bool),
        Text(String),
    }
    Ok(match Flag::deserialize(d)? {
        Flag::Bool(b) => b,
        Flag::Text(t) => t == "true",
    })
}

#[derive(Deserialize)]
struct SignInBody {
    id_token: String,
    /// Apple only shares the name on the first sign-in, and only with the app.
    name: Option<String>,
}

async fn google(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(body): Json<SignInBody>,
) -> Result<(CookieJar, Json<SignedIn>), AppError> {
    let verifier = state.id_tokens.google.clone();
    finish(&state, &headers, jar, Provider::Google, verifier, body).await
}

async fn apple(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(body): Json<SignInBody>,
) -> Result<(CookieJar, Json<SignedIn>), AppError> {
    let verifier = state.id_tokens.apple.clone();
    finish(&state, &headers, jar, Provider::Apple, verifier, body).await
}

async fn finish(
    state: &AppState,
    headers: &HeaderMap,
    jar: CookieJar,
    provider: Provider,
    verifier: Option<Verifier>,
    body: SignInBody,
) -> Result<(CookieJar, Json<SignedIn>), AppError> {
    let verifier = verifier.ok_or(AppError::Client(
        StatusCode::NOT_FOUND,
        "That sign-in isn't set up.",
    ))?;
    let failed = AppError::Client(
        StatusCode::UNAUTHORIZED,
        "That sign-in didn't work. Please try again.",
    );
    let claims = match verifier.verify(&body.id_token).await {
        Ok(claims) => claims,
        Err(e) => {
            tracing::warn!("native sign-in token rejected: {e:#}");
            return Err(failed);
        }
    };
    let Some(email) = claims.email.filter(|_| claims.email_verified) else {
        tracing::warn!("native sign-in without a verified email");
        return Err(failed);
    };
    let identity = Identity {
        sub: claims.sub,
        email,
        name: claims.name.or(body.name),
    };
    let Some(id) = find_or_create_user(&state.db, provider, identity).await? else {
        return Err(AppError::Client(
            StatusCode::CONFLICT,
            "That email's account is linked to a different login. Use that one instead.",
        ));
    };
    let user = find_user(&state.db, id).await?;
    sign_in(state, headers, jar, user).await
}
