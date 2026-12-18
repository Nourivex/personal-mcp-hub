use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;

use crate::services::telegram_bot::{SendTelegramOptions, escape_html, send_telegram_message};
use crate::state::AppState;
use crate::tools::ToolCallResult;

pub async fn save_project_blueprint(state: &AppState, args: &Value) -> ToolCallResult {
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

    let version = match state.db.get_next_blueprint_version(slug).await {
        Ok(v) => v,
        Err(e) => return ToolCallResult::error(e),
    };

    let saved = match state
        .db
        .insert_project_blueprint(slug, version, title, markdown_content)
        .await
    {
        Ok(s) => s,
        Err(e) => return ToolCallResult::error(e),
    };

    let mut telegram_notified = false;
    if notify_telegram {
        let body_html = format!(
            "Slug: <code>{}</code>\nVersi: <b>v{}</b>\nID: <code>{}</code>",
            escape_html(slug),
            version,
            saved.id
        );
        if let Err(e) = send_telegram_message(
            &state.http,
            &state.env,
            SendTelegramOptions {
                title: Some(&format!("Blueprint Tersimpan: {title}")),
                body_html: &body_html,
                disable_preview: true,
                chat_id: None,
                bot_token: None,
            },
        )
        .await
        {
            return ToolCallResult::error(e);
        }
        telegram_notified = true;
    }

    ToolCallResult::json_pretty(&serde_json::json!({
        "id": saved.id,
        "slug": saved.slug,
        "version": saved.version,
        "title": saved.title,
        "created_at": saved.created_at,
        "telegram_notified": telegram_notified,
    }))
}

pub async fn list_project_blueprints(state: &AppState, args: &Value) -> ToolCallResult {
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

    match state.db.list_project_blueprints(slug, limit).await {
        Ok(items) => ToolCallResult::json_pretty(&serde_json::json!({
            "count": items.len(),
            "items": items,
        })),
        Err(e) => ToolCallResult::error(e),
    }
}

pub async fn read_project_blueprint(state: &AppState, args: &Value) -> ToolCallResult {
    let slug = args.get("slug").and_then(|v| v.as_str()).unwrap_or("").trim();
    if slug.is_empty() {
        return ToolCallResult::error("Validasi gagal: slug wajib diisi.");
    }
    let version = args
        .get("version")
        .and_then(|v| v.as_i64())
        .map(|v| v as i32);

    match state.db.get_project_blueprint(slug, version).await {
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
