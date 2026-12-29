//! Zotero Web API v3 client, limited to the user's own library.

use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::time::Instant;

use super::clip;
use crate::state::AppState;

const MAX_RESPONSE: usize = 3 * 1024 * 1024;
/// Pause key for `Backoff`, which concerns the whole hub.
const HUB: u64 = 0;

/// Stored in the encrypted vault. User ID and permission come from Zotero.
#[derive(Clone, Serialize, Deserialize)]
pub struct ZoteroLink {
    pub api_key: String,
    pub user_id: u64,
    pub can_write: bool,
}

impl std::fmt::Debug for ZoteroLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZoteroLink")
            .field("user_id", &self.user_id)
            .field("can_write", &self.can_write)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub enum ZoteroError {
    /// 403: the key is wrong, revoked or lacks permission.
    Denied,
    NotFound,
    /// 412: this write token was already used.
    AlreadySent,
    TooLarge,
    Wait(u64),
    Unavailable,
}

impl ZoteroError {
    pub fn message(&self) -> String {
        match self {
            Self::Denied => "Zotero menolak API key. Periksa izin key atau hubungkan ulang di /dashboard.".into(),
            Self::NotFound => "Data tidak ditemukan di library Zotero Anda.".into(),
            Self::AlreadySent => "Permintaan yang sama sudah dikirim ke Zotero dalam 12 jam terakhir, jadi tidak dibuat ulang. Cek library Anda.".into(),
            Self::TooLarge => "Hasil terlalu besar. Pilih koleksi yang lebih kecil atau item_keys.".into(),
            Self::Wait(secs) => format!("Zotero meminta jeda. Coba lagi dalam {secs} detik."),
            Self::Unavailable => "Zotero tidak bisa dihubungi saat ini. Coba lagi nanti.".into(),
        }
    }
}

pub struct Reply {
    pub body: String,
    pub total: Option<u64>,
}

impl Reply {
    pub fn json(&self) -> Result<Value, ZoteroError> {
        serde_json::from_str(&self.body).map_err(|_| ZoteroError::Unavailable)
    }
}

/// Zotero keys are alphanumeric; anything else never reaches a header.
pub fn valid_api_key(key: &str) -> bool {
    (16..=64).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Item and collection keys go into paths.
pub fn valid_object_key(key: &str) -> bool {
    key.len() == 8
        && key
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

fn paused(state: &AppState, user: u64) -> Option<u64> {
    let mut pauses = state
        .research
        .zotero_pauses
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    pauses.retain(|_, until| *until > now);
    [HUB, user]
        .iter()
        .filter_map(|k| pauses.get(k))
        .max()
        .map(|until| (*until - now).as_secs().max(1))
}

fn pause(state: &AppState, key: u64, secs: u64) {
    let until = Instant::now() + Duration::from_secs(secs.min(3600));
    state
        .research
        .zotero_pauses
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, until);
}

/// One request. `path` is built only from validated parts.
async fn send(
    state: &AppState,
    api_key: &str,
    user: u64,
    path: &str,
    query: &[(&str, String)],
    write: Option<(&str, &Value)>,
) -> Result<Reply, ZoteroError> {
    use ZoteroError::Unavailable;
    let _slot = tokio::time::timeout(
        Duration::from_secs(10),
        state.research.zotero_slots.acquire(),
    )
    .await
    .map_err(|_| Unavailable)?
    .map_err(|_| Unavailable)?;
    if let Some(secs) = paused(state, user) {
        return Err(ZoteroError::Wait(secs));
    }

    let mut url = url::Url::parse(&format!("{}{path}", state.research.zotero_base))
        .map_err(|_| Unavailable)?;
    if !query.is_empty() {
        url.query_pairs_mut()
            .extend_pairs(query.iter().map(|(k, v)| (*k, v.as_str())));
    }
    let mut key = HeaderValue::from_str(api_key).map_err(|_| ZoteroError::Denied)?;
    key.set_sensitive(true);
    let mut headers = HeaderMap::new();
    headers.insert("zotero-api-version", HeaderValue::from_static("3"));
    headers.insert("zotero-api-key", key);

    let client = &state.research.zotero_http;
    let request = match write {
        None => client.get(url),
        Some((token, body)) => client
            .post(url)
            .header("zotero-write-token", token)
            .json(body),
    };
    let mut response = request
        .headers(headers)
        .send()
        .await
        .map_err(|_| Unavailable)?;

    let seconds = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
    };
    let status = response.status().as_u16();
    if let Some(secs) = seconds("backoff") {
        pause(state, HUB, secs);
    }
    let retry = seconds("retry-after");
    let total = seconds("total-results");
    match status {
        200 => {}
        403 => return Err(ZoteroError::Denied),
        404 => return Err(ZoteroError::NotFound),
        412 => return Err(ZoteroError::AlreadySent),
        413 => return Err(ZoteroError::TooLarge),
        429 | 503 => {
            let secs = retry.unwrap_or(30);
            pause(state, user, secs);
            return Err(ZoteroError::Wait(secs));
        }
        _ => return Err(Unavailable),
    }

    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Unavailable)? {
        if body.len() + chunk.len() > MAX_RESPONSE {
            return Err(ZoteroError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Reply {
        body: String::from_utf8_lossy(&body).into_owned(),
        total,
    })
}

/// GET below `/users/<id>`.
pub async fn get(
    state: &AppState,
    link: &ZoteroLink,
    path: &str,
    query: &[(&str, String)],
) -> Result<Reply, ZoteroError> {
    let path = format!("/users/{}{path}", link.user_id);
    send(state, &link.api_key, link.user_id, &path, query, None).await
}

/// Create one item. `Ok` carries its new key.
pub async fn create_item(
    state: &AppState,
    link: &ZoteroLink,
    token: &str,
    item: Value,
) -> Result<String, String> {
    let path = format!("/users/{}/items", link.user_id);
    let body = Value::Array(vec![item]);
    let reply = send(
        state,
        &link.api_key,
        link.user_id,
        &path,
        &[],
        Some((token, &body)),
    )
    .await
    .map_err(|e| e.message())?;
    let data = reply.json().map_err(|e| e.message())?;
    // HTTP 200 still reports failures per item.
    if let Some(failure) = data["failed"].get("0") {
        let reason = failure["message"].as_str().unwrap_or("tanpa keterangan");
        return Err(format!("Zotero menolak item: {}", clip(reason, 200)));
    }
    data["success"]["0"]
        .as_str()
        .or_else(|| data["successful"]["0"]["key"].as_str())
        .or_else(|| data["unchanged"]["0"].as_str())
        .map(str::to_string)
        .ok_or_else(|| "Zotero tidak mengonfirmasi item baru. Cek library Anda.".to_string())
}

/// Ask Zotero who the key belongs to. The key travels only in a header.
pub async fn inspect_key(state: &AppState, api_key: &str) -> Result<ZoteroLink, &'static str> {
    if !valid_api_key(api_key) {
        return Err("The value does not look like a Zotero API key.");
    }
    // Not tied to an account yet, so it uses its own pause slot.
    let reply = send(state, api_key, u64::MAX, "/keys/current", &[], None).await;
    let data = match reply.and_then(|r| r.json()) {
        Ok(data) => data,
        Err(ZoteroError::Denied | ZoteroError::NotFound) => {
            return Err("Zotero rejected this API key.");
        }
        Err(_) => return Err("Zotero could not be reached, try again later."),
    };
    let access = &data["access"]["user"];
    if access["library"] != true {
        return Err("This key has no access to your personal library.");
    }
    let user_id = data["userID"]
        .as_u64()
        .filter(|id| *id > 0 && *id < u64::MAX)
        .ok_or("Zotero did not return a user ID.")?;
    Ok(ZoteroLink {
        api_key: api_key.to_string(),
        user_id,
        can_write: access["write"] == true,
    })
}
