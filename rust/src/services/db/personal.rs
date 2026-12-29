//! Memories, reminders and blueprint search. The service role bypasses RLS, so
//! every request names its owner. The one exception is claiming a due reminder:
//! the scheduler is global and gets the owner back from the claimed row.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::SupabaseDb;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryRow {
    pub id: i64,
    pub memory_key: Option<String>,
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub project: Option<String>,
    pub updated_at: String,
}

/// The full writable state of a memory.
#[derive(Debug, Clone, Default, Serialize)]
pub struct MemoryDraft {
    pub memory_key: Option<String>,
    pub title: String,
    pub content: String,
    pub tags: Vec<String>,
    pub project: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlueprintHit {
    pub slug: String,
    pub version: i32,
    pub title: String,
    pub snippet: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReminderDraft {
    pub login_id: String,
    pub message: String,
    pub timezone: String,
    pub anchor_local: String,
    pub repeat_every: Option<String>,
    pub due_at: DateTime<Utc>,
    pub next_attempt_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReminderRow {
    pub id: i64,
    pub owner_id: String,
    pub login_id: String,
    pub message: String,
    pub timezone: String,
    pub anchor_local: String,
    pub repeat_every: Option<String>,
    pub due_at: DateTime<Utc>,
    pub next_attempt_at: DateTime<Utc>,
    pub status: String,
    pub attempts: i32,
    pub lease_until: Option<DateTime<Utc>>,
    pub lease_token: Option<String>,
    pub last_error: Option<String>,
    pub last_sent_at: Option<DateTime<Utc>>,
}

/// State after a delivery attempt. Writing it releases the lease.
#[derive(Debug, Clone, Serialize)]
pub struct ReminderUpdate {
    pub status: String,
    pub due_at: DateTime<Utc>,
    pub next_attempt_at: DateTime<Utc>,
    pub attempts: i32,
    pub last_error: Option<String>,
    pub last_sent_at: Option<DateTime<Utc>>,
}

/// Returned by inserts and updates that hit the unique (owner_id, memory_key).
pub const DUPLICATE_KEY: &str = "duplicate_key";

#[async_trait]
pub trait PersonalStore: Send + Sync {
    async fn count_memories(&self, owner_id: &str) -> Result<usize, String>;
    async fn get_memory(&self, owner_id: &str, id: i64) -> Result<Option<MemoryRow>, String>;
    async fn get_memory_by_key(
        &self,
        owner_id: &str,
        key: &str,
    ) -> Result<Option<MemoryRow>, String>;
    async fn insert_memory(&self, owner_id: &str, draft: &MemoryDraft)
    -> Result<MemoryRow, String>;
    async fn update_memory(
        &self,
        owner_id: &str,
        id: i64,
        draft: &MemoryDraft,
    ) -> Result<Option<MemoryRow>, String>;
    async fn delete_memory(&self, owner_id: &str, id: i64) -> Result<bool, String>;
    async fn search_memories(
        &self,
        owner_id: &str,
        query: &str,
        project: Option<&str>,
        limit: usize,
    ) -> Result<Vec<MemoryRow>, String>;
    async fn search_blueprints(
        &self,
        owner_id: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<BlueprintHit>, String>;

    async fn insert_reminder(
        &self,
        owner_id: &str,
        draft: &ReminderDraft,
    ) -> Result<ReminderRow, String>;
    async fn list_reminders(
        &self,
        owner_id: &str,
        include_done: bool,
        limit: usize,
    ) -> Result<Vec<ReminderRow>, String>;
    async fn count_pending_reminders(&self, owner_id: &str) -> Result<usize, String>;
    async fn cancel_reminder(&self, owner_id: &str, id: i64) -> Result<bool, String>;
    async fn claim_due_reminder(
        &self,
        now: DateTime<Utc>,
        lease_secs: i64,
        token: &str,
    ) -> Result<Option<ReminderRow>, String>;
    /// False when the row is no longer this claim's (cancelled or reclaimed).
    async fn finish_reminder(
        &self,
        owner_id: &str,
        id: i64,
        lease_token: &str,
        update: &ReminderUpdate,
    ) -> Result<bool, String>;
}

fn enc(value: &str) -> String {
    urlencoding::encode(value).into_owned()
}

fn with_owner<T: Serialize>(owner_id: &str, draft: &T) -> Value {
    let mut body = serde_json::to_value(draft).unwrap_or_default();
    body["owner_id"] = owner_id.into();
    body
}

impl SupabaseDb {
    /// Errors carry only the status and PostgREST code: the response text can quote rows.
    async fn rows<T: serde::de::DeserializeOwned>(
        &self,
        op: &str,
        req: reqwest::RequestBuilder,
    ) -> Result<Vec<T>, String> {
        let res = self
            .auth_headers(req)
            .timeout(std::time::Duration::from_secs(15))
            .header("Prefer", "return=representation")
            .send()
            .await
            .map_err(|e| format!("Supabase {op} error: {}", e.without_url()))?;
        let status = res.status();
        if !status.is_success() {
            let body: Value = res.json().await.unwrap_or_default();
            let code = body["code"].as_str().unwrap_or("-");
            if code == "23505" {
                return Err(DUPLICATE_KEY.to_string());
            }
            return Err(format!(
                "Supabase {op} error: HTTP {} ({code})",
                status.as_u16()
            ));
        }
        res.json()
            .await
            .map_err(|_| format!("Supabase {op} parse error"))
    }
}

#[async_trait]
impl PersonalStore for SupabaseDb {
    async fn count_memories(&self, owner_id: &str) -> Result<usize, String> {
        let url = format!(
            "{}/mcp_memories?select=id&owner_id=eq.{}&limit=1000",
            self.rest_base,
            enc(owner_id)
        );
        Ok(self
            .rows::<Value>("countMemories", self.client.get(url))
            .await?
            .len())
    }

    async fn get_memory(&self, owner_id: &str, id: i64) -> Result<Option<MemoryRow>, String> {
        let url = format!(
            "{}/mcp_memories?select=*&owner_id=eq.{}&id=eq.{id}&limit=1",
            self.rest_base,
            enc(owner_id)
        );
        Ok(self.rows("getMemory", self.client.get(url)).await?.pop())
    }

    async fn get_memory_by_key(
        &self,
        owner_id: &str,
        key: &str,
    ) -> Result<Option<MemoryRow>, String> {
        let url = format!(
            "{}/mcp_memories?select=*&owner_id=eq.{}&memory_key=eq.{}&limit=1",
            self.rest_base,
            enc(owner_id),
            enc(key)
        );
        Ok(self
            .rows("getMemoryByKey", self.client.get(url))
            .await?
            .pop())
    }

    async fn insert_memory(
        &self,
        owner_id: &str,
        draft: &MemoryDraft,
    ) -> Result<MemoryRow, String> {
        let url = format!("{}/mcp_memories?select=*", self.rest_base);
        let req = self.client.post(url).json(&with_owner(owner_id, draft));
        self.rows("insertMemory", req)
            .await?
            .pop()
            .ok_or_else(|| "Supabase insertMemory returned empty".to_string())
    }

    async fn update_memory(
        &self,
        owner_id: &str,
        id: i64,
        draft: &MemoryDraft,
    ) -> Result<Option<MemoryRow>, String> {
        let url = format!(
            "{}/mcp_memories?select=*&owner_id=eq.{}&id=eq.{id}",
            self.rest_base,
            enc(owner_id)
        );
        let mut body = with_owner(owner_id, draft);
        body["updated_at"] = Utc::now().to_rfc3339().into();
        let req = self.client.patch(url).json(&body);
        Ok(self.rows("updateMemory", req).await?.pop())
    }

    async fn delete_memory(&self, owner_id: &str, id: i64) -> Result<bool, String> {
        let url = format!(
            "{}/mcp_memories?select=id&owner_id=eq.{}&id=eq.{id}",
            self.rest_base,
            enc(owner_id)
        );
        let rows: Vec<Value> = self.rows("deleteMemory", self.client.delete(url)).await?;
        Ok(!rows.is_empty())
    }

    async fn search_memories(
        &self,
        owner_id: &str,
        query: &str,
        project: Option<&str>,
        limit: usize,
    ) -> Result<Vec<MemoryRow>, String> {
        let url = format!("{}/rpc/mcp_search_memories", self.rest_base);
        let body = json!({
            "p_owner": owner_id, "p_query": query, "p_project": project, "p_limit": limit,
        });
        self.rows("searchMemories", self.client.post(url).json(&body))
            .await
    }

    async fn search_blueprints(
        &self,
        owner_id: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<BlueprintHit>, String> {
        let url = format!("{}/rpc/mcp_search_blueprints", self.rest_base);
        let body = json!({ "p_owner": owner_id, "p_query": query, "p_limit": limit });
        self.rows("searchBlueprints", self.client.post(url).json(&body))
            .await
    }

    async fn insert_reminder(
        &self,
        owner_id: &str,
        draft: &ReminderDraft,
    ) -> Result<ReminderRow, String> {
        let url = format!("{}/mcp_reminders?select=*", self.rest_base);
        let req = self.client.post(url).json(&with_owner(owner_id, draft));
        self.rows("insertReminder", req)
            .await?
            .pop()
            .ok_or_else(|| "Supabase insertReminder returned empty".to_string())
    }

    async fn list_reminders(
        &self,
        owner_id: &str,
        include_done: bool,
        limit: usize,
    ) -> Result<Vec<ReminderRow>, String> {
        let mut url = format!(
            "{}/mcp_reminders?select=*&owner_id=eq.{}&limit={limit}",
            self.rest_base,
            enc(owner_id)
        );
        url.push_str(if include_done {
            "&order=id.desc"
        } else {
            "&status=eq.pending&order=due_at.asc"
        });
        self.rows("listReminders", self.client.get(url)).await
    }

    async fn count_pending_reminders(&self, owner_id: &str) -> Result<usize, String> {
        let url = format!(
            "{}/mcp_reminders?select=id&owner_id=eq.{}&status=eq.pending&limit=1000",
            self.rest_base,
            enc(owner_id)
        );
        Ok(self
            .rows::<Value>("countReminders", self.client.get(url))
            .await?
            .len())
    }

    async fn cancel_reminder(&self, owner_id: &str, id: i64) -> Result<bool, String> {
        let url = format!(
            "{}/mcp_reminders?select=id&owner_id=eq.{}&id=eq.{id}&status=eq.pending",
            self.rest_base,
            enc(owner_id)
        );
        let req = self
            .client
            .patch(url)
            .json(&json!({ "status": "cancelled" }));
        let rows: Vec<Value> = self.rows("cancelReminder", req).await?;
        Ok(!rows.is_empty())
    }

    async fn claim_due_reminder(
        &self,
        now: DateTime<Utc>,
        lease_secs: i64,
        token: &str,
    ) -> Result<Option<ReminderRow>, String> {
        let url = format!("{}/rpc/mcp_claim_due_reminder", self.rest_base);
        let body = json!({ "p_now": now, "p_lease_seconds": lease_secs, "p_token": token });
        Ok(self
            .rows("claimReminder", self.client.post(url).json(&body))
            .await?
            .pop())
    }

    async fn finish_reminder(
        &self,
        owner_id: &str,
        id: i64,
        lease_token: &str,
        update: &ReminderUpdate,
    ) -> Result<bool, String> {
        // status=pending: a reminder cancelled while sending stays cancelled.
        let url = format!(
            "{}/mcp_reminders?select=id&owner_id=eq.{}&id=eq.{id}&lease_token=eq.{}&status=eq.pending",
            self.rest_base,
            enc(owner_id),
            enc(lease_token)
        );
        let mut body = serde_json::to_value(update).unwrap_or_default();
        body["lease_until"] = Value::Null;
        body["lease_token"] = Value::Null;
        let rows: Vec<Value> = self
            .rows("finishReminder", self.client.patch(url).json(&body))
            .await?;
        Ok(!rows.is_empty())
    }
}
