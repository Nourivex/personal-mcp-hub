use std::time::Duration;

use chrono::Utc;
use chrono_tz::Tz;
use serde_json::{Value, json};

use crate::services::telegram_bot::{SendTelegramPhotoOptions, escape_html, send_telegram_photo};
use crate::principal::Principal;
use crate::services::vault::load_vault;
use crate::state::AppState;
use crate::tools::ToolCallResult;

pub async fn convert_currency(state: &AppState, args: &Value) -> ToolCallResult {
    let amount = args.get("amount").and_then(|v| v.as_f64()).unwrap_or(1.0);
    let from = args
        .get("from")
        .and_then(|v| v.as_str())
        .unwrap_or("USD")
        .trim()
        .to_uppercase();
    let to = args
        .get("to")
        .and_then(|v| v.as_str())
        .unwrap_or("IDR")
        .trim()
        .to_uppercase();

    if from.len() != 3 || to.len() != 3 {
        return ToolCallResult::error(
            "Validasi gagal: kode mata uang 'from' dan 'to' harus 3 huruf ISO (misal USD, IDR).",
        );
    }

    let cache_key = format!("fx:{from}");
    let rates_json: Value = if let Some(cached) = state.cache.get(&cache_key) {
        serde_json::from_str(&cached).unwrap_or(Value::Null)
    } else {
        let url = format!("https://open.er-api.com/v6/latest/{}", urlencoding::encode(&from));
        let res = match state.http.get(&url).timeout(Duration::from_secs(10)).send().await {
            Ok(r) => r,
            Err(e) => return ToolCallResult::error(format!("Gagal mengambil kurs: {e}")),
        };
        if !res.status().is_success() {
            return ToolCallResult::error(format!("Currency API HTTP {}", res.status().as_u16()));
        }
        let body: Value = match res.json().await {
            Ok(v) => v,
            Err(e) => return ToolCallResult::error(format!("Gagal parse kurs JSON: {e}")),
        };
        if let Ok(s) = serde_json::to_string(&body) {
            state.cache.set(cache_key, s, Duration::from_secs(900));
        }
        body
    };

    let Some(rate) = rates_json
        .get("rates")
        .and_then(|r| r.get(&to))
        .and_then(|v| v.as_f64())
    else {
        return ToolCallResult::error(format!("Mata uang tujuan '{to}' tidak ditemukan."));
    };

    let converted = (amount * rate * 100.0).round() / 100.0;
    ToolCallResult::json_pretty(&json!({
        "amount": amount,
        "from": from,
        "to": to,
        "rate": rate,
        "converted": converted,
        "updated_utc": rates_json.get("time_last_update_utc"),
    }))
}

pub async fn get_weather_forecast(state: &AppState, args: &Value) -> ToolCallResult {
    let city = args.get("city").and_then(|v| v.as_str()).unwrap_or("").trim();
    if city.is_empty() {
        return ToolCallResult::error("Validasi gagal: parameter 'city' wajib diisi.");
    }

    let cache_key = format!("weather:{}", city.to_lowercase());
    if let Some(cached) = state.cache.get(&cache_key) {
        return ToolCallResult::text(cached);
    }

    let geo_url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=en&format=json",
        urlencoding::encode(city)
    );
    let geo_res = match state.http.get(&geo_url).timeout(Duration::from_secs(10)).send().await {
        Ok(r) => r,
        Err(e) => return ToolCallResult::error(format!("Gagal geocoding kota: {e}")),
    };
    if !geo_res.status().is_success() {
        return ToolCallResult::error(format!(
            "Open-Meteo Geocoding HTTP {}",
            geo_res.status().as_u16()
        ));
    }
    let geo: Value = geo_res.json().await.unwrap_or(Value::Null);
    let Some(loc) = geo.get("results").and_then(|r| r.as_array()).and_then(|a| a.first()) else {
        return ToolCallResult::error(format!("Kota '{city}' tidak ditemukan."));
    };

    let lat = loc.get("latitude").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let lon = loc.get("longitude").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let resolved_name = loc.get("name").and_then(|v| v.as_str()).unwrap_or(city);
    let country = loc.get("country").and_then(|v| v.as_str()).unwrap_or("");

    let fc_url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,relative_humidity_2m,apparent_temperature,wind_speed_10m,weather_code&daily=temperature_2m_max,temperature_2m_min,precipitation_probability_max&forecast_days=3&timezone=auto"
    );

    let mut weather_payload: Option<Value> = None;
    if let Ok(fc_res) = state.http.get(&fc_url).timeout(Duration::from_secs(10)).send().await {
        if fc_res.status().is_success() {
            if let Ok(fc) = fc_res.json::<Value>().await {
                if fc.get("current").is_some() && fc.get("daily").is_some() {
                    weather_payload = Some(json!({
                        "provider": "open-meteo",
                        "location": {
                            "name": resolved_name,
                            "country": country,
                            "latitude": lat,
                            "longitude": lon,
                            "timezone": fc.get("timezone"),
                        },
                        "current": fc.get("current"),
                        "daily_3_days": fc.get("daily"),
                    }));
                }
            }
        }
    }

    // Fallback ke wttr.in jika Open-Meteo rate-limit (429) atau gagal
    if weather_payload.is_none() {
        let wttr_url = format!("https://wttr.in/{}?format=j1", urlencoding::encode(city));
        if let Ok(w_res) = state.http.get(&wttr_url).timeout(Duration::from_secs(10)).send().await {
            if w_res.status().is_success() {
                if let Ok(w) = w_res.json::<Value>().await {
                    let cur = w.get("current_condition").and_then(|c| c.as_array()).and_then(|a| a.first());
                    let days = w.get("weather").and_then(|d| d.as_array()).map(|a| a.iter().take(3).cloned().collect::<Vec<_>>());
                    if cur.is_some() {
                        weather_payload = Some(json!({
                            "provider": "wttr.in",
                            "location": {
                                "name": resolved_name,
                                "country": country,
                                "latitude": lat,
                                "longitude": lon,
                            },
                            "current": cur,
                            "daily_3_days": days,
                        }));
                    }
                }
            }
        }
    }

    let Some(final_val) = weather_payload else {
        return ToolCallResult::error(
            "Gagal mengambil data cuaca dari Open-Meteo dan fallback wttr.in.",
        );
    };

    let output = serde_json::to_string_pretty(&final_val).unwrap_or_else(|_| "{}".to_string());
    state
        .cache
        .set(cache_key, output.clone(), Duration::from_secs(900));
    ToolCallResult::text(output)
}

pub fn extract_youtube_video_id(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.len() == 11
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Some(trimmed.to_string());
    }
    let u = url::Url::parse(trimmed).ok()?;
    let host = u.host_str()?.to_lowercase();
    if host.contains("youtu.be") {
        let seg = u.path_segments()?.next()?.trim();
        if !seg.is_empty() {
            return Some(seg.to_string());
        }
    }
    if host.contains("youtube.com") {
        if let Some((_, v)) = u.query_pairs().find(|(k, _)| k == "v") {
            let id = v.trim();
            if !id.is_empty() {
                return Some(id.to_string());
            }
        }
        let segs: Vec<&str> = u.path_segments()?.collect();
        if segs.len() >= 2 && matches!(segs[0], "shorts" | "embed" | "live") {
            let id = segs[1].trim();
            if !id.is_empty() {
                return Some(id.to_string());
            }
        }
    }
    None
}

pub async fn fetch_youtube_info(state: &AppState, args: &Value) -> ToolCallResult {
    let raw_url = args.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
    let Some(video_id) = extract_youtube_video_id(raw_url) else {
        return ToolCallResult::error(
            "Validasi gagal: berikan URL YouTube atau Video ID (11 karakter) yang valid.",
        );
    };

    let cache_key = format!("yt:{video_id}");
    if let Some(cached) = state.cache.get(&cache_key) {
        return ToolCallResult::text(cached);
    }

    let watch_url = format!("https://www.youtube.com/watch?v={video_id}");
    let oembed_url = format!(
        "https://www.youtube.com/oembed?url={}&format=json",
        urlencoding::encode(&watch_url)
    );
    let res = match state.http.get(&oembed_url).timeout(Duration::from_secs(10)).send().await {
        Ok(r) => r,
        Err(e) => return ToolCallResult::error(format!("Gagal mengambil info YouTube: {e}")),
    };
    if !res.status().is_success() {
        return ToolCallResult::error(format!("YouTube oEmbed HTTP {}", res.status().as_u16()));
    }
    let data: Value = match res.json().await {
        Ok(v) => v,
        Err(e) => return ToolCallResult::error(format!("Gagal parse YouTube JSON: {e}")),
    };

    let output = serde_json::to_string_pretty(&json!({
        "video_id": video_id,
        "watch_url": watch_url,
        "title": data.get("title"),
        "author_name": data.get("author_name"),
        "author_url": data.get("author_url"),
        "thumbnail_url": data.get("thumbnail_url"),
        "provider_name": data.get("provider_name"),
    }))
    .unwrap_or_else(|_| "{}".to_string());

    state
        .cache
        .set(cache_key, output.clone(), Duration::from_secs(900));
    ToolCallResult::text(output)
}

pub fn get_world_time(args: &Value) -> ToolCallResult {
    let tz_name = args
        .get("timezone")
        .and_then(|v| v.as_str())
        .unwrap_or("Asia/Jakarta")
        .trim();

    let Ok(tz) = tz_name.parse::<Tz>() else {
        return ToolCallResult::error(format!(
            "Timezone '{tz_name}' tidak valid. Gunakan format IANA seperti 'Asia/Jakarta', 'UTC', 'Asia/Tokyo', atau 'America/New_York'."
        ));
    };

    let now_utc = Utc::now();
    let local_dt = now_utc.with_timezone(&tz);

    ToolCallResult::json_pretty(&json!({
        "timezone": tz.name(),
        "iso_8601": local_dt.to_rfc3339(),
        "formatted": local_dt.format("%Y-%m-%d %H:%M:%S %Z").to_string(),
        "day_of_week": local_dt.format("%A").to_string(),
        "utc_iso_8601": now_utc.to_rfc3339(),
        "unix_timestamp": now_utc.timestamp(),
    }))
}

pub async fn generate_qr_code(
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> ToolCallResult {
    let data = args.get("data").and_then(|v| v.as_str()).unwrap_or("").trim();
    if data.is_empty() {
        return ToolCallResult::error("Validasi gagal: parameter 'data' wajib diisi.");
    }
    let size = args
        .get("size")
        .and_then(|v| v.as_u64())
        .unwrap_or(256)
        .clamp(64, 1000);
    let send_to_telegram = args
        .get("send_to_telegram")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let qr_url = format!(
        "https://api.qrserver.com/v1/create-qr-code/?size={}x{}&data={}",
        size,
        size,
        urlencoding::encode(data)
    );

    let mut telegram_sent = false;
    let mut telegram_message_id: Option<i64> = None;
    let mut telegram_note: Option<String> = None;

    if send_to_telegram {
        let vault = load_vault(state.db.as_ref(), principal, &state.env).await;
        if !principal.is_authenticated() {
            telegram_note = Some("Login via /mcp/oauth untuk mengirim QR otomatis ke Telegram.".to_string());
        } else if let Ok(cfg) = vault {
            let cfg = cfg.unwrap_or_default();
            if let (Some(bot_token), Some(chat_id)) = (
                cfg.telegram_bot_token.as_deref().filter(|s| !s.is_empty()),
                cfg.telegram_chat_id.as_deref().filter(|s| !s.is_empty()),
            ) {
                let caption = format!(
                    "<b>QR Code ({size}x{size})</b>\nTarget: <code>{}</code>\nLink QR: <a href=\"{}\">Buka Gambar QR</a>",
                    escape_html(data),
                    escape_html(&qr_url)
                );
                // Unduh PNG QR di server lalu upload multipart ke Telegram agar lebih reliable
                let qr_b64 = match state.http.get(&qr_url).timeout(Duration::from_secs(10)).send().await {
                    Ok(r) if r.status().is_success() => r.bytes().await.ok().map(|b| {
                        use base64::{Engine as _, engine::general_purpose::STANDARD};
                        format!("data:image/png;base64,{}", STANDARD.encode(&b))
                    }),
                    _ => None,
                };
                match send_telegram_photo(
                    &state.http,
                    &state.env,
                    SendTelegramPhotoOptions {
                        photo_url: if qr_b64.is_none() { Some(&qr_url) } else { None },
                        base64_data: qr_b64.as_deref(),
                        caption: Some(&caption),
                        disable_notification: false,
                        chat_id: Some(chat_id),
                        bot_token: Some(bot_token),
                    },
                )
                .await
                {
                    Ok(res) => {
                        telegram_sent = true;
                        telegram_message_id = Some(res.message_id);
                    }
                    Err(e) => {
                        let hint = if e.contains("chat not found") {
                            " — Pastikan Anda sudah menekan /start pada bot Telegram Anda dan Chat ID di /dashboard sudah benar."
                        } else {
                            ""
                        };
                        telegram_note = Some(format!("Gagal kirim ke Telegram: {e}{hint}"));
                    }
                }
            } else {
                telegram_note = Some("Telegram Bot Token / Chat ID belum diatur di /dashboard.".to_string());
            }
        } else {
            telegram_note = Some("Konfigurasi tidak bisa dibaca. Coba lagi nanti.".to_string());
        }
    }

    ToolCallResult::json_pretty(&json!({
        "data": data,
        "size": format!("{size}x{size}"),
        "qr_image_url": qr_url,
        "markdown_embed": format!("![QR Code]({qr_url})"),
        "telegram_sent": telegram_sent,
        "telegram_message_id": telegram_message_id,
        "telegram_note": telegram_note,
    }))
}
