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
use std::sync::Arc;
use tower::ServiceExt;

use crate::maps::SharedMaps;

fn app(db: PgPool) -> Router {
    app_with_maps(db, no_maps())
}

fn app_with_maps(db: PgPool, maps: SharedMaps) -> Router {
    crate::router(
        db,
        "does-not-exist",
        true,
        None,
        Default::default(),
        no_rates(),
        maps,
    )
}

/// No map service, so no addresses, travel times or requests.
fn no_maps() -> SharedMaps {
    Arc::new(crate::maps::NoMaps)
}

/// Every lookup fails, without touching the network.
fn no_rates() -> crate::rates::Rates {
    crate::rates::Rates::new(String::new())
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

#[sqlx::test]
async fn metrics_label_requests_by_route_not_id(db: PgPool) {
    let recorder = metrics_exporter_prometheus::PrometheusBuilder::new().build_recorder();
    let handle = recorder.handle();
    let _local = metrics::set_default_local_recorder(&recorder);

    let app = app(db);
    let (cookie, trip) = owner_with_trip(&app).await;
    get(&app, &trip, &cookie).await;
    call(&app, "GET", "/api/nope", None, Value::Null).await;

    let out = handle.render();
    assert!(out
        .contains(r#"http_requests_total{method="GET",route="/api/trips/{trip}",status="200"} 1"#));
    assert!(!out.contains(&format!("{trip}\"")));
    // Unknown paths aren't routes, so scanners can't add series.
    assert!(!out.contains("/api/nope"));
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
    crate::router(
        db,
        "does-not-exist",
        true,
        Some(google),
        Default::default(),
        no_rates(),
        no_maps(),
    )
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

fn lisbon() -> Value {
    json!({ "name": " Lisbon ", "destination": "Portugal", "start_date": "2027-05-01", "end_date": "2027-05-03" })
}

fn stop(day: &str, time: Option<&str>, title: &str) -> Value {
    json!({ "day": day, "start_time": time, "title": title })
}

/// Signs up and creates a trip. Returns the session cookie and the trip's path.
async fn owner_with_trip(app: &Router) -> (String, String) {
    let cookie = session(&sign_up(app, "ana@example.com").await);
    let res = call(app, "POST", "/api/trips", Some(&cookie), lisbon()).await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let trip = json_body(res).await;
    assert_eq!(trip["name"], "Lisbon");
    (cookie, format!("/api/trips/{}", trip["id"]))
}

async fn get(app: &Router, path: &str, cookie: &str) -> Value {
    json_body(call(app, "GET", path, Some(cookie), Value::Null).await).await
}

#[sqlx::test]
async fn stops_are_ordered_by_day_then_time(db: PgPool) {
    let app = app(db);
    let (ana, trip) = owner_with_trip(&app).await;
    let stops = format!("{trip}/stops");
    for body in [
        stop("2027-05-02", Some("09:00"), "third"),
        stop("2027-05-01", None, "second, any time"),
        stop("2027-05-01", Some("20:15"), "first"),
    ] {
        let res = call(&app, "POST", &stops, Some(&ana), body).await;
        assert_eq!(res.status(), StatusCode::CREATED);
    }
    let detail = get(&app, &trip, &ana).await;
    let titles: Vec<_> = detail["stops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| &s["title"])
        .collect();
    assert_eq!(titles, ["first", "second, any time", "third"]);
    assert_eq!(detail["stops"][0]["start_time"], "20:15");
    assert_eq!(detail["stops"][1]["start_time"], Value::Null);
    assert_eq!(detail["stops"][0]["added_by"], "Ana");
    assert_eq!(
        get(&app, "/api/trips", &ana)
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[sqlx::test]
async fn outsiders_cannot_see_or_touch_a_trip(db: PgPool) {
    let app = app(db);
    let (ana, trip) = owner_with_trip(&app).await;
    let stops = format!("{trip}/stops");
    let body = stop("2027-05-01", None, "Museum");
    call(&app, "POST", &stops, Some(&ana), body.clone()).await;
    let id = get(&app, &trip, &ana).await["stops"][0]["id"].clone();
    let stop_path = format!("{stops}/{id}");
    let mut edit = body.clone();
    edit["version"] = json!(1);

    let eve = session(&sign_up(&app, "eve@example.com").await);
    let eves = json_body(call(&app, "POST", "/api/trips", Some(&eve), lisbon()).await).await;
    // Going through your own trip doesn't reach someone else's stop either.
    let sideways = format!("/api/trips/{}/stops/{id}", eves["id"]);
    for (method, path, body) in [
        ("GET", &trip, Value::Null),
        ("PUT", &trip, lisbon()),
        ("DELETE", &trip, Value::Null),
        ("POST", &stops, body),
        ("PUT", &stop_path, edit.clone()),
        ("DELETE", &stop_path, Value::Null),
        ("PUT", &sideways, edit),
    ] {
        let res = call(&app, method, path, Some(&eve), body.clone()).await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND, "{method} {path}");
        let res = call(&app, method, path, None, body).await;
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{method} {path}");
    }
    call(&app, "DELETE", &sideways, Some(&eve), Value::Null).await;
    assert_eq!(
        get(&app, &trip, &ana).await["stops"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        get(&app, "/api/trips", &eve)
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[sqlx::test]
async fn members_can_edit_but_only_the_owner_deletes(db: PgPool) {
    let app = app(db.clone());
    let (ana, trip) = owner_with_trip(&app).await;
    let ben = session(&sign_up(&app, "ben@example.com").await);
    sqlx::query(
        "INSERT INTO trip_members (trip_id, user_id, role)
         SELECT t.id, u.id, 'member' FROM trips t, users u WHERE u.email = 'ben@example.com'",
    )
    .execute(&db)
    .await
    .unwrap();

    let body = stop("2027-05-01", None, "Beach");
    let res = call(&app, "POST", &format!("{trip}/stops"), Some(&ben), body).await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let res = call(&app, "DELETE", &trip, Some(&ben), Value::Null).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let res = call(&app, "DELETE", &trip, Some(&ana), Value::Null).await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    let res = call(&app, "GET", &trip, Some(&ana), Value::Null).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn stale_edits_do_not_overwrite_newer_ones(db: PgPool) {
    let app = app(db);
    let (ana, trip) = owner_with_trip(&app).await;
    let stops = format!("{trip}/stops");
    call(
        &app,
        "POST",
        &stops,
        Some(&ana),
        stop("2027-05-01", None, "Museum"),
    )
    .await;
    let id = get(&app, &trip, &ana).await["stops"][0]["id"].clone();
    let path = format!("{stops}/{id}");
    let edit = |title: &str, version: i32| {
        let mut body = stop("2027-05-03", Some("10:00"), title);
        body["version"] = json!(version);
        call(&app, "PUT", &path, Some(&ana), body)
    };
    assert_eq!(edit("Mine", 1).await.status(), StatusCode::NO_CONTENT);
    assert_eq!(edit("Stale", 1).await.status(), StatusCode::CONFLICT);
    let saved = get(&app, &trip, &ana).await["stops"][0].clone();
    assert_eq!(
        (&saved["title"], &saved["day"]),
        (&json!("Mine"), &json!("2027-05-03"))
    );

    let res = call(&app, "DELETE", &path, Some(&ana), Value::Null).await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(edit("Gone", 2).await.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn trip_and_stop_input_is_validated(db: PgPool) {
    let app = app(db);
    let (ana, trip) = owner_with_trip(&app).await;
    for (key, value) in [
        ("name", " "),
        ("end_date", "2027-04-30"),
        ("end_date", "2027-09-01"),
    ] {
        let mut body = lisbon();
        body[key] = json!(value);
        let res = call(&app, "POST", "/api/trips", Some(&ana), body).await;
        assert_eq!(
            res.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{key} {value}"
        );
    }
    let stops = format!("{trip}/stops");
    for (key, value) in [
        ("title", ""),
        ("day", "2027-05-04"),
        ("link", "javascript:alert(1)"),
        ("link", "javascript://x/%0aalert(1)"),
    ] {
        let mut body = stop("2027-05-01", None, "Museum");
        body[key] = json!(value);
        let res = call(&app, "POST", &stops, Some(&ana), body).await;
        assert_eq!(
            res.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{key} {value}"
        );
    }
    let mut body = stop("2027-05-03", None, "Museum");
    body["link"] = json!("example.com/tickets");
    call(&app, "POST", &stops, Some(&ana), body).await;
    let detail = get(&app, &trip, &ana).await;
    assert_eq!(detail["stops"][0]["link"], "https://example.com/tickets");

    // Shortening the trip would strand the stop on May 3, so nothing changes.
    let mut shorter = lisbon();
    shorter["end_date"] = json!("2027-05-02");
    let res = call(&app, "PUT", &trip, Some(&ana), shorter).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    assert_eq!(get(&app, &trip, &ana).await["end_date"], "2027-05-03");
}

#[sqlx::test]
async fn stops_can_be_for_some_people_or_everyone(db: PgPool) {
    let app = app(db);
    let (ana, trip) = owner_with_trip(&app).await;
    let people = format!("{trip}/people");
    let stops = format!("{trip}/stops");
    for name in ["Ben", "Grandad"] {
        let res = call(&app, "POST", &people, Some(&ana), json!({ "name": name })).await;
        assert_eq!(res.status(), StatusCode::CREATED);
    }
    let res = call(&app, "POST", &people, Some(&ana), json!({ "name": "ben" })).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);

    let detail = get(&app, &trip, &ana).await;
    assert_eq!(detail["people"][0]["name"], "Ana");
    let id = |i: usize| detail["people"][i]["id"].clone();
    let (ana_id, ben, grandad) = (id(0), id(1), id(2));

    let with = |title: &str, time: &str, who: Value| {
        let mut body = stop("2027-05-01", Some(time), title);
        body["people"] = who;
        call(&app, "POST", &stops, Some(&ana), body)
    };
    with("Museum", "13:00", json!([ben, ana_id, ben])).await;
    with("Rest", "13:30", json!([grandad])).await;
    with("Show", "17:00", Value::Null).await;
    assert_eq!(
        with("Nobody", "18:00", json!([])).await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        with("Stranger", "18:00", json!([ben, 999_999]))
            .await
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let detail = get(&app, &trip, &ana).await;
    let who: Vec<_> = detail["stops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["people"].clone())
        .collect();
    assert_eq!(who, [json!([ana_id, ben]), json!([grandad]), Value::Null]);

    // Removing someone leaves their solo stop with nobody, not with everybody.
    let path = format!("{people}/{grandad}");
    call(&app, "DELETE", &path, Some(&ana), Value::Null).await;
    assert_eq!(
        get(&app, &trip, &ana).await["stops"][1]["people"],
        json!([])
    );
    let path = format!("{people}/{ana_id}");
    let res = call(&app, "DELETE", &path, Some(&ana), Value::Null).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);

    // Outsiders can't manage people, and can't put this trip's people on their own stops.
    let eve = session(&sign_up(&app, "eve@example.com").await);
    let path = format!("{people}/{ben}");
    for (method, path) in [("POST", &people), ("PUT", &path), ("DELETE", &path)] {
        let res = call(&app, method, path, Some(&eve), json!({ "name": "Eve" })).await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND, "{method}");
    }
    let eves = json_body(call(&app, "POST", "/api/trips", Some(&eve), lisbon()).await).await;
    let mut body = stop("2027-05-01", None, "Sneaky");
    body["people"] = json!([ben]);
    let path = format!("/api/trips/{}/stops", eves["id"]);
    let res = call(&app, "POST", &path, Some(&eve), body).await;
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // Changing a stop back to everyone clears the list.
    let museum = &detail["stops"][0]["id"];
    let mut body = stop("2027-05-01", None, "Museum");
    body["version"] = json!(1);
    let res = call(&app, "PUT", &format!("{stops}/{museum}"), Some(&ana), body).await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    let detail = get(&app, &trip, &ana).await;
    assert!(detail["stops"]
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s["title"] != "Museum" || s["people"].is_null()));

    let path = format!("{people}/{ben}");
    let res = call(&app, "PUT", &path, Some(&ana), json!({ "name": "ANA" })).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    let res = call(&app, "PUT", &path, Some(&ana), json!({ "name": "Benji" })).await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
}

#[sqlx::test]
async fn seed_data_loads_and_can_be_rerun(db: PgPool) {
    let app = app(db.clone());
    let (ana, _) = owner_with_trip(&app).await;
    for _ in 0..2 {
        // Temporary functions belong to a connection, so use a fresh one each time.
        let mut conn = db.acquire().await.unwrap().detach();
        sqlx::raw_sql(include_str!("../seed.sql"))
            .execute(&mut conn)
            .await
            .unwrap();
    }
    let trips: i64 = sqlx::query_scalar("SELECT count(*) FROM trips")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(
        trips, 5,
        "four demo trips plus the one that was already there"
    );
    assert_eq!(
        get(&app, "/api/trips", &ana)
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // A misspelled name in the seed would leave a stop with nobody going.
    let empty: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM stops s WHERE NOT for_everyone
         AND NOT EXISTS (SELECT 1 FROM stop_travelers WHERE stop_id = s.id)",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(empty, 0);
}

#[sqlx::test]
async fn invite_link_lets_people_join_until_cancelled(db: PgPool) {
    let app = app(db);
    let (ana, trip) = owner_with_trip(&app).await;
    let people = format!("{trip}/people");
    let invite = format!("{trip}/invite");
    for name in ["Ben", "Grandad"] {
        call(&app, "POST", &people, Some(&ana), json!({ "name": name })).await;
    }
    assert_eq!(get(&app, &trip, &ana).await["invite_token"], Value::Null);
    let res = call(&app, "POST", &invite, Some(&ana), Value::Null).await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    let detail = get(&app, &trip, &ana).await;
    let token = detail["invite_token"].as_str().unwrap();
    assert_eq!(token.len(), 64);
    let link = format!("/api/invites/{token}");
    let join = format!("{link}/join");

    // Signed out: the trip and its owner, but nobody else's name and no way in.
    let shown = json_body(call(&app, "GET", &link, None, Value::Null).await).await;
    assert_eq!(
        (&shown["name"], &shown["owner"]),
        (&json!("Lisbon"), &json!("Ana"))
    );
    assert!(!shown.to_string().contains("Grandad"));
    for (method, path) in [("GET", format!("{link}/people")), ("POST", join.clone())] {
        let res = call(&app, method, &path, None, json!({ "name": "X" })).await;
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }

    // Ben joins as the Ben already on the list.
    let ben = session(&sign_up(&app, "ben@example.com").await);
    let choices = get(&app, &format!("{link}/people"), &ben).await;
    assert_eq!(choices["joined_trip"], Value::Null);
    let ben_id = choices["unclaimed"][0]["id"].clone();
    let claim = json!({ "traveler_id": ben_id });
    let res = call(&app, "POST", &join, Some(&ben), claim.clone()).await;
    assert_eq!(
        format!("/api/trips/{}", json_body(res).await["trip_id"]),
        trip
    );
    let detail = get(&app, &trip, &ben).await;
    assert_eq!(detail["role"], "member");
    assert_eq!(
        detail["invite_token"],
        Value::Null,
        "members don't see the link"
    );
    assert_eq!(detail["people"].as_array().unwrap().len(), 3);
    // Joining twice changes nothing.
    let res = call(&app, "POST", &join, Some(&ben), json!({ "name": "Ben 2" })).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        get(&app, &trip, &ben).await["people"]
            .as_array()
            .unwrap()
            .len(),
        3
    );

    // Cat can't take Ben's place or a used name, and a failed try doesn't let her in.
    let cat = session(&sign_up(&app, "cat@example.com").await);
    for body in [claim, json!({ "name": "GRANDAD" })] {
        let res = call(&app, "POST", &join, Some(&cat), body).await;
        assert_eq!(res.status(), StatusCode::CONFLICT);
    }
    let res = call(&app, "GET", &trip, Some(&cat), Value::Null).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // Only the owner manages the link. A new one replaces the old, and cancelling ends it.
    for method in ["POST", "DELETE"] {
        let res = call(&app, method, &invite, Some(&ben), Value::Null).await;
        assert_eq!(res.status(), StatusCode::FORBIDDEN);
    }
    call(&app, "POST", &invite, Some(&ana), Value::Null).await;
    let res = call(&app, "POST", &join, Some(&cat), json!({ "name": "Cat" })).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let new = get(&app, &trip, &ana).await["invite_token"]
        .as_str()
        .unwrap()
        .to_owned();
    call(&app, "DELETE", &invite, Some(&ana), Value::Null).await;
    let res = call(
        &app,
        "GET",
        &format!("/api/invites/{new}"),
        None,
        Value::Null,
    )
    .await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn removing_a_member_ends_their_access(db: PgPool) {
    let app = app(db);
    let (ana, trip) = owner_with_trip(&app).await;
    let invite = format!("{trip}/invite");
    call(&app, "POST", &invite, Some(&ana), Value::Null).await;
    let token = get(&app, &trip, &ana).await["invite_token"]
        .as_str()
        .unwrap()
        .to_owned();
    let join = format!("/api/invites/{token}/join");
    let ben = session(&sign_up(&app, "ben@example.com").await);
    let cat = session(&sign_up(&app, "cat@example.com").await);
    call(&app, "POST", &join, Some(&ben), json!({ "name": "Ben" })).await;
    call(&app, "POST", &join, Some(&cat), json!({ "name": "Cat" })).await;

    let detail = get(&app, &trip, &ana).await;
    let person = |i: usize| format!("{trip}/people/{}", detail["people"][i]["id"]);
    let (owner, ben_row, cat_row) = (person(0), person(1), person(2));
    for (path, who, status) in [
        (&ben_row, &cat, StatusCode::FORBIDDEN),
        (&owner, &cat, StatusCode::FORBIDDEN),
        (&owner, &ana, StatusCode::CONFLICT),
        // Cat leaves on her own, which keeps the link working for others.
        (&cat_row, &cat, StatusCode::NO_CONTENT),
    ] {
        let res = call(&app, "DELETE", path, Some(who), Value::Null).await;
        assert_eq!(res.status(), status, "{path}");
    }
    assert_eq!(get(&app, &trip, &ana).await["invite_token"], token);

    let res = call(&app, "DELETE", &ben_row, Some(&ana), Value::Null).await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    for who in [&ben, &cat] {
        let res = call(&app, "GET", &trip, Some(who), Value::Null).await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }
    // Ben still has the old link, and it no longer lets him back in.
    let res = call(&app, "POST", &join, Some(&ben), json!({ "name": "Ben" })).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn stops_can_have_a_duration(db: PgPool) {
    let app = app(db);
    let (ana, trip) = owner_with_trip(&app).await;
    let stops = format!("{trip}/stops");
    let train = |minutes: Value| {
        let mut body = stop("2027-05-01", Some("23:30"), "Night train");
        body["duration_minutes"] = minutes;
        body["version"] = json!(1);
        body
    };
    for bad in [0, -5, 1441] {
        let res = call(&app, "POST", &stops, Some(&ana), train(json!(bad))).await;
        assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
    }
    let res = call(&app, "POST", &stops, Some(&ana), train(json!(95))).await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let saved = get(&app, &trip, &ana).await["stops"][0].clone();
    assert_eq!(saved["duration_minutes"], 95);
    let path = format!("{stops}/{}", saved["id"]);
    call(&app, "PUT", &path, Some(&ana), train(Value::Null)).await;
    assert_eq!(
        get(&app, &trip, &ana).await["stops"][0]["duration_minutes"],
        Value::Null
    );
}

#[sqlx::test]
async fn places_are_read_from_google_links_when_signed_in(db: PgPool) {
    let app = app(db);
    let link = "https://www.google.com/maps/place/Louvre,+Paris/";
    let body = json!({ "link": link });
    let res = call(&app, "POST", "/api/places", None, body.clone()).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    let cookie = session(&sign_up(&app, "ana@example.com").await);
    let res = call(&app, "POST", "/api/places", Some(&cookie), body).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        json_body(res).await,
        json!({ "title": "Louvre", "address": "Paris", "link": link, "place_id": null })
    );

    let body = json!({ "link": "https://example.com" });
    let res = call(&app, "POST", "/api/places", Some(&cookie), body).await;
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

/// A stand-in for Google's Places and Routes APIs that insists on the cheap field masks. Places
/// knows one place. For Routes, Belém is a long walk from everywhere and the rest are short ones.
async fn fake_google(db: PgPool) -> SharedMaps {
    use axum::{
        extract::Path,
        http::HeaderMap,
        routing::{get, post},
        Json,
    };

    async fn search(
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> Result<Json<Value>, StatusCode> {
        if headers["x-goog-api-key"] != "key" || headers["x-goog-fieldmask"] != "places.id" {
            return Err(StatusCode::FORBIDDEN);
        }
        Ok(Json(match body["textQuery"].as_str().unwrap() {
            "teamLab" => json!({ "places": [{ "id": "ChIJ_team-Lab" }] }),
            "Broken" => return Err(StatusCode::INTERNAL_SERVER_ERROR),
            // What Google sends when nothing matches.
            _ => json!({}),
        }))
    }
    async fn details(
        headers: HeaderMap,
        Path(id): Path<String>,
    ) -> Result<Json<Value>, StatusCode> {
        if id != "ChIJ_team-Lab" {
            return Err(StatusCode::NOT_FOUND);
        }
        match headers["x-goog-fieldmask"].to_str().unwrap() {
            "location" => Ok(Json(
                json!({ "location": { "latitude": 35.6491, "longitude": 139.7898 } }),
            )),
            "formattedAddress" => Ok(Json(json!({ "formattedAddress": "6-1-16 Toyosu, Tokyo" }))),
            _ => Err(StatusCode::BAD_REQUEST),
        }
    }
    async fn compute(
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> Result<Json<Value>, StatusCode> {
        if headers["x-goog-api-key"] != "key" || headers["x-goog-fieldmask"] != "routes.duration" {
            return Err(StatusCode::FORBIDDEN);
        }
        let place = |end: &str| {
            let w = &body[end];
            w["address"]
                .as_str()
                .or(w["placeId"].as_str())
                .unwrap()
                .to_owned()
        };
        let far = [place("origin"), place("destination")].contains(&"ChIJ_belem".to_owned());
        let seconds = match (body["travelMode"].as_str().unwrap(), far) {
            (_, _) if place("destination") == "Atlantis" => return Ok(Json(json!({}))),
            ("WALK", false) => 539,
            ("WALK", true) => 5400,
            ("DRIVE", true) => 1260,
            ("TRANSIT", true) => 2400,
            _ => return Err(StatusCode::BAD_REQUEST),
        };
        Ok(Json(
            json!({ "routes": [{ "duration": format!("{seconds}s") }] }),
        ))
    }
    let fake = Router::new()
        .route("/places:searchText", post(search))
        .route("/places/{id}", get(details))
        .route("/directions/v2:computeRoutes", post(compute));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, fake).await.unwrap() });
    Arc::new(crate::maps::google::GoogleMaps::new(
        db,
        "key".into(),
        url.clone(),
        format!("{url}/directions/v2"),
    ))
}

#[sqlx::test]
async fn google_addresses_are_shown_but_never_stored(db: PgPool) {
    let app = app_with_maps(db.clone(), fake_google(db.clone()).await);
    let (cookie, trip) = owner_with_trip(&app).await;
    let import = |name: &str, pin: &str| {
        let link = format!("https://www.google.com/maps/place/{name}/data={pin}");
        let (app, cookie) = (app.clone(), cookie.clone());
        async move {
            let body = json!({ "link": link });
            let res = call(&app, "POST", "/api/places", Some(&cookie), body).await;
            assert_eq!(res.status(), StatusCode::OK);
            json_body(res).await["place_id"].clone()
        }
    };
    let pin = "!3d35.6491207!4d139.7897739";
    let id = import("teamLab", pin).await;
    assert_eq!(id, "ChIJ_team-Lab");
    // Same name in another city, nothing found, an outage, no pin, and an address in the link.
    assert_eq!(import("teamLab", "!3d34.7!4d135.5").await, Value::Null);
    assert_eq!(import("Nowhere", pin).await, Value::Null);
    assert_eq!(import("Broken", pin).await, Value::Null);
    assert_eq!(import("teamLab", "").await, Value::Null);
    assert_eq!(import("teamLab,+Toyosu", pin).await, Value::Null);

    let day = lisbon()["start_date"].clone();
    let mut body = json!({ "day": day, "title": "teamLab", "place_id": id });
    let stops = format!("{trip}/stops");
    let res = call(&app, "POST", &stops, Some(&cookie), body.clone()).await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let stop = get(&app, &trip, &cookie).await["stops"][0].clone();
    assert_eq!(stop["place_id"], "ChIJ_team-Lab");
    let path = format!("{stops}/{}", stop["id"]);
    let address = format!("{path}/address");
    let shown = get(&app, &address, &cookie).await;
    assert_eq!(
        shown,
        json!({
            "address": "6-1-16 Toyosu, Tokyo",
            "url": "https://www.google.com/maps/search/?api=1&query=teamLab&query_place_id=ChIJ_team-Lab",
            "credit": "Google Maps",
        })
    );
    let stored: String = sqlx::query_scalar("SELECT address FROM stops")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(stored, "");

    let ben = session(&sign_up(&app, "ben@example.com").await);
    let res = call(&app, "GET", &address, Some(&ben), Value::Null).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // An ID Google has retired shows nothing, and so does one replaced by a typed address.
    for (version, id, typed) in [(1, "gone", ""), (2, "ChIJ_team-Lab", "Typed by hand")] {
        body["version"] = json!(version);
        body["place_id"] = json!(id);
        body["address"] = json!(typed);
        let res = call(&app, "PUT", &path, Some(&cookie), body.clone()).await;
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        assert_eq!(get(&app, &address, &cookie).await["address"], Value::Null);
    }

    body["place_id"] = json!("../secrets");
    let res = call(&app, "POST", &stops, Some(&cookie), body).await;
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[sqlx::test]
async fn google_requests_stop_at_the_daily_limit(db: PgPool) {
    let app = app_with_maps(db.clone(), fake_google(db.clone()).await);
    let (cookie, trip) = owner_with_trip(&app).await;
    let body =
        json!({ "day": lisbon()["start_date"], "title": "teamLab", "place_id": "ChIJ_team-Lab" });
    let stops = format!("{trip}/stops");
    call(&app, "POST", &stops, Some(&cookie), body).await;
    let id = get(&app, &trip, &cookie).await["stops"][0]["id"].clone();
    let address = format!("{stops}/{id}/address");
    let used = || async {
        sqlx::query_scalar::<_, i32>("SELECT requests FROM google_usage ORDER BY day DESC LIMIT 1")
            .fetch_one(&db)
            .await
            .unwrap()
    };

    assert!(get(&app, &address, &cookie).await["address"].is_string());
    assert_eq!(used().await, 1);

    // Ten at once with five left: exactly five get through.
    sqlx::query("UPDATE google_usage SET requests = 295")
        .execute(&db)
        .await
        .unwrap();
    let mut lookups = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let (app, address, cookie) = (app.clone(), address.clone(), cookie.clone());
        lookups.spawn(async move { get(&app, &address, &cookie).await["address"].is_string() });
    }
    let shown = lookups.join_all().await;
    assert_eq!(shown.iter().filter(|found| **found).count(), 5);
    assert_eq!(used().await, 300);

    // Importing still works, just without Google's address.
    let link = "https://www.google.com/maps/place/teamLab/data=!3d35.6491207!4d139.7897739";
    let body = json!({ "link": link });
    let res = call(&app, "POST", "/api/places", Some(&cookie), body).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(json_body(res).await["place_id"], Value::Null);
    assert_eq!(used().await, 300);

    // A new day starts from zero.
    sqlx::query("UPDATE google_usage SET day = day - 1")
        .execute(&db)
        .await
        .unwrap();
    assert!(get(&app, &address, &cookie).await["address"].is_string());
    assert_eq!(used().await, 1);
}

#[sqlx::test]
async fn people_hear_when_someone_else_moves_their_stop(db: PgPool) {
    let app = app(db);
    let (ana, trip) = owner_with_trip(&app).await;
    call(
        &app,
        "POST",
        &format!("{trip}/invite"),
        Some(&ana),
        Value::Null,
    )
    .await;
    let token = get(&app, &trip, &ana).await["invite_token"].clone();
    let join = format!("/api/invites/{}/join", token.as_str().unwrap());
    let mut others = vec![];
    for name in ["Ben", "Cat"] {
        let cookie = session(&sign_up(&app, &format!("{name}@example.com")).await);
        let res = call(&app, "POST", &join, Some(&cookie), json!({ "name": name })).await;
        assert_eq!(res.status(), StatusCode::OK);
        others.push(cookie);
    }
    let (ben, cat) = (&others[0], &others[1]);
    let people = get(&app, &trip, &ana).await["people"].clone();
    let (ana_id, ben_id) = (people[0]["id"].clone(), people[1]["id"].clone());

    // Dinner is for Ana and Ben. Cat isn't going.
    let mut dinner = stop("2027-05-01", Some("18:00"), "Dinner");
    dinner["people"] = json!([ana_id, ben_id]);
    call(
        &app,
        "POST",
        &format!("{trip}/stops"),
        Some(&ana),
        dinner.clone(),
    )
    .await;
    let id = get(&app, &trip, &ana).await["stops"][0]["id"].clone();
    let path = format!("{trip}/stops/{id}");
    let mut version = 0;
    let mut save = |who: &str, body: &Value| {
        version += 1;
        let mut body = body.clone();
        body["version"] = json!(version);
        let (app, path, who) = (app.clone(), path.clone(), who.to_owned());
        async move {
            let res = call(&app, "PUT", &path, Some(&who), body).await;
            assert_eq!(res.status(), StatusCode::NO_CONTENT);
        }
    };
    let changes = |who: &str| {
        let (app, who) = (app.clone(), who.to_owned());
        async move { get(&app, "/api/changes", &who).await }
    };

    // Adding a stop, or changing something other than its time, tells nobody.
    dinner["notes"] = json!("Bring cash");
    save(&ana, &dinner).await;
    assert_eq!(changes(ben).await, json!([]));

    dinner["start_time"] = json!("19:00");
    save(&ana, &dinner).await;
    let first = changes(ben).await[0].clone();
    assert_eq!(first["title"], "Dinner");
    assert_eq!(first["trip_name"], "Lisbon");
    assert_eq!(first["changed_by"], "Ana");
    assert_eq!(
        (&first["old_start_time"], &first["start_time"]),
        (&json!("18:00"), &json!("19:00"))
    );
    assert_eq!(changes(&ana).await, json!([]), "not the person who did it");
    assert_eq!(changes(cat).await, json!([]), "not someone who isn't going");

    // Moving it again is still one change, from the time Ben last knew.
    dinner["day"] = json!("2027-05-02");
    dinner["start_time"] = Value::Null;
    save(&ana, &dinner).await;
    let list = changes(ben).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["old_start_time"], "18:00");
    assert_eq!(list[0]["start_time"], Value::Null);
    assert_eq!(list[0]["old_day"], "2027-05-01");
    assert_eq!(list[0]["day"], "2027-05-02");

    let seen = |who: &str, id: &Value| {
        let (app, who, body) = (app.clone(), who.to_owned(), json!({ "ids": [id] }));
        async move {
            let res = call(&app, "POST", "/api/changes/seen", Some(&who), body).await;
            assert_eq!(res.status(), StatusCode::NO_CONTENT);
        }
    };
    // Neither an outdated dismissal nor someone else's hides it. Ben's own does.
    seen(ben, &first["id"]).await;
    seen(cat, &list[0]["id"]).await;
    assert_eq!(changes(ben).await.as_array().unwrap().len(), 1);
    seen(ben, &list[0]["id"]).await;
    assert_eq!(changes(ben).await, json!([]));

    // Moved and moved back: nothing to tell.
    dinner["start_time"] = json!("20:00");
    save(&ana, &dinner).await;
    assert_eq!(changes(ben).await.as_array().unwrap().len(), 1);
    dinner["start_time"] = Value::Null;
    save(&ana, &dinner).await;
    assert_eq!(changes(ben).await, json!([]));

    // For everyone: Cat hears about it, until she's taken off the stop.
    dinner["people"] = Value::Null;
    dinner["start_time"] = json!("21:00");
    save(ben, &dinner).await;
    assert_eq!(changes(&ana).await[0]["changed_by"], "Ben");
    assert_eq!(changes(cat).await.as_array().unwrap().len(), 1);
    assert_eq!(changes(ben).await, json!([]));
    dinner["people"] = json!([ana_id, ben_id]);
    save(ben, &dinner).await;
    assert_eq!(changes(cat).await, json!([]));

    let res = call(&app, "GET", "/api/changes", None, Value::Null).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn trips_can_show_an_exchange_rate(db: PgPool) {
    use axum::{extract::Path, routing::get as route_get, Json};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let lookups = Arc::new(AtomicUsize::new(0));
    let counter = lookups.clone();
    let fake = Router::new().route(
        "/rate/{base}/{quote}",
        route_get(move |Path((base, quote)): Path<(String, String)>| {
            counter.fetch_add(1, Ordering::SeqCst);
            async move {
                if base != "EUR" {
                    return Err(StatusCode::UNPROCESSABLE_ENTITY);
                }
                Ok(Json(
                    json!({ "date": "2027-05-01", "base": base, "quote": quote, "rate": 1.07 }),
                ))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, fake).await.unwrap() });
    let rates = crate::rates::Rates::new(url);
    let app = crate::router(
        db,
        "does-not-exist",
        true,
        None,
        Default::default(),
        rates,
        no_maps(),
    );

    // Off unless asked for.
    let (ana, trip) = owner_with_trip(&app).await;
    let rate = format!("{trip}/rate");
    assert_eq!(get(&app, &trip, &ana).await["local_currency"], Value::Null);
    assert_eq!(get(&app, &rate, &ana).await, Value::Null);
    assert_eq!(lookups.load(Ordering::SeqCst), 0);

    let with = |local: Value, home: Value| {
        let mut body = lisbon();
        body["local_currency"] = local;
        body["home_currency"] = home;
        let (app, trip, ana) = (app.clone(), trip.clone(), ana.clone());
        async move { call(&app, "PUT", &trip, Some(&ana), body).await.status() }
    };
    for (local, home) in [
        (json!("EUR"), Value::Null),
        (Value::Null, json!("USD")),
        (json!("EUR"), json!("EUR")),
        (json!("eur"), json!("USD")),
        (json!("../"), json!("USD")),
    ] {
        let status = with(local.clone(), home.clone()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{local} {home}");
    }

    assert_eq!(with(json!("EUR"), json!("USD")).await, StatusCode::OK);
    let detail = get(&app, &trip, &ana).await;
    assert_eq!(detail["local_currency"], "EUR");
    assert_eq!(detail["home_currency"], "USD");
    for _ in 0..2 {
        assert_eq!(
            get(&app, &rate, &ana).await,
            json!({ "date": "2027-05-01", "base": "EUR", "quote": "USD", "rate": 1.07 })
        );
    }
    // The second one came from memory.
    assert_eq!(lookups.load(Ordering::SeqCst), 1);

    let ben = session(&sign_up(&app, "ben@example.com").await);
    let res = call(&app, "GET", &rate, Some(&ben), Value::Null).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // Someone's own country wins over the trip's home currency.
    let settle = |country: Value| {
        let (app, ana) = (app.clone(), ana.clone());
        let body = json!({ "home_country": country });
        async move { call(&app, "PUT", "/api/account", Some(&ana), body).await }
    };
    for bad in ["XX", "gb", ""] {
        let status = settle(json!(bad)).await.status();
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
    }
    assert_eq!(
        json_body(settle(json!("GB")).await).await["home_currency"],
        "GBP"
    );
    assert_eq!(get(&app, "/api/auth/me", &ana).await["home_country"], "GB");
    let body = json!({ "email": "ana@example.com", "password": "correct horse" });
    let res = call(&app, "POST", "/api/auth/login", None, body).await;
    assert_eq!(json_body(res).await["home_currency"], "GBP");
    assert_eq!(get(&app, &rate, &ana).await["quote"], "GBP");
    // Already home, so there's nothing to convert.
    settle(json!("PT")).await;
    assert_eq!(get(&app, &rate, &ana).await, Value::Null);
    settle(Value::Null).await;
    assert_eq!(get(&app, &rate, &ana).await["quote"], "USD");
    let body = json!({ "home_country": "GB" });
    let res = call(&app, "PUT", "/api/account", None, body).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    // A failed lookup isn't an error for the page.
    assert_eq!(with(json!("JPY"), json!("USD")).await, StatusCode::OK);
    assert_eq!(get(&app, &rate, &ana).await, Value::Null);

    assert_eq!(with(Value::Null, Value::Null).await, StatusCode::OK);
    assert_eq!(get(&app, &trip, &ana).await["home_currency"], Value::Null);
}

#[sqlx::test]
async fn travel_times_walk_short_hops_and_drive_the_rest(db: PgPool) {
    let app = app_with_maps(db.clone(), fake_google(db.clone()).await);
    let (ana, trip) = owner_with_trip(&app).await;
    let stops = format!("{trip}/stops");
    for (title, address, place) in [
        ("Castle", "Castelo de São Jorge", None),
        ("Alfama", "Alfama", None),
        ("Belém", "", Some("ChIJ_belem")),
        ("Lunch", "", None),
        ("Ferry", "Atlantis", None),
    ] {
        let mut body = stop("2027-05-01", None, title);
        body["address"] = json!(address);
        body["place_id"] = json!(place);
        let res = call(&app, "POST", &stops, Some(&ana), body).await;
        assert_eq!(res.status(), StatusCode::CREATED);
    }
    let ids: Vec<Value> = get(&app, &trip, &ana).await["stops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].clone())
        .collect();
    let full_leg = |from: usize, to: usize, cookie: &str| {
        let path = format!("{trip}/travel/{}/{}", ids[from], ids[to]);
        let (app, cookie) = (app.clone(), cookie.to_owned());
        async move { get(&app, &path, &cookie).await }
    };
    // Just the times.
    let leg = |from, to, cookie| {
        let found = full_leg(from, to, cookie);
        async move {
            let found = found.await;
            json!({ "walk": found["walk"], "drive": found["drive"], "transit": found["transit"] })
        }
    };
    let used = || async {
        sqlx::query_scalar::<_, i32>("SELECT routes FROM google_usage")
            .fetch_one(&db)
            .await
            .unwrap()
    };

    // A short walk needs one request; a long one adds driving.
    let none = json!({ "walk": null, "drive": null, "transit": null });
    assert_eq!(
        full_leg(0, 1, &ana).await,
        json!({
            "walk": 9, "drive": null, "transit": null, "credit": "Google Maps",
            "url": "https://www.google.com/maps/dir/?api=1&origin=Castelo+de+S%C3%A3o+Jorge&destination=Alfama&travelmode=walking",
        })
    );
    assert_eq!(used().await, 1);
    let to_belem = full_leg(1, 2, &ana).await["url"].clone();
    assert_eq!(to_belem, "https://www.google.com/maps/dir/?api=1&origin=Alfama&destination=Bel%C3%A9m&destination_place_id=ChIJ_belem&travelmode=driving");
    assert_eq!(used().await, 3);
    assert_eq!(
        leg(1, 2, &ana).await,
        json!({ "walk": 90, "drive": 21, "transit": null })
    );
    assert_eq!(used().await, 5);
    // No address, nowhere Google can route to, or the same stop: nothing to show.
    assert_eq!(leg(2, 3, &ana).await, none);
    assert_eq!(leg(0, 4, &ana).await, none);
    assert_eq!(full_leg(0, 0, &ana).await["credit"], Value::Null);
    // Atlantis was tried on foot and by car.
    assert_eq!(used().await, 7);

    // Public transport is per person, and only for long walks.
    let res = call(
        &app,
        "PUT",
        "/api/account",
        Some(&ana),
        json!({ "home_country": null, "show_transit": true }),
    )
    .await;
    assert_eq!(json_body(res).await["show_transit"], true);
    assert_eq!(
        leg(2, 0, &ana).await,
        json!({ "walk": 90, "drive": 21, "transit": 40 })
    );
    assert_eq!(leg(0, 1, &ana).await["transit"], Value::Null);
    // Leaving it out of the settings keeps it.
    call(
        &app,
        "PUT",
        "/api/account",
        Some(&ana),
        json!({ "home_country": "PT" }),
    )
    .await;
    assert_eq!(get(&app, "/api/auth/me", &ana).await["show_transit"], true);

    let ben = session(&sign_up(&app, "ben@example.com").await);
    let path = format!("{trip}/travel/{}/{}", ids[0], ids[1]);
    let res = call(&app, "GET", &path, Some(&ben), Value::Null).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // Places has its own allowance, so running out of one doesn't stop the other.
    sqlx::query("UPDATE google_usage SET routes = 300, requests = 0")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(leg(0, 1, &ana).await, none);
    assert_eq!(used().await, 300);
}

/// Another map service, to show the app only talks to them through the trait.
struct Atlas;

#[async_trait::async_trait]
impl crate::maps::Maps for Atlas {
    fn name(&self) -> &'static str {
        "atlas"
    }
    fn credit(&self) -> Option<&'static str> {
        Some("Atlas")
    }
    fn is_place_id(&self, id: &str) -> bool {
        id.starts_with("atlas:")
    }
    async fn find_place(
        &self,
        name: &str,
        _pin: crate::maps::Location,
    ) -> anyhow::Result<Option<String>> {
        Ok(Some(format!("atlas:{name}")))
    }
    async fn address(&self, id: &str) -> anyhow::Result<Option<String>> {
        Ok(Some(format!("{} Street", id.trim_start_matches("atlas:"))))
    }
    async fn travel_time(
        &self,
        _from: crate::maps::Place<'_>,
        _to: crate::maps::Place<'_>,
        mode: crate::maps::Mode,
    ) -> anyhow::Result<Option<u64>> {
        Ok(Some(match mode {
            crate::maps::Mode::Walk => 1800,
            _ => 600,
        }))
    }
    fn place_url(&self, id: &str, _name: &str) -> Option<String> {
        Some(format!("https://atlas.test/{id}"))
    }
    fn directions_url(
        &self,
        _from: crate::maps::Place<'_>,
        _to: crate::maps::Place<'_>,
        _mode: crate::maps::Mode,
    ) -> Option<String> {
        None
    }
}

#[sqlx::test]
async fn the_map_service_can_be_swapped(db: PgPool) {
    let google = app_with_maps(db.clone(), fake_google(db.clone()).await);
    let (ana, trip) = owner_with_trip(&google).await;
    let stops = format!("{trip}/stops");
    let day = lisbon()["start_date"].clone();
    let body = json!({ "day": day, "title": "teamLab", "place_id": "ChIJ_team-Lab" });
    call(&google, "POST", &stops, Some(&ana), body).await;

    // Google's IDs mean nothing to Atlas, so they're left out, and Atlas's own are used instead.
    let atlas = app_with_maps(db.clone(), Arc::new(Atlas));
    let stop = get(&atlas, &trip, &ana).await["stops"][0].clone();
    assert_eq!(stop["place_id"], Value::Null);
    let address = format!("{stops}/{}/address", stop["id"]);
    assert_eq!(get(&atlas, &address, &ana).await["address"], Value::Null);
    let res = call(
        &atlas,
        "POST",
        &stops,
        Some(&ana),
        json!({ "day": day, "title": "Pier", "place_id": "ChIJ_team-Lab" }),
    )
    .await;
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let link = "https://www.google.com/maps/place/Pier/data=!3d38.7!4d-9.1";
    let res = call(
        &atlas,
        "POST",
        "/api/places",
        Some(&ana),
        json!({ "link": link }),
    )
    .await;
    let place = json_body(res).await["place_id"].clone();
    assert_eq!(place, "atlas:Pier");
    let body = json!({ "day": day, "title": "Pier", "place_id": place });
    call(&atlas, "POST", &stops, Some(&ana), body).await;
    let ids: Vec<Value> = get(&atlas, &trip, &ana).await["stops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].clone())
        .collect();
    let address = format!("{stops}/{}/address", ids[1]);
    assert_eq!(
        get(&atlas, &address, &ana).await,
        json!({ "address": "Pier Street", "url": "https://atlas.test/atlas:Pier", "credit": "Atlas" })
    );

    // Swapping back brings Google's ID back, and hides Atlas's.
    let first = get(&google, &trip, &ana).await["stops"].clone();
    assert_eq!(first[0]["place_id"], "ChIJ_team-Lab");
    assert_eq!(first[1]["place_id"], Value::Null);

    // The teamLab stop has no place Atlas knows, so there's nothing to route.
    let mut body = json!({ "day": day, "title": "Hotel", "address": "Rua Augusta" });
    call(&atlas, "POST", &stops, Some(&ana), body.clone()).await;
    body["title"] = json!("Station");
    body["address"] = json!("Rossio");
    call(&atlas, "POST", &stops, Some(&ana), body).await;
    let ids: Vec<Value> = get(&atlas, &trip, &ana).await["stops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].clone())
        .collect();
    let leg = |from: usize, to: usize| {
        let path = format!("{trip}/travel/{}/{}", ids[from], ids[to]);
        let (atlas, ana) = (atlas.clone(), ana.clone());
        async move { get(&atlas, &path, &ana).await }
    };
    assert_eq!(leg(0, 2).await["walk"], Value::Null);
    assert_eq!(
        leg(2, 3).await,
        json!({ "walk": 30, "drive": 10, "transit": null, "url": null, "credit": "Atlas" })
    );
}

/// A request the way the mobile apps send it, with a bearer token once they have one.
async fn app_call(
    app: &Router,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Value,
) -> Response {
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-client", "app");
    if let Some(token) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let req = req.body(Body::from(body.to_string())).unwrap();
    app.clone().oneshot(req).await.unwrap()
}

#[sqlx::test]
async fn apps_get_a_bearer_token_instead_of_a_cookie(db: PgPool) {
    let app = app(db);
    let body = json!({ "name": "Ana", "email": "ana@example.com", "password": "correct horse" });
    let res = app_call(&app, "POST", "/api/auth/signup", None, body).await;
    assert_eq!(res.status(), StatusCode::CREATED);
    assert!(res.headers().get(header::SET_COOKIE).is_none());
    let token = json_body(res).await["token"].as_str().unwrap().to_owned();

    let res = app_call(&app, "GET", "/api/auth/me", Some(&token), Value::Null).await;
    assert_eq!(json_body(res).await["email"], "ana@example.com");
    let res = app_call(&app, "POST", "/api/auth/logout", Some(&token), Value::Null).await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    let res = app_call(&app, "GET", "/api/auth/me", Some(&token), Value::Null).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    // Browsers never see the token, so page scripts can't read a session.
    let body = json!({ "email": "ana@example.com", "password": "correct horse" });
    let res = call(&app, "POST", "/api/auth/login", None, body).await;
    assert!(session_cookie(&res).is_some());
    assert!(json_body(res).await.get("token").is_none());
}

#[sqlx::test]
async fn only_the_apps_origins_may_call_the_api_from_other_sites(db: PgPool) {
    let app = app(db);
    for (origin, allowed) in [
        ("capacitor://localhost", true),
        ("https://localhost", true),
        ("https://evil.test", false),
    ] {
        let req = Request::builder()
            .method("OPTIONS")
            .uri("/api/trips")
            .header(header::ORIGIN, origin)
            .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
            .header(
                header::ACCESS_CONTROL_REQUEST_HEADERS,
                "authorization,content-type,x-client",
            )
            .body(Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        let headers = res.headers();
        let got = headers.get(header::ACCESS_CONTROL_ALLOW_ORIGIN);
        assert_eq!(got.map(|v| v.to_str().unwrap()), allowed.then_some(origin));
        assert!(headers
            .get(header::ACCESS_CONTROL_ALLOW_CREDENTIALS)
            .is_none());
    }
}

/// Test only: signs fake Google and Apple ID tokens. Its public half is served by `fake_keys`.
const TEST_KEY: &str = include_str!("testdata/id_token_key.pem");
const TEST_KEY_MODULUS: &str = "53knT-uYzhmRby_-oCdi3BDHooMO6ZuBGWS_LCScTxKORFFuVCvvqYIxl3buXywQ1UE5NrJKQpMT8oX4XIR5uDiyj4zYPQfYynvs0LCwl4Ca5wREoA3dgbjGpYOEZxnGJvqBnFL24mfv3Fz2kLdq4LVuyKNyzCoZ58wIKip1nVl1MqPy6yYJUu0MdsOMfRDsAaDn4oPQmDVRFJsi_ruL_CNE03dQqXUxAEbPgiFVgTrI2Cb80jZmlEqjfRrXbweuAPookjNZYifK4yovK69iaJqWXY3DVdfQ0JWkgBVmZqnBoDWQX2XiPMaLLU0IRG-EwZGhsGv8IX9uFzK1HnA2ZQ";

/// Serves the test key the way Google and Apple publish theirs. Returns the URL.
async fn fake_keys() -> String {
    use axum::{routing::get, Json};
    let keys = json!({ "keys": [{
        "kty": "RSA", "kid": "k1", "alg": "RS256", "use": "sig",
        "n": TEST_KEY_MODULUS, "e": "AQAB",
    }] });
    let fake = Router::new().route("/keys", get(move || async move { Json(keys) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/keys", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, fake).await.unwrap() });
    url
}

fn id_token(kid: &str, claims: Value) -> String {
    use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some(kid.into());
    let key = EncodingKey::from_rsa_pem(TEST_KEY.as_bytes()).unwrap();
    encode(&header, &claims, &key).unwrap()
}

fn in_an_hour() -> i64 {
    chrono::Utc::now().timestamp() + 3600
}

async fn app_with_native_sign_in(db: PgPool) -> Router {
    use crate::native::{IdTokens, Verifier};
    let keys = fake_keys().await;
    let id_tokens = IdTokens {
        google: Some(Verifier::new(&["https://accounts.google.com"], "web-client", &keys).unwrap()),
        apple: Some(Verifier::new(&["https://appleid.apple.com"], "com.test.app", &keys).unwrap()),
    };
    crate::router(
        db,
        "does-not-exist",
        true,
        None,
        id_tokens,
        no_rates(),
        no_maps(),
    )
}

#[sqlx::test]
async fn apps_sign_in_with_google_and_apple_id_tokens(db: PgPool) {
    let app = app_with_native_sign_in(db.clone()).await;
    let google = |claims: Value| json!({ "id_token": id_token("k1", claims) });
    let ana = json!({
        "iss": "https://accounts.google.com", "aud": "web-client", "exp": in_an_hour(),
        "sub": "g1", "email": "Ana@example.com", "email_verified": true, "name": "Ana G",
    });
    let res = app_call(&app, "POST", "/api/auth/native/google", None, google(ana)).await;
    assert_eq!(res.status(), StatusCode::OK);
    let me = json_body(res).await;
    assert_eq!(me["name"], "Ana G");
    let token = me["token"].as_str().unwrap();
    let res = app_call(&app, "GET", "/api/auth/me", Some(token), Value::Null).await;
    assert_eq!(json_body(res).await["email"], "ana@example.com");

    // Apple sends the email flag as a string and the name only through the app. The same
    // verified email signs in to the same account.
    let apple = json!({ "id_token": id_token("k1", json!({
        "iss": "https://appleid.apple.com", "aud": "com.test.app", "exp": in_an_hour(),
        "sub": "a1", "email": "ana@example.com", "email_verified": "true",
    })), "name": "Someone Else" });
    let res = app_call(&app, "POST", "/api/auth/native/apple", None, apple).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(json_body(res).await["id"], me["id"]);

    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(users, 1);
}

#[sqlx::test]
async fn apps_id_tokens_must_be_genuine_current_and_for_us(db: PgPool) {
    let app = app_with_native_sign_in(db.clone()).await;
    let base = json!({
        "iss": "https://accounts.google.com", "aud": "web-client", "exp": in_an_hour(),
        "sub": "g1", "email": "ana@example.com", "email_verified": true,
    });
    let with = |key: &str, value: Value| {
        let mut claims = base.clone();
        claims[key] = value;
        id_token("k1", claims)
    };
    for (why, token) in [
        ("someone else's app", with("aud", json!("other-client"))),
        ("another issuer", with("iss", json!("https://evil.test"))),
        (
            "expired",
            with("exp", json!(chrono::Utc::now().timestamp() - 3600)),
        ),
        ("unverified email", with("email_verified", json!(false))),
        ("unknown key", id_token("k2", base.clone())),
        ("not a token", "nope".into()),
    ] {
        let body = json!({ "id_token": token });
        let res = app_call(&app, "POST", "/api/auth/native/google", None, body).await;
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{why}");
    }
    // Off when the server isn't set up for it.
    let app = crate::router(
        db,
        "does-not-exist",
        true,
        None,
        Default::default(),
        no_rates(),
        no_maps(),
    );
    let body = json!({ "id_token": id_token("k1", base) });
    let res = app_call(&app, "POST", "/api/auth/native/apple", None, body).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn deleting_an_account_deletes_the_trips_it_owns(db: PgPool) {
    let app = app(db.clone());
    let (ana, trip) = owner_with_trip(&app).await;
    let bea = session(&sign_up(&app, "bea@example.com").await);
    let res = call(&app, "POST", "/api/trips", Some(&bea), lisbon()).await;
    let beas_trip = json_body(res).await["id"].as_i64().unwrap();
    // Ana is also on Bea's trip.
    sqlx::query(
        "INSERT INTO trip_members (trip_id, user_id, role)
         SELECT $1, id, 'member' FROM users WHERE email = 'ana@example.com'",
    )
    .bind(beas_trip)
    .execute(&db)
    .await
    .unwrap();

    let res = call(&app, "DELETE", "/api/account", Some(&ana), Value::Null).await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert!(set_cookie(&res).contains("Max-Age=0"));
    let res = call(&app, "GET", "/api/auth/me", Some(&ana), Value::Null).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    let res = call(&app, "GET", &trip, Some(&bea), Value::Null).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let res = call(
        &app,
        "GET",
        &format!("/api/trips/{beas_trip}"),
        Some(&bea),
        Value::Null,
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let users: Vec<String> = sqlx::query_scalar("SELECT email FROM users")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(users, ["bea@example.com"]);
}
