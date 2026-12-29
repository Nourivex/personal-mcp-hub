use std::sync::OnceLock;
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use regex::Regex;
use reqwest::{Client, multipart};
use serde::{Deserialize, Serialize};

use crate::config::EnvConfig;
use crate::services::db::DatabaseBackend;

const TELEGRAM_MAX_LENGTH: usize = 4000;
const TELEGRAM_REQUEST_TIMEOUT_SECS: u64 = 15;
const TELEGRAM_MAX_RETRIES: u32 = 3;
const TELEGRAM_BASE_BACKOFF_MS: u64 = 500;

pub fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn sanitize_telegram_html(input: &str) -> String {
    static RE_BR: OnceLock<Regex> = OnceLock::new();
    static RE_P_CLOSE: OnceLock<Regex> = OnceLock::new();
    static RE_P_OPEN: OnceLock<Regex> = OnceLock::new();
    static RE_ALLOWED: OnceLock<Regex> = OnceLock::new();
    static RE_AMP: OnceLock<Regex> = OnceLock::new();
    static RE_RESTORE: OnceLock<Regex> = OnceLock::new();

    let re_br = RE_BR.get_or_init(|| Regex::new(r"(?i)<br\s*/?>").unwrap());
    let re_p_close = RE_P_CLOSE.get_or_init(|| Regex::new(r"(?i)</p>").unwrap());
    let re_p_open = RE_P_OPEN.get_or_init(|| Regex::new(r"(?i)<p(?:\s[^>]*)?>").unwrap());
    let re_allowed = RE_ALLOWED.get_or_init(|| {
        Regex::new(r#"(?i)<(/?)(b|strong|i|em|u|ins|s|strike|del|code|pre|blockquote|tg-spoiler)>|<code\s+class=["']language-([a-zA-Z0-9_+-]+)["']\s*>|<a\s+href=["'](https?://[^"']+)["']\s*>|</a>"#).unwrap()
    });
    let re_amp = RE_AMP.get_or_init(|| Regex::new(r"&").unwrap());
    let re_restore = RE_RESTORE.get_or_init(|| Regex::new(r"\x00TG_TAG_(\d+)\x00").unwrap());

    let step1 = re_br.replace_all(input, "\n");
    let step2 = re_p_close.replace_all(&step1, "\n");
    let normalized = re_p_open.replace_all(&step2, "");

    let mut placeholders: Vec<String> = Vec::new();
    let protected = re_allowed.replace_all(&normalized, |caps: &regex::Captures| {
        let idx = placeholders.len();
        if let Some(href) = caps.get(4) {
            let safe_href = href.as_str().replace('"', "&quot;");
            placeholders.push(format!(r#"<a href="{safe_href}">"#));
        } else if let Some(lang) = caps.get(3) {
            placeholders.push(format!(r#"<code class="language-{}">"#, lang.as_str()));
        } else if let Some(tag) = caps.get(2) {
            let slash = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            placeholders.push(format!("<{slash}{}>", tag.as_str().to_lowercase()));
        } else {
            placeholders.push("</a>".to_string());
        }
        format!("\x00TG_TAG_{idx}\x00")
    });

    // Escape stray &, <, > while preserving already-valid entities &amp; &lt; &gt; &quot;
    let amp_escaped = re_amp.replace_all(&protected, |caps: &regex::Captures| {
        let start = caps.get(0).unwrap().start();
        let rest = &protected[start..];
        if rest.starts_with("&amp;")
            || rest.starts_with("&lt;")
            || rest.starts_with("&gt;")
            || rest.starts_with("&quot;")
        {
            "&".to_string()
        } else {
            "&amp;".to_string()
        }
    });
    let escaped = amp_escaped.replace('<', "&lt;").replace('>', "&gt;");

    re_restore
        .replace_all(&escaped, |caps: &regex::Captures| {
            let idx: usize = caps[1].parse().unwrap_or(0);
            placeholders.get(idx).cloned().unwrap_or_default()
        })
        .into_owned()
}

pub fn chunk_telegram_message(text: &str, max_length: usize) -> Vec<String> {
    let char_count = text.chars().count();
    if char_count <= max_length {
        return vec![text.to_string()];
    }

    let mut chunks = Vec::new();
    let mut remaining = text;

    while !remaining.is_empty() {
        if remaining.chars().count() <= max_length {
            chunks.push(remaining.to_string());
            break;
        }

        // Find byte offset of the max_length-th char
        let byte_limit = remaining
            .char_indices()
            .nth(max_length)
            .map(|(idx, _)| idx)
            .unwrap_or(remaining.len());

        let slice = &remaining[..byte_limit];
        let split_at = slice
            .rfind('\n')
            .filter(|&i| i > 0)
            .or_else(|| slice.rfind(' ').filter(|&i| i > 0))
            .unwrap_or(byte_limit);

        let chunk = remaining[..split_at].trim_end();
        if !chunk.is_empty() {
            chunks.push(chunk.to_string());
        }
        remaining = remaining[split_at..].trim_start();
    }

    chunks
}

#[derive(Deserialize)]
struct TelegramApiResp<T> {
    ok: bool,
    result: Option<T>,
    description: Option<String>,
}

#[derive(Deserialize)]
pub struct TelegramMessageIdResult {
    pub message_id: i64,
}

async fn call_telegram_api_json<T: for<'de> Deserialize<'de>>(
    client: &Client,
    env: &EnvConfig,
    method: &str,
    body: &serde_json::Value,
    bot_token_override: Option<&str>,
) -> Result<T, String> {
    let token = bot_token_override.unwrap_or(&env.telegram_bot_token);
    let url = format!("https://api.telegram.org/bot{token}/{method}");
    let mut last_err = String::new();

    for attempt in 1..=TELEGRAM_MAX_RETRIES {
        let send_res = client
            .post(&url)
            .timeout(Duration::from_secs(TELEGRAM_REQUEST_TIMEOUT_SECS))
            .json(body)
            .send()
            .await;

        match send_res {
            Ok(resp) => {
                let status = resp.status();
                if !status.is_success() {
                    let err_text = resp.text().await.unwrap_or_default();
                    let code = status.as_u16();
                    let err = format!("Telegram API error ({code}): {err_text}");
                    let retryable = code == 429 || code >= 500;
                    if retryable && attempt < TELEGRAM_MAX_RETRIES {
                        last_err = err;
                        tokio::time::sleep(Duration::from_millis(
                            TELEGRAM_BASE_BACKOFF_MS * 2u64.pow(attempt - 1),
                        ))
                        .await;
                        continue;
                    }
                    return Err(err);
                }

                let data: TelegramApiResp<T> = resp
                    .json()
                    .await
                    .map_err(|e| format!("Telegram response parse error: {}", e.without_url()))?;
                if !data.ok || data.result.is_none() {
                    return Err(format!(
                        "Telegram API returned ok=false: {}",
                        data.description.unwrap_or_else(|| "Unknown error".to_string())
                    ));
                }
                return Ok(data.result.unwrap());
            }
            Err(e) => {
                // The URL embeds the bot token.
                last_err = e.without_url().to_string();
                if attempt >= TELEGRAM_MAX_RETRIES {
                    return Err(last_err);
                }
                tokio::time::sleep(Duration::from_millis(
                    TELEGRAM_BASE_BACKOFF_MS * 2u64.pow(attempt - 1),
                ))
                .await;
            }
        }
    }

    Err(if last_err.is_empty() {
        format!("Telegram API {method} failed after {TELEGRAM_MAX_RETRIES} attempts")
    } else {
        last_err
    })
}

async fn call_telegram_api_multipart<T: for<'de> Deserialize<'de>>(
    client: &Client,
    env: &EnvConfig,
    method: &str,
    build_form: impl Fn() -> Result<multipart::Form, String>,
    bot_token_override: Option<&str>,
) -> Result<T, String> {
    let token = bot_token_override.unwrap_or(&env.telegram_bot_token);
    let url = format!("https://api.telegram.org/bot{token}/{method}");
    let mut last_err = String::new();

    for attempt in 1..=TELEGRAM_MAX_RETRIES {
        let form = build_form()?;
        let send_res = client
            .post(&url)
            .timeout(Duration::from_secs(TELEGRAM_REQUEST_TIMEOUT_SECS))
            .multipart(form)
            .send()
            .await;

        match send_res {
            Ok(resp) => {
                let status = resp.status();
                if !status.is_success() {
                    let err_text = resp.text().await.unwrap_or_default();
                    let code = status.as_u16();
                    let err = format!("Telegram API error ({code}): {err_text}");
                    let retryable = code == 429 || code >= 500;
                    if retryable && attempt < TELEGRAM_MAX_RETRIES {
                        last_err = err;
                        tokio::time::sleep(Duration::from_millis(
                            TELEGRAM_BASE_BACKOFF_MS * 2u64.pow(attempt - 1),
                        ))
                        .await;
                        continue;
                    }
                    return Err(err);
                }

                let data: TelegramApiResp<T> = resp
                    .json()
                    .await
                    .map_err(|e| format!("Telegram response parse error: {}", e.without_url()))?;
                if !data.ok || data.result.is_none() {
                    return Err(format!(
                        "Telegram API returned ok=false: {}",
                        data.description.unwrap_or_else(|| "Unknown error".to_string())
                    ));
                }
                return Ok(data.result.unwrap());
            }
            Err(e) => {
                // The URL embeds the bot token.
                last_err = e.without_url().to_string();
                if attempt >= TELEGRAM_MAX_RETRIES {
                    return Err(last_err);
                }
                tokio::time::sleep(Duration::from_millis(
                    TELEGRAM_BASE_BACKOFF_MS * 2u64.pow(attempt - 1),
                ))
                .await;
            }
        }
    }

    Err(if last_err.is_empty() {
        format!("Telegram API {method} failed after {TELEGRAM_MAX_RETRIES} attempts")
    } else {
        last_err
    })
}

fn decode_base64_input(raw: &str, default_mime: &str) -> Result<(Vec<u8>, String), String> {
    if let Some(rest) = raw.strip_prefix("data:") {
        if let Some((meta, b64)) = rest.split_once(";base64,") {
            let bytes = STANDARD
                .decode(b64.trim())
                .map_err(|e| format!("Invalid base64 data URI: {e}"))?;
            return Ok((bytes, meta.to_string()));
        }
    }
    let bytes = STANDARD
        .decode(raw.trim())
        .map_err(|e| format!("Invalid base64 data: {e}"))?;
    Ok((bytes, default_mime.to_string()))
}

pub struct SendTelegramOptions<'a> {
    pub title: Option<&'a str>,
    pub body_html: &'a str,
    pub disable_preview: bool,
    pub chat_id: Option<&'a str>,
    pub bot_token: Option<&'a str>,
}

pub struct TelegramSendResult {
    pub chunks_sent: usize,
    pub message_ids: Vec<i64>,
}

pub async fn send_telegram_message(
    client: &Client,
    env: &EnvConfig,
    opts: SendTelegramOptions<'_>,
) -> Result<TelegramSendResult, String> {
    let target_chat_id = opts.chat_id.unwrap_or(&env.telegram_allowed_chat_id);
    let sanitized_body = sanitize_telegram_html(opts.body_html);
    let full_message = match opts.title {
        Some(t) if !t.is_empty() => format!("<b>{}</b>\n\n{}", escape_html(t), sanitized_body),
        _ => sanitized_body,
    };

    let chunks = chunk_telegram_message(&full_message, TELEGRAM_MAX_LENGTH);
    let mut message_ids = Vec::with_capacity(chunks.len());

    for chunk in &chunks {
        let body = serde_json::json!({
            "chat_id": target_chat_id,
            "text": chunk,
            "parse_mode": "HTML",
            "disable_web_page_preview": opts.disable_preview,
        });
        let res: TelegramMessageIdResult =
            call_telegram_api_json(client, env, "sendMessage", &body, opts.bot_token).await?;
        message_ids.push(res.message_id);
    }

    Ok(TelegramSendResult {
        chunks_sent: chunks.len(),
        message_ids,
    })
}

pub struct SendTelegramPhotoOptions<'a> {
    pub photo_url: Option<&'a str>,
    pub base64_data: Option<&'a str>,
    pub caption: Option<&'a str>,
    pub disable_notification: bool,
    pub chat_id: Option<&'a str>,
    pub bot_token: Option<&'a str>,
}

pub async fn send_telegram_photo(
    client: &Client,
    env: &EnvConfig,
    opts: SendTelegramPhotoOptions<'_>,
) -> Result<TelegramMessageIdResult, String> {
    if opts.photo_url.is_none() && opts.base64_data.is_none() {
        return Err("Either photoUrl or base64Data must be provided".to_string());
    }

    let target_chat_id = opts.chat_id.unwrap_or(&env.telegram_allowed_chat_id).to_string();
    let sanitized_caption = opts.caption.map(sanitize_telegram_html);

    if let Some(b64) = opts.base64_data {
        let (bytes, mime_type) = decode_base64_input(b64, "image/png")?;
        let ext = mime_type
            .split('/')
            .nth(1)
            .and_then(|s| s.split('+').next())
            .filter(|s| !s.is_empty())
            .unwrap_or("png")
            .to_string();

        return call_telegram_api_multipart(
            client,
            env,
            "sendPhoto",
            || {
                let part = multipart::Part::bytes(bytes.clone())
                    .file_name(format!("image.{ext}"))
                    .mime_str(&mime_type)
                    .map_err(|e| e.to_string())?;
                let mut form = multipart::Form::new()
                    .text("chat_id", target_chat_id.clone())
                    .part("photo", part);
                if let Some(cap) = &sanitized_caption {
                    form = form
                        .text("caption", cap.clone())
                        .text("parse_mode", "HTML");
                }
                if opts.disable_notification {
                    form = form.text("disable_notification", "true");
                }
                Ok(form)
            },
            opts.bot_token,
        )
        .await;
    }

    let mut body = serde_json::json!({
        "chat_id": target_chat_id,
        "photo": opts.photo_url.unwrap_or_default(),
        "disable_notification": opts.disable_notification,
    });
    if let Some(cap) = sanitized_caption {
        body["caption"] = serde_json::Value::String(cap);
        body["parse_mode"] = serde_json::Value::String("HTML".to_string());
    }

    call_telegram_api_json(client, env, "sendPhoto", &body, opts.bot_token).await
}

pub struct SendTelegramDocumentOptions<'a> {
    pub filename: &'a str,
    pub content: Option<&'a str>,
    pub base64_data: Option<&'a str>,
    pub caption: Option<&'a str>,
    pub disable_notification: bool,
    pub chat_id: Option<&'a str>,
    pub bot_token: Option<&'a str>,
}

pub async fn send_telegram_document(
    client: &Client,
    env: &EnvConfig,
    opts: SendTelegramDocumentOptions<'_>,
) -> Result<TelegramMessageIdResult, String> {
    if opts.content.is_none() && opts.base64_data.is_none() {
        return Err("Either content or base64Data must be provided".to_string());
    }

    let target_chat_id = opts.chat_id.unwrap_or(&env.telegram_allowed_chat_id).to_string();
    let sanitized_caption = opts.caption.map(sanitize_telegram_html);

    let (bytes, mime_type) = if let Some(b64) = opts.base64_data {
        decode_base64_input(b64, "application/octet-stream")?
    } else {
        (
            opts.content.unwrap_or_default().as_bytes().to_vec(),
            "text/plain; charset=utf-8".to_string(),
        )
    };
    let filename = opts.filename.to_string();

    call_telegram_api_multipart(
        client,
        env,
        "sendDocument",
        || {
            let part = multipart::Part::bytes(bytes.clone())
                .file_name(filename.clone())
                .mime_str(&mime_type)
                .map_err(|e| e.to_string())?;
            let mut form = multipart::Form::new()
                .text("chat_id", target_chat_id.clone())
                .part("document", part);
            if let Some(cap) = &sanitized_caption {
                form = form
                    .text("caption", cap.clone())
                    .text("parse_mode", "HTML");
            }
            if opts.disable_notification {
                form = form.text("disable_notification", "true");
            }
            Ok(form)
        },
        opts.bot_token,
    )
    .await
}

#[derive(Debug, Deserialize)]
pub struct TelegramUpdatePayload {
    pub update_id: Option<i64>,
    pub message: Option<TelegramIncomingMessage>,
}

#[derive(Debug, Deserialize)]
pub struct TelegramIncomingMessage {
    pub message_id: i64,
    pub chat: TelegramChat,
    pub text: Option<String>,
    pub caption: Option<String>,
    pub reply_to_message: Option<TelegramReplyMessage>,
}

#[derive(Debug, Deserialize)]
pub struct TelegramChat {
    pub id: serde_json::Value,
}

#[derive(Debug, Deserialize)]
pub struct TelegramReplyMessage {
    pub text: Option<String>,
    pub caption: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct WebhookUpdateResult {
    pub accepted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

pub async fn handle_telegram_webhook_update(
    update: TelegramUpdatePayload,
    allowed_chat_id: &str,
    db: &dyn DatabaseBackend,
) -> Result<WebhookUpdateResult, String> {
    let Some(msg) = update.message else {
        return Ok(WebhookUpdateResult {
            accepted: false,
            reason: Some("No message payload in update".to_string()),
        });
    };

    let chat_id = match &msg.chat.id {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        other => other.to_string(),
    };
    if chat_id != allowed_chat_id {
        return Ok(WebhookUpdateResult {
            accepted: false,
            reason: Some("Unauthorized chat_id".to_string()),
        });
    }

    let raw_text = msg
        .text
        .as_deref()
        .or(msg.caption.as_deref())
        .unwrap_or("")
        .trim()
        .to_string();
    if raw_text.is_empty() {
        return Ok(WebhookUpdateResult {
            accepted: false,
            reason: Some("Message has no text or caption".to_string()),
        });
    }

    let reply_text = msg
        .reply_to_message
        .as_ref()
        .and_then(|r| r.text.as_deref().or(r.caption.as_deref()))
        .unwrap_or("")
        .trim();

    let text = if reply_text.is_empty() {
        raw_text
    } else {
        format!("[Reply to: {reply_text}]\n{raw_text}")
    };

    let inserted = db
        .insert_telegram_inbox_message(msg.message_id, &text)
        .await?;

    Ok(WebhookUpdateResult {
        accepted: true,
        reason: Some(if inserted {
            "Stored in inbox".to_string()
        } else {
            "Duplicate message ignored".to_string()
        }),
    })
}
