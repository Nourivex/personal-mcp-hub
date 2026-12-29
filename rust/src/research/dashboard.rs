//! Zotero card on `/dashboard` and its save, test and disconnect actions.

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
use crate::dashboard::{CONFIG_NOTICE_COOKIE, build_cookie, dashboard_session, parse_form_or_json};
use crate::oauth::escape_html_attr;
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

fn bilingual(tag: &str, attrs: &str, en: &str, id: &str) -> String {
    format!(r#"<{tag} {attrs} data-i18n-en="{en}" data-i18n-id="{id}">{en}</{tag}>"#)
}

pub(crate) fn zotero_card(view: &ZoteroView) -> String {
    let status = if view.connected {
        let (en, id) = if view.can_write {
            ("Read and write", "Baca dan tulis")
        } else {
            ("Read only", "Hanya baca")
        };
        format!(
            r#"<span class="mono" style="color:var(--ok-text);">{} | ID {}</span> {}"#,
            escape_html_attr(&view.key_masked),
            view.user_id,
            bilingual("span", r#"class="badge badge-ok""#, en, id),
        )
    } else {
        bilingual(
            "span",
            r#"style="color:var(--dim);""#,
            "Not connected",
            "Belum terhubung",
        )
    };
    let actions = if view.connected {
        let test = bilingual(
            "button",
            r#"type="submit" class="btn""#,
            "Test Connection",
            "Tes Koneksi",
        );
        let disconnect = bilingual(
            "button",
            r#"type="submit" class="btn" style="color:var(--err-text);border-color:var(--err-border);background:var(--err-bg);""#,
            "Disconnect",
            "Putuskan",
        );
        format!(
            r#"<form method="POST" action="/dashboard/zotero/test" style="margin:0;">{test}</form>
          <form method="POST" action="/dashboard/zotero/disconnect" style="margin:0;">{disconnect}</form>"#
        )
    } else {
        String::new()
    };
    let title = bilingual(
        "h2",
        r#"style="margin:0;""#,
        "Zotero Library",
        "Library Zotero",
    );
    let intro = bilingual(
        "p",
        r#"style="margin:8px 0 12px;color:var(--muted);font-size:12.5px;""#,
        "Create a private key at zotero.org/settings/keys. A read-only key is enough for search and citations. Write access is only needed to add items and notes.",
        "Buat key pribadi di zotero.org/settings/keys. Key baca saja cukup untuk mencari dan sitasi. Izin tulis hanya perlu untuk menambah item dan catatan.",
    );
    let save = bilingual(
        "button",
        r#"type="submit" class="btn btn-primary" style="white-space:nowrap;""#,
        "Save Key",
        "Simpan Key",
    );
    let placeholder = if view.connected {
        "•••••••• (leave blank to keep)"
    } else {
        "Zotero API key"
    };
    format!(
        r#"<section class="card" id="zotero-card">
        <div style="display:flex;justify-content:space-between;align-items:center;flex-wrap:wrap;gap:8px;">
          {title}
          <div style="font-size:12px;">{status}</div>
        </div>
        {intro}
        <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;">
          <form method="POST" action="/dashboard/zotero" autocomplete="off" style="display:flex;gap:8px;flex:1 1 260px;margin:0;">
            <input name="zotero_api_key" aria-label="Zotero API key" class="input-mono" type="password" autocomplete="new-password" data-lpignore="true" data-1p-ignore="true" placeholder="{placeholder}" style="min-width:0;" />
            {save}
          </form>
          {actions}
        </div>
      </section>"#
    )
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
