//! Data isolation and owner access (Phase 0). Nothing here leaves 127.0.0.1.
mod common;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, StatusCode, Uri, header};
use axum::response::Response;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, Mac};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sha2::Sha256;
use tower::ServiceExt;

use common::{MockDb, connect, read_body_json, read_body_str, test_env};
use personal_mcp_hub::app::build_router;
use personal_mcp_hub::config::EnvConfig;
use personal_mcp_hub::dashboard::google_login_session;
use personal_mcp_hub::oauth::create_personal_access_token;
use personal_mcp_hub::principal::{AccessLevel, OWNER_VAULT_ID, OwnerMarker, Principal};
use personal_mcp_hub::services::db::{DatabaseBackend, NewSentNewsItem};
use personal_mcp_hub::services::vault::{
    UserIntegrationConfig, encrypt_secret, save_user_vault_config,
};
use personal_mcp_hub::state::AppState;
use personal_mcp_hub::tools::storage::blueprint_telegram_target;

const SECRET: &str = "test_secret_token_1234567890";
const ADMIN: &str = "admin@mcp.nour.web.id";
const BOSS: &str = "boss@example.com";
const OWNER_TOOL_COUNT: usize = 58;
const USER_TOOL_COUNT: usize = 57;
const GUEST_TOOL_COUNT: usize = 20;
/// A User holding an Owner address without owner proof: no vault, no integrations.
const NO_VAULT_TOOL_COUNT: usize = 28;

struct Hub {
    app: axum::Router,
    state: Arc<AppState>,
    db: Arc<MockDb>,
}

fn hub_with(env: EnvConfig, db: Arc<MockDb>) -> Hub {
    let mut state = AppState::new(env, db.clone(), PathBuf::from("../public"));
    // Dead proxy: any outbound request (Telegram) fails locally.
    Arc::get_mut(&mut state).unwrap().http = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all("http://127.0.0.1:1").unwrap())
        .build()
        .unwrap();
    Hub {
        app: build_router(state.clone()),
        state,
        db,
    }
}

fn owner_env() -> EnvConfig {
    let mut env = test_env(10_000);
    env.owner_emails = vec![BOSS.to_string()];
    env
}

fn hub() -> Hub {
    hub_with(owner_env(), Arc::new(MockDb::default()))
}

/// Integration tools only show for connected accounts.
async fn connect_accounts(hub: &Hub) {
    for key in [OWNER_VAULT_ID, "alice@example.com", "me@example.com"] {
        connect(&hub.db, key, &hub.state.env).await;
    }
}

fn pat(email: &str) -> String {
    create_personal_access_token(email, None, SECRET)
}

async fn send(app: &axum::Router, req: Request<Body>) -> Response {
    app.clone().oneshot(req).await.unwrap()
}

fn mcp_request(token: Option<&str>, sid: Option<&str>, body: Value) -> Request<Body> {
    let mut b = Request::builder()
        .method("POST")
        .uri("/mcp")
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(t) = token {
        b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    if let Some(s) = sid {
        b = b.header("mcp-session-id", s);
    }
    b.body(Body::from(body.to_string())).unwrap()
}

async fn rpc(hub: &Hub, token: Option<&str>, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let resp = send(&hub.app, mcp_request(token, Some("sid-test"), body)).await;
    assert_eq!(resp.status(), StatusCode::OK);
    read_body_json(resp).await
}

async fn tool_names(hub: &Hub, token: Option<&str>) -> Vec<String> {
    let res = rpc(hub, token, "tools/list", json!({})).await;
    res["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

/// (is_error, text) of a tool result.
async fn tool(hub: &Hub, token: &str, name: &str, args: Value) -> (bool, String) {
    let res = rpc(
        hub,
        Some(token),
        "tools/call",
        json!({"name": name, "arguments": args}),
    )
    .await;
    let result = &res["result"];
    (
        result["isError"] == true,
        result["content"][0]["text"].as_str().unwrap().to_string(),
    )
}

async fn save_bp(hub: &Hub, token: &str, content: &str) -> Value {
    let (err, text) = tool(
        hub,
        token,
        "save_project_blueprint",
        json!({"slug": "plan", "title": content, "markdown_content": content, "notify_telegram": false}),
    )
    .await;
    assert!(!err, "{text}");
    serde_json::from_str(&text).unwrap()
}

// ---------- isolation ----------

#[tokio::test]
async fn blueprints_are_isolated_per_account() {
    let hub = hub();
    let (alice, bob) = (pat("alice@example.com"), pat("bob@example.com"));

    assert_eq!(save_bp(&hub, SECRET, "OWNER-DOC").await["version"], 1);
    assert_eq!(save_bp(&hub, &bob, "BOB-DOC").await["version"], 1);

    let (_, list) = tool(&hub, &alice, "list_project_blueprints", json!({})).await;
    assert_eq!(serde_json::from_str::<Value>(&list).unwrap()["count"], 0);
    let (err, text) = tool(
        &hub,
        &alice,
        "read_project_blueprint",
        json!({"slug": "plan"}),
    )
    .await;
    assert!(err && !text.contains("-DOC"));

    // Same slug: neither overwrites nor shifts anybody's version numbers.
    assert_eq!(save_bp(&hub, &alice, "ALICE-DOC").await["version"], 1);
    assert_eq!(save_bp(&hub, &alice, "ALICE-DOC-2").await["version"], 2);
    assert_eq!(save_bp(&hub, SECRET, "OWNER-DOC-2").await["version"], 2);
    assert_eq!(save_bp(&hub, &bob, "BOB-DOC-2").await["version"], 2);

    for (token, mine) in [
        (alice.as_str(), "ALICE"),
        (bob.as_str(), "BOB"),
        (SECRET, "OWNER"),
    ] {
        let (_, text) = tool(
            &hub,
            token,
            "read_project_blueprint",
            json!({"slug": "plan", "version": 1}),
        )
        .await;
        assert!(text.contains(&format!("{mine}-DOC")), "{text}");
        let (_, list) = tool(&hub, token, "list_project_blueprints", json!({})).await;
        assert_eq!(serde_json::from_str::<Value>(&list).unwrap()["count"], 2);
    }
}

#[tokio::test]
async fn news_history_is_isolated_per_account() {
    let hub = hub();
    let item = |title: &str| {
        vec![NewSentNewsItem {
            url: "https://example.com/same".to_string(),
            title: title.to_string(),
            category: None,
        }]
    };
    // The same URL is a separate record for each account.
    for (owner, title) in [
        ("owner", "OWNER-NEWS"),
        ("user:bob@example.com", "BOB-NEWS"),
    ] {
        assert_eq!(
            hub.db.insert_sent_news(owner, item(title)).await.unwrap(),
            1
        );
    }

    let (_, alice) = tool(
        &hub,
        &pat("alice@example.com"),
        "check_news_history",
        json!({}),
    )
    .await;
    assert!(!alice.contains("-NEWS"), "{alice}");
    let (_, bob) = tool(
        &hub,
        &pat("Bob@Example.com"),
        "check_news_history",
        json!({}),
    )
    .await;
    assert!(bob.contains("BOB-NEWS") && !bob.contains("OWNER-NEWS"));
    let (_, owner) = tool(&hub, SECRET, "check_news_history", json!({})).await;
    assert!(owner.contains("OWNER-NEWS") && !owner.contains("BOB-NEWS"));
}

#[test]
fn principal_data_ids_cannot_collide_with_owner() {
    let env = owner_env();
    let user = Principal::resolve("Owner", None, &env);
    assert_eq!(user.level(), AccessLevel::User);
    assert_eq!(user.vault_id(), Some("Owner"));
    assert_eq!(user.owner_id(), Some("user:owner"));

    for marker in [OwnerMarker::Secret, OwnerMarker::Email] {
        let p = Principal::resolve(BOSS, Some(marker), &env);
        assert_eq!(p.level(), AccessLevel::Owner);
        assert_eq!(
            (p.vault_id(), p.owner_id()),
            (Some(OWNER_VAULT_ID), Some("owner"))
        );
    }
    // A matching email string alone never grants Owner.
    assert_eq!(
        Principal::resolve(BOSS, None, &env).level(),
        AccessLevel::User
    );
    // Email origin requires current membership; secret origin does not.
    let other = "x@example.com";
    assert_eq!(
        Principal::resolve(other, Some(OwnerMarker::Email), &env).level(),
        AccessLevel::User
    );
    assert_eq!(
        Principal::resolve(other, Some(OwnerMarker::Secret), &env).level(),
        AccessLevel::Owner
    );
    let guest = Principal::guest();
    assert_eq!(
        (guest.level(), guest.vault_id(), guest.owner_id()),
        (AccessLevel::Guest, None, None)
    );
}

#[test]
fn owner_emails_env_is_parsed_case_insensitively() {
    let map: HashMap<String, String> = [
        ("MCP_SECRET_TOKEN", SECRET),
        ("TELEGRAM_BOT_TOKEN", "1:x"),
        ("TELEGRAM_ALLOWED_CHAT_ID", "1"),
        ("TELEGRAM_WEBHOOK_SECRET", "12345678"),
        ("SUPABASE_URL", "https://example.supabase.co"),
        ("SUPABASE_SERVICE_ROLE_KEY", "k"),
        ("OWNER_EMAILS", " Boss@Example.com, ,two@example.com "),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    let env = EnvConfig::from_map(&map).unwrap();
    assert_eq!(env.owner_emails, vec![BOSS, "two@example.com"]);
    assert!(env.is_owner_email("BOSS@example.com"));
    assert!(env.is_reserved_email("ADMIN@mcp.nour.web.id"));
    assert!(!env.is_reserved_email("alice@example.com"));
}

#[tokio::test]
async fn telegram_inbox_is_owner_only_for_list_and_call() {
    let hub = hub();
    connect_accounts(&hub).await;
    hub.db
        .insert_telegram_inbox_message(1, "PRIVATE-MESSAGE")
        .await
        .unwrap();
    let alice = pat("alice@example.com");

    let owner = tool_names(&hub, Some(SECRET)).await;
    let user = tool_names(&hub, Some(&alice)).await;
    let guest = tool_names(&hub, None).await;
    assert_eq!(
        (owner.len(), user.len(), guest.len()),
        (OWNER_TOOL_COUNT, USER_TOOL_COUNT, GUEST_TOOL_COUNT)
    );
    assert!(owner.contains(&"get_telegram_inbox".to_string()));
    assert!(!user.contains(&"get_telegram_inbox".to_string()));

    for token in [Some(alice.as_str()), None] {
        let res = rpc(
            &hub,
            token,
            "tools/call",
            json!({"name": "get_telegram_inbox"}),
        )
        .await;
        assert_eq!(res["error"]["code"], -32601, "{res}");
        assert!(!res.to_string().contains("PRIVATE-MESSAGE"));
    }
}

// ---------- owner marker ----------

async fn form_post(
    hub: &Hub,
    uri: &str,
    cookie: Option<&str>,
    fields: &[(&str, &str)],
) -> Response {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields)
        .finish();
    let mut b = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    send(&hub.app, b.body(Body::from(body)).unwrap()).await
}

fn session_cookie(resp: &Response) -> Option<String> {
    resp.headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .filter_map(|v| v.split(';').next())
        .find(|v| v.starts_with("mcp_pub_session=") && !v.ends_with('='))
        .map(String::from)
}

async fn dashboard_pat(hub: &Hub, cookie: &str) -> String {
    let req = Request::builder()
        .method("POST")
        .uri("/dashboard/tokens")
        .header(header::COOKIE, cookie)
        .header(header::ACCEPT, "application/json")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap();
    let resp = send(&hub.app, req).await;
    assert_eq!(resp.status(), StatusCode::CREATED);
    read_body_json(resp).await["token"]
        .as_str()
        .unwrap()
        .to_string()
}

/// authorize -> code -> access/refresh -> refreshed access/refresh -> refreshed again.
/// Returns every access token issued along the way.
async fn oauth_access_tokens(
    hub: &Hub,
    cookie: Option<&str>,
    admin_token: Option<&str>,
) -> Vec<String> {
    let redirect = "https://client.test/cb";
    let mut fields = vec![("client_id", "dyn_test"), ("redirect_uri", redirect)];
    if let Some(t) = admin_token {
        fields.push(("admin_token", t));
    }
    let resp = form_post(hub, "/oauth/authorize", cookie, &fields).await;
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    let location = resp.headers()[header::LOCATION]
        .to_str()
        .unwrap()
        .to_string();
    let code = url::Url::parse(&location)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == "code")
        .unwrap()
        .1
        .into_owned();

    let mut fields = vec![
        ("grant_type", "authorization_code".to_string()),
        ("code", code),
        ("redirect_uri", redirect.to_string()),
    ];
    let mut access = Vec::new();
    for _ in 0..3 {
        let mut pairs: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
        pairs.push(("client_id", "dyn_test"));
        let resp = form_post(hub, "/oauth/token", None, &pairs).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let tokens = read_body_json(resp).await;
        access.push(tokens["access_token"].as_str().unwrap().to_string());
        fields = vec![
            ("grant_type", "refresh_token".to_string()),
            (
                "refresh_token",
                tokens["refresh_token"].as_str().unwrap().to_string(),
            ),
        ];
    }
    access
}

async fn assert_tool_count(hub: &Hub, tokens: &[String], expected: usize) {
    for t in tokens {
        assert_eq!(tool_names(hub, Some(t)).await.len(), expected);
    }
}

async fn passkey_cookie(hub: &Hub, email: &str) -> String {
    let resp = form_post(
        hub,
        "/dashboard/auth/login",
        None,
        &[("email", email), ("password", SECRET)],
    )
    .await;
    session_cookie(&resp).expect("passkey login")
}

#[tokio::test]
async fn secret_origin_owner_survives_every_derived_token() {
    // No OWNER_EMAILS: secret-based owners do not need the list.
    let hub = hub_with(test_env(10_000), Arc::new(MockDb::default()));
    connect_accounts(&hub).await;

    assert_tool_count(
        &hub,
        &oauth_access_tokens(&hub, None, Some(SECRET)).await,
        OWNER_TOOL_COUNT,
    )
    .await;

    for email in [ADMIN, "me@example.com"] {
        let cookie = passkey_cookie(&hub, email).await;
        let token = dashboard_pat(&hub, &cookie).await;
        assert_tool_count(&hub, std::slice::from_ref(&token), OWNER_TOOL_COUNT).await;
        for tokens in [
            oauth_access_tokens(&hub, Some(&cookie), None).await,
            oauth_access_tokens(&hub, None, Some(&token)).await,
        ] {
            assert_tool_count(&hub, &tokens, OWNER_TOOL_COUNT).await;
        }
    }
}

fn id_token(claims: Value) -> String {
    format!("h.{}.s", URL_SAFE_NO_PAD.encode(claims.to_string()))
}

#[tokio::test]
async fn google_origin_owner_propagates_and_is_rechecked() {
    let hub = hub();
    connect_accounts(&hub).await;
    let (email, session) = google_login_session(
        &id_token(json!({"email": "Boss@Example.com", "email_verified": true})),
        &hub.state.env,
    )
    .unwrap();
    assert_eq!(email, BOSS);
    let cookie = format!("mcp_pub_session={session}");

    let mut tokens = oauth_access_tokens(&hub, Some(&cookie), None).await;
    let personal = dashboard_pat(&hub, &cookie).await;
    tokens.extend(oauth_access_tokens(&hub, None, Some(&personal)).await);
    tokens.push(personal);
    assert_tool_count(&hub, &tokens, OWNER_TOOL_COUNT).await;

    // Address removed from OWNER_EMAILS: the same tokens drop to User.
    let removed = hub_with(test_env(10_000), hub.db.clone());
    assert_tool_count(&removed, &tokens, NO_VAULT_TOOL_COUNT).await;
    let refreshed = oauth_access_tokens(&removed, Some(&cookie), None).await;
    assert_tool_count(&removed, &refreshed, NO_VAULT_TOOL_COUNT).await;
}

#[tokio::test]
async fn google_login_requires_verified_email_and_ordinary_users_stay_users() {
    let hub = hub();
    connect_accounts(&hub).await;
    for claims in [
        json!({"email": BOSS}),
        json!({"email": BOSS, "email_verified": false}),
        json!({"email": BOSS, "email_verified": "false"}),
        json!({"email_verified": true}),
    ] {
        assert!(
            google_login_session(&id_token(claims.clone()), &hub.state.env).is_err(),
            "{claims}"
        );
    }

    let (_, session) = google_login_session(
        &id_token(json!({"email": "alice@example.com", "email_verified": true})),
        &hub.state.env,
    )
    .unwrap();
    let cookie = format!("mcp_pub_session={session}");
    let tokens = oauth_access_tokens(&hub, Some(&cookie), None).await;
    assert_tool_count(&hub, &tokens, USER_TOOL_COUNT).await;
}

fn sign(payload: Value, secret: &str) -> String {
    let body = URL_SAFE_NO_PAD.encode(payload.to_string());
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body.as_bytes());
    format!(
        "{body}.{}",
        URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
    )
}

#[tokio::test]
async fn legacy_tokens_are_users_and_forged_tokens_are_rejected() {
    let hub = hub();
    connect_accounts(&hub).await;
    let exp = chrono::Utc::now().timestamp() + 600;
    for sub in [BOSS, ADMIN] {
        let legacy = [
            sign(
                json!({"typ": "personal", "sub": sub, "jti": "j", "iat": 0, "exp": exp}),
                SECRET,
            ),
            sign(
                json!({"typ": "access", "client_id": "c", "sub": sub, "exp": exp}),
                SECRET,
            ),
        ];
        assert_tool_count(&hub, &legacy, NO_VAULT_TOOL_COUNT).await;

        let session = sign(
            json!({"typ": "dash_session", "sub": sub, "role": "admin", "login_at": "x", "exp": exp}),
            SECRET,
        );
        let cookie = format!("mcp_pub_session={session}");
        let tokens = oauth_access_tokens(&hub, Some(&cookie), None).await;
        assert_tool_count(&hub, &tokens, NO_VAULT_TOOL_COUNT).await;
    }

    let claims =
        json!({"typ": "access", "client_id": "c", "sub": BOSS, "own": "secret", "exp": exp});
    let forged = sign(claims.clone(), "not_the_server_secret_000000");
    let plain = pat("alice@example.com");
    let tampered = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(claims.to_string()),
        plain.split_once('.').unwrap().1
    );
    for token in [forged, tampered] {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
        let resp = send(&hub.app, mcp_request(Some(&token), Some("s"), body)).await;
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }
}

// ---------- Supabase login paths ----------

#[derive(Default)]
struct FakeAuth {
    hits: Mutex<Vec<String>>,
    user: Mutex<Value>,
}

async fn fake_auth_handler(State(f): State<Arc<FakeAuth>>, uri: Uri) -> axum::Json<Value> {
    f.hits.lock().unwrap().push(uri.path().to_string());
    axum::Json(f.user.lock().unwrap().clone())
}

async fn hub_with_fake_auth() -> (Hub, Arc<FakeAuth>) {
    let fake = Arc::new(FakeAuth::default());
    let router = axum::Router::new()
        .fallback(fake_auth_handler)
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut env = owner_env();
    env.supabase_url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let db = Arc::new(MockDb::default());
    let mut state = AppState::new(env, db.clone(), PathBuf::from("../public"));
    Arc::get_mut(&mut state).unwrap().http = reqwest::Client::builder().no_proxy().build().unwrap();
    let hub = Hub {
        app: build_router(state.clone()),
        state,
        db,
    };
    (hub, fake)
}

#[tokio::test]
async fn password_login_and_register_are_blocked_for_reserved_addresses() {
    let (hub, fake) = hub_with_fake_auth().await;
    connect_accounts(&hub).await;
    for email in [BOSS, "BOSS@Example.com", ADMIN, " Admin@MCP.nour.web.id "] {
        for uri in ["/dashboard/auth/login", "/dashboard/auth/register"] {
            let resp = form_post(
                &hub,
                uri,
                None,
                &[("email", email), ("password", "hunter22")],
            )
            .await;
            assert_eq!(resp.status(), StatusCode::FORBIDDEN, "{uri} {email}");
            assert!(session_cookie(&resp).is_none());
        }
    }
    assert!(
        fake.hits.lock().unwrap().is_empty(),
        "Supabase must not be called"
    );

    // Secret login still works for reserved addresses.
    for email in [BOSS, ADMIN] {
        passkey_cookie(&hub, email).await;
    }

    // Ordinary accounts are unchanged, and are Users.
    let fields = [("email", "alice@example.com"), ("password", "hunter22")];
    let resp = form_post(&hub, "/dashboard/auth/register", None, &fields).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let resp = form_post(&hub, "/dashboard/auth/login", None, &fields).await;
    let cookie = session_cookie(&resp).unwrap();
    let token = dashboard_pat(&hub, &cookie).await;
    assert_tool_count(&hub, &[token], USER_TOOL_COUNT).await;
}

#[tokio::test]
async fn supabase_google_callback_requires_a_verified_google_identity() {
    let (hub, fake) = hub_with_fake_auth().await;
    connect_accounts(&hub).await;
    let identity = |provider: &str, email: &str, verified: bool| {
        json!({"email": BOSS, "identities": [{
            "provider": provider,
            "identity_data": {"email": email, "email_verified": verified},
        }]})
    };
    let plain = id_token(json!({"amr": [{"method": "oauth"}]}));
    let password = id_token(json!({"amr": [{"method": "password"}]}));
    let callback = |token: String| {
        Request::builder()
            .uri(format!("/dashboard/auth/callback?access_token={token}"))
            .body(Body::empty())
            .unwrap()
    };

    for (user, token) in [
        (json!({"email": BOSS}), &plain),
        (identity("email", BOSS, true), &plain),
        (identity("google", BOSS, false), &plain),
        (identity("google", "other@example.com", true), &plain),
        (identity("google", BOSS, true), &password),
    ] {
        *fake.user.lock().unwrap() = user.clone();
        let resp = send(&hub.app, callback(token.clone())).await;
        assert!(session_cookie(&resp).is_none(), "{user}");
        assert_eq!(resp.status(), StatusCode::FORBIDDEN, "{user}");
    }

    // Accepted, but this path is never an Owner grant.
    *fake.user.lock().unwrap() = identity("google", BOSS, true);
    let resp = send(&hub.app, callback(plain)).await;
    let cookie = session_cookie(&resp).expect("verified google identity");
    let tokens = oauth_access_tokens(&hub, Some(&cookie), None).await;
    assert_tool_count(&hub, &tokens, NO_VAULT_TOOL_COUNT).await;
}

// ---------- vault ----------

#[tokio::test]
async fn unreadable_vault_is_never_overwritten() {
    let hub = hub();
    let cookie = passkey_cookie(&hub, "me@example.com").await;
    for stored in [
        "garbage".to_string(),
        encrypt_secret(r#"{"github_token":"keep"}"#, "another key").unwrap(),
    ] {
        hub.db
            .upsert_user_config("me@example.com", &stored)
            .await
            .unwrap();
        let resp = form_post(
            &hub,
            "/dashboard/config",
            Some(&cookie),
            &[("telegram_chat_id", "42")],
        )
        .await;
        assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!read_body_str(resp).await.is_empty());
        assert_eq!(hub.db.configs.lock().unwrap()["me@example.com"], stored);
    }
}

// ---------- sessions ----------

#[tokio::test]
async fn existing_session_never_lends_its_principal() {
    let hub = hub();
    connect_accounts(&hub).await;
    let alice = pat("alice@example.com");
    let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"});
    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
    let resp = send(&hub.app, mcp_request(Some(SECRET), None, init)).await;
    let sid = resp.headers()["mcp-session-id"]
        .to_str()
        .unwrap()
        .to_string();

    for (token, expected) in [
        (None, GUEST_TOOL_COUNT),
        (Some(alice.as_str()), USER_TOOL_COUNT),
        (Some(SECRET), OWNER_TOOL_COUNT),
    ] {
        let resp = send(&hub.app, mcp_request(token, Some(&sid), list.clone())).await;
        let body = read_body_json(resp).await;
        assert_eq!(body["result"]["tools"].as_array().unwrap().len(), expected);
    }

    // Another principal cannot delete the session either.
    let delete = |token: &str| {
        Request::builder()
            .method("DELETE")
            .uri("/mcp")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header("mcp-session-id", &sid)
            .body(Body::empty())
            .unwrap()
    };
    assert_eq!(
        send(&hub.app, delete(&alice)).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(&hub.app, delete(SECRET)).await.status(),
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn sse_message_requires_the_principal_that_opened_the_stream() {
    let hub = hub();
    connect_accounts(&hub).await;
    let connect = Request::builder()
        .uri("/sse")
        .header(header::AUTHORIZATION, format!("Bearer {SECRET}"))
        .body(Body::empty())
        .unwrap();
    let mut stream = send(&hub.app, connect).await.into_body();
    let frame = stream.frame().await.unwrap().unwrap().into_data().unwrap();
    let text = String::from_utf8(frame.to_vec()).unwrap();
    let endpoint = text.split("data: ").nth(1).unwrap().trim().to_string();

    let post = |token: Option<String>| {
        let mut b = Request::builder().method("POST").uri(&endpoint);
        if let Some(t) = token {
            b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        b.body(Body::from(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
        ))
        .unwrap()
    };
    for token in [None, Some(pat("alice@example.com"))] {
        assert_eq!(
            send(&hub.app, post(token)).await.status(),
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        send(&hub.app, post(Some(SECRET.to_string())))
            .await
            .status(),
        StatusCode::ACCEPTED
    );
    // The first message on the stream is the owner's own response.
    let frame = stream.frame().await.unwrap().unwrap().into_data().unwrap();
    assert!(
        String::from_utf8(frame.to_vec())
            .unwrap()
            .contains("get_telegram_inbox")
    );
}

// ---------- blueprint notification ----------

async fn save_notifying(hub: &Hub, token: &str) -> Value {
    let (err, text) = tool(
        hub,
        token,
        "save_project_blueprint",
        json!({"slug": "n", "title": "t", "markdown_content": "m"}),
    )
    .await;
    assert!(!err, "{text}");
    serde_json::from_str(&text).unwrap()
}

#[tokio::test]
async fn user_notification_uses_own_bot_and_never_fails_the_save() {
    let hub = hub();
    let alice = pat("alice@example.com");

    let saved = save_notifying(&hub, &alice).await;
    assert_eq!(saved["telegram_notified"], false);
    assert!(
        saved["telegram_reason"]
            .as_str()
            .unwrap()
            .contains("/dashboard")
    );

    let cfg = UserIntegrationConfig {
        telegram_bot_token: Some("555:ALICE_BOT_SECRET".to_string()),
        telegram_chat_id: Some("42".to_string()),
        ..Default::default()
    };
    save_user_vault_config(hub.db.as_ref(), "alice@example.com", &cfg, &hub.state.env)
        .await
        .unwrap();
    let saved = save_notifying(&hub, &alice).await;
    assert_eq!(saved["version"], 2);
    assert_eq!(saved["telegram_notified"], false);
    let reason = saved["telegram_reason"].as_str().unwrap();
    assert!(
        !reason.is_empty() && !reason.contains("ALICE_BOT_SECRET"),
        "{reason}"
    );
}

#[tokio::test]
async fn blueprint_notification_target_by_access_level() {
    let hub = hub();
    let env = &hub.state.env;
    let user = Principal::resolve("alice@example.com", None, env);
    let owner = Principal::resolve(ADMIN, Some(OwnerMarker::Secret), env);

    assert!(blueprint_telegram_target(&hub.state, &user).await.is_err());
    // Owner without own credentials falls back to the hub bot from env.
    assert_eq!(
        blueprint_telegram_target(&hub.state, &owner).await,
        Ok(None)
    );

    let cfg = UserIntegrationConfig {
        telegram_bot_token: Some("1:own".to_string()),
        telegram_chat_id: Some("7".to_string()),
        ..Default::default()
    };
    for (principal, id) in [(&user, "alice@example.com"), (&owner, ADMIN)] {
        save_user_vault_config(hub.db.as_ref(), id, &cfg, env)
            .await
            .unwrap();
        assert_eq!(
            blueprint_telegram_target(&hub.state, principal).await,
            Ok(Some(("1:own".to_string(), "7".to_string())))
        );
    }
}
