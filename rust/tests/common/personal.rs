//! In-memory PersonalStore with the same owner and lease rules as the SQL.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};

use personal_mcp_hub::services::db::personal::*;

use super::MockDb;

#[derive(Default)]
pub struct PersonalData {
    pub memories: Mutex<Vec<(String, MemoryRow)>>,
    pub reminders: Mutex<Vec<ReminderRow>>,
    pub blueprint_queries: Mutex<Vec<(String, String)>>,
    /// Behaves like a database without migration 03.
    pub missing_tables: AtomicBool,
}

fn row(id: i64, d: &MemoryDraft) -> MemoryRow {
    MemoryRow {
        id,
        memory_key: d.memory_key.clone(),
        title: d.title.clone(),
        content: d.content.clone(),
        tags: d.tags.clone(),
        project: d.project.clone(),
        updated_at: Utc::now().to_rfc3339(),
    }
}

fn taken(rows: &[(String, MemoryRow)], owner: &str, key: &Option<String>, except: i64) -> bool {
    key.is_some()
        && rows
            .iter()
            .any(|(o, r)| o == owner && r.id != except && &r.memory_key == key)
}

#[async_trait]
impl PersonalStore for MockDb {
    async fn count_memories(&self, owner: &str) -> Result<usize, String> {
        let rows = self.personal.memories.lock().unwrap();
        Ok(rows.iter().filter(|(o, _)| o == owner).count())
    }

    async fn get_memory(&self, owner: &str, id: i64) -> Result<Option<MemoryRow>, String> {
        let rows = self.personal.memories.lock().unwrap();
        Ok(rows
            .iter()
            .find(|(o, r)| o == owner && r.id == id)
            .map(|(_, r)| r.clone()))
    }

    async fn get_memory_by_key(&self, owner: &str, key: &str) -> Result<Option<MemoryRow>, String> {
        let rows = self.personal.memories.lock().unwrap();
        Ok(rows
            .iter()
            .find(|(o, r)| o == owner && r.memory_key.as_deref() == Some(key))
            .map(|(_, r)| r.clone()))
    }

    async fn insert_memory(&self, owner: &str, d: &MemoryDraft) -> Result<MemoryRow, String> {
        let id = self.next_id();
        let mut rows = self.personal.memories.lock().unwrap();
        if taken(&rows, owner, &d.memory_key, id) {
            return Err(DUPLICATE_KEY.into());
        }
        rows.push((owner.to_string(), row(id, d)));
        Ok(row(id, d))
    }

    async fn update_memory(
        &self,
        owner: &str,
        id: i64,
        d: &MemoryDraft,
    ) -> Result<Option<MemoryRow>, String> {
        let mut rows = self.personal.memories.lock().unwrap();
        if taken(&rows, owner, &d.memory_key, id) {
            return Err(DUPLICATE_KEY.into());
        }
        let found = rows.iter_mut().find(|(o, r)| o == owner && r.id == id);
        Ok(found.map(|(_, r)| {
            *r = row(id, d);
            r.clone()
        }))
    }

    async fn delete_memory(&self, owner: &str, id: i64) -> Result<bool, String> {
        let mut rows = self.personal.memories.lock().unwrap();
        let before = rows.len();
        rows.retain(|(o, r)| !(o == owner && r.id == id));
        Ok(rows.len() < before)
    }

    async fn search_memories(
        &self,
        owner: &str,
        query: &str,
        project: Option<&str>,
        limit: usize,
    ) -> Result<Vec<MemoryRow>, String> {
        let q = query.to_lowercase();
        let rows = self.personal.memories.lock().unwrap();
        Ok(rows
            .iter()
            .rev()
            .filter(|(o, r)| {
                o == owner
                    && project.is_none_or(|p| r.project.as_deref() == Some(p))
                    && format!("{}\n{}\n{}", r.title, r.content, r.tags.join(" "))
                        .to_lowercase()
                        .contains(&q)
            })
            .take(limit)
            .map(|(_, r)| r.clone())
            .collect())
    }

    async fn search_blueprints(
        &self,
        owner: &str,
        query: &str,
        _limit: usize,
    ) -> Result<Vec<BlueprintHit>, String> {
        self.personal
            .blueprint_queries
            .lock()
            .unwrap()
            .push((owner.to_string(), query.to_string()));
        Ok(Vec::new())
    }

    async fn insert_reminder(&self, owner: &str, d: &ReminderDraft) -> Result<ReminderRow, String> {
        let row = ReminderRow {
            id: self.next_id(),
            owner_id: owner.to_string(),
            login_id: d.login_id.clone(),
            message: d.message.clone(),
            timezone: d.timezone.clone(),
            anchor_local: d.anchor_local.clone(),
            repeat_every: d.repeat_every.clone(),
            due_at: d.due_at,
            next_attempt_at: d.next_attempt_at,
            status: "pending".into(),
            attempts: 0,
            lease_until: None,
            lease_token: None,
            last_error: None,
            last_sent_at: None,
        };
        self.personal.reminders.lock().unwrap().push(row.clone());
        Ok(row)
    }

    async fn list_reminders(
        &self,
        owner: &str,
        include_done: bool,
        limit: usize,
    ) -> Result<Vec<ReminderRow>, String> {
        let rows = self.personal.reminders.lock().unwrap();
        Ok(rows
            .iter()
            .filter(|r| r.owner_id == owner && (include_done || r.status == "pending"))
            .take(limit)
            .cloned()
            .collect())
    }

    async fn count_pending_reminders(&self, owner: &str) -> Result<usize, String> {
        Ok(self.list_reminders(owner, false, usize::MAX).await?.len())
    }

    async fn cancel_reminder(&self, owner: &str, id: i64) -> Result<bool, String> {
        let mut rows = self.personal.reminders.lock().unwrap();
        let found = rows
            .iter_mut()
            .find(|r| r.owner_id == owner && r.id == id && r.status == "pending");
        Ok(found.map(|r| r.status = "cancelled".into()).is_some())
    }

    async fn claim_due_reminder(
        &self,
        now: DateTime<Utc>,
        lease_secs: i64,
        token: &str,
    ) -> Result<Option<ReminderRow>, String> {
        if self.personal.missing_tables.load(Ordering::SeqCst) {
            return Err("Supabase claimReminder error: HTTP 404 (PGRST202)".into());
        }
        let mut rows = self.personal.reminders.lock().unwrap();
        let found = rows.iter_mut().find(|r| {
            r.status == "pending"
                && r.next_attempt_at <= now
                && r.lease_until.is_none_or(|t| t < now)
        });
        Ok(found.map(|r| {
            r.lease_until = Some(now + Duration::seconds(lease_secs));
            r.lease_token = Some(token.to_string());
            r.clone()
        }))
    }

    async fn finish_reminder(
        &self,
        owner: &str,
        id: i64,
        lease_token: &str,
        u: &ReminderUpdate,
    ) -> Result<bool, String> {
        let mut rows = self.personal.reminders.lock().unwrap();
        let found = rows.iter_mut().find(|r| {
            r.owner_id == owner
                && r.id == id
                && r.status == "pending"
                && r.lease_token.as_deref() == Some(lease_token)
        });
        Ok(found
            .map(|r| {
                r.status = u.status.clone();
                r.due_at = u.due_at;
                r.next_attempt_at = u.next_attempt_at;
                r.attempts = u.attempts;
                r.last_error = u.last_error.clone();
                r.last_sent_at = u.last_sent_at;
                r.lease_until = None;
                r.lease_token = None;
            })
            .is_some())
    }
}
