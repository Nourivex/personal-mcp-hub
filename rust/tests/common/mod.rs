#![allow(dead_code)]

mod personal;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use http_body_util::BodyExt;
use serde_json::Value;

use personal_mcp_hub::app::build_router;
use personal_mcp_hub::config::EnvConfig;
use personal_mcp_hub::services::automation_config::AutomationConfig;
use personal_mcp_hub::services::db::{
    DatabaseBackend, NewPersonalToken, NewSentNewsItem, PersonalTokenRow, ProjectBlueprintRow,
    ProjectBlueprintSummary, SentNewsRow, TelegramInboxRow, hash_url,
};
use personal_mcp_hub::services::vault::{
    DeveloperIntegrations, UserIntegrationConfig, save_user_vault_config,
};
use personal_mcp_hub::state::AppState;

#[derive(Default)]
pub struct MockDb {
    sent_news: Mutex<Vec<(String, SentNewsRow)>>,
    inbox: Mutex<Vec<TelegramInboxRow>>,
    inbox_ids: Mutex<HashSet<i64>>,
    blueprints: Mutex<Vec<(String, ProjectBlueprintRow)>>,
    tokens: Mutex<Vec<PersonalTokenRow>>,
    pub configs: Mutex<HashMap<String, String>>,
    pub fail_config_reads: std::sync::atomic::AtomicBool,
    usage_logs: Mutex<Vec<String>>,
    next_id: Mutex<i64>,
    pub personal: personal::PersonalData,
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
    async fn insert_sent_news(
        &self,
        owner_id: &str,
        items: Vec<NewSentNewsItem>,
    ) -> Result<usize, String> {
        let mut rows = self.sent_news.lock().unwrap();
        let mut inserted = 0;
        for item in items {
            let url_hash = hash_url(&item.url);
            if rows
                .iter()
                .any(|(o, r)| o == owner_id && r.url_hash == url_hash)
            {
                continue;
            }
            let row = SentNewsRow {
                id: self.next_id(),
                url_hash,
                url: item.url,
                title: item.title,
                category: item.category,
                sent_at: chrono::Utc::now().to_rfc3339(),
            };
            rows.push((owner_id.to_string(), row));
            inserted += 1;
        }
        Ok(inserted)
    }

    async fn query_news_history(
        &self,
        owner_id: &str,
        _days: i64,
        keyword: Option<&str>,
    ) -> Result<Vec<SentNewsRow>, String> {
        let rows = self.sent_news.lock().unwrap();
        Ok(rows
            .iter()
            .filter(|(o, r)| o == owner_id && keyword.is_none_or(|k| r.title.contains(k)))
            .map(|(_, r)| r.clone())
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

    async fn get_next_blueprint_version(&self, owner_id: &str, slug: &str) -> Result<i32, String> {
        let rows = self.blueprints.lock().unwrap();
        let max_v = rows
            .iter()
            .filter(|(o, r)| o == owner_id && r.slug == slug)
            .map(|(_, r)| r.version)
            .max()
            .unwrap_or(0);
        Ok(max_v + 1)
    }

    async fn insert_project_blueprint(
        &self,
        owner_id: &str,
        slug: &str,
        version: i32,
        title: &str,
        markdown_content: &str,
    ) -> Result<ProjectBlueprintRow, String> {
        let mut rows = self.blueprints.lock().unwrap();
        if rows
            .iter()
            .any(|(o, r)| o == owner_id && r.slug == slug && r.version == version)
        {
            return Err("duplicate key (owner_id, slug, version)".to_string());
        }
        let row = ProjectBlueprintRow {
            id: self.next_id(),
            slug: slug.to_string(),
            version,
            title: title.to_string(),
            markdown_content: markdown_content.to_string(),
            created_at: chrono::Utc::now().to_rfc3339(),
        };
        rows.push((owner_id.to_string(), row.clone()));
        Ok(row)
    }

    async fn list_project_blueprints(
        &self,
        owner_id: &str,
        slug: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ProjectBlueprintSummary>, String> {
        let rows = self.blueprints.lock().unwrap();
        Ok(rows
            .iter()
            .rev()
            .filter(|(o, r)| o == owner_id && slug.is_none_or(|s| s.is_empty() || r.slug == s))
            .take(limit)
            .map(|(_, r)| ProjectBlueprintSummary {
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
        owner_id: &str,
        slug: &str,
        version: Option<i32>,
    ) -> Result<Option<ProjectBlueprintRow>, String> {
        let rows = self.blueprints.lock().unwrap();
        Ok(rows
            .iter()
            .filter(|(o, r)| {
                o == owner_id && r.slug == slug && version.is_none_or(|v| r.version == v)
            })
            .max_by_key(|(_, r)| r.version)
            .map(|(_, r)| r.clone()))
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

    async fn list_personal_tokens(
        &self,
        user_email: &str,
    ) -> Result<Vec<PersonalTokenRow>, String> {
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
        if self
            .fail_config_reads
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            return Err("database unavailable".to_string());
        }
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

pub fn test_env(rate_limit_max: u32) -> EnvConfig {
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
        google_oauth_redirect_uri: "https://mcp.example.com/dashboard/auth/google/callback"
            .to_string(),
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
        owner_emails: vec![],
        github_oauth_client_id: String::new(),
        github_oauth_client_secret: String::new(),
        trello_api_key: String::new(),
        openalex_api_key: String::new(),
        crossref_mailto: String::new(),
    }
}

pub fn setup_app(rate_limit_max: u32) -> (axum::Router, Arc<AppState>, Arc<MockDb>) {
    let db = Arc::new(MockDb::default());
    let public_dir = PathBuf::from("../public");
    let state = AppState::new(test_env(rate_limit_max), db.clone(), public_dir);
    let router = build_router(state.clone());
    (router, state, db)
}

pub async fn read_body_str(resp: axum::response::Response) -> String {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

pub async fn read_body_json(resp: axum::response::Response) -> Value {
    let s = read_body_str(resp).await;
    serde_json::from_str(&s).unwrap()
}

/// Every integration filled in, so every integration tool is available.
pub async fn connect(db: &MockDb, vault_key: &str, env: &EnvConfig) {
    let cfg = UserIntegrationConfig {
        telegram_bot_token: Some("555:TEST_BOT".to_string()),
        telegram_chat_id: Some("42".to_string()),
        n8n_webhook_base_url: Some("https://n8n.example.com".to_string()),
        automation: AutomationConfig {
            n8n_api_key: Some("test-n8n-key".to_string()),
            n8n_api_origin: Some("https://n8n.example.com".to_string()),
            ai_provider: Some("openai".to_string()),
            ai_api_key: Some("test-ai-key".to_string()),
            ai_model: Some("test-model".to_string()),
            ..Default::default()
        },
        github_token: Some("gh_TEST".to_string()),
        developer: DeveloperIntegrations {
            vercel_token: Some("vc_TEST".to_string()),
            trello_api_key: Some("trkey".to_string()),
            trello_token: Some("trtoken".to_string()),
            ..Default::default()
        },
        zotero: Some(personal_mcp_hub::research::zotero::ZoteroLink {
            api_key: "TestZoteroKey1234567890".to_string(),
            user_id: 1,
            can_write: true,
        }),
        ..Default::default()
    };
    save_user_vault_config(db, vault_key, &cfg, env)
        .await
        .unwrap();
}
