//! Memories, reminders and the developer integrations (GitHub, Vercel, Trello).

pub mod api;
pub mod catalog;
pub mod connections;
mod defs;
pub mod github;
pub mod memory;
pub mod reminders;
pub mod scheduler;
pub mod trello;
pub mod vercel;

pub use defs::definitions;

use serde_json::Value;

use crate::principal::Principal;
use crate::services::vault::{UserIntegrationConfig, load_vault};
use crate::state::AppState;
use crate::tools::ToolCallResult;
use api::ApiBases;

/// None for names that are not ours. Access rules live in `mcp/server.rs`.
pub async fn call(
    state: &AppState,
    principal: &Principal,
    name: &str,
    args: &Value,
) -> Option<ToolCallResult> {
    call_with(&ApiBases::production(), state, principal, name, args).await
}

#[doc(hidden)]
pub async fn call_with(
    bases: &ApiBases,
    state: &AppState,
    principal: &Principal,
    name: &str,
    args: &Value,
) -> Option<ToolCallResult> {
    let result = match name {
        "save_memory" => memory::save(state, principal, args).await,
        "search_memory" => memory::search(state, principal, args).await,
        "delete_memory" => memory::delete(state, principal, args).await,
        "search_blueprints" => memory::search_blueprints(state, principal, args).await,
        "create_reminder" => reminders::create(state, principal, args).await,
        "list_reminders" => reminders::list(state, principal, args).await,
        "cancel_reminder" => reminders::cancel(state, principal, args).await,
        "github_list_activity" => github::list_activity(bases, state, principal, args).await,
        "github_read_file" => github::read_file(bases, state, principal, args).await,
        "github_create_issue" => github::create_issue(bases, state, principal, args).await,
        "get_deploy_status" => vercel::deploy_status(bases, state, principal, args).await,
        "list_trello_cards" => trello::list_cards(bases, state, principal, args).await,
        "create_trello_card" => trello::create_card(bases, state, principal, args).await,
        _ => return None,
    };
    Some(result.unwrap_or_else(ToolCallResult::error))
}

pub(crate) type ToolResult = Result<ToolCallResult, String>;

pub(crate) fn owner_of(principal: &Principal) -> Result<&str, String> {
    principal
        .owner_id()
        .ok_or_else(|| "Silakan login terlebih dahulu.".to_string())
}

/// The caller's own vault. Never the hub's or the Owner's env credentials.
pub(crate) async fn vault(
    state: &AppState,
    principal: &Principal,
) -> Result<UserIntegrationConfig, String> {
    Ok(load_vault(state.db.as_ref(), principal, &state.env)
        .await?
        .unwrap_or_default())
}

pub(crate) fn text<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    args.get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Trimmed text of at most `max` characters; None when absent or blank.
pub(crate) fn bounded<'a>(
    args: &'a Value,
    name: &str,
    max: usize,
) -> Result<Option<&'a str>, String> {
    match text(args, name) {
        Some(v) if v.chars().count() > max => {
            Err(format!("Validasi gagal: {name} maksimal {max} karakter."))
        }
        other => Ok(other),
    }
}

pub(crate) fn required<'a>(args: &'a Value, name: &str, max: usize) -> Result<&'a str, String> {
    bounded(args, name, max)?.ok_or_else(|| format!("Validasi gagal: {name} wajib diisi."))
}

pub(crate) fn number(args: &Value, name: &str, default: u64, max: u64) -> usize {
    args.get(name)
        .and_then(Value::as_u64)
        .unwrap_or(default)
        .clamp(1, max) as usize
}

pub(crate) fn id_arg(args: &Value) -> Result<i64, String> {
    args.get("id")
        .and_then(Value::as_i64)
        .filter(|id| *id > 0)
        .ok_or_else(|| "Validasi gagal: id wajib berupa angka positif.".to_string())
}

pub(crate) fn clip(value: &str, max: usize) -> String {
    match value.char_indices().nth(max) {
        Some((end, _)) => format!("{}...", &value[..end]),
        None => value.to_string(),
    }
}
