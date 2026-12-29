//! Zotero tile on `/dashboard` and its save, test and disconnect actions.

use std::sync::Arc;

use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::post,
};
use axum_extra::extract::cookie::CookieJar;
use serde::Serialize;

use super::zotero::{ZoteroLink, inspect_key};
use crate::dashboard::icons::ZOTERO;
use crate::dashboard::ui::{Status, Tile, form, get_key, secret, text};
use crate::dashboard::{CONFIG_NOTICE_COOKIE, build_cookie, dashboard_session, parse_form_or_json};
use crate::principal::Principal;
use crate::services::vault::{UserIntegrationConfig, load_vault, mask_secret, save_vault};
use crate::state::AppState;

/// What the dashboard may show: never the key itself.
#[derive(Debug, Clone, Serialize)]
pub struct ZoteroView {
    pub connected: bool,
    pub key_masked: String,
    pub user_id: u64,
    pub can_write: bool,
}

impl ZoteroView {
    pub fn new(link: Option<&ZoteroLink>) -> Self {
        Self {
            connected: link.is_some(),
            key_masked: mask_secret(link.map(|l| l.api_key.as_str())),
            user_id: link.map_or(0, |l| l.user_id),
            can_write: link.is_some_and(|l| l.can_write),
        }
    }
}

pub(crate) fn tile(view: &ZoteroView) -> Tile {
    let on = view.connected;
    let mut body = form(
        "/dashboard/zotero",
        &secret(
            "zotero-key",
            "zotero_api_key",
            ("API key", "API key"),
            &view.key_masked,
            "",
        ),
        on.then_some("/dashboard/zotero/test"),
        on.then_some("/dashboard/zotero/disconnect"),
    );
    if on {
        let access = if view.can_write {
            (
                "This key can read and write.",
                "Key ini bisa membaca dan menulis.",
            )
        } else {
            (
                "This key is read only, so items cannot be added.",
                "Key ini hanya bisa membaca, jadi item tidak bisa ditambahkan.",
            )
        };
        body = text("p", r#"class="dlg-intro""#, access) + &body;
    } else {
        body = get_key(
            "https://www.zotero.org/settings/keys/new?name=Personal%20MCP%20Hub&library_access=1&notes_access=1&write_access=1",
            ("Create a key at Zotero", "Buat key di Zotero"),
        ) + &body;
    }
    Tile {
        key: "zotero",
        icon: ZOTERO,
        title: ("Zotero", "Zotero"),
        about: (
            "Search references and build citations.",
            "Cari referensi dan buat sitasi.",
        ),
        intro: (
            "Create a private key at zotero.org/settings/keys. Write access is only needed to add items and notes.",
            "Buat key pribadi di zotero.org/settings/keys. Izin tulis hanya perlu untuk menambah item dan catatan.",
        ),
        status: Status::from_connected(on),
        body,
    }
}

fn wants_json(headers: &HeaderMap) -> bool {
    headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|a| a.contains("application/json"))
}

/// JSON for scripts, otherwise the dashboard notice box. Failures say "failed".
fn finish(
    state: &AppState,
    jar: CookieJar,
    headers: &HeaderMap,
    outcome: Result<String, String>,
) -> Response {
    if wants_json(headers) {
        let (status, ok, message) = match outcome {
            Ok(m) => (StatusCode::OK, true, m),
            Err(m) => (StatusCode::BAD_REQUEST, false, m),
        };
        return (
            status,
            Json(serde_json::json!({ "ok": ok, "message": message })),
        )
            .into_response();
    }
    let notice = outcome.unwrap_or_else(|e| format!("Zotero failed: {e}"));
    let jar = jar.add(build_cookie(CONFIG_NOTICE_COOKIE, notice, &state.env, 60));
    (jar, Redirect::to("/dashboard")).into_response()
}

/// The signed-in account and its readable vault.
async fn account(
    state: &AppState,
    jar: &CookieJar,
) -> Result<(Principal, UserIntegrationConfig), Response> {
    let error = |status: StatusCode, message: &str| {
        (status, Json(serde_json::json!({ "error": message }))).into_response()
    };
    let Some((_, principal)) = dashboard_session(jar, &state.env) else {
        return Err(error(StatusCode::UNAUTHORIZED, "Unauthorized"));
    };
    if principal.vault_id().is_none() {
        return Err(error(StatusCode::FORBIDDEN, "This account has no vault."));
    }
    // An unreadable vault is not an empty one.
    match load_vault(state.db.as_ref(), &principal, &state.env).await {
        Ok(cfg) => Ok((principal, cfg.unwrap_or_default())),
        Err(e) => Err(error(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("Settings not changed: {e}"),
        )),
    }
}

async fn store(
    state: &AppState,
    principal: &Principal,
    mut cfg: UserIntegrationConfig,
    link: Option<ZoteroLink>,
) -> Result<(), String> {
    cfg.zotero = link;
    save_vault(state.db.as_ref(), principal, &cfg, &state.env).await
}

async fn save(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (principal, cfg) = match account(&state, &jar).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    let input = parse_form_or_json(&headers, &body);
    let key = input.get("zotero_api_key").map(|s| s.trim()).unwrap_or("");
    let outcome = if key.is_empty() {
        Ok("Zotero key unchanged.".to_string())
    } else {
        match inspect_key(&state, key).await {
            Err(e) => Err(format!("{e} The previous key was kept.")),
            Ok(link) => store(&state, &principal, cfg, Some(link))
                .await
                .map(|()| "Zotero connected. Reconnect your MCP client to refresh tools.".into()),
        }
    };
    finish(&state, jar, &headers, outcome)
}

/// Also refreshes the stored user ID and write permission.
async fn test(State(state): State<Arc<AppState>>, jar: CookieJar, headers: HeaderMap) -> Response {
    let (principal, cfg) = match account(&state, &jar).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    let outcome = match cfg.zotero.clone() {
        None => Err("Zotero is not connected.".to_string()),
        Some(old) => match inspect_key(&state, &old.api_key).await {
            Err(e) => Err(e.to_string()),
            Ok(link) => {
                let access = if link.can_write {
                    "read and write"
                } else {
                    "read only"
                };
                let message = format!("Zotero connection OK ({access}).");
                store(&state, &principal, cfg, Some(link))
                    .await
                    .map(|()| message)
            }
        },
    };
    finish(&state, jar, &headers, outcome)
}

async fn disconnect(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    headers: HeaderMap,
) -> Response {
    let (principal, cfg) = match account(&state, &jar).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    let outcome = store(&state, &principal, cfg, None)
        .await
        .map(|()| "Zotero disconnected.".to_string());
    finish(&state, jar, &headers, outcome)
}

pub(crate) fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/dashboard/zotero", post(save))
        .route("/dashboard/zotero/test", post(test))
        .route("/dashboard/zotero/disconnect", post(disconnect))
}
