//! Dashboard cards and routes for the n8n API and the AI provider.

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

use super::{
    CONFIG_NOTICE_COOKIE, NO_VAULT, build_cookie, dashboard_session, parse_form_or_json,
    server_error, unauthorized,
};
use crate::oauth::escape_html_attr;
use crate::principal::Principal;
use crate::services::automation_config::{
    AiForm, N8nForm, apply_ai, apply_n8n, disconnect_ai, disconnect_n8n, test_ai, test_n8n,
};
use crate::services::security::SafeFetcher;
use crate::services::vault::{
    MaskedUserIntegrationView, UserIntegrationConfig, load_vault, save_vault, to_masked_vault_view,
};
use crate::state::AppState;

#[derive(Clone, Copy)]
enum Action {
    Save,
    Test,
    Disconnect,
}

#[derive(Clone, Copy)]
enum Service {
    N8n,
    Ai,
}

pub(super) fn routes() -> Router<Arc<AppState>> {
    let mut router = Router::new();
    for (service, name) in [(Service::N8n, "n8n"), (Service::Ai, "ai")] {
        for (action, suffix) in [
            (Action::Save, ""),
            (Action::Test, "/test"),
            (Action::Disconnect, "/disconnect"),
        ] {
            router = router.route(
                &format!("/dashboard/integrations/{name}{suffix}"),
                post(
                    move |state: State<Arc<AppState>>,
                          jar: CookieJar,
                          headers: HeaderMap,
                          body: Bytes| {
                        handle(service, action, state, jar, headers, body)
                    },
                ),
            );
        }
    }
    router
}

/// Changes the vault and returns the notice to show, or the status and message of a refusal.
async fn apply(
    service: Service,
    action: Action,
    state: &AppState,
    principal: &Principal,
    input: std::collections::HashMap<String, String>,
) -> Result<(String, UserIntegrationConfig), (StatusCode, String)> {
    let internal = |e| (StatusCode::INTERNAL_SERVER_ERROR, e);
    // An unreadable vault is not an empty one: saving over it would destroy secrets.
    let mut cfg = load_vault(state.db.as_ref(), principal, &state.env)
        .await
        .map_err(|e| internal(format!("Settings not saved: {e}")))?
        .unwrap_or_default();
    let field = |name: &str| input.get(name).cloned().unwrap_or_default();
    let notice = match (service, action) {
        (_, Action::Test) => {
            let fetcher = SafeFetcher::public();
            let (label, result) = match service {
                Service::N8n => ("n8n", test_n8n(&fetcher, &cfg).await),
                Service::Ai => ("AI provider", test_ai(&fetcher, &cfg).await),
            };
            let notice = match result {
                Ok(()) => format!("Connection to {label} succeeded."),
                Err(e) => format!("Connection to {label} failed: {e}"),
            };
            return Ok((notice, cfg));
        }
        (Service::N8n, Action::Save) => {
            let form = N8nForm {
                url: field("n8n_url"),
                api_key: field("n8n_api_key"),
            };
            apply_n8n(&mut cfg, &form).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
            "n8n API settings saved."
        }
        (Service::Ai, Action::Save) => {
            let form = AiForm {
                provider: field("provider"),
                base_url: field("base_url"),
                api_key: field("api_key"),
                model: field("model"),
            };
            apply_ai(&mut cfg, &form).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
            "AI provider settings saved."
        }
        (Service::N8n, Action::Disconnect) => {
            disconnect_n8n(&mut cfg);
            "n8n API disconnected."
        }
        (Service::Ai, Action::Disconnect) => {
            disconnect_ai(&mut cfg);
            "AI provider disconnected."
        }
    };
    save_vault(state.db.as_ref(), principal, &cfg, &state.env)
        .await
        .map_err(internal)?;
    Ok((notice.to_string(), cfg))
}

/// Cookie values cannot carry separators or non ASCII text.
fn cookie_safe(notice: &str) -> String {
    notice
        .chars()
        .filter(|c| c.is_ascii() && !c.is_ascii_control() && *c != ';')
        .take(300)
        .collect()
}

async fn handle(
    service: Service,
    action: Action,
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some((_, principal)) = dashboard_session(&jar, &state.env) else {
        return unauthorized();
    };
    if principal.vault_id().is_none() {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": NO_VAULT })),
        )
            .into_response();
    }
    let input = parse_form_or_json(&headers, &body);
    let as_json = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|a| a.contains("application/json"));

    let (status, notice, saved) = match apply(service, action, &state, &principal, input).await {
        Ok((notice, cfg)) => (StatusCode::OK, notice, Some(cfg)),
        Err((status, message)) if status.is_server_error() => return server_error(message),
        Err((status, message)) => (status, format!("Not saved: {message}"), None),
    };
    if as_json {
        let view = saved.as_ref().map(|c| to_masked_vault_view(Some(c)));
        return (
            status,
            Json(serde_json::json!({ "notice": notice, "view": view })),
        )
            .into_response();
    }
    let jar = jar.add(build_cookie(
        CONFIG_NOTICE_COOKIE,
        cookie_safe(&notice),
        &state.env,
        60,
    ));
    (jar, Redirect::to("/dashboard")).into_response()
}

fn saved_badge(masked: &str) -> String {
    if masked.is_empty() {
        r#"<span style="color:var(--dim);" data-i18n-en="Not set" data-i18n-id="Belum diisi">Not set</span>"#.to_string()
    } else {
        format!(
            r#"<span class="mono" style="color:var(--ok-text);">Saved ({})</span>"#,
            escape_html_attr(masked)
        )
    }
}

fn label(target: &str, en: &str, id: &str) -> String {
    format!(
        r#"<label for="{target}" style="display:block;margin-bottom:4px;font-size:12px;color:var(--muted);" data-i18n-en="{en}" data-i18n-id="{id}">{en}</label>"#
    )
}

fn input(id: &str, name: &str, kind: &str, value: &str, placeholder: &str) -> String {
    let autocomplete = if kind == "password" {
        "new-password"
    } else {
        "off"
    };
    format!(
        r#"<input id="{id}" name="{name}" class="input-mono" type="{kind}" autocomplete="{autocomplete}" data-lpignore="true" data-1p-ignore="true" value="{}" placeholder="{placeholder}" />"#,
        escape_html_attr(value)
    )
}

fn buttons(name: &str) -> String {
    format!(
        r#"<div style="display:flex;justify-content:space-between;gap:8px;flex-wrap:wrap;margin-top:14px;padding-top:12px;border-top:1px solid var(--border);">
  <div style="display:flex;gap:8px;flex-wrap:wrap;">
    <button type="submit" form="{name}-form" class="btn btn-primary" data-i18n-en="Save" data-i18n-id="Simpan">Save</button>
    <form method="POST" action="/dashboard/integrations/{name}/test" style="margin:0;"><button type="submit" class="btn" data-i18n-en="Test Connection" data-i18n-id="Tes Koneksi">Test Connection</button></form>
  </div>
  <form method="POST" action="/dashboard/integrations/{name}/disconnect" style="margin:0;"><button type="submit" class="btn" style="color:var(--err-text);border-color:var(--err-border);background:var(--err-bg);" data-i18n-en="Disconnect" data-i18n-id="Putuskan">Disconnect</button></form>
</div>"#
    )
}

fn card(name: &str, title: (&str, &str), badge: &str, intro: (&str, &str), fields: &str) -> String {
    format!(
        r#"<section class="card" data-integration="{name}" style="min-width:0;">
  <div style="display:flex;justify-content:space-between;align-items:center;flex-wrap:wrap;gap:8px;">
    <h2 style="margin:0;" data-i18n-en="{}" data-i18n-id="{}">{}</h2>
    {badge}
  </div>
  <p style="margin:8px 0 14px;color:var(--muted);font-size:12.5px;" data-i18n-en="{}" data-i18n-id="{}">{}</p>
  <form id="{name}-form" method="POST" action="/dashboard/integrations/{name}" autocomplete="off" style="display:flex;flex-direction:column;gap:10px;">{fields}</form>
  {}
</section>"#,
        title.0,
        title.1,
        title.0,
        intro.0,
        intro.1,
        intro.0,
        buttons(name)
    )
}

pub(super) fn cards(view: &MaskedUserIntegrationView) -> String {
    let auto = &view.automation;
    let keep = |masked: &str, empty: &'static str| {
        if masked.is_empty() {
            empty
        } else {
            "•••••••• (leave blank to keep)"
        }
    };

    let mut n8n_fields = format!(
        "<div>{}{}</div><div>{}{}</div>",
        label(
            "n8n-api-url",
            "Instance URL (https)",
            "URL Instance (https)"
        ),
        input(
            "n8n-api-url",
            "n8n_url",
            "url",
            &view.n8n_webhook_base_url,
            "https://n8n.yourdomain.com"
        ),
        label("n8n-api-key", "n8n API Key", "API Key n8n"),
        input(
            "n8n-api-key",
            "n8n_api_key",
            "password",
            "",
            keep(&auto.n8n_api_key_masked, "n8n Settings, API")
        ),
    );
    if !auto.n8n_api_key_masked.is_empty() && !auto.n8n_api_ready {
        n8n_fields.push_str(r#"<p style="margin:0;font-size:12px;color:var(--err-text);" data-i18n-en="The instance URL changed. Enter the API key again." data-i18n-id="URL instance berubah. Masukkan ulang API key.">The instance URL changed. Enter the API key again.</p>"#);
    }

    let options: String = [
        ("gemini", "Google Gemini"),
        ("openai", "OpenAI"),
        ("custom", "Custom (OpenAI compatible)"),
    ]
    .iter()
    .map(|(value, text)| {
        let selected = if auto.ai_provider == *value {
            " selected"
        } else {
            ""
        };
        format!(r#"<option value="{value}"{selected}>{text}</option>"#)
    })
    .collect();
    let custom_base = if auto.ai_provider == "custom" {
        auto.ai_base_url.as_str()
    } else {
        ""
    };
    let ai_fields = format!(
        r#"<div>{}<select id="ai-provider" name="provider" class="input-mono">{options}</select></div><div>{}{}</div><div>{}{}</div><div>{}{}</div>"#,
        label("ai-provider", "Provider", "Penyedia"),
        label(
            "ai-base",
            "Base URL (custom only)",
            "Base URL (khusus custom)"
        ),
        input(
            "ai-base",
            "base_url",
            "url",
            custom_base,
            "https://api.example.com/v1/"
        ),
        label("ai-key", "API Key", "API Key"),
        input(
            "ai-key",
            "api_key",
            "password",
            "",
            keep(&auto.ai_api_key_masked, "API key")
        ),
        label("ai-model", "Model name", "Nama model"),
        input("ai-model", "model", "text", &auto.ai_model, "model id"),
    );

    format!(
        r#"<div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,320px),1fr));gap:18px;align-items:start;">{}{}</div>"#,
        card(
            "n8n",
            ("n8n API", "n8n API"),
            &saved_badge(&auto.n8n_api_key_masked),
            (
                "Let your AI client build and manage workflows on your own n8n. Changes are saved as drafts. Minimum scopes: workflow list, read, create, update, activate, deactivate; execution list, read, retry.",
                "Biarkan klien AI membuat dan mengelola workflow di n8n milik Anda. Perubahan disimpan sebagai draft. Scope minimum: workflow list, read, create, update, activate, deactivate; execution list, read, retry.",
            ),
            &n8n_fields,
        ),
        card(
            "ai",
            ("AI Provider", "Penyedia AI"),
            &saved_badge(&auto.ai_api_key_masked),
            (
                "The content of AI tool requests (prompts, page text, images) is sent to the provider you choose, billed to your own key. Changing provider or base URL needs the key again. Test Connection sends one tiny request.",
                "Isi permintaan tool AI (prompt, teks halaman, gambar) dikirim ke penyedia yang Anda pilih, ditagih ke key Anda. Mengganti penyedia atau base URL mewajibkan key diisi ulang. Tes Koneksi mengirim satu permintaan kecil.",
            ),
            &ai_fields,
        ),
    )
}
