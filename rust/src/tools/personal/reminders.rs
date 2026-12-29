//! Reminder tools and the time rules they share with the scheduler.
//! Stored times are UTC; the local wall time of the first occurrence is kept so
//! that repeats never drift.

use chrono::{DateTime, Duration, LocalResult, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Tz;
use serde_json::{Value, json};

use super::{ToolResult, bounded, id_arg, number, owner_of, required};
use crate::principal::{AccessLevel, Principal};
use crate::services::db::personal::{ReminderDraft, ReminderRow};
use crate::state::AppState;
use crate::tools::ToolCallResult;

pub const MAX_PENDING_REMINDERS: usize = 50;
pub const MAX_HORIZON_DAYS: i64 = 366;
const MAX_MESSAGE_CHARS: usize = 1000;
const DEFAULT_TIMEZONE: &str = "Asia/Jakarta";
/// Clock skew tolerated for "now".
const PAST_GRACE_SECS: i64 = 60;
const LOCAL_FORMAT: &str = "%Y-%m-%dT%H:%M:%S";

fn parse_timezone(name: &str) -> Result<Tz, String> {
    name.parse()
        .map_err(|_| "Validasi gagal: timezone harus nama IANA, misalnya Asia/Jakarta.".to_string())
}

/// A wall time in `tz`. None inside a DST gap; the earlier instant when repeated.
fn resolve_local(tz: Tz, local: NaiveDateTime) -> Option<DateTime<Utc>> {
    match tz.from_local_datetime(&local) {
        LocalResult::Single(t) | LocalResult::Ambiguous(t, _) => Some(t.to_utc()),
        LocalResult::None => None,
    }
}

/// Like `resolve_local`, but a gap moves the occurrence forward instead of losing it.
fn resolve_occurrence(tz: Tz, local: NaiveDateTime) -> Option<DateTime<Utc>> {
    (0..=4).find_map(|hours| resolve_local(tz, local + Duration::hours(hours)))
}

/// RFC 3339 with offset, or `YYYY-MM-DD[T ]HH:MM[:SS]` read in `tz`.
pub fn parse_when(raw: &str, tz: Tz) -> Result<DateTime<Utc>, String> {
    let raw = raw.trim();
    if let Ok(t) = DateTime::parse_from_rfc3339(raw) {
        return Ok(t.to_utc());
    }
    let normalized = raw.replacen(' ', "T", 1);
    let local = NaiveDateTime::parse_from_str(&normalized, LOCAL_FORMAT)
        .or_else(|_| NaiveDateTime::parse_from_str(&normalized, "%Y-%m-%dT%H:%M"))
        .map_err(|_| {
            "Validasi gagal: when harus ISO 8601, misalnya 2030-01-31T09:00:00+07:00 atau 2030-01-31 09:00.".to_string()
        })?;
    resolve_local(tz, local).ok_or_else(|| {
        format!("Validasi gagal: jam {normalized} tidak ada di {tz} karena peralihan DST. Pilih jam lain.")
    })
}

/// First occurrence after `now`, skipping every missed one. None for unknown values.
pub fn next_occurrence(row: &ReminderRow, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let days = match row.repeat_every.as_deref()? {
        "daily" => 1,
        "weekly" => 7,
        _ => return None,
    };
    let tz: Tz = row.timezone.parse().ok()?;
    let anchor = NaiveDateTime::parse_from_str(&row.anchor_local, LOCAL_FORMAT).ok()?;
    let after = now.max(row.due_at);
    let elapsed = after.with_timezone(&tz).date_naive() - anchor.date();
    let mut k = (elapsed.num_days() / days - 1).max(0);
    loop {
        let next = resolve_occurrence(tz, anchor + Duration::days(k * days))?;
        if next > after {
            return Some(next);
        }
        k += 1;
    }
}

pub fn local_time(utc: DateTime<Utc>, timezone: &str) -> String {
    let tz: Tz = timezone.parse().unwrap_or(chrono_tz::Asia::Jakarta);
    utc.with_timezone(&tz)
        .format("%Y-%m-%d %H:%M %:z")
        .to_string()
}

fn view(row: &ReminderRow) -> Value {
    json!({
        "id": row.id, "message": row.message, "status": row.status,
        "due_at_utc": row.due_at.to_rfc3339(),
        "due_local": local_time(row.due_at, &row.timezone),
        "timezone": row.timezone, "repeat": row.repeat_every,
        "attempts": row.attempts, "last_error": row.last_error,
    })
}

pub async fn create(state: &AppState, principal: &Principal, args: &Value) -> ToolResult {
    let owner = owner_of(principal)?;
    // The login whose vault the tools read; the scheduler rebuilds the same principal.
    let login = match principal.level() {
        AccessLevel::Owner => principal.fallback_vault_id(),
        _ => principal.vault_id(),
    }
    .ok_or("Akun ini tidak punya vault.")?;
    let message = required(args, "message", MAX_MESSAGE_CHARS)?;
    let timezone = bounded(args, "timezone", 64)?.unwrap_or(DEFAULT_TIMEZONE);
    let tz = parse_timezone(timezone)?;
    let repeat = match bounded(args, "repeat", 10)? {
        None | Some("none") => None,
        Some(r @ ("daily" | "weekly")) => Some(r.to_string()),
        Some(_) => return Err("Validasi gagal: repeat hanya daily atau weekly.".into()),
    };
    let due_at = parse_when(required(args, "when", 40)?, tz)?;
    let now = Utc::now();
    if due_at < now - Duration::seconds(PAST_GRACE_SECS) {
        return Err(format!(
            "Validasi gagal: waktu sudah lewat ({}). Sekarang {}.",
            local_time(due_at, timezone),
            local_time(now, timezone)
        ));
    }
    if due_at > now + Duration::days(MAX_HORIZON_DAYS) {
        return Err(format!(
            "Validasi gagal: pengingat maksimal {MAX_HORIZON_DAYS} hari ke depan."
        ));
    }
    if state.db.count_pending_reminders(owner).await? >= MAX_PENDING_REMINDERS {
        return Err(format!(
            "Batas {MAX_PENDING_REMINDERS} pengingat aktif tercapai. Batalkan yang tidak perlu."
        ));
    }
    let draft = ReminderDraft {
        login_id: login.to_string(),
        message: message.to_string(),
        timezone: tz.name().to_string(),
        anchor_local: due_at.with_timezone(&tz).format(LOCAL_FORMAT).to_string(),
        repeat_every: repeat,
        due_at,
        next_attempt_at: due_at,
    };
    let row = state.db.insert_reminder(owner, &draft).await?;
    Ok(ToolCallResult::json_pretty(&view(&row)))
}

pub async fn list(state: &AppState, principal: &Principal, args: &Value) -> ToolResult {
    let owner = owner_of(principal)?;
    let include_done = args["include_done"].as_bool().unwrap_or(false);
    let limit = number(args, "limit", 20, 50);
    let rows = state.db.list_reminders(owner, include_done, limit).await?;
    let items: Vec<Value> = rows.iter().map(view).collect();
    Ok(ToolCallResult::json_pretty(
        &json!({ "count": items.len(), "items": items }),
    ))
}

pub async fn cancel(state: &AppState, principal: &Principal, args: &Value) -> ToolResult {
    let owner = owner_of(principal)?;
    let id = id_arg(args)?;
    if !state.db.cancel_reminder(owner, id).await? {
        return Err("Pengingat aktif dengan id itu tidak ditemukan.".into());
    }
    Ok(ToolCallResult::json_pretty(&json!({ "cancelled": id })))
}
