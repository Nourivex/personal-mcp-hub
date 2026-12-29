//! Tiered access (Phase 1). Nothing here leaves 127.0.0.1.
mod common;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use tower::ServiceExt;

use common::{MockDb, connect, read_body_json, read_body_str, test_env};
use personal_mcp_hub::app::build_router;
use personal_mcp_hub::config::EnvConfig;
use personal_mcp_hub::dashboard::google_login_session;
use personal_mcp_hub::oauth::create_personal_access_token;
use personal_mcp_hub::principal::{OWNER_VAULT_ID, OwnerMarker, Principal};
use personal_mcp_hub::services::db::{DatabaseBackend, SupabaseDb};
use personal_mcp_hub::services::public_catalog::{MCP_TOOL_CATALOG, ToolAccess};
use personal_mcp_hub::services::sessions::{
    MAX_GUEST_STREAMS, MAX_SESSION_ID_LEN, MAX_STREAMS_PER_ACCOUNT, SessionStore, StreamLimiter,
};
use personal_mcp_hub::services::vault::{
    UserIntegrationConfig, load_vault, save_user_vault_config,
};
use personal_mcp_hub::state::{AppState, McpSession};

const SECRET: &str = "test_secret_token_1234567890";
const ADMIN: &str = "admin@mcp.nour.web.id";
const PHONE: &str = "phone@example.com";
const LAPTOP: &str = "laptop@example.com";
const ALICE: &str = "alice@example.com";
const TELEGRAM_TOOLS: [&str; 4] = [
    "send_telegram_digest",
    "send_telegram_photo",
    "send_telegram_document",
    "get_telegram_inbox",
];

struct Hub {
    app: axum::Router,
    state: Arc<AppState>,
    db: Arc<MockDb>,
}

fn hub_with(env: EnvConfig, db: Arc<MockDb>) -> Hub {
    let mut state = AppState::new(env, db.clone(), PathBuf::from("../public"));
    // Dead proxy: any outbound request fails locally.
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
    env.owner_emails = vec![PHONE.to_string(), LAPTOP.to_string()];
    env
}

fn hub() -> Hub {
    hub_with(owner_env(), Arc::new(MockDb::default()))
}

fn pat(email: &str) -> String {
    create_personal_access_token(email, None, SECRET)
}

fn owner_pat(email: &str) -> String {
    create_personal_access_token(email, Some(OwnerMarker::Email), SECRET)
}

async fn send(hub: &Hub, req: Request<Body>) -> Response {
    hub.app.clone().oneshot(req).await.unwrap()
}

fn mcp(token: Option<&str>, ip: &str, sid: &str, body: Value) -> Request<Body> {
    let mut b = Request::builder()
        .method("POST")
        .uri("/mcp")
        .header("x-forwarded-for", ip)
        .header("mcp-session-id", sid)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(t) = token {
        b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    b.body(Body::from(body.to_string())).unwrap()
}

async fn rpc(hub: &Hub, token: Option<&str>, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let resp = send(hub, mcp(token, "10.0.0.1", "sid", body)).await;
    assert_eq!(resp.status(), StatusCode::OK);
    read_body_json(resp).await
}

async fn names(hub: &Hub, token: Option<&str>) -> Vec<String> {
    let res = rpc(hub, token, "tools/list", json!({})).await;
    res["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

async fn has(hub: &Hub, token: &str, tool: &str) -> bool {
    names(hub, Some(token)).await.iter().any(|n| n == tool)
}

async fn call(hub: &Hub, token: Option<&str>, name: &str, args: Value) -> Value {
    rpc(
        hub,
        token,
        "tools/call",
        json!({"name": name, "arguments": args}),
    )
    .await
}

fn cookie_for(email: &str, env: &EnvConfig) -> String {
    let claims = json!({"email": email, "email_verified": true}).to_string();
    let id_token = format!("h.{}.s", URL_SAFE_NO_PAD.encode(claims));
    let (_, session) = google_login_session(&id_token, env).unwrap();
    format!("mcp_pub_session={session}")
}

async fn form(hub: &Hub, uri: &str, cookie: &str, fields: &[(&str, &str)]) -> Response {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields)
        .finish();
    let req = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(body))
        .unwrap();
    send(hub, req).await
}

async fn dashboard(hub: &Hub, cookie: &str) -> String {
    let req = Request::builder()
        .uri("/dashboard")
        .header(header::COOKIE, cookie)
        .body(Body::empty())
        .unwrap();
    read_body_str(send(hub, req).await).await
}

async fn put(hub: &Hub, key: &str, chat: &str) {
    let cfg = UserIntegrationConfig {
        telegram_bot_token: Some(format!("1:bot-{chat}")),
        telegram_chat_id: Some(chat.to_string()),
        ..Default::default()
    };
    save_user_vault_config(hub.db.as_ref(), key, &cfg, &hub.state.env)
        .await
        .unwrap();
}

fn row(hub: &Hub, key: &str) -> Option<String> {
    hub.db.configs.lock().unwrap().get(key).cloned()
}

async fn owner_chat(hub: &Hub, email: &str) -> Option<String> {
    let p = Principal::resolve(email, Some(OwnerMarker::Secret), &hub.state.env);
    load_vault(hub.db.as_ref(), &p, &hub.state.env)
        .await
        .unwrap()
        .and_then(|c| c.telegram_chat_id)
}

// ---------- shared owner vault ----------

#[tokio::test]
async fn owner_logins_share_one_vault_and_keep_old_rows() {
    let hub = hub();
    put(&hub, PHONE, "from-phone").await;
    let old = row(&hub, PHONE);

    // Fallback: only the login's own old row.
    assert_eq!(owner_chat(&hub, PHONE).await.as_deref(), Some("from-phone"));
    assert_eq!(owner_chat(&hub, LAPTOP).await, None);

    // First save merges the fallback into the shared key.
    let cookie = cookie_for(PHONE, &hub.state.env);
    let resp = form(
        &hub,
        "/dashboard/config",
        &cookie,
        &[("github_token", "gh-new")],
    )
    .await;
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    assert!(row(&hub, OWNER_VAULT_ID).is_some());
    assert_eq!(row(&hub, PHONE), old);

    for email in [PHONE, LAPTOP, ADMIN] {
        assert_eq!(owner_chat(&hub, email).await.as_deref(), Some("from-phone"));
    }
    assert!(has(&hub, &owner_pat(LAPTOP), "send_telegram_digest").await);
    assert!(has(&hub, SECRET, "send_telegram_digest").await);
    let page = dashboard(&hub, &cookie_for(LAPTOP, &hub.state.env)).await;
    assert!(page.contains("from-phone"));
}

#[tokio::test]
async fn non_owners_never_reach_owner_vaults() {
    let hub = hub();
    for key in [OWNER_VAULT_ID, ADMIN, PHONE] {
        put(&hub, key, "OWNER-CHAT").await;
    }
    for id in [OWNER_VAULT_ID, "Owner:Shared", ADMIN, PHONE] {
        let user = Principal::resolve(id, None, &hub.state.env);
        assert_eq!(user.vault_id(), None, "{id}");
        assert!(
            !has(&hub, &pat(id), "send_telegram_digest").await,
            "{id}"
        );
    }
}

#[tokio::test]
async fn vault_errors_abort_instead_of_falling_back() {
    let hub = hub();
    put(&hub, PHONE, "old").await;
    hub.db
        .upsert_user_config(OWNER_VAULT_ID, "corrupt")
        .await
        .unwrap();
    let cookie = cookie_for(PHONE, &hub.state.env);
    let resp = form(&hub, "/dashboard/config", &cookie, &[("telegram_chat_id", "9")]).await;
    assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(row(&hub, OWNER_VAULT_ID).as_deref(), Some("corrupt"));

    // tools/list still works, without integration tools.
    let listed = names(&hub, Some(SECRET)).await;
    assert!(listed.iter().any(|n| n == "save_project_blueprint"));
    assert!(TELEGRAM_TOOLS.iter().all(|t| !listed.iter().any(|n| n == t)));
    let res = call(&hub, Some(&owner_pat(PHONE)), "trigger_n8n_webhook", json!({})).await;
    assert_eq!(res["result"]["isError"], true, "{res}");
    assert!(!res.to_string().contains("belum terhubung"), "{res}");
}

#[tokio::test]
async fn deleting_the_owner_vault_does_not_revive_old_secrets() {
    let hub = hub();
    put(&hub, PHONE, "phone-old").await;
    put(&hub, LAPTOP, "laptop-old").await;
    put(&hub, OWNER_VAULT_ID, "shared").await;

    let cookie = cookie_for(LAPTOP, &hub.state.env);
    let resp = form(&hub, "/dashboard/config/delete", &cookie, &[]).await;
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    for email in [PHONE, LAPTOP, ADMIN] {
        assert_eq!(owner_chat(&hub, email).await, None, "{email}");
    }
    assert!(row(&hub, LAPTOP).is_none());
}

#[tokio::test]
async fn removed_owner_email_loses_the_shared_vault_in_the_dashboard() {
    let db = Arc::new(MockDb::default());
    let before = hub_with(owner_env(), db.clone());
    put(&before, OWNER_VAULT_ID, "SHARED-CHAT").await;
    let cookie = cookie_for(LAPTOP, &before.state.env);
    assert!(dashboard(&before, &cookie).await.contains("SHARED-CHAT"));

    let after = hub_with(test_env(10_000), db);
    let page = dashboard(&after, &cookie).await;
    assert!(!page.contains("SHARED-CHAT"));
    let shared = row(&after, OWNER_VAULT_ID);
    form(&after, "/dashboard/config/delete", &cookie, &[]).await;
    assert_eq!(row(&after, OWNER_VAULT_ID), shared);
}

// ---------- strict per-account credentials ----------

#[tokio::test]
async fn users_and_guests_never_use_owner_or_hub_credentials() {
    let mut env = owner_env();
    env.monitored_urls = vec!["https://hub-private.example.com".to_string()];
    let hub = hub_with(env, Arc::new(MockDb::default()));
    connect(&hub.db, OWNER_VAULT_ID, &hub.state.env).await;
    let alice = pat(ALICE);

    for name in [
        "send_telegram_digest",
        "send_telegram_photo",
        "send_telegram_document",
        "trigger_n8n_webhook",
    ] {
        let res = call(&hub, Some(&alice), name, json!({})).await;
        assert_eq!(res["result"]["isError"], true, "{name}: {res}");
        assert!(res.to_string().contains("belum terhubung"), "{res}");
    }
    for token in [None, Some(alice.as_str())] {
        let res = call(&hub, token, "check_services_health", json!({})).await;
        assert!(!res.to_string().contains("hub-private"), "{res}");
        let res = call(
            &hub,
            token,
            "generate_qr_code",
            json!({"data": "x", "send_to_telegram": true}),
        )
        .await;
        let text = res["result"]["content"][0]["text"].as_str().unwrap();
        let out: Value = serde_json::from_str(text).unwrap();
        assert_eq!(out["telegram_sent"], false);
        assert!(!text.contains("Gagal kirim"), "no send attempted: {text}");
    }
    let cookie = cookie_for(ALICE, &hub.state.env);
    let resp = form(&hub, "/dashboard/config/test-telegram", &cookie, &[]).await;
    let set = format!("{:?}", resp.headers());
    assert!(set.contains("not%20configured"), "{set}");
}

// ---------- refusals and visibility ----------

#[tokio::test]
async fn refusals_are_specific_and_unknown_tools_stay_not_found() {
    let hub = hub();
    for name in ["save_project_blueprint", "get_telegram_inbox"] {
        let res = call(&hub, None, name, json!({})).await;
        let msg = res["error"]["message"].as_str().unwrap();
        assert!(msg.contains("https://mcp.example.com/dashboard"), "{msg}");
        assert!(msg.contains("login"), "{msg}");
    }
    let res = call(&hub, Some(&pat(ALICE)), "get_telegram_inbox", json!({})).await;
    let msg = res["error"]["message"].as_str().unwrap();
    assert!(msg.contains("hanya untuk Owner"), "{msg}");
    for token in [None, Some(SECRET)] {
        let res = call(&hub, token, "nope", json!({})).await;
        assert_eq!(res["error"]["code"], -32601);
        assert_eq!(res["error"]["message"], "Tool not found: nope");
    }
}

#[tokio::test]
async fn integration_tools_follow_the_account_settings() {
    let hub = hub();
    let alice = pat(ALICE);
    let before = names(&hub, Some(&alice)).await;
    assert!(!before.iter().any(|n| n == "trigger_n8n_webhook"));
    assert!(!before.iter().any(|n| n == "send_telegram_digest"));

    put(&hub, ALICE, "7").await;
    assert!(has(&hub, &alice, "send_telegram_digest").await);
    assert!(!has(&hub, &alice, "trigger_n8n_webhook").await);
    assert!(!has(&hub, &alice, "get_telegram_inbox").await);

    hub.db.fail_config_reads.store(true, Ordering::SeqCst);
    let listed = names(&hub, Some(&alice)).await;
    assert_eq!(listed, before);
}

#[tokio::test]
async fn catalog_tools_list_and_docs_name_the_same_tools() {
    let hub = hub();
    connect(&hub.db, OWNER_VAULT_ID, &hub.state.env).await;
    connect(&hub.db, ALICE, &hub.state.env).await;
    let sorted = |mut v: Vec<String>| {
        v.sort();
        v
    };
    let catalog = |allowed: &[ToolAccess]| {
        sorted(
            MCP_TOOL_CATALOG
                .iter()
                .filter(|t| allowed.contains(&t.access))
                .map(|t| t.name.to_string())
                .collect(),
        )
    };
    use ToolAccess::{Authenticated, Owner, Public};
    assert_eq!(sorted(names(&hub, None).await), catalog(&[Public]));
    assert_eq!(
        sorted(names(&hub, Some(&pat(ALICE))).await),
        catalog(&[Public, Authenticated])
    );
    let all = catalog(&[Public, Authenticated, Owner]);
    assert_eq!(sorted(names(&hub, Some(SECRET)).await), all);

    let docs = std::fs::read_to_string("../docs/TOOLS.md").unwrap();
    let documented = docs
        .lines()
        .filter(|l| l.starts_with("### "))
        .filter_map(|l| l.split('`').nth(1).map(String::from))
        .collect();
    assert_eq!(sorted(documented), all);
}

#[tokio::test]
async fn pages_show_the_access_level() {
    let hub = hub();
    let owner = dashboard(&hub, &cookie_for(PHONE, &hub.state.env)).await;
    assert!(owner.contains(r#"data-access-level="owner""#));
    let user = dashboard(&hub, &cookie_for(ALICE, &hub.state.env)).await;
    assert!(user.contains(r#"data-access-level="user""#));

    let req = Request::builder().uri("/").body(Body::empty()).unwrap();
    let home = read_body_str(send(&hub, req).await).await;
    assert!(home.contains("Guest") && home.contains("Owner only"));
}

// ---------- rate limits ----------

fn ping(token: Option<&str>, ip: &str) -> Request<Body> {
    mcp(
        token,
        ip,
        "sid",
        json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}),
    )
}

async fn status(hub: &Hub, token: Option<&str>, ip: &str) -> StatusCode {
    send(hub, ping(token, ip)).await.status()
}

#[tokio::test]
async fn accounts_are_limited_across_tokens_and_ips() {
    let hub = hub_with(test_env(2), Arc::new(MockDb::default()));
    let ok = StatusCode::OK;
    let limited = StatusCode::TOO_MANY_REQUESTS;

    // Guests exhaust their IP without touching signed-in accounts.
    for expected in [ok, ok, limited] {
        assert_eq!(status(&hub, None, "1.1.1.1").await, expected);
    }
    let (a1, a2) = (pat(ALICE), pat(ALICE));
    assert_eq!(status(&hub, Some(&a1), "1.1.1.1").await, ok);
    assert_eq!(status(&hub, Some(&a2), "2.2.2.2").await, ok);
    let resp = send(&hub, ping(Some(&a1), "3.3.3.3")).await;
    assert_eq!(resp.status(), limited);
    assert_eq!(resp.headers()["x-ratelimit-limit"], "2");
    assert!(resp.headers().contains_key(header::RETRY_AFTER));
    assert_eq!(status(&hub, Some(&pat("bob@example.com")), "1.1.1.1").await, ok);

    // A spoofed IP cannot name an account bucket.
    for _ in 0..3 {
        status(&hub, None, "acct:owner").await;
    }
    assert_eq!(status(&hub, Some(SECRET), "4.4.4.4").await, ok);
}

#[tokio::test]
async fn invalid_tokens_are_limited_by_ip_before_verification() {
    let hub = hub_with(test_env(2), Arc::new(MockDb::default()));
    for _ in 0..2 {
        assert_eq!(
            status(&hub, Some("junk"), "9.9.9.9").await,
            StatusCode::UNAUTHORIZED
        );
    }
    // Blocked before the token is even looked at.
    for token in ["junk", SECRET] {
        assert_eq!(
            status(&hub, Some(token), "9.9.9.9").await,
            StatusCode::TOO_MANY_REQUESTS
        );
    }
    assert_eq!(status(&hub, Some(SECRET), "8.8.8.8").await, StatusCode::OK);
}

// ---------- bounded sessions and streams ----------

fn session(principal: Principal) -> McpSession {
    McpSession {
        principal,
        client_label: "t".to_string(),
    }
}

fn user_principal(id: &str) -> Principal {
    Principal::resolve(id, None, &test_env(1))
}

#[test]
fn session_store_is_capped_and_guests_cannot_evict_users() {
    let ttl = Duration::from_secs(60);
    let t0 = Instant::now();
    let at = |s: u64| t0 + Duration::from_secs(s);
    let mut store = SessionStore::new(2, ttl);

    store.touch("g1", session(Principal::guest()), at(0));
    store.touch("u1", session(user_principal("a@example.com")), at(1));
    // A full store drops the oldest guest, never a user.
    store.touch("g2", session(Principal::guest()), at(2));
    assert!(!store.contains("g1") && store.contains("u1") && store.contains("g2"));
    store.touch("u2", session(user_principal("b@example.com")), at(3));
    assert!(!store.contains("g2") && store.contains("u1") && store.contains("u2"));
    store.touch("g3", session(Principal::guest()), at(4));
    assert!(!store.contains("g3") && store.len() == 2);
    store.touch("u3", session(user_principal("c@example.com")), at(5));
    assert!(!store.contains("u1") && store.contains("u3"));

    // Idle sessions expire, and the same id can be resumed.
    store.touch("u1", session(user_principal("a@example.com")), at(200));
    assert_eq!(store.len(), 1);
    assert!(store.contains("u1"));
}

#[test]
fn stream_limiter_reserves_room_for_signed_in_users() {
    let limiter = Arc::new(StreamLimiter::default());
    let guests: Vec<_> = (0..MAX_GUEST_STREAMS)
        .map(|_| limiter.acquire(&Principal::guest()).unwrap())
        .collect();
    assert!(limiter.acquire(&Principal::guest()).is_none());

    let user = user_principal("a@example.com");
    let held: Vec<_> = (0..MAX_STREAMS_PER_ACCOUNT)
        .map(|_| limiter.acquire(&user).unwrap())
        .collect();
    assert!(limiter.acquire(&user).is_none());
    assert!(limiter.acquire(&user_principal("b@example.com")).is_some());

    drop(guests);
    drop(held);
    assert!(limiter.acquire(&user).is_some());
}

#[tokio::test]
async fn http_sessions_and_streams_are_bounded() {
    let hub = hub();
    let long = "x".repeat(MAX_SESSION_ID_LEN + 1);
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"});
    let resp = send(&hub, mcp(None, "1.1.1.1", &long, body)).await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // GET resumes an unknown (for example expired) session.
    let open = |uri: &str| {
        Request::builder()
            .uri(uri)
            .header("mcp-session-id", "gone")
            .body(Body::empty())
            .unwrap()
    };
    let mut held = Vec::new();
    for i in 0..MAX_GUEST_STREAMS {
        let uri = if i % 2 == 0 { "/mcp" } else { "/sse" };
        let resp = send(&hub, open(uri)).await;
        assert_eq!(resp.status(), StatusCode::OK);
        held.push(resp);
    }
    for uri in ["/mcp", "/sse"] {
        let resp = send(&hub, open(uri)).await;
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE, "{uri}");
    }
    held.pop();
    assert_eq!(send(&hub, open("/sse")).await.status(), StatusCode::OK);
}

// ---------- storage ----------

#[tokio::test]
async fn unreadable_config_response_is_an_error_not_a_missing_vault() {
    let router = axum::Router::new().fallback(|| async { "not json" });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let db = SupabaseDb::new(
        &base,
        "key",
        reqwest::Client::builder().no_proxy().build().unwrap(),
    );
    assert!(db.get_user_config_encrypted("a").await.is_err());
}

// ---------- dashboard forms ----------

#[tokio::test]
async fn each_settings_form_keeps_what_the_others_saved() {
    let hub = hub();
    let cookie = cookie_for(ALICE, &hub.state.env);
    let save = |fields: &'static [(&'static str, &'static str)]| {
        form(&hub, "/dashboard/config", &cookie, fields)
    };
    save(&[("monitored_urls", "https://one.example.com, https://two.example.com")]).await;
    save(&[("telegram_bot_token", "1:abc"), ("telegram_chat_id", "77")]).await;

    let page = dashboard(&hub, &cookie).await;
    assert!(page.contains("https://one.example.com, https://two.example.com"));
    assert!(page.contains(r#"value="77""#));

    // An empty field that was sent still clears the list.
    save(&[("monitored_urls", "")]).await;
    assert!(!dashboard(&hub, &cookie).await.contains("one.example.com"));
}

#[tokio::test]
async fn a_refused_save_is_shown_as_an_error() {
    let hub = hub();
    let session = cookie_for(ALICE, &hub.state.env);
    let resp = form(
        &hub,
        "/dashboard/integrations/n8n",
        &session,
        &[("n8n_url", "http://plain.example.com"), ("n8n_api_key", "k")],
    )
    .await;
    let notice = resp
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with("mcp_cfg_notice="))
        .and_then(|v| v.split(';').next())
        .expect("notice cookie")
        .to_string();
    let page = dashboard(&hub, &format!("{session}; {notice}")).await;
    assert!(page.contains(r#"class="notice notice-err""#));
}

#[tokio::test]
async fn an_unreadable_vault_is_not_shown_as_disconnected() {
    let hub = hub();
    hub.db.upsert_user_config(ALICE, "corrupt").await.unwrap();
    let page = dashboard(&hub, &cookie_for(ALICE, &hub.state.env)).await;
    assert!(page.contains("notice-err") && !page.contains("integration-telegram"));

    let healthy = dashboard(&hub, &cookie_for("bob@example.com", &hub.state.env)).await;
    for key in ["telegram", "n8n", "ai", "zotero", "github", "vercel", "trello", "sites"] {
        assert!(healthy.contains(&format!(r#"id="integration-{key}""#)), "{key}");
    }
}
