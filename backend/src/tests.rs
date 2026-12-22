//! Each test runs against its own temporary database, created by `sqlx::test`.

use axum::{
    body::Body,
    http::{header, Request, StatusCode},
    response::Response,
    Router,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;

fn app(db: PgPool) -> Router {
    crate::router(db, "does-not-exist", true, None)
}

async fn call(
    app: &Router,
    method: &str,
    path: &str,
    cookie: Option<&str>,
    body: Value,
) -> Response {
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(cookie) = cookie {
        req = req.header(header::COOKIE, cookie);
    }
    let req = req.body(Body::from(body.to_string())).unwrap();
    app.clone().oneshot(req).await.unwrap()
}

async fn sign_up(app: &Router, email: &str) -> Response {
    let body = json!({ "name": " Ana ", "email": email, "password": "correct horse" });
    call(app, "POST", "/api/auth/signup", None, body).await
}

fn set_cookie(res: &Response) -> String {
    res.headers()[header::SET_COOKIE].to_str().unwrap().into()
}

fn session(res: &Response) -> String {
    set_cookie(res).split(';').next().unwrap().into()
}

async fn json_body(res: Response) -> Value {
    serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

#[sqlx::test]
async fn signup_signs_you_in_and_logout_ends_the_session(db: PgPool) {
    let app = app(db.clone());
    let res = sign_up(&app, " Ana@Example.com ").await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let raw = set_cookie(&res);
    for attr in [
        "HttpOnly",
        "Secure",
        "SameSite=Lax",
        "Path=/",
        "Max-Age=2592000",
    ] {
        assert!(raw.contains(attr), "{attr} missing from {raw}");
    }
    let cookie = session(&res);

    let res = call(&app, "GET", "/api/auth/me", Some(&cookie), Value::Null).await;
    let me = json_body(res).await;
    assert_eq!(me["email"], "ana@example.com");
    assert_eq!(me["name"], "Ana");
    assert!(me.get("password_hash").is_none());

    let stored: String = sqlx::query_scalar("SELECT password_hash FROM users")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(stored.starts_with("$argon2id$"));

    let res = call(&app, "POST", "/api/auth/logout", Some(&cookie), Value::Null).await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert!(set_cookie(&res).contains("Max-Age=0"));
    // The old cookie is dead on the server too, not just cleared in the browser.
    let res = call(&app, "GET", "/api/auth/me", Some(&cookie), Value::Null).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn login_needs_the_right_password(db: PgPool) {
    let app = app(db);
    sign_up(&app, "ana@example.com").await;
    let login = |email: &str, password: &str| {
        let body = json!({ "email": email, "password": password });
        let app = app.clone();
        async move { call(&app, "POST", "/api/auth/login", None, body).await }
    };

    let res = login("ANA@example.com", "correct horse").await;
    assert_eq!(res.status(), StatusCode::OK);
    let cookie = session(&res);
    let res = call(&app, "GET", "/api/auth/me", Some(&cookie), Value::Null).await;
    assert_eq!(res.status(), StatusCode::OK);

    let wrong = login("ana@example.com", "wrong password").await;
    let unknown = login("nobody@example.com", "no such user").await;
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(unknown.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(json_body(wrong).await, json_body(unknown).await);
}

#[sqlx::test]
async fn signup_rejects_bad_input_and_taken_emails(db: PgPool) {
    let app = app(db);
    for (name, email, password) in [
        ("", "a@example.com", "long enough"),
        ("Ana", "not-an-email", "long enough"),
        ("Ana", "a b@example.com", "long enough"),
        ("Ana", "a@example.com", "short"),
    ] {
        let body = json!({ "name": name, "email": email, "password": password });
        let res = call(&app, "POST", "/api/auth/signup", None, body).await;
        assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY, "{email}");
    }
    assert_eq!(
        sign_up(&app, "a@example.com").await.status(),
        StatusCode::CREATED
    );
    assert_eq!(
        sign_up(&app, "A@example.com").await.status(),
        StatusCode::CONFLICT
    );
}

#[sqlx::test]
async fn expired_and_missing_sessions_are_signed_out(db: PgPool) {
    let app = app(db.clone());
    let cookie = session(&sign_up(&app, "ana@example.com").await);
    sqlx::query("UPDATE sessions SET expires_at = now() - interval '1 second'")
        .execute(&db)
        .await
        .unwrap();
    for cookie in [Some(cookie.as_str()), Some("session=made-up"), None] {
        let res = call(&app, "GET", "/api/auth/me", cookie, Value::Null).await;
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }
}

#[sqlx::test]
async fn repeated_attempts_are_blocked(db: PgPool) {
    let app = app(db);
    let body = json!({ "email": "ana@example.com", "password": "guess" });
    for _ in 0..20 {
        let res = call(&app, "POST", "/api/auth/login", None, body.clone()).await;
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }
    let res = call(&app, "POST", "/api/auth/login", None, body).await;
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[sqlx::test]
async fn unknown_api_paths_are_404(db: PgPool) {
    let res = call(&app(db), "GET", "/api/nope", None, Value::Null).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

/// A stand-in for Google. The authorization code picks which profile comes back.
async fn app_with_google(db: PgPool) -> Router {
    use axum::{
        extract::Form,
        http::HeaderMap,
        routing::{get, post},
        Json,
    };
    use std::collections::HashMap;

    async fn token(Form(form): Form<HashMap<String, String>>) -> Result<Json<Value>, StatusCode> {
        let ok = form["client_secret"] == "secret"
            && form["grant_type"] == "authorization_code"
            && form["redirect_uri"] == "https://trips.test/api/auth/google/callback"
            && form["code_verifier"].len() == 64;
        ok.then(|| Json(json!({ "access_token": form["code"] })))
            .ok_or(StatusCode::BAD_REQUEST)
    }
    async fn userinfo(headers: HeaderMap) -> Json<Value> {
        let token = headers[header::AUTHORIZATION].to_str().unwrap();
        Json(match token.trim_start_matches("Bearer ") {
            "ana" => {
                json!({ "sub": "1", "email": "Ana@example.com", "email_verified": true, "name": "Ana G" })
            }
            "ana-new-email" => {
                json!({ "sub": "1", "email": "new@example.com", "email_verified": true })
            }
            "other-sub" => {
                json!({ "sub": "2", "email": "ana@example.com", "email_verified": true })
            }
            _ => json!({ "sub": "3", "email": "ana@example.com", "email_verified": false }),
        })
    }
    let fake = Router::new()
        .route("/token", post(token))
        .route("/userinfo", get(userinfo));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, fake).await.unwrap() });

    let google = crate::google::Google {
        client_id: "id".into(),
        client_secret: "secret".into(),
        redirect_uri: "https://trips.test/api/auth/google/callback".into(),
        auth_url: "https://google.test/auth".into(),
        token_url: format!("{base}/token"),
        userinfo_url: format!("{base}/userinfo"),
        http: reqwest::Client::new(),
    };
    crate::router(db, "does-not-exist", true, Some(google))
}

/// Goes through the redirect to Google and back, returning the callback response.
async fn google_sign_in(app: &Router, code: &str) -> Response {
    let res = call(app, "GET", "/api/auth/google", None, Value::Null).await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let url = reqwest::Url::parse(location(&res)).unwrap();
    let state = url.query_pairs().find(|(k, _)| k == "state").unwrap().1;
    let path = format!("/api/auth/google/callback?code={code}&state={state}");
    call(app, "GET", &path, Some(&session(&res)), Value::Null).await
}

fn location(res: &Response) -> &str {
    res.headers()[header::LOCATION].to_str().unwrap()
}

fn session_cookie(res: &Response) -> Option<String> {
    res.headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap())
        .find(|v| v.starts_with("session="))
        .map(|v| v.split(';').next().unwrap().into())
}

#[sqlx::test]
async fn google_creates_an_account_then_finds_it_again(db: PgPool) {
    let app = app_with_google(db.clone()).await;
    // The second visit has a new email but the same Google ID.
    for code in ["ana", "ana-new-email"] {
        let res = google_sign_in(&app, code).await;
        assert_eq!(location(&res), "/trips");
        let cookie = session_cookie(&res).unwrap();
        let me = call(&app, "GET", "/api/auth/me", Some(&cookie), Value::Null).await;
        assert_eq!(json_body(me).await["email"], "ana@example.com");
    }
    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(users, 1);
    // No password was ever set, so password login must fail cleanly.
    let body = json!({ "email": "ana@example.com", "password": "" });
    let res = call(&app, "POST", "/api/auth/login", None, body).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn google_takes_over_an_unverified_password_account(db: PgPool) {
    let app = app_with_google(db).await;
    let old = session(&sign_up(&app, "ana@example.com").await);
    let res = google_sign_in(&app, "ana").await;
    assert_eq!(location(&res), "/trips");

    let me = call(&app, "GET", "/api/auth/me", Some(&old), Value::Null).await;
    assert_eq!(me.status(), StatusCode::UNAUTHORIZED);
    let body = json!({ "email": "ana@example.com", "password": "correct horse" });
    let res = call(&app, "POST", "/api/auth/login", None, body).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn google_rejects_forged_and_untrusted_callbacks(db: PgPool) {
    let app = app_with_google(db).await;
    let start = call(&app, "GET", "/api/auth/google", None, Value::Null).await;
    let flow = session(&start);
    for (cookie, query) in [
        (Some(flow.as_str()), "code=ana&state=forged"),
        (Some(flow.as_str()), "code=ana"),
        (None, "code=ana&state=forged"),
    ] {
        let path = format!("/api/auth/google/callback?{query}");
        let res = call(&app, "GET", &path, cookie, Value::Null).await;
        assert_eq!(location(&res), "/login?error=google");
        assert!(session_cookie(&res).is_none());
    }

    google_sign_in(&app, "ana").await;
    // Unverified email, and a different Google account claiming a linked email.
    for code in ["unverified", "other-sub"] {
        let res = google_sign_in(&app, code).await;
        assert_eq!(location(&res), "/login?error=google", "{code}");
        assert!(session_cookie(&res).is_none());
    }
}

#[sqlx::test]
async fn google_is_off_without_credentials(db: PgPool) {
    let app = app(db);
    let res = call(&app, "GET", "/api/auth/providers", None, Value::Null).await;
    assert_eq!(json_body(res).await["google"], false);
    let res = call(&app, "GET", "/api/auth/google", None, Value::Null).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}
