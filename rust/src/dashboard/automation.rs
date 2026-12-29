//! Dashboard tiles and routes for the n8n API and the AI provider.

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

use super::ui::{Status, Tile, connect_first, field, form, secret, text};
use super::{
    CONFIG_NOTICE_COOKIE, NO_VAULT, build_cookie, dashboard_session, icons, parse_form_or_json,
    server_error, unauthorized,
};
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

pub(super) fn tiles(view: &MaskedUserIntegrationView) -> [Tile; 2] {
    [n8n(view), ai(view)]
}

fn n8n(view: &MaskedUserIntegrationView) -> Tile {
    let auto = &view.automation;
    let has_key = !auto.n8n_api_key_masked.is_empty();
    let has_url = !view.n8n_webhook_base_url.is_empty();
    let url = |id: &str, name: &str| {
        field(
            id,
            name,
            "url",
            ("Instance URL (https)", "URL instance (https)"),
            &view.n8n_webhook_base_url,
            "https://n8n.yourdomain.com",
        )
    };

    let mut api = url("n8n-api-url", "n8n_url")
        + &secret(
            "n8n-api-key",
            "n8n_api_key",
            ("API key", "API key"),
            &auto.n8n_api_key_masked,
            "n8n Settings, n8n API",
        );
    if has_key && !auto.n8n_api_ready {
        api.push_str(&text(
            "p",
            r#"class="warnline""#,
            (
                "The instance URL changed. Enter the API key again.",
                "URL instance berubah. Masukkan ulang API key.",
            ),
        ));
    }

    // Both features share one URL. With an API key it is edited above, next to that key.
    let mut hook = if has_key {
        String::new()
    } else {
        url("n8n-hook-url", "n8n_webhook_base_url")
    };
    hook.push_str(
        &secret(
            "n8n-hook-secret",
            "n8n_webhook_secret",
            ("Webhook secret (optional)", "Secret webhook (opsional)"),
            &view.n8n_webhook_secret_masked,
            "",
        )
        .replace(" required />", " />"),
    );

    Tile {
        key: "n8n",
        icon: icons::N8N,
        title: ("n8n", "n8n"),
        about: (
            "Build and manage your workflows.",
            "Buat dan kelola workflow Anda.",
        ),
        intro: (
            "Your AI client can edit workflows on your own n8n. Changes are saved as drafts until you publish them.",
            "Klien AI bisa mengubah workflow di n8n milik Anda. Perubahan disimpan sebagai draft sampai Anda menerbitkannya.",
        ),
        status: if auto.n8n_api_ready {
            Status::On
        } else if has_key {
            Status::Attention(("Enter the key again", "Isi ulang key"))
        } else if has_url {
            Status::Attention(("Webhook only", "Hanya webhook"))
        } else {
            Status::Off
        },
        body: format!(
            r#"{}<details class="fold">{}{}</details><details class="fold">{}{}</details>"#,
            form(
                "/dashboard/integrations/n8n",
                &api,
                auto.n8n_api_ready
                    .then_some("/dashboard/integrations/n8n/test"),
                has_key.then_some("/dashboard/integrations/n8n/disconnect"),
            ),
            text("summary", "", ("Webhook trigger", "Pemicu webhook")),
            form("/dashboard/config", &hook, None, None),
            text(
                "summary",
                "",
                ("Required API scopes", "Scope API yang diperlukan")
            ),
            text(
                "p",
                r#"class="muted""#,
                (
                    "Workflow: list, read, create, update, activate, deactivate. Execution: list, read, retry.",
                    "Workflow: list, read, create, update, activate, deactivate. Execution: list, read, retry.",
                ),
            ),
        ),
    }
}

fn ai(view: &MaskedUserIntegrationView) -> Tile {
    let auto = &view.automation;
    let connected = !auto.ai_api_key_masked.is_empty();
    let options: String = [
        ("gemini", "Google Gemini"),
        ("openai", "OpenAI"),
        ("custom", "Custom (OpenAI compatible)"),
    ]
    .iter()
    .map(|(value, name)| {
        let selected = if auto.ai_provider == *value {
            " selected"
        } else {
            ""
        };
        format!(r#"<option value="{value}"{selected}>{name}</option>"#)
    })
    .collect();
    let custom_base = if auto.ai_provider == "custom" {
        auto.ai_base_url.as_str()
    } else {
        ""
    };
    let fields = format!(
        r#"<div class="field">{}<select id="ai-provider" name="provider" class="input">{options}</select></div>{}{}{}"#,
        text("label", r#"for="ai-provider""#, ("Provider", "Penyedia")),
        field(
            "ai-base",
            "base_url",
            "url",
            ("Base URL", "Base URL"),
            custom_base,
            "https://api.example.com/v1/",
        ),
        secret(
            "ai-key",
            "api_key",
            ("API key", "API key"),
            &auto.ai_api_key_masked,
            "",
        ),
        field(
            "ai-model",
            "model",
            "text",
            ("Model name", "Nama model"),
            &auto.ai_model,
            "model id",
        ),
    );
    let manual = form(
        "/dashboard/integrations/ai",
        &fields,
        connected.then_some("/dashboard/integrations/ai/test"),
        connected.then_some("/dashboard/integrations/ai/disconnect"),
    );
    let body = if connected {
        manual
    } else {
        connect_first(
            "ai",
            ("Connect with OpenRouter", "Hubungkan dengan OpenRouter"),
            (
                "One account for many models. It starts with a free model, and you can pick another later. Free models may keep what you send.",
                "Satu akun untuk banyak model. Awalnya memakai model gratis dan bisa diganti nanti. Penyedia model gratis bisa menyimpan data yang Anda kirim.",
            ),
            &manual,
        )
    };
    Tile {
        key: "ai",
        icon: icons::AI,
        title: ("AI provider", "Penyedia AI"),
        about: (
            "Gemini, OpenAI or any compatible API.",
            "Gemini, OpenAI, atau API lain yang kompatibel.",
        ),
        intro: (
            "Prompts, page text and images from AI tools are sent to the provider you choose and billed to your key. Changing provider needs the key again.",
            "Prompt, teks halaman, dan gambar dari tool AI dikirim ke penyedia pilihan Anda dan ditagih ke key Anda. Ganti penyedia berarti mengisi key lagi.",
        ),
        status: Status::from_connected(connected),
        body,
    }
}
