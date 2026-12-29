use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;

use crate::principal::{AccessLevel, Principal};
use crate::services::telegram_bot::{SendTelegramOptions, escape_html, send_telegram_message};
use crate::services::vault::load_vault;
use crate::state::AppState;
use crate::tools::ToolCallResult;
use crate::tools::telegram::resolve_user_telegram_credentials;

const LOGIN_REQUIRED: &str = "Silakan login terlebih dahulu.";

/// Bot token and chat ID for blueprint notifications. `Ok(None)` means the hub
/// owner's bot from env, which only the Owner may use.
pub async fn blueprint_telegram_target(
    state: &AppState,
    principal: &Principal,
) -> Result<Option<(String, String)>, String> {
    // A read error must not fall through to the hub bot.
    load_vault(state.db.as_ref(), principal, &state.env).await?;
    match resolve_user_telegram_credentials(state, principal).await {
        Ok(creds) => Ok(Some(creds)),
        Err(_) if principal.level() == AccessLevel::Owner => Ok(None),
        Err(e) => Err(e),
    }
}

async fn notify_blueprint(
    state: &AppState,
    principal: &Principal,
    title: &str,
    body_html: &str,
) -> Result<(), String> {
    let target = blueprint_telegram_target(state, principal).await?;
    let (bot_token, chat_id) = match &target {
        Some((token, chat)) => (Some(token.as_str()), Some(chat.as_str())),
        None => (None, None),
    };
    let options = SendTelegramOptions {
        title: Some(title),
        body_html,
        disable_preview: true,
        chat_id,
        bot_token,
    };
    match send_telegram_message(&state.http, &state.env, options).await {
        Ok(_) => Ok(()),
        Err(e) => {
            // Request errors contain the API URL, which embeds the bot token.
            let token = bot_token.unwrap_or(&state.env.telegram_bot_token);
            Err(if token.is_empty() {
                e
            } else {
                e.replace(token, "[token]")
            })
        }
    }
}

pub async fn save_project_blueprint(
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> ToolCallResult {
    let Some(owner_id) = principal.owner_id() else {
        return ToolCallResult::error(LOGIN_REQUIRED);
    };

    static SLUG_RE: OnceLock<Regex> = OnceLock::new();
    let slug_re = SLUG_RE.get_or_init(|| Regex::new(r"^[a-z0-9-]+$").unwrap());

    let slug = args.get("slug").and_then(|v| v.as_str()).unwrap_or("").trim();
    if slug.is_empty() || !slug_re.is_match(slug) {
        return ToolCallResult::error(
            "Validasi gagal: slug hanya boleh huruf kecil, angka, dan tanda hubung",
        );
    }

    let title = args
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if title.is_empty() {
        return ToolCallResult::error("Validasi gagal: title wajib diisi");
    }

    let markdown_content = args
        .get("markdown_content")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if markdown_content.trim().is_empty() {
        return ToolCallResult::error("Validasi gagal: markdown_content wajib diisi");
    }

    let notify_telegram = args
        .get("notify_telegram")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let version = match state.db.get_next_blueprint_version(owner_id, slug).await {
        Ok(v) => v,
        Err(e) => return ToolCallResult::error(e),
    };

    let saved = match state
        .db
        .insert_project_blueprint(owner_id, slug, version, title, markdown_content)
        .await
    {
        Ok(s) => s,
        Err(e) => return ToolCallResult::error(e),
    };

    // The blueprint is already saved: a notification problem is reported, not raised.
    let mut telegram_notified = false;
    let mut telegram_reason = None;
    if notify_telegram {
        let body_html = format!(
            "Slug: <code>{}</code>\nVersi: <b>v{}</b>\nID: <code>{}</code>",
            escape_html(slug),
            version,
            saved.id
        );
        let heading = format!("Blueprint Tersimpan: {title}");
        match notify_blueprint(state, principal, &heading, &body_html).await {
            Ok(()) => telegram_notified = true,
            Err(e) => telegram_reason = Some(e),
        }
    }

    let mut result = serde_json::json!({
        "id": saved.id,
        "slug": saved.slug,
        "version": saved.version,
        "title": saved.title,
        "created_at": saved.created_at,
        "telegram_notified": telegram_notified,
    });
    if let Some(reason) = telegram_reason {
        result["telegram_reason"] = reason.into();
    }
    ToolCallResult::json_pretty(&result)
}

pub async fn list_project_blueprints(
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> ToolCallResult {
    let Some(owner_id) = principal.owner_id() else {
        return ToolCallResult::error(LOGIN_REQUIRED);
    };
    let slug = args
        .get("slug")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(20)
        .clamp(1, 50) as usize;

    match state.db.list_project_blueprints(owner_id, slug, limit).await {
        Ok(items) => ToolCallResult::json_pretty(&serde_json::json!({
            "count": items.len(),
            "items": items,
        })),
        Err(e) => ToolCallResult::error(e),
    }
}

pub async fn read_project_blueprint(
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> ToolCallResult {
    let Some(owner_id) = principal.owner_id() else {
        return ToolCallResult::error(LOGIN_REQUIRED);
    };
    let slug = args.get("slug").and_then(|v| v.as_str()).unwrap_or("").trim();
    if slug.is_empty() {
        return ToolCallResult::error("Validasi gagal: slug wajib diisi.");
    }
    let version = args
        .get("version")
        .and_then(|v| v.as_i64())
        .map(|v| v as i32);

    match state.db.get_project_blueprint(owner_id, slug, version).await {
        Ok(Some(bp)) => ToolCallResult::json_pretty(&serde_json::json!({
            "id": bp.id,
            "slug": bp.slug,
            "version": bp.version,
            "title": bp.title,
            "created_at": bp.created_at,
            "markdown_content": bp.markdown_content,
        })),
        Ok(None) => ToolCallResult::error(format!("Blueprint '{slug}' tidak ditemukan.")),
        Err(e) => ToolCallResult::error(e),
    }
}
