//! In-process delivery of due reminders.
//!
//! Delivery is at least once. Telegram has no idempotency key, so a reminder can
//! arrive twice if the reply to sendMessage is lost, or the process dies (or the
//! database is unreachable) between sending and recording. Claims are atomic and
//! leased, so overlapping processes do not both send, and a crash loses nothing.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::json;
use tokio::sync::watch;
use tokio::time::MissedTickBehavior;

use super::api::{self, ApiBases};
use super::reminders::{local_time, next_occurrence};
use crate::principal::{ADMIN_EMAIL, AccessLevel, OwnerMarker, Principal};
use crate::services::db::personal::{ReminderRow, ReminderUpdate};
use crate::services::telegram_bot::escape_html;
use crate::services::vault::load_vault;
use crate::state::AppState;

const TICK: Duration = Duration::from_secs(60);
/// Far longer than one send, so a lease only expires after a crash.
pub const LEASE_SECS: i64 = 300;
const MAX_PER_TICK: usize = 100;
/// Minutes before retry 1, 2, ...; after the last one the occurrence is given up.
pub const BACKOFF_MINUTES: [i64; 7] = [1, 5, 15, 60, 240, 720, 1440];
/// One log line per this many failing ticks.
const LOG_EVERY: u32 = 60;

enum Failure {
    Retry(String, Option<i64>),
    Permanent(String),
}

/// Runs until `shutdown` changes or its sender is dropped.
pub async fn run(state: Arc<AppState>, mut shutdown: watch::Receiver<bool>) {
    let bases = ApiBases::production();
    let mut ticker = tokio::time::interval(TICK);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut failures: u32 = 0;
    loop {
        tokio::select! {
            _ = shutdown.changed() => return,
            _ = ticker.tick() => {}
        }
        match tick(&bases, &state, Utc::now(), &shutdown).await {
            Ok(_) => failures = 0,
            Err(e) => {
                if failures.is_multiple_of(LOG_EVERY) {
                    tracing::warn!("reminder scheduler: {e} (migrasi 03 sudah dijalankan?)");
                }
                failures = failures.wrapping_add(1);
            }
        }
    }
}

/// Deliver everything due at `now`, one claim at a time. Returns the number handled.
#[doc(hidden)]
pub async fn tick(
    bases: &ApiBases,
    state: &AppState,
    now: DateTime<Utc>,
    shutdown: &watch::Receiver<bool>,
) -> Result<usize, String> {
    let mut handled = 0;
    while handled < MAX_PER_TICK && !*shutdown.borrow() {
        let token = uuid::Uuid::new_v4().to_string();
        let Some(row) = state.db.claim_due_reminder(now, LEASE_SECS, &token).await? else {
            break;
        };
        let update = outcome(&row, deliver(bases, state, &row, now).await, now);
        record(state, &row, &token, &update).await;
        handled += 1;
    }
    Ok(handled)
}

/// Retried briefly: losing this write would send the message again.
async fn record(state: &AppState, row: &ReminderRow, token: &str, update: &ReminderUpdate) {
    for attempt in 1..=3u64 {
        match state
            .db
            .finish_reminder(&row.owner_id, row.id, token, update)
            .await
        {
            Ok(_) => return,
            Err(e) if attempt == 3 => {
                tracing::warn!("reminder {} not recorded: {e}", row.id);
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(500 * attempt)).await,
        }
    }
}

fn outcome(row: &ReminderRow, result: Result<(), Failure>, now: DateTime<Utc>) -> ReminderUpdate {
    let mut update = ReminderUpdate {
        status: "pending".to_string(),
        due_at: row.due_at,
        next_attempt_at: row.next_attempt_at,
        attempts: 0,
        last_error: None,
        last_sent_at: row.last_sent_at,
    };
    // Move a repeating reminder on, collapsing missed occurrences.
    let advance = |update: &mut ReminderUpdate, done: &str| match next_occurrence(row, now) {
        Some(next) => {
            update.due_at = next;
            update.next_attempt_at = next;
        }
        None => update.status = done.to_string(),
    };
    match result {
        Ok(()) => {
            update.last_sent_at = Some(now);
            advance(&mut update, "sent");
        }
        Err(Failure::Permanent(e)) => {
            update.status = "failed".to_string();
            update.attempts = row.attempts + 1;
            update.last_error = Some(e);
        }
        Err(Failure::Retry(e, after_secs)) => {
            update.last_error = Some(e);
            match BACKOFF_MINUTES.get(row.attempts.max(0) as usize) {
                Some(minutes) => {
                    update.attempts = row.attempts + 1;
                    let wait = (minutes * 60).max(after_secs.unwrap_or(0).min(86_400));
                    update.next_attempt_at = now + chrono::Duration::seconds(wait);
                }
                None => advance(&mut update, "failed"),
            }
        }
    }
    update
}

/// Bot token and chat of the reminder's owner, resolved exactly like a tool call.
/// The hub bot is never a fallback.
async fn credentials(state: &AppState, row: &ReminderRow) -> Result<(String, String), Failure> {
    let env = &state.env;
    let is_owner = Principal::resolve(&row.login_id, Some(OwnerMarker::Secret), env);
    let principals = if is_owner.owner_id() == Some(row.owner_id.as_str()) {
        // Before the shared vault exists the row lives under one of the Owner logins.
        std::iter::once(row.login_id.as_str())
            .chain(env.owner_emails.iter().map(String::as_str))
            .chain([ADMIN_EMAIL])
            .map(|login| Principal::resolve(login, Some(OwnerMarker::Secret), env))
            .collect()
    } else {
        let user = Principal::resolve(&row.login_id, None, env);
        if user.level() != AccessLevel::User
            || user.owner_id() != Some(row.owner_id.as_str())
            || user.vault_id().is_none()
        {
            return Err(Failure::Permanent("akun tidak punya vault".into()));
        }
        vec![user]
    };
    for principal in &principals {
        let cfg = load_vault(state.db.as_ref(), principal, env)
            .await
            .map_err(|_| Failure::Retry("vault tidak bisa dibaca".into(), None))?;
        let Some(cfg) = cfg else { continue };
        let set = |v: Option<String>| v.filter(|s| !s.trim().is_empty());
        if let (Some(token), Some(chat)) = (set(cfg.telegram_bot_token), set(cfg.telegram_chat_id))
        {
            return Ok((token, chat));
        }
        break;
    }
    Err(Failure::Retry("Telegram belum terhubung".into(), None))
}

/// A single sendMessage: retrying inside one attempt would multiply duplicates.
async fn deliver(
    bases: &ApiBases,
    state: &AppState,
    row: &ReminderRow,
    now: DateTime<Utc>,
) -> Result<(), Failure> {
    let (token, chat_id) = credentials(state, row).await?;
    // The token is part of the path, so it must not be able to change it.
    if !token
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-'))
    {
        return Err(Failure::Permanent("token bot Telegram tidak valid".into()));
    }
    let late = if now - row.due_at > chrono::Duration::minutes(5) {
        ", terlambat"
    } else {
        ""
    };
    let text = format!(
        "<b>Pengingat</b>\n\n{}\n\n<i>Jadwal: {}{late}</i>",
        escape_html(&row.message),
        escape_html(&local_time(row.due_at, &row.timezone)),
    );
    let req = state
        .http
        .post(format!("{}/bot{token}/sendMessage", bases.telegram))
        .json(&json!({ "chat_id": chat_id, "text": text, "parse_mode": "HTML" }));
    let res = api::send("Telegram", req)
        .await
        .map_err(|e| Failure::Retry(e, None))?;
    let body = res.json();
    let code = res.status.as_u16();
    if res.status.is_success() && body["ok"] == true {
        return Ok(());
    }
    let reason = format!(
        "Telegram HTTP {code}: {}",
        super::clip(body["description"].as_str().unwrap_or(""), 150)
    );
    if matches!(code, 400 | 401 | 403 | 404) {
        Err(Failure::Permanent(reason))
    } else {
        Err(Failure::Retry(
            reason,
            body["parameters"]["retry_after"].as_i64(),
        ))
    }
}
