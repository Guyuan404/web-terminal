use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::Value;
use tempfile::tempdir;
use tower::ServiceExt;

use web_terminal::config::AppConfig;
use web_terminal::{build_app, AppState};

fn make_test_state() -> (AppState, tempfile::TempDir) {
    let dir = tempdir().expect("tempdir");
    let config = AppConfig {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        db_path: dir.path().join("test.db"),
        master_key_path: dir.path().join(".master.key"),
        master_key_env: None,
        legacy_hosts_file: dir.path().join("hosts.json"),
        session_ttl_secs: 3600,
    };
    let state = AppState::from_config(config).expect("init app state");
    (state, dir)
}

fn make_test_app() -> (axum::Router, tempfile::TempDir) {
    let (state, dir) = make_test_state();
    (build_app(state), dir)
}

fn extract_cookie(res: &axum::http::Response<Body>) -> String {
    let val = res
        .headers()
        .get(header::SET_COOKIE)
        .expect("expected Set-Cookie header")
        .to_str()
        .unwrap();
    val.split(';').next().unwrap().to_string()
}

async fn read_json(res: axum::http::Response<Body>) -> Value {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).expect("valid json body")
}

async fn login_helper(app: &axum::Router) -> (String, String) {
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/me")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let anon_cookie = extract_cookie(&res);
    let me = read_json(res).await;
    assert_eq!(me["authenticated"], false);
    assert_eq!(me["setup_required"], true);
    let anon_csrf = me["csrf_token"].as_str().unwrap().to_string();

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/setup")
                .header(header::COOKIE, &anon_cookie)
                .header("X-CSRFToken", &anon_csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"username":"admin","password":"test-password-123"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let auth_cookie = extract_cookie(&res);
    assert_ne!(anon_cookie, auth_cookie, "session ID must rotate on setup");
    let body = read_json(res).await;
    assert_eq!(body["authenticated"], true);
    assert_eq!(body["setup_required"], false);
    let auth_csrf = body["csrf_token"].as_str().unwrap().to_string();

    (auth_cookie, auth_csrf)
}

#[tokio::test]
async fn unauthenticated_endpoints_rejected_and_spa_served() {
    let (app, _dir) = make_test_app();

    // SPA index loads on /
    let res = app
        .clone()
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Protected APIs return 401
    for uri in ["/api/hosts", "/api/snippets", "/api/settings", "/api/sftp/123/list", "/ws/terminal"] {
        let res = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "uri={uri}");
    }

    // Unknown /api/* returns 404 JSON instead of SPA HTML
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/nonexistent")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn hosts_crud_encrypts_secrets_and_never_leaks_them() {
    let (app, _dir) = make_test_app();
    let (cookie, csrf) = login_helper(&app).await;

    // Create SSH private-key host with group & tags
    let payload = serde_json::json!({
        "name": "k8s-prod-01",
        "group_name": "生产集群",
        "tags": ["k8s", "tokyo"],
        "hostname": "10.0.10.20",
        "port": 2222,
        "username": "ubuntu",
        "auth_type": "key",
        "private_key": "-----BEGIN OPENSSH PRIVATE KEY-----\nSECRET_KEY_MATERIAL\n-----END OPENSSH PRIVATE KEY-----",
        "passphrase": "my-key-passphrase",
        "notes": "Main control plane"
    });

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/hosts")
                .header(header::COOKIE, &cookie)
                .header("X-CSRFToken", &csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let created = read_json(res).await;
    let serialized = created.to_string();
    assert!(!serialized.contains("SECRET_KEY_MATERIAL"));
    assert!(!serialized.contains("my-key-passphrase"));
    assert_eq!(created["host"]["has_private_key"], true);
    assert_eq!(created["host"]["has_passphrase"], true);
    assert_eq!(created["host"]["group_name"], "生产集群");
    let host_id = created["host"]["id"].as_str().unwrap().to_string();

    // Update host without re-sending private key (must preserve encrypted key)
    let update_payload = serde_json::json!({
        "name": "k8s-prod-01",
        "group_name": "核心集群",
        "tags": ["k8s", "primary"],
        "hostname": "10.0.10.21",
        "port": 22,
        "username": "ubuntu",
        "auth_type": "key",
        "notes": "Updated IP"
    });
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri(format!("/api/hosts/{host_id}"))
                .header(header::COOKIE, &cookie)
                .header("X-CSRFToken", &csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(update_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let updated = read_json(res).await;
    assert_eq!(updated["host"]["has_private_key"], true);
    assert_eq!(updated["host"]["hostname"], "10.0.10.21");

    // Delete host
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri(format!("/api/hosts/{host_id}"))
                .header(header::COOKIE, &cookie)
                .header("X-CSRFToken", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn snippets_settings_csrf_and_injection_guard() {
    let (app, _dir) = make_test_app();
    let (cookie, csrf) = login_helper(&app).await;

    // Seeded default snippets exist
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/snippets")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = read_json(res).await;
    assert!(body["snippets"].as_array().unwrap().len() >= 4);

    // Create snippet
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/snippets")
                .header(header::COOKIE, &cookie)
                .header("X-CSRFToken", &csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"name":"Nginx重载","command":"sudo nginx -t && sudo systemctl reload nginx","category":"Web运维"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let snippet_id = read_json(res).await["snippet"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Delete snippet without CSRF -> 403
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri(format!("/api/snippets/{snippet_id}"))
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // Delete snippet with CSRF -> 200
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri(format!("/api/snippets/{snippet_id}"))
                .header(header::COOKIE, &cookie)
                .header("X-CSRFToken", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Update terminal settings
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/settings/terminal")
                .header(header::COOKIE, &cookie)
                .header("X-CSRFToken", &csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"terminal_font_size":16,"terminal_theme":"catppuccin"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let settings = read_json(res).await;
    assert_eq!(settings["settings"]["terminal_font_size"], 16);

    // Command injection attempt on /api/test_connection -> 400
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/test_connection")
                .header(header::COOKIE, &cookie)
                .header("X-CSRFToken", &csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"hostname":"127.0.0.1;whoami","port":22}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn setup_login_and_reset_flow() {
    let (state, _dir) = make_test_state();
    let app = build_app(state.clone());

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/me")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let me = read_json(res).await;
    assert_eq!(me["authenticated"], false);
    assert_eq!(me["setup_required"], true);

    let (auth_cookie, auth_csrf) = login_helper(&app).await;

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/setup")
                .header(header::COOKIE, &auth_cookie)
                .header("X-CSRFToken", &auth_csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"username":"other","password":"another-password"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CONFLICT);
    let body = read_json(res).await;
    assert_eq!(body["code"], "already_registered");

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/me")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let anon_cookie = extract_cookie(&res);
    let me = read_json(res).await;
    assert_eq!(me["authenticated"], false);
    assert_eq!(me["setup_required"], false);
    let anon_csrf = me["csrf_token"].as_str().unwrap().to_string();

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/login")
                .header(header::COOKIE, &anon_cookie)
                .header("X-CSRFToken", &anon_csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"username":"admin","password":"wrong-password"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/login")
                .header(header::COOKIE, &anon_cookie)
                .header("X-CSRFToken", &anon_csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"username":"admin","password":"test-password-123"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = read_json(res).await;
    assert_eq!(body["authenticated"], true);
    assert_eq!(body["setup_required"], false);

    state.db.clear_auth_credential().unwrap();

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/hosts")
                .header(header::COOKIE, &auth_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    let body = read_json(res).await;
    assert_eq!(body["code"], "setup_required");

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/me")
                .header(header::COOKIE, &auth_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let reset_cookie = extract_cookie(&res);
    let me = read_json(res).await;
    assert_eq!(me["authenticated"], false);
    assert_eq!(me["setup_required"], true);
    let reset_csrf = me["csrf_token"].as_str().unwrap().to_string();

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/setup")
                .header(header::COOKIE, &reset_cookie)
                .header("X-CSRFToken", &reset_csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"username":"newadmin","password":"new-password-456"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = read_json(res).await;
    assert_eq!(body["authenticated"], true);
    assert_eq!(body["username"], "newadmin");
    assert_eq!(body["setup_required"], false);
}
