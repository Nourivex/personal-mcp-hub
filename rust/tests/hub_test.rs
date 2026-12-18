use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

use personal_mcp_hub::app::build_router;
use personal_mcp_hub::config::EnvConfig;
use personal_mcp_hub::oauth::create_personal_access_token;
use personal_mcp_hub::services::cache::TtlCache;
use personal_mcp_hub::services::db::{
    DatabaseBackend, NewPersonalToken, NewSentNewsItem, PersonalTokenRow, ProjectBlueprintRow,
    ProjectBlueprintSummary, SentNewsRow, TelegramInboxRow, hash_url,
};
use personal_mcp_hub::services::telegram_bot::{chunk_telegram_message, sanitize_telegram_html};
use personal_mcp_hub::services::vault::{
    UserIntegrationConfig, decrypt_secret, encrypt_secret, mask_secret, to_masked_vault_view,
};
use personal_mcp_hub::state::AppState;

#[derive(Default)]
struct MockDb {
    sent_news: Mutex<Vec<SentNewsRow>>,
    sent_hashes: Mutex<HashSet<String>>,
    inbox: Mutex<Vec<TelegramInboxRow>>,
    inbox_ids: Mutex<HashSet<i64>>,
    blueprints: Mutex<Vec<ProjectBlueprintRow>>,
    tokens: Mutex<Vec<PersonalTokenRow>>,
    configs: Mutex<HashMap<String, String>>,
    usage_logs: Mutex<Vec<String>>,
    next_id: Mutex<i64>,
}

impl MockDb {
    fn next_id(&self) -> i64 {
        let mut g = self.next_id.lock().unwrap();
        *g += 1;
        *g
    }
}

#[async_trait]
impl DatabaseBackend for MockDb {
    async fn insert_sent_news(&self, items: Vec<NewSentNewsItem>) -> Result<usize, String> {
        let mut hashes = self.sent_hashes.lock().unwrap();
        let mut rows = self.sent_news.lock().unwrap();
        let mut inserted = 0;
        for item in items {
            let h = hash_url(&item.url);
            if hashes.insert(h.clone()) {
                rows.push(SentNewsRow {
                    id: self.next_id(),
                    url_hash: h,
                    url: item.url,
                    title: item.title,
                    category: item.category,
                    sent_at: chrono::Utc::now().to_rfc3339(),
                });
                inserted += 1;
            }
        }
        Ok(inserted)
    }

    async fn query_news_history(
        &self,
        _days: i64,
        keyword: Option<&str>,
    ) -> Result<Vec<SentNewsRow>, String> {
        let rows = self.sent_news.lock().unwrap();
        let kw = keyword.map(|s| s.to_lowercase());
        Ok(rows
            .iter()
            .filter(|r| match &kw {
                Some(k) if !k.is_empty() => {
                    r.title.to_lowercase().contains(k) || r.url.to_lowercase().contains(k)
                }
                _ => true,
            })
            .cloned()
            .collect())
    }

    async fn insert_telegram_inbox_message(
        &self,
        telegram_msg_id: i64,
        text: &str,
    ) -> Result<bool, String> {
        let mut ids = self.inbox_ids.lock().unwrap();
        if !ids.insert(telegram_msg_id) {
            return Ok(false);
        }
        let mut rows = self.inbox.lock().unwrap();
        rows.push(TelegramInboxRow {
            id: self.next_id(),
            telegram_msg_id,
            text: text.to_string(),
            is_processed: false,
            received_at: chrono::Utc::now().to_rfc3339(),
        });
        Ok(true)
    }

    async fn get_telegram_inbox_messages(
        &self,
        unread_only: bool,
        limit: usize,
        mark_as_read: bool,
    ) -> Result<Vec<TelegramInboxRow>, String> {
        let mut rows = self.inbox.lock().unwrap();
        let mut out = Vec::new();
        for r in rows.iter_mut().rev() {
            if unread_only && r.is_processed {
                continue;
            }
            out.push(r.clone());
            if mark_as_read {
                r.is_processed = true;
            }
            if out.len() >= limit {
                break;
            }
        }
        Ok(out)
    }

    async fn get_next_blueprint_version(&self, slug: &str) -> Result<i32, String> {
        let rows = self.blueprints.lock().unwrap();
        let max_v = rows
            .iter()
            .filter(|r| r.slug == slug)
            .map(|r| r.version)
            .max()
            .unwrap_or(0);
        Ok(max_v + 1)
    }

    async fn insert_project_blueprint(
        &self,
        slug: &str,
        version: i32,
        title: &str,
        markdown_content: &str,
    ) -> Result<ProjectBlueprintRow, String> {
        let row = ProjectBlueprintRow {
            id: self.next_id(),
            slug: slug.to_string(),
            version,
            title: title.to_string(),
            markdown_content: markdown_content.to_string(),
            created_at: chrono::Utc::now().to_rfc3339(),
        };
        self.blueprints.lock().unwrap().push(row.clone());
        Ok(row)
    }

    async fn list_project_blueprints(
        &self,
        slug: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ProjectBlueprintSummary>, String> {
        let rows = self.blueprints.lock().unwrap();
        Ok(rows
            .iter()
            .rev()
            .filter(|r| match slug {
                Some(s) if !s.is_empty() => r.slug == s,
                _ => true,
            })
            .take(limit)
            .map(|r| ProjectBlueprintSummary {
                id: r.id,
                slug: r.slug.clone(),
                version: r.version,
                title: r.title.clone(),
                created_at: r.created_at.clone(),
            })
            .collect())
    }

    async fn get_project_blueprint(
        &self,
        slug: &str,
        version: Option<i32>,
    ) -> Result<Option<ProjectBlueprintRow>, String> {
        let rows = self.blueprints.lock().unwrap();
        let found = rows
            .iter()
            .filter(|r| r.slug == slug && version.map(|v| r.version == v).unwrap_or(true))
            .max_by_key(|r| r.version)
            .cloned();
        Ok(found)
    }

    async fn create_personal_token_record(
        &self,
        entry: NewPersonalToken,
    ) -> Result<PersonalTokenRow, String> {
        let row = PersonalTokenRow {
            id: self.next_id(),
            user_email: entry.user_email,
            label: entry.label,
            token_hash: entry.token_hash,
            token_prefix: entry.token_prefix,
            is_revoked: false,
            created_at: chrono::Utc::now().to_rfc3339(),
            last_used_at: None,
        };
        self.tokens.lock().unwrap().push(row.clone());
        Ok(row)
    }

    async fn list_personal_tokens(&self, user_email: &str) -> Result<Vec<PersonalTokenRow>, String> {
        let rows = self.tokens.lock().unwrap();
        Ok(rows
            .iter()
            .filter(|r| r.user_email == user_email)
            .cloned()
            .collect())
    }

    async fn revoke_personal_token(&self, id: i64, user_email: &str) -> Result<bool, String> {
        let mut rows = self.tokens.lock().unwrap();
        for r in rows.iter_mut() {
            if r.id == id && r.user_email == user_email {
                r.is_revoked = true;
                return Ok(true);
            }
        }
        Ok(false)
    }

    async fn is_token_revoked(&self, token_hash: &str) -> bool {
        let rows = self.tokens.lock().unwrap();
        rows.iter()
            .any(|r| r.token_hash == token_hash && r.is_revoked)
    }

    async fn upsert_user_config(
        &self,
        user_id: &str,
        encrypted_payload: &str,
    ) -> Result<(), String> {
        self.configs
            .lock()
            .unwrap()
            .insert(user_id.to_string(), encrypted_payload.to_string());
        Ok(())
    }

    async fn get_user_config_encrypted(&self, user_id: &str) -> Result<Option<String>, String> {
        Ok(self.configs.lock().unwrap().get(user_id).cloned())
    }

    async fn delete_user_config(&self, user_id: &str) -> Result<bool, String> {
        Ok(self.configs.lock().unwrap().remove(user_id).is_some())
    }

    async fn insert_usage_log(
        &self,
        _method: &str,
        _auth_mode: &str,
        ip_hash: &str,
        _status_code: u16,
    ) -> Result<(), String> {
        self.usage_logs.lock().unwrap().push(ip_hash.to_string());
        Ok(())
    }

    async fn get_persistent_usage_stats(&self) -> Result<(u64, u64), String> {
        let logs = self.usage_logs.lock().unwrap();
        let unique: HashSet<&str> = logs.iter().map(String::as_str).collect();
        Ok((logs.len() as u64, unique.len() as u64))
    }
}

fn test_env(rate_limit_max: u32) -> EnvConfig {
    EnvConfig {
        port: 3000,
        node_env: "test".to_string(),
        public_base_url: "https://mcp.example.com".to_string(),
        mcp_secret_token: "test_secret_token_1234567890".to_string(),
        config_encryption_key: "test_vault_encryption_key_32bytes!".to_string(),
        mcp_oauth_client_id: "".to_string(),
        mcp_oauth_client_secret: "".to_string(),
        google_oauth_client_id: "".to_string(),
        google_oauth_client_secret: "".to_string(),
        google_oauth_redirect_uri: "https://mcp.example.com/dashboard/auth/google/callback".to_string(),
        telegram_bot_token: "123:test_bot".to_string(),
        telegram_allowed_chat_id: "999999".to_string(),
        telegram_webhook_secret: "wh_secret_1234".to_string(),
        supabase_url: "https://example.supabase.co".to_string(),
        supabase_anon_key: "anon_key".to_string(),
        supabase_service_role_key: "service_key".to_string(),
        mcp_rate_limit_max: rate_limit_max,
        mcp_rate_limit_window_ms: 60_000,
        n8n_base_url: "http://n8n:5678".to_string(),
        monitored_urls: vec![],
    }
}

fn setup_app(rate_limit_max: u32) -> (axum::Router, Arc<AppState>, Arc<MockDb>) {
    let db = Arc::new(MockDb::default());
    let public_dir = PathBuf::from("../public");
    let state = AppState::new(test_env(rate_limit_max), db.clone(), public_dir);
    let router = build_router(state.clone());
    (router, state, db)
}

async fn read_body_str(resp: axum::response::Response) -> String {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

async fn read_body_json(resp: axum::response::Response) -> Value {
    let s = read_body_str(resp).await;
    serde_json::from_str(&s).unwrap()
}

#[tokio::test]
async fn test_health_endpoint_without_auth() {
    let (app, _, _) = setup_app(60);
    let resp = app
        .oneshot(Request::builder().uri("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = read_body_json(resp).await;
    assert_eq!(body["status"], "ok");
    assert_eq!(body["service"], "personal-mcp-hub");
}

#[tokio::test]
async fn test_public_homepage_without_auth() {
    let (app, _, _) = setup_app(60);
    let resp = app
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let html = read_body_str(resp).await;
    assert!(html.contains("Personal MCP Hub"));
    assert!(html.contains("https://mcp.example.com/mcp"));
}

#[tokio::test]
async fn test_zero_friction_public_mcp_and_auth_rejection() {
    let (app, _, _) = setup_app(60);

    // 1. Invalid bearer token rejected with 401 + WWW-Authenticate
    let bad_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(header::AUTHORIZATION, "Bearer invalid_token")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_resp.status(), StatusCode::UNAUTHORIZED);
    assert!(bad_resp.headers().contains_key(header::WWW_AUTHENTICATE));

    // 2. /mcp/oauth requires Bearer token
    let oauth_req_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp/oauth")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(oauth_req_resp.status(), StatusCode::UNAUTHORIZED);
    let www = oauth_req_resp
        .headers()
        .get(header::WWW_AUTHENTICATE)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(www.contains("oauth-protected-resource/mcp/oauth"));

    // 3. Unauthenticated /mcp initialize succeeds & lists only 3 public tools
    let init_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(init_resp.status(), StatusCode::OK);
    let sid = init_resp
        .headers()
        .get("mcp-session-id")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();

    let list_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("mcp-session-id", &sid)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_resp.status(), StatusCode::OK);
    let body = read_body_json(list_resp).await;
    let tools = body["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 17);
}

#[tokio::test]
async fn test_authenticated_mcp_lists_all_10_tools() {
    let (app, state, _) = setup_app(60);
    let auth_hdr = format!("Bearer {}", state.env.mcp_secret_token);

    let init_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(header::AUTHORIZATION, &auth_hdr)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(init_resp.status(), StatusCode::OK);
    let sid = init_resp
        .headers()
        .get("mcp-session-id")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();

    let list_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(header::AUTHORIZATION, &auth_hdr)
                .header("mcp-session-id", &sid)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    let body = read_body_json(list_resp).await;
    let tools = body["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 26);
}

#[tokio::test]
async fn test_per_ip_rate_limiting_on_mcp() {
    let (app, _, _) = setup_app(2);

    for i in 0..2 {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/mcp")
                    .header("x-forwarded-for", "203.0.113.10")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "request {i} should succeed");
    }

    let blocked = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("x-forwarded-for", "203.0.113.10")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(blocked.headers().contains_key(header::RETRY_AFTER));
}

#[tokio::test]
async fn test_vault_aes_256_gcm_and_masking() {
    let master = "my_master_secret";
    let secret = "123456:ABCDEF_secret_token";
    let enc = encrypt_secret(secret, master).unwrap();
    assert!(enc.starts_with("v1:"));
    let dec = decrypt_secret(&enc, master).unwrap();
    assert_eq!(dec, secret);
    assert!(decrypt_secret(&enc, "wrong_key").is_err());

    assert_eq!(mask_secret(Some("1234567890")), "••••••••7890");
    assert_eq!(mask_secret(Some("ab")), "••••••••");
    assert_eq!(mask_secret(None), "");

    let view = to_masked_vault_view(Some(&UserIntegrationConfig {
        telegram_bot_token: Some("bot_secret_9876".to_string()),
        telegram_chat_id: Some("112233".to_string()),
        n8n_webhook_base_url: Some("https://n8n.test".to_string()),
        n8n_webhook_secret: None,
        github_token: Some("ghp_1234567890abcd".to_string()),
        monitored_urls: Some(vec!["https://a.com".to_string(), "https://b.com".to_string()]),
    }));
    assert!(view.has_telegram_bot_token);
    assert_eq!(view.telegram_bot_token_masked, "••••••••9876");
    assert!(!view.has_n8n_webhook_secret);
    assert!(view.has_github_token);
    assert_eq!(view.github_token_masked, "••••••••abcd");
    assert_eq!(view.monitored_urls_csv, "https://a.com, https://b.com");
}

#[tokio::test]
async fn test_dashboard_login_config_and_token_revocation() {
    let (app, state, db) = setup_app(60);

    // Login as owner
    let login_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/dashboard/auth/login")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "email=owner@example.com&password={}",
                    state.env.mcp_secret_token
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login_resp.status(), StatusCode::SEE_OTHER);
    let set_cookie = login_resp
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap();
    let cookie_pair = set_cookie.split(';').next().unwrap().to_string();

    // Create Personal Access Token
    let tok_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/dashboard/tokens")
                .header(header::COOKIE, &cookie_pair)
                .header(header::ACCEPT, "application/json")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"label":"cli-test"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(tok_resp.status(), StatusCode::CREATED);
    let tok_json = read_body_json(tok_resp).await;
    let raw_token = tok_json["token"].as_str().unwrap().to_string();
    let token_id = tok_json["record"]["id"].as_i64().unwrap();

    // Use PAT on /mcp
    let ok_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(header::AUTHORIZATION, format!("Bearer {raw_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_resp.status(), StatusCode::OK);

    // Revoke PAT
    let rev_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/dashboard/tokens/{token_id}/revoke"))
                .header(header::COOKIE, &cookie_pair)
                .header(header::ACCEPT, "application/json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rev_resp.status(), StatusCode::OK);
    let rev_json = read_body_json(rev_resp).await;
    assert_eq!(rev_json["revoked"], true);

    // Revoked PAT must now be rejected
    let rejected = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(header::AUTHORIZATION, format!("Bearer {raw_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::UNAUTHORIZED);
    let _ = db;
}

#[tokio::test]
async fn test_oauth_discovery_dcr_and_pkce_s256_flow() {
    let (app, state, _) = setup_app(60);

    // Discovery metadata
    let meta = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/.well-known/oauth-authorization-server")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(meta.status(), StatusCode::OK);
    let meta_json = read_body_json(meta).await;
    assert_eq!(
        meta_json["token_endpoint"],
        "https://mcp.example.com/oauth/token"
    );

    // Dynamic Client Registration
    let dcr = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/register")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"client_name":"Test Client","redirect_uris":["https://client.test/cb"]}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dcr.status(), StatusCode::CREATED);
    let dcr_json = read_body_json(dcr).await;
    let client_id = dcr_json["client_id"].as_str().unwrap().to_string();
    let client_secret = dcr_json["client_secret"].as_str().unwrap().to_string();

    // PKCE S256
    let verifier = "test_pkce_code_verifier_1234567890_abcdef";
    let mut hasher = Sha256::new();
    hasher.update(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(hasher.finalize());

    let pat = create_personal_access_token("user@example.com", &state.env.mcp_secret_token);
    let auth_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/authorize")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "client_id={}&redirect_uri={}&state=xyz&code_challenge={}&code_challenge_method=S256&admin_token={}",
                    urlencoding::encode(&client_id),
                    urlencoding::encode("https://client.test/cb"),
                    urlencoding::encode(&challenge),
                    urlencoding::encode(&pat),
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(auth_resp.status(), StatusCode::SEE_OTHER);
    let loc = auth_resp
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap();
    let loc_url = url::Url::parse(loc).unwrap();
    let code = loc_url
        .query_pairs()
        .find(|(k, _)| k == "code")
        .unwrap()
        .1
        .into_owned();

    // Token exchange
    let tok_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/oauth/token")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "grant_type=authorization_code&code={}&redirect_uri={}&client_id={}&client_secret={}&code_verifier={}",
                    urlencoding::encode(&code),
                    urlencoding::encode("https://client.test/cb"),
                    urlencoding::encode(&client_id),
                    urlencoding::encode(&client_secret),
                    urlencoding::encode(verifier),
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(tok_resp.status(), StatusCode::OK);
    let tok_json = read_body_json(tok_resp).await;
    let access_token = tok_json["access_token"].as_str().unwrap();

    // Access /mcp/oauth with OAuth access token
    let mcp_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp/oauth")
                .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(mcp_resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_public_icons_without_auth() {
    let (app, _, _) = setup_app(60);
    for path in ["/icon.png", "/icon.svg", "/favicon.ico"] {
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "asset {path} should return 200");
    }
}

#[test]
fn test_telegram_sanitize_and_chunking() {
    let raw = r#"<p>Hello &amp; <b>World</b><br/>Line 2</p><pre><code class="language-python">if a < b: print(a)</code></pre>"#;
    let sanitized = sanitize_telegram_html(raw);
    assert!(sanitized.contains("<b>World</b>"));
    assert!(sanitized.contains(r#"<code class="language-python">if a &lt; b: print(a)</code>"#));
    assert!(!sanitized.contains("<br"));
    assert!(!sanitized.contains("<p>"));

    let long_text = "word ".repeat(1000);
    let chunks = chunk_telegram_message(&long_text, 4000);
    assert!(chunks.len() >= 2);
    for c in &chunks {
        assert!(c.chars().count() <= 4000);
    }
}

#[tokio::test]
async fn test_telegram_webhook_and_dedup() {
    let (app, state, db) = setup_app(60);

    // Wrong secret -> 401
    let bad = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/webhook/telegram/wrong")
                .header("x-telegram-bot-api-secret-token", "wrong")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"update_id":1}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::UNAUTHORIZED);

    // Valid webhook
    let good = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/webhook/telegram/{}", state.env.telegram_webhook_secret))
                .header(
                    "x-telegram-bot-api-secret-token",
                    &state.env.telegram_webhook_secret,
                )
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "update_id": 100,
                        "message": {
                            "message_id": 42,
                            "chat": { "id": 999999 },
                            "text": "Halo dari Telegram"
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(good.status(), StatusCode::OK);
    let body = read_body_json(good).await;
    assert_eq!(body["accepted"], true);

    let msgs = db.get_telegram_inbox_messages(true, 10, true).await.unwrap();
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].text, "Halo dari Telegram");
}

#[tokio::test]
async fn test_news_dedup_and_blueprint_versioning() {
    let (_, _, db) = setup_app(60);

    let inserted1 = db
        .insert_sent_news(vec![NewSentNewsItem {
            url: "https://example.com/1".to_string(),
            title: "News 1".to_string(),
            category: Some("ai-llm".to_string()),
        }])
        .await
        .unwrap();
    assert_eq!(inserted1, 1);

    let inserted2 = db
        .insert_sent_news(vec![NewSentNewsItem {
            url: "https://example.com/1".to_string(),
            title: "News 1".to_string(),
            category: Some("ai-llm".to_string()),
        }])
        .await
        .unwrap();
    assert_eq!(inserted2, 0);

    let v1 = db.get_next_blueprint_version("my-proj").await.unwrap();
    assert_eq!(v1, 1);
    db.insert_project_blueprint("my-proj", v1, "Title 1", "# Doc")
        .await
        .unwrap();
    let v2 = db.get_next_blueprint_version("my-proj").await.unwrap();
    assert_eq!(v2, 2);
}

#[tokio::test]
async fn test_two_way_blueprint_tools_and_usage_logging() {
    let (app, state, db) = setup_app(60);
    db.insert_project_blueprint("alpha", 1, "Alpha v1", "# V1")
        .await
        .unwrap();
    db.insert_project_blueprint("alpha", 2, "Alpha v2", "# V2")
        .await
        .unwrap();

    let auth_hdr = format!("Bearer {}", state.env.mcp_secret_token);
    let init_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(header::AUTHORIZATION, &auth_hdr)
                .header(header::USER_AGENT, "Gemini-Connected-Apps/1.0")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    let sid = init_resp
        .headers()
        .get("mcp-session-id")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();

    // list_project_blueprints
    let list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(header::AUTHORIZATION, &auth_hdr)
                .header("mcp-session-id", &sid)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 2,
                        "method": "tools/call",
                        "params": {
                            "name": "list_project_blueprints",
                            "arguments": { "slug": "alpha" }
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_resp.status(), StatusCode::OK);
    let list_json = read_body_json(list_resp).await;
    let text = list_json["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Alpha v2"));

    // read_project_blueprint (latest -> v2)
    let read_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(header::AUTHORIZATION, &auth_hdr)
                .header("mcp-session-id", &sid)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 3,
                        "method": "tools/call",
                        "params": {
                            "name": "read_project_blueprint",
                            "arguments": { "slug": "alpha" }
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(read_resp.status(), StatusCode::OK);
    let read_json = read_body_json(read_resp).await;
    let read_text = read_json["result"]["content"][0]["text"].as_str().unwrap();
    assert!(read_text.contains("# V2"));

    // Verify usage logs captured client & tool details
    let summary = state.usage.summary();
    assert!(summary.recent_logs.iter().any(|l| {
        l.client == "Gemini" && l.detail.as_deref() == Some("tool:read_project_blueprint")
    }));
}

#[test]
fn test_ttl_cache_hit_and_expiry() {
    let cache = TtlCache::new(2);
    cache.set("k1", "v1".to_string(), std::time::Duration::from_secs(60));
    assert_eq!(cache.get("k1").as_deref(), Some("v1"));

    cache.set("k2", "v2".to_string(), std::time::Duration::from_millis(0));
    assert_eq!(cache.get("k2"), None);
}

#[test]
fn test_parse_rss_and_atom_feeds() {
    let rss = r#"<rss version="2.0"><channel>
        <item><title><![CDATA[Rust 1.100 Released]]></title><link>https://blog.rust-lang.org/1.100</link><pubDate>Fri, 18 Dec 2026 10:00:00 GMT</pubDate></item>
    </channel></rss>"#;
    let rss_items = personal_mcp_hub::tools::news::parse_rss_or_atom(rss, "https://blog.rust-lang.org/feed.xml", 10);
    assert_eq!(rss_items.len(), 1);
    assert_eq!(rss_items[0].title, "Rust 1.100 Released");
    assert_eq!(rss_items[0].url, "https://blog.rust-lang.org/1.100");

    let atom = r#"<feed xmlns="http://www.w3.org/2005/Atom">
        <entry><title>Axum 0.8 Notes</title><link rel="alternate" href="https://example.com/axum"/><updated>2026-12-18T10:00:00Z</updated></entry>
    </feed>"#;
    let atom_items = personal_mcp_hub::tools::news::parse_rss_or_atom(atom, "https://example.com/atom.xml", 10);
    assert_eq!(atom_items.len(), 1);
    assert_eq!(atom_items[0].title, "Axum 0.8 Notes");
    assert_eq!(atom_items[0].url, "https://example.com/axum");
}

#[tokio::test]
async fn test_direct_google_oauth_redirect_and_state_validation() {
    let db = Arc::new(MockDb::default());
    let mut env = test_env(60);
    env.google_oauth_client_id = "test-google-client-id.apps.googleusercontent.com".to_string();
    env.google_oauth_client_secret = "test-google-client-secret".to_string();
    let state = AppState::new(env, db, PathBuf::from("../public"));
    let app = build_router(state);

    // 1. /dashboard login page uses /dashboard/auth/google
    let dash = app
        .clone()
        .oneshot(Request::builder().uri("/dashboard").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(dash.status(), StatusCode::OK);
    let html = read_body_str(dash).await;
    assert!(html.contains(r#"href="/dashboard/auth/google""#));

    // 2. /dashboard/auth/google redirects to accounts.google.com with signed state cookie
    let start = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/dashboard/auth/google")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(start.status(), StatusCode::SEE_OTHER);
    let loc = start.headers().get(header::LOCATION).unwrap().to_str().unwrap();
    assert!(loc.starts_with("https://accounts.google.com/o/oauth2/v2/auth"));
    assert!(loc.contains("test-google-client-id.apps.googleusercontent.com"));
    let cookie = start.headers().get(header::SET_COOKIE).unwrap().to_str().unwrap();
    assert!(cookie.contains("mcp_google_oauth_state="));

    // 3. Callback with mismatched state fails with 400
    let cb = app
        .oneshot(
            Request::builder()
                .uri("/dashboard/auth/google/callback?code=abc&state=wrong")
                .header(header::COOKIE, cookie.split(';').next().unwrap())
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cb.status(), StatusCode::BAD_REQUEST);
}

#[test]
fn test_parse_github_repo_slug() {
    use personal_mcp_hub::tools::news::parse_github_repo_slug;
    assert_eq!(
        parse_github_repo_slug("Nourivex/personal-mcp-hub"),
        Some(("Nourivex".to_string(), "personal-mcp-hub".to_string()))
    );
    assert_eq!(
        parse_github_repo_slug("https://github.com/Nourivex/personal-mcp-hub.git"),
        Some(("Nourivex".to_string(), "personal-mcp-hub".to_string()))
    );
    assert_eq!(parse_github_repo_slug("invalid"), None);
}

#[tokio::test]
async fn test_utility_tools_world_time_qr_and_youtube_id() {
    use personal_mcp_hub::tools::utility::{
        extract_youtube_video_id, generate_qr_code, get_world_time,
    };

    assert_eq!(
        extract_youtube_video_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
        Some("dQw4w9WgXcQ".to_string())
    );
    assert_eq!(
        extract_youtube_video_id("https://youtu.be/dQw4w9WgXcQ"),
        Some("dQw4w9WgXcQ".to_string())
    );

    let time_res = get_world_time(&json!({ "timezone": "Asia/Jakarta" }));
    assert!(time_res.is_error.is_none());
    assert!(time_res.content[0].text.contains("Asia/Jakarta"));

    let (_, state, _) = setup_app(60);
    let qr_res = generate_qr_code(&state, None, &json!({ "data": "https://nour.web.id", "size": 300 })).await;
    assert!(qr_res.is_error.is_none());
    assert!(qr_res.content[0].text.contains("300x300"));
}

#[tokio::test]
async fn test_stateless_mcp_session_auto_resumes_after_restart() {
    let (app, _, _) = setup_app(60);
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("mcp-session-id", "restarted-session-id-123")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = read_body_json(resp).await;
    let tools = body["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 17);
}

#[tokio::test]
async fn test_persistent_usage_stats_on_public_homepage() {
    let (app, _, db) = setup_app(60);
    db.insert_usage_log("POST /mcp", "public", "user_hash_a", 200)
        .await
        .unwrap();
    db.insert_usage_log("POST /mcp", "public", "user_hash_a", 200)
        .await
        .unwrap();
    db.insert_usage_log("POST /mcp", "bearer", "user_hash_b", 200)
        .await
        .unwrap();

    let resp = app
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let html = read_body_str(resp).await;
    assert!(html.contains(">3<") && html.contains("Total Requests"));
    assert!(html.contains(">2<") && html.contains("Unique Users"));
}

#[test]
fn test_parse_targets_arg_variants() {
    use personal_mcp_hub::tools::infra::parse_targets_arg;

    assert_eq!(
        parse_targets_arg(&json!({ "targets": ["https://a.com", "https://b.com"] })),
        vec!["https://a.com", "https://b.com"]
    );
    assert_eq!(
        parse_targets_arg(&json!({ "targets": "[\"https://a.com\",\"https://b.com\"]" })),
        vec!["https://a.com", "https://b.com"]
    );
    assert_eq!(
        parse_targets_arg(&json!({ "targets": "https://a.com, https://b.com" })),
        vec!["https://a.com", "https://b.com"]
    );
    assert_eq!(
        parse_targets_arg(&json!({ "url": "https://a.com" })),
        vec!["https://a.com"]
    );
}
