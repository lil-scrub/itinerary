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
    crate::router(db, "does-not-exist", true)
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
