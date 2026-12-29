//! GitHub, Vercel and Trello on the dashboard: save, test and disconnect.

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

use super::ui::{Status, Tile, field, form, secret};
use super::{
    CONFIG_NOTICE_COOKIE, NO_VAULT, SAVED_NOTICE, build_cookie, dashboard_session, icons,
    parse_form_or_json, server_error, unauthorized,
};
use crate::services::vault::{UserIntegrationConfig, load_vault, mask_secret, save_vault};
use crate::state::AppState;
use crate::tools::personal::api::ApiBases;
use crate::tools::personal::connections;

pub(super) fn routes() -> Router<Arc<AppState>> {
    Router::new().route("/dashboard/integrations/{service}/{action}", post(handle))
}

pub(super) fn tiles(cfg: Option<&UserIntegrationConfig>) -> [Tile; 2] {
    let dev = cfg.map(|c| c.developer.clone()).unwrap_or_default();
    let mask = |v: &Option<String>| mask_secret(v.as_deref());
    let (vercel, key, token) = (
        mask(&dev.vercel_token),
        mask(&dev.trello_api_key),
        mask(&dev.trello_token),
    );
    let (vercel_on, trello_on) = (!vercel.is_empty(), !key.is_empty() && !token.is_empty());
    [
        Tile {
            key: "vercel",
            icon: icons::VERCEL,
            title: ("Vercel", "Vercel"),
            about: (
                "Follow the status of your deploys.",
                "Pantau status deploy Anda.",
            ),
            intro: (
                "Create a token in your Vercel account settings. The team ID is only needed for team projects.",
                "Buat token di pengaturan akun Vercel. Team ID hanya perlu untuk proyek tim.",
            ),
            status: Status::from_connected(vercel_on),
            body: form(
                "/dashboard/integrations/vercel/save",
                &(secret(
                    "vercel-token",
                    "vercel_token",
                    ("Token", "Token"),
                    &vercel,
                    "",
                ) + &field(
                    "vercel-team",
                    "vercel_team_id",
                    "text",
                    ("Team ID (optional)", "Team ID (opsional)"),
                    dev.vercel_team_id.as_deref().unwrap_or_default(),
                    "team_...",
                )),
                vercel_on.then_some("/dashboard/integrations/vercel/test"),
                vercel_on.then_some("/dashboard/integrations/vercel/disconnect"),
            ),
        },
        Tile {
            key: "trello",
            icon: icons::TRELLO,
            title: ("Trello", "Trello"),
            about: ("Read and create cards.", "Lihat dan buat kartu."),
            intro: (
                "Create an API key in the Trello Power-Up admin page, then generate a token for your account.",
                "Buat API key di halaman admin Power-Up Trello, lalu buat token untuk akun Anda.",
            ),
            status: Status::from_connected(trello_on),
            body: form(
                "/dashboard/integrations/trello/save",
                &(secret(
                    "trello-key",
                    "trello_api_key",
                    ("API key", "API key"),
                    &key,
                    "",
                ) + &secret(
                    "trello-token",
                    "trello_token",
                    ("Token", "Token"),
                    &token,
                    "",
                )),
                trello_on.then_some("/dashboard/integrations/trello/test"),
                trello_on.then_some("/dashboard/integrations/trello/disconnect"),
            ),
        },
    ]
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
