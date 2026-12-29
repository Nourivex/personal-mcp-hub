//! Dashboard cards for GitHub, Vercel and Trello: save, test and disconnect.

use std::sync::Arc;

use axum::{
    Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::post,
};
use axum_extra::extract::cookie::CookieJar;

use super::{
    CONFIG_NOTICE_COOKIE, NO_VAULT, SAVED_NOTICE, build_cookie, dashboard_session,
    parse_form_or_json, server_error, unauthorized,
};
use crate::oauth::escape_html_attr;
use crate::services::vault::{UserIntegrationConfig, load_vault, mask_secret, save_vault};
use crate::state::AppState;
use crate::tools::personal::api::ApiBases;
use crate::tools::personal::connections;

pub(super) fn routes() -> Router<Arc<AppState>> {
    Router::new().route("/dashboard/integrations/{service}/{action}", post(handle))
}

struct Field {
    name: &'static str,
    label: &'static str,
    secret: bool,
    value: String,
}

fn field(name: &'static str, label: &'static str, secret: bool, value: &Option<String>) -> Field {
    Field {
        name,
        label,
        secret,
        value: value.clone().unwrap_or_default(),
    }
}

fn button(action: &str, en: &str, id: &str, style: &str) -> String {
    format!(
        r#"<button type="submit" formaction="{action}" formnovalidate class="btn btn-sm" style="{style}" data-i18n-en="{en}" data-i18n-id="{id}">{en}</button>"#
    )
}

fn card(
    service: &str,
    title: &str,
    connected: bool,
    help_en: &str,
    help_id: &str,
    fields: &[Field],
) -> String {
    let base = format!("/dashboard/integrations/{service}");
    let (badge, en, id) = if connected {
        ("badge-ok", "Connected", "Terhubung")
    } else {
        ("badge-err", "Not connected", "Belum terhubung")
    };
    let inputs: String = fields
        .iter()
        .map(|f| {
            let id = format!("{service}-{}", f.name);
            let (kind, value, placeholder) = if f.secret && !f.value.is_empty() {
                ("password", String::new(), format!("{} (leave blank to keep)", mask_secret(Some(&f.value))))
            } else if f.secret {
                ("password", String::new(), String::new())
            } else {
                ("text", f.value.clone(), String::new())
            };
            format!(
                r#"<div><label for="{id}" style="display:block;margin-bottom:4px;font-size:12px;color:var(--muted);">{label}</label>
<input id="{id}" name="{name}" class="input-mono" type="{kind}" autocomplete="new-password" data-lpignore="true" data-1p-ignore="true" value="{value}" placeholder="{placeholder}" /></div>"#,
                label = f.label,
                name = f.name,
                value = escape_html_attr(&value),
                placeholder = escape_html_attr(&placeholder),
            )
        })
        .collect();
    let mut buttons = String::new();
    if !fields.is_empty() {
        buttons.push_str(
            r#"<button type="submit" class="btn btn-sm btn-primary" data-i18n-en="Save" data-i18n-id="Simpan">Save</button>"#,
        );
    }
    buttons.push_str(&button(
        &format!("{base}/test"),
        "Test connection",
        "Tes koneksi",
        "",
    ));
    buttons.push_str(&button(
        &format!("{base}/disconnect"),
        "Disconnect",
        "Putuskan",
        "color:var(--err-text);border-color:var(--err-border);background:var(--err-bg);",
    ));
    // The first submit button is Save, so Enter never disconnects.
    format!(
        r#"<section class="card" id="integration-{service}" style="min-width:0;">
<div style="display:flex;justify-content:space-between;align-items:center;gap:8px;flex-wrap:wrap;margin-bottom:8px;">
<h2 style="margin:0;">{title}</h2><span class="badge {badge}" data-i18n-en="{en}" data-i18n-id="{id}">{en}</span></div>
<p style="margin:0 0 12px;color:var(--muted);font-size:12.5px;" data-i18n-en="{help_en}" data-i18n-id="{help_id}">{help_en}</p>
<form method="POST" action="{base}/save" autocomplete="off" style="display:flex;flex-direction:column;gap:10px;margin:0;">
{inputs}<div style="display:flex;gap:8px;flex-wrap:wrap;">{buttons}</div></form></section>"#
    )
}

pub(super) fn cards(cfg: Option<&UserIntegrationConfig>) -> String {
    let cfg = cfg.cloned().unwrap_or_default();
    let dev = &cfg.developer;
    let set = |v: &Option<String>| v.as_deref().is_some_and(|s| !s.is_empty());
    let github = card(
        "github",
        "GitHub",
        set(&cfg.github_token),
        "Uses the GitHub token saved in the vault above. A fine-grained token with read access, plus Issues write to open issues, is enough.",
        "Memakai token GitHub yang disimpan di vault di atas. Token fine-grained dengan akses baca, ditambah Issues write untuk membuat issue, sudah cukup.",
        &[],
    );
    let vercel = card(
        "vercel",
        "Vercel",
        set(&dev.vercel_token),
        "Create a token in Vercel account settings. Team ID is only needed for team projects.",
        "Buat token di pengaturan akun Vercel. Team ID hanya perlu untuk proyek tim.",
        &[
            field("vercel_token", "Vercel Token", true, &dev.vercel_token),
            field(
                "vercel_team_id",
                "Team ID (optional)",
                false,
                &dev.vercel_team_id,
            ),
        ],
    );
    let trello = card(
        "trello",
        "Trello",
        set(&dev.trello_api_key) && set(&dev.trello_token),
        "Create an API key in the Trello Power-Up admin page, then generate a token for your account.",
        "Buat API key di halaman admin Power-Up Trello, lalu buat token untuk akun Anda.",
        &[
            field(
                "trello_api_key",
                "Trello API Key",
                true,
                &dev.trello_api_key,
            ),
            field("trello_token", "Trello Token", true, &dev.trello_token),
        ],
    );
    format!(
        r#"<div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(min(280px,100%),1fr));gap:18px;align-items:start;">{github}{vercel}{trello}</div>"#
    )
}

async fn handle(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    headers: HeaderMap,
    Path((service, action)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    let Some((_, principal)) = dashboard_session(&jar, &state.env) else {
        return unauthorized();
    };
    if principal.vault_id().is_none() {
        return (StatusCode::FORBIDDEN, NO_VAULT).into_response();
    }
    if !["github", "vercel", "trello"].contains(&service.as_str()) {
        return StatusCode::NOT_FOUND.into_response();
    }
    // An unreadable vault is not an empty one: saving over it would destroy secrets.
    let mut cfg = match load_vault(state.db.as_ref(), &principal, &state.env).await {
        Ok(cfg) => cfg.unwrap_or_default(),
        Err(e) => return server_error(format!("Settings not changed: {e}")),
    };
    let notice = match action.as_str() {
        "test" => connections::test(&ApiBases::production(), &state.http, &cfg, &service).await,
        "save" | "disconnect" => {
            let applied = if action == "save" {
                connections::apply(&mut cfg, &service, &parse_form_or_json(&headers, &body))
            } else {
                connections::disconnect(&mut cfg, &service);
                Ok(())
            };
            if let Err(e) = applied {
                e
            } else if let Err(e) = save_vault(state.db.as_ref(), &principal, &cfg, &state.env).await
            {
                return server_error(e);
            } else if action == "save" {
                SAVED_NOTICE.to_string()
            } else {
                "Integration disconnected.".to_string()
            }
        }
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let jar = jar.add(build_cookie(CONFIG_NOTICE_COOKIE, notice, &state.env, 60));
    (jar, Redirect::to("/dashboard")).into_response()
}
