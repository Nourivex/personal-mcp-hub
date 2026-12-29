use serde_json::Value;

use crate::principal::Principal;
use crate::services::db::NewSentNewsItem;
use crate::services::telegram_bot::{
    SendTelegramDocumentOptions, SendTelegramOptions, SendTelegramPhotoOptions,
    send_telegram_document, send_telegram_message, send_telegram_photo,
};
use crate::services::vault::get_user_vault_config;
use crate::state::AppState;
use crate::tools::ToolCallResult;

pub(crate) async fn resolve_user_telegram_credentials(
    state: &AppState,
    user_id: Option<&str>,
) -> Result<(String, String), String> {
    let cfg = get_user_vault_config(state.db.as_ref(), user_id, &state.env).await?;
    let bot_token = cfg
        .as_ref()
        .and_then(|c| c.telegram_bot_token.as_ref())
        .filter(|s| !s.is_empty())
        .cloned();
    let chat_id = cfg
        .as_ref()
        .and_then(|c| c.telegram_chat_id.as_ref())
        .filter(|s| !s.is_empty())
        .cloned();

    match (bot_token, chat_id) {
        (Some(t), Some(c)) => Ok((t, c)),
        _ => Err(format!(
            "Konfigurasi Telegram Bot (TELEGRAM_BOT_TOKEN & TELEGRAM_CHAT_ID) belum diisi untuk akun Anda. Silakan lengkapi di {}/dashboard terlebih dahulu.",
            state.env.public_base_url
        )),
    }
}

pub async fn send_telegram_digest(
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> ToolCallResult {
    let user_id = principal.vault_id();
    let Some(owner_id) = principal.owner_id() else {
        return ToolCallResult::error("Silakan login terlebih dahulu.");
    };
    let title = args.get("title").and_then(|v| v.as_str()).unwrap_or("").trim();
    let body_html = args
        .get("body_html")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if title.is_empty() || body_html.is_empty() {
        return ToolCallResult::error("Validasi gagal: title dan body_html wajib diisi.");
    }

    let category = args
        .get("category")
        .and_then(|v| v.as_str())
        .unwrap_or("chat");
    let disable_preview = args
        .get("disable_preview")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let (bot_token, chat_id) = match resolve_user_telegram_credentials(state, user_id).await {
        Ok(c) => c,
        Err(msg) => return ToolCallResult::error(msg),
    };

    let result = match send_telegram_message(
        &state.http,
        &state.env,
        SendTelegramOptions {
            title: Some(title),
            body_html,
            disable_preview,
            chat_id: Some(&chat_id),
            bot_token: Some(&bot_token),
        },
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return ToolCallResult::error(e),
    };

    let mut recorded_news_count = 0usize;
    if let Some(arr) = args.get("news_items").and_then(|v| v.as_array()) {
        let items: Vec<NewSentNewsItem> = arr
            .iter()
            .filter_map(|item| {
                let url = item.get("url").and_then(|v| v.as_str())?.trim().to_string();
                let item_title = item.get("title").and_then(|v| v.as_str())?.trim().to_string();
                if url.is_empty() || item_title.is_empty() {
                    return None;
                }
                Some(NewSentNewsItem {
                    url,
                    title: item_title,
                    category: Some(category.to_string()),
                })
            })
            .collect();
        if !items.is_empty() {
            match state.db.insert_sent_news(owner_id, items).await {
                Ok(n) => recorded_news_count = n,
                Err(e) => return ToolCallResult::error(e),
            }
        }
    }

    ToolCallResult::json_pretty(&serde_json::json!({
        "status": "sent",
        "chunks_sent": result.chunks_sent,
        "message_ids": result.message_ids,
        "recorded_news_count": recorded_news_count,
    }))
}

pub async fn get_telegram_inbox(
    state: &AppState,
    user_id: Option<&str>,
    args: &Value,
) -> ToolCallResult {
    if let Err(msg) = resolve_user_telegram_credentials(state, user_id).await {
        return ToolCallResult::error(msg);
    }

    let unread_only = args
        .get("unread_only")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(10)
        .clamp(1, 50) as usize;
    let mark_as_read = args
        .get("mark_as_read")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    match state
        .db
        .get_telegram_inbox_messages(unread_only, limit, mark_as_read)
        .await
    {
        Ok(messages) => ToolCallResult::json_pretty(&serde_json::json!({
            "count": messages.len(),
            "messages": messages,
        })),
        Err(e) => ToolCallResult::error(e),
    }
}

pub async fn tool_send_telegram_photo(
    state: &AppState,
    user_id: Option<&str>,
    args: &Value,
) -> ToolCallResult {
    let photo_url = args.get("photo_url").and_then(|v| v.as_str());
    let base64_data = args.get("base64_data").and_then(|v| v.as_str());
    if photo_url.is_none() && base64_data.is_none() {
        return ToolCallResult::error(
            "Validasi gagal: salah satu dari photo_url atau base64_data wajib diisi.",
        );
    }

    let caption = args.get("caption").and_then(|v| v.as_str());
    let disable_notification = args
        .get("disable_notification")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let (bot_token, chat_id) = match resolve_user_telegram_credentials(state, user_id).await {
        Ok(c) => c,
        Err(msg) => return ToolCallResult::error(msg),
    };

    match send_telegram_photo(
        &state.http,
        &state.env,
        SendTelegramPhotoOptions {
            photo_url,
            base64_data,
            caption,
            disable_notification,
            chat_id: Some(&chat_id),
            bot_token: Some(&bot_token),
        },
    )
    .await
    {
        Ok(res) => ToolCallResult::json_pretty(&serde_json::json!({
            "status": "sent",
            "message_id": res.message_id,
        })),
        Err(e) => ToolCallResult::error(e),
    }
}

pub async fn tool_send_telegram_document(
    state: &AppState,
    user_id: Option<&str>,
    args: &Value,
) -> ToolCallResult {
    let filename = args
        .get("filename")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let content = args.get("content").and_then(|v| v.as_str());
    let base64_data = args.get("base64_data").and_then(|v| v.as_str());
    if filename.is_empty() {
        return ToolCallResult::error("Validasi gagal: filename wajib diisi.");
    }
    if content.is_none() && base64_data.is_none() {
        return ToolCallResult::error(
            "Validasi gagal: salah satu dari content atau base64_data wajib diisi.",
        );
    }

    let caption = args.get("caption").and_then(|v| v.as_str());
    let (bot_token, chat_id) = match resolve_user_telegram_credentials(state, user_id).await {
        Ok(c) => c,
        Err(msg) => return ToolCallResult::error(msg),
    };

    match send_telegram_document(
        &state.http,
        &state.env,
        SendTelegramDocumentOptions {
            filename,
            content,
            base64_data,
            caption,
            disable_notification: false,
            chat_id: Some(&chat_id),
            bot_token: Some(&bot_token),
        },
    )
    .await
    {
        Ok(res) => ToolCallResult::json_pretty(&serde_json::json!({
            "status": "sent",
            "filename": filename,
            "message_id": res.message_id,
        })),
        Err(e) => ToolCallResult::error(e),
    }
}
