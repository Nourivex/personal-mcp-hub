use std::collections::HashSet;
use std::sync::Mutex;

use async_trait::async_trait;
use chrono::{Duration, Utc};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Memories, reminders and blueprint search.
pub mod personal;
use personal::PersonalStore;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SentNewsRow {
    pub id: i64,
    pub url_hash: String,
    pub url: String,
    pub title: String,
    pub category: Option<String>,
    pub sent_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramInboxRow {
    pub id: i64,
    pub telegram_msg_id: i64,
    pub text: String,
    pub is_processed: bool,
    pub received_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectBlueprintRow {
    pub id: i64,
    pub slug: String,
    pub version: i32,
    pub title: String,
    pub markdown_content: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectBlueprintSummary {
    pub id: i64,
    pub slug: String,
    pub version: i32,
    pub title: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonalTokenRow {
    pub id: i64,
    pub user_email: String,
    pub label: String,
    pub token_hash: String,
    pub token_prefix: String,
    pub is_revoked: bool,
    pub created_at: String,
    pub last_used_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewSentNewsItem {
    pub url: String,
    pub title: String,
    pub category: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewPersonalToken {
    pub user_email: String,
    pub label: String,
    pub token_hash: String,
    pub token_prefix: String,
}

pub fn hash_url(url: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(url.trim().as_bytes());
    hex::encode(hasher.finalize())
}

#[async_trait]
pub trait DatabaseBackend: PersonalStore + Send + Sync {
    // Blueprint dan riwayat berita: server memakai service role yang melewati RLS,
    // jadi setiap query wajib menulis dan memfilter owner_id.
    async fn insert_sent_news(
        &self,
        owner_id: &str,
        items: Vec<NewSentNewsItem>,
    ) -> Result<usize, String>;
    async fn query_news_history(
        &self,
        owner_id: &str,
        days: i64,
        keyword: Option<&str>,
    ) -> Result<Vec<SentNewsRow>, String>;

    async fn insert_telegram_inbox_message(
        &self,
        telegram_msg_id: i64,
        text: &str,
    ) -> Result<bool, String>;
    async fn get_telegram_inbox_messages(
        &self,
        unread_only: bool,
        limit: usize,
        mark_as_read: bool,
    ) -> Result<Vec<TelegramInboxRow>, String>;

    async fn get_next_blueprint_version(&self, owner_id: &str, slug: &str) -> Result<i32, String>;
    async fn insert_project_blueprint(
        &self,
        owner_id: &str,
        slug: &str,
        version: i32,
        title: &str,
        markdown_content: &str,
    ) -> Result<ProjectBlueprintRow, String>;
    async fn list_project_blueprints(
        &self,
        owner_id: &str,
        slug: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ProjectBlueprintSummary>, String>;
    async fn get_project_blueprint(
        &self,
        owner_id: &str,
        slug: &str,
        version: Option<i32>,
    ) -> Result<Option<ProjectBlueprintRow>, String>;

    async fn create_personal_token_record(
        &self,
        entry: NewPersonalToken,
    ) -> Result<PersonalTokenRow, String>;
    async fn list_personal_tokens(&self, user_email: &str) -> Result<Vec<PersonalTokenRow>, String>;
    async fn revoke_personal_token(&self, id: i64, user_email: &str) -> Result<bool, String>;
    async fn is_token_revoked(&self, token_hash: &str) -> bool;

    async fn upsert_user_config(
        &self,
        user_id: &str,
        encrypted_payload: &str,
    ) -> Result<(), String>;
    async fn get_user_config_encrypted(&self, user_id: &str) -> Result<Option<String>, String>;
    async fn delete_user_config(&self, user_id: &str) -> Result<bool, String>;

    async fn insert_usage_log(
        &self,
        method: &str,
        auth_mode: &str,
        ip_hash: &str,
        status_code: u16,
    ) -> Result<(), String>;
    async fn get_persistent_usage_stats(&self) -> Result<(u64, u64), String>;
}

pub struct SupabaseDb {
    client: Client,
    rest_base: String,
    service_role_key: String,
    revoked_cache: Mutex<HashSet<String>>,
}

impl SupabaseDb {
    pub fn new(supabase_url: &str, service_role_key: &str, client: Client) -> Self {
        let rest_base = format!("{}/rest/v1", supabase_url.trim_end_matches('/'));
        Self {
            client,
            rest_base,
            service_role_key: service_role_key.to_string(),
            revoked_cache: Mutex::new(HashSet::new()),
        }
    }

    fn auth_headers(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        req.header("apikey", &self.service_role_key)
            .header("Authorization", format!("Bearer {}", self.service_role_key))
    }
}

#[async_trait]
impl DatabaseBackend for SupabaseDb {
    async fn insert_sent_news(
        &self,
        owner_id: &str,
        items: Vec<NewSentNewsItem>,
    ) -> Result<usize, String> {
        if items.is_empty() {
            return Ok(0);
        }
        let rows: Vec<serde_json::Value> = items
            .into_iter()
            .map(|item| {
                serde_json::json!({
                    "owner_id": owner_id,
                    "url_hash": hash_url(&item.url),
                    "url": item.url.trim(),
                    "title": item.title.trim(),
                    "category": item.category.unwrap_or_else(|| "general".to_string()),
                })
            })
            .collect();

        let url = format!("{}/mcp_sent_news_history?on_conflict=owner_id,url_hash&select=id", self.rest_base);
        let res = self
            .auth_headers(self.client.post(&url))
            .header("Prefer", "resolution=ignore-duplicates,return=representation")
            .json(&rows)
            .send()
            .await
            .map_err(|e| format!("Supabase insertSentNews error: {e}"))?;

        if !res.status().is_success() {
            let txt = res.text().await.unwrap_or_default();
            return Err(format!("Supabase insertSentNews error: {txt}"));
        }

        let inserted: Vec<serde_json::Value> = res.json().await.unwrap_or_default();
        Ok(inserted.len())
    }

    async fn query_news_history(
        &self,
        owner_id: &str,
        days: i64,
        keyword: Option<&str>,
    ) -> Result<Vec<SentNewsRow>, String> {
        let clamped_days = days.clamp(1, 30);
        let cutoff = (Utc::now() - Duration::days(clamped_days)).to_rfc3339();
        let mut url = format!(
            "{}/mcp_sent_news_history?select=*&owner_id=eq.{}&sent_at=gte.{}&order=sent_at.desc",
            self.rest_base,
            urlencoding::encode(owner_id),
            urlencoding::encode(&cutoff)
        );

        if let Some(kw) = keyword.map(|s| s.trim()).filter(|s| !s.is_empty()) {
            let sanitized: String = kw
                .chars()
                .filter(|c| !matches!(c, '%' | '_' | ',' | '(' | ')'))
                .collect();
            if !sanitized.is_empty() {
                let or_clause = format!(
                    "(title.ilike.*{0}*,url.ilike.*{0}*,category.ilike.*{0}*)",
                    sanitized
                );
                url.push_str("&or=");
                url.push_str(&urlencoding::encode(&or_clause));
            }
        }

        let res = self
            .auth_headers(self.client.get(&url))
            .send()
            .await
            .map_err(|e| format!("Supabase queryNewsHistory error: {e}"))?;

        if !res.status().is_success() {
            let txt = res.text().await.unwrap_or_default();
            return Err(format!("Supabase queryNewsHistory error: {txt}"));
        }

        res.json::<Vec<SentNewsRow>>()
            .await
            .map_err(|e| format!("Supabase queryNewsHistory parse error: {e}"))
    }

    async fn insert_telegram_inbox_message(
        &self,
        telegram_msg_id: i64,
        text: &str,
    ) -> Result<bool, String> {
        let url = format!(
            "{}/mcp_telegram_inbox?on_conflict=telegram_msg_id&select=id",
            self.rest_base
        );
        let body = serde_json::json!({
            "telegram_msg_id": telegram_msg_id,
            "text": text,
        });

        let res = self
            .auth_headers(self.client.post(&url))
            .header("Prefer", "resolution=ignore-duplicates,return=representation")
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Supabase insertTelegramInboxMessage error: {e}"))?;

        if !res.status().is_success() {
            let txt = res.text().await.unwrap_or_default();
            return Err(format!("Supabase insertTelegramInboxMessage error: {txt}"));
        }

        let rows: Vec<serde_json::Value> = res.json().await.unwrap_or_default();
        Ok(!rows.is_empty())
    }

    async fn get_telegram_inbox_messages(
        &self,
        unread_only: bool,
        limit: usize,
        mark_as_read: bool,
    ) -> Result<Vec<TelegramInboxRow>, String> {
        let mut url = format!(
            "{}/mcp_telegram_inbox?select=*&order=received_at.desc&limit={}",
            self.rest_base, limit
        );
        if unread_only {
            url.push_str("&is_processed=eq.false");
        }

        let res = self
            .auth_headers(self.client.get(&url))
            .send()
            .await
            .map_err(|e| format!("Supabase getTelegramInboxMessages error: {e}"))?;

        if !res.status().is_success() {
            let txt = res.text().await.unwrap_or_default();
            return Err(format!("Supabase getTelegramInboxMessages error: {txt}"));
        }

        let rows: Vec<TelegramInboxRow> = res
            .json()
            .await
            .map_err(|e| format!("Supabase getTelegramInboxMessages parse error: {e}"))?;

        if mark_as_read && !rows.is_empty() {
            let unread_ids: Vec<String> = rows
                .iter()
                .filter(|r| !r.is_processed)
                .map(|r| r.id.to_string())
                .collect();
            if !unread_ids.is_empty() {
                let patch_url = format!(
                    "{}/mcp_telegram_inbox?id=in.({})",
                    self.rest_base,
                    unread_ids.join(",")
                );
                let patch_res = self
                    .auth_headers(self.client.patch(&patch_url))
                    .json(&serde_json::json!({ "is_processed": true }))
                    .send()
                    .await
                    .map_err(|e| format!("Supabase markAsRead error: {e}"))?;
                if !patch_res.status().is_success() {
                    let txt = patch_res.text().await.unwrap_or_default();
                    return Err(format!("Supabase markAsRead error: {txt}"));
                }
            }
        }

        Ok(rows)
    }

    async fn get_next_blueprint_version(&self, owner_id: &str, slug: &str) -> Result<i32, String> {
        let url = format!(
            "{}/mcp_project_blueprints?select=version&owner_id=eq.{}&slug=eq.{}&order=version.desc&limit=1",
            self.rest_base,
            urlencoding::encode(owner_id),
            urlencoding::encode(slug)
        );
        let res = self
            .auth_headers(self.client.get(&url))
            .send()
            .await
            .map_err(|e| format!("Supabase getNextBlueprintVersion error: {e}"))?;

        if !res.status().is_success() {
            let txt = res.text().await.unwrap_or_default();
            return Err(format!("Supabase getNextBlueprintVersion error: {txt}"));
        }

        #[derive(Deserialize)]
        struct VersionRow {
            version: i32,
        }
        let rows: Vec<VersionRow> = res.json().await.unwrap_or_default();
        let latest = rows.first().map(|r| r.version).unwrap_or(0);
        Ok(latest + 1)
    }

    async fn insert_project_blueprint(
        &self,
        owner_id: &str,
        slug: &str,
        version: i32,
        title: &str,
        markdown_content: &str,
    ) -> Result<ProjectBlueprintRow, String> {
        let url = format!("{}/mcp_project_blueprints?select=*", self.rest_base);
        let body = serde_json::json!({
            "owner_id": owner_id,
            "slug": slug,
            "version": version,
            "title": title,
            "markdown_content": markdown_content,
        });

        let res = self
            .auth_headers(self.client.post(&url))
            .header("Prefer", "return=representation")
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Supabase insertProjectBlueprint error: {e}"))?;

        if !res.status().is_success() {
            let txt = res.text().await.unwrap_or_default();
            return Err(format!("Supabase insertProjectBlueprint error: {txt}"));
        }

        let mut rows: Vec<ProjectBlueprintRow> = res
            .json()
            .await
            .map_err(|e| format!("Supabase insertProjectBlueprint parse error: {e}"))?;
        rows.pop()
            .ok_or_else(|| "Supabase insertProjectBlueprint returned empty".to_string())
    }

    async fn list_project_blueprints(
        &self,
        owner_id: &str,
        slug: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ProjectBlueprintSummary>, String> {
        let mut url = format!(
            "{}/mcp_project_blueprints?select=id,slug,version,title,created_at&owner_id=eq.{}&order=created_at.desc&limit={}",
            self.rest_base,
            urlencoding::encode(owner_id),
            limit.clamp(1, 50)
        );
        if let Some(s) = slug.map(str::trim).filter(|s| !s.is_empty()) {
            url.push_str("&slug=eq.");
            url.push_str(&urlencoding::encode(s));
        }

        let res = self
            .auth_headers(self.client.get(&url))
            .send()
            .await
            .map_err(|e| format!("Supabase listProjectBlueprints error: {e}"))?;

        if !res.status().is_success() {
            let txt = res.text().await.unwrap_or_default();
            return Err(format!("Supabase listProjectBlueprints error: {txt}"));
        }

        res.json::<Vec<ProjectBlueprintSummary>>()
            .await
            .map_err(|e| format!("Supabase listProjectBlueprints parse error: {e}"))
    }

    async fn get_project_blueprint(
        &self,
        owner_id: &str,
        slug: &str,
        version: Option<i32>,
    ) -> Result<Option<ProjectBlueprintRow>, String> {
        let mut url = format!(
            "{}/mcp_project_blueprints?select=*&owner_id=eq.{}&slug=eq.{}&order=version.desc&limit=1",
            self.rest_base,
            urlencoding::encode(owner_id),
            urlencoding::encode(slug)
        );
        if let Some(v) = version {
            url.push_str(&format!("&version=eq.{v}"));
        }

        let res = self
            .auth_headers(self.client.get(&url))
            .send()
            .await
            .map_err(|e| format!("Supabase getProjectBlueprint error: {e}"))?;

        if !res.status().is_success() {
            let txt = res.text().await.unwrap_or_default();
            return Err(format!("Supabase getProjectBlueprint error: {txt}"));
        }

        let mut rows: Vec<ProjectBlueprintRow> = res
            .json()
            .await
            .map_err(|e| format!("Supabase getProjectBlueprint parse error: {e}"))?;
        Ok(rows.pop())
    }

    async fn create_personal_token_record(
        &self,
        entry: NewPersonalToken,
    ) -> Result<PersonalTokenRow, String> {
        let url = format!("{}/mcp_personal_tokens?select=*", self.rest_base);
        let body = serde_json::json!({
            "user_email": entry.user_email,
            "label": entry.label,
            "token_hash": entry.token_hash,
            "token_prefix": entry.token_prefix,
        });

        let res = self
            .auth_headers(self.client.post(&url))
            .header("Prefer", "return=representation")
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Supabase createPersonalTokenRecord error: {e}"))?;

        if !res.status().is_success() {
            let txt = res.text().await.unwrap_or_default();
            return Err(format!("Supabase createPersonalTokenRecord error: {txt}"));
        }

        let mut rows: Vec<PersonalTokenRow> = res
            .json()
            .await
            .map_err(|e| format!("Supabase createPersonalTokenRecord parse error: {e}"))?;
        rows.pop()
            .ok_or_else(|| "Supabase createPersonalTokenRecord returned empty".to_string())
    }

    async fn list_personal_tokens(&self, user_email: &str) -> Result<Vec<PersonalTokenRow>, String> {
        let url = format!(
            "{}/mcp_personal_tokens?select=*&user_email=eq.{}&order=created_at.desc&limit=20",
            self.rest_base,
            urlencoding::encode(user_email)
        );
        let res = self
            .auth_headers(self.client.get(&url))
            .send()
            .await
            .map_err(|e| format!("Supabase listPersonalTokens error: {e}"))?;

        if !res.status().is_success() {
            let txt = res.text().await.unwrap_or_default();
            return Err(format!("Supabase listPersonalTokens error: {txt}"));
        }

        res.json::<Vec<PersonalTokenRow>>()
            .await
            .map_err(|e| format!("Supabase listPersonalTokens parse error: {e}"))
    }

    async fn revoke_personal_token(&self, id: i64, user_email: &str) -> Result<bool, String> {
        let url = format!(
            "{}/mcp_personal_tokens?id=eq.{}&user_email=eq.{}&select=token_hash",
            self.rest_base,
            id,
            urlencoding::encode(user_email)
        );
        let res = self
            .auth_headers(self.client.patch(&url))
            .header("Prefer", "return=representation")
            .json(&serde_json::json!({ "is_revoked": true }))
            .send()
            .await
            .map_err(|e| format!("Supabase revokePersonalToken error: {e}"))?;

        if !res.status().is_success() {
            let txt = res.text().await.unwrap_or_default();
            return Err(format!("Supabase revokePersonalToken error: {txt}"));
        }

        #[derive(Deserialize)]
        struct HashRow {
            token_hash: String,
        }
        let rows: Vec<HashRow> = res.json().await.unwrap_or_default();
        if !rows.is_empty() {
            let mut cache = self.revoked_cache.lock().unwrap_or_else(|e| e.into_inner());
            for row in &rows {
                if !row.token_hash.is_empty() {
                    cache.insert(row.token_hash.clone());
                }
            }
            return Ok(true);
        }
        Ok(false)
    }

    async fn is_token_revoked(&self, token_hash: &str) -> bool {
        {
            let cache = self.revoked_cache.lock().unwrap_or_else(|e| e.into_inner());
            if cache.contains(token_hash) {
                return true;
            }
        }

        let url = format!(
            "{}/mcp_personal_tokens?select=is_revoked&token_hash=eq.{}&limit=1",
            self.rest_base,
            urlencoding::encode(token_hash)
        );
        let Ok(res) = self.auth_headers(self.client.get(&url)).send().await else {
            return false;
        };
        if !res.status().is_success() {
            return false;
        }
        #[derive(Deserialize)]
        struct RevRow {
            is_revoked: Option<bool>,
        }
        let rows: Vec<RevRow> = res.json().await.unwrap_or_default();
        let revoked = rows.first().and_then(|r| r.is_revoked).unwrap_or(false);
        if revoked {
            let mut cache = self.revoked_cache.lock().unwrap_or_else(|e| e.into_inner());
            cache.insert(token_hash.to_string());
        }
        revoked
    }

    async fn upsert_user_config(
        &self,
        user_id: &str,
        encrypted_payload: &str,
    ) -> Result<(), String> {
        let url = format!("{}/mcp_user_configs?on_conflict=user_id", self.rest_base);
        let body = serde_json::json!({
            "user_id": user_id,
            "encrypted_payload": encrypted_payload,
            "updated_at": Utc::now().to_rfc3339(),
        });

        let res = self
            .auth_headers(self.client.post(&url))
            .header("Prefer", "resolution=merge-duplicates")
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Supabase upsertUserConfig error: {e}"))?;

        if !res.status().is_success() {
            let txt = res.text().await.unwrap_or_default();
            return Err(format!("Supabase upsertUserConfig error: {txt}"));
        }
        Ok(())
    }

    async fn get_user_config_encrypted(&self, user_id: &str) -> Result<Option<String>, String> {
        let url = format!(
            "{}/mcp_user_configs?select=encrypted_payload&user_id=eq.{}&limit=1",
            self.rest_base,
            urlencoding::encode(user_id)
        );
        let res = self
            .auth_headers(self.client.get(&url))
            .send()
            .await
            .map_err(|e| format!("Supabase getUserConfigEncrypted error: {e}"))?;

        if !res.status().is_success() {
            let txt = res.text().await.unwrap_or_default();
            return Err(format!("Supabase getUserConfigEncrypted error: {txt}"));
        }

        #[derive(Deserialize)]
        struct CfgRow {
            encrypted_payload: Option<String>,
        }
        let rows: Vec<CfgRow> = res
            .json()
            .await
            .map_err(|e| format!("Supabase getUserConfigEncrypted error: {e}"))?;
        Ok(rows.into_iter().next().and_then(|r| r.encrypted_payload))
    }

    async fn delete_user_config(&self, user_id: &str) -> Result<bool, String> {
        let url = format!(
            "{}/mcp_user_configs?user_id=eq.{}&select=id",
            self.rest_base,
            urlencoding::encode(user_id)
        );
        let res = self
            .auth_headers(self.client.delete(&url))
            .header("Prefer", "return=representation")
            .send()
            .await
            .map_err(|e| format!("Supabase deleteUserConfig error: {e}"))?;

        if !res.status().is_success() {
            let txt = res.text().await.unwrap_or_default();
            return Err(format!("Supabase deleteUserConfig error: {txt}"));
        }
        let rows: Vec<serde_json::Value> = res.json().await.unwrap_or_default();
        Ok(!rows.is_empty())
    }

    async fn insert_usage_log(
        &self,
        method: &str,
        auth_mode: &str,
        ip_hash: &str,
        status_code: u16,
    ) -> Result<(), String> {
        let url = format!("{}/mcp_usage_logs", self.rest_base);
        let body = serde_json::json!({
            "method": method,
            "auth_mode": auth_mode,
            "ip_hash": ip_hash,
            "status_code": status_code as i32,
        });

        let res = self
            .auth_headers(self.client.post(&url))
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Supabase insertUsageLog error: {e}"))?;

        if !res.status().is_success() {
            let txt = res.text().await.unwrap_or_default();
            return Err(format!("Supabase insertUsageLog error: {txt}"));
        }
        Ok(())
    }

    async fn get_persistent_usage_stats(&self) -> Result<(u64, u64), String> {
        let url = format!(
            "{}/mcp_usage_logs?select=ip_hash&order=id.desc&limit=5000",
            self.rest_base
        );
        let res = self
            .auth_headers(self.client.get(&url))
            .header("Prefer", "count=exact")
            .send()
            .await
            .map_err(|e| format!("Supabase getPersistentUsageStats error: {e}"))?;

        if !res.status().is_success() {
            let txt = res.text().await.unwrap_or_default();
            return Err(format!("Supabase getPersistentUsageStats error: {txt}"));
        }

        let exact_total = res
            .headers()
            .get("content-range")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split('/').nth(1))
            .and_then(|n| n.parse::<u64>().ok());

        #[derive(Deserialize)]
        struct IpRow {
            ip_hash: String,
        }
        let rows: Vec<IpRow> = res.json().await.unwrap_or_default();
        let total = exact_total.unwrap_or(rows.len() as u64);
        let unique_ips: HashSet<&str> = rows.iter().map(|r| r.ip_hash.as_str()).collect();
        Ok((total, unique_ips.len() as u64))
    }
}
