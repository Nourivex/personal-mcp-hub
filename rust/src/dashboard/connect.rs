//! One-click connections: OpenRouter and GitHub (authorization code with PKCE) and
//! Trello (token returned in the URL fragment).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::{
    Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
};
use axum_extra::extract::cookie::CookieJar;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{
    CONFIG_NOTICE_COOKIE, build_cookie, dashboard_session, parse_form_or_json, removal_cookie,
};
use crate::config::EnvConfig;
use crate::oauth::{sign_token, timing_safe_equal_str, verify_signed_token};
use crate::principal::Principal;
use crate::services::automation_config::{AiForm, OPENROUTER_BASE, apply_ai};
use crate::services::security::read_text_limited;
use crate::services::vault::{UserIntegrationConfig, load_vault, save_vault};
use crate::shell;
use crate::state::AppState;
use crate::tools::personal::connections;

const CONNECT_COOKIE: &str = "mcp_connect";
const TOKEN_TYPE: &str = "connect";
const LIFETIME_SECS: i64 = 600;
const BACK: &str = "/dashboard#integrations";
const GITHUB_TOKEN_URL: &str = "https://github.com/login/oauth/access_token";
const OPENROUTER_KEY_URL: &str = "https://openrouter.ai/api/v1/auth/keys";
/// Works without credits, so a new connection can be used right away.
const OPENROUTER_MODEL: &str = "openrouter/free";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Service {
    Ai,
    Github,
    Trello,
}

impl Service {
    fn parse(key: &str) -> Option<Self> {
        match key {
            "ai" => Some(Self::Ai),
            "github" => Some(Self::Github),
            "trello" => Some(Self::Trello),
            _ => None,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Ai => "ai",
            Self::Github => "github",
            Self::Trello => "trello",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Ai => "OpenRouter",
            Self::Github => "GitHub",
            Self::Trello => "Trello",
        }
    }

    /// OpenRouter needs no registration; the others need an app of the hub's operator.
    pub(super) fn available(self, env: &EnvConfig) -> bool {
        match self {
            Self::Ai => true,
            Self::Github => {
                !env.github_oauth_client_id.is_empty() && !env.github_oauth_client_secret.is_empty()
            }
            Self::Trello => !env.trello_api_key.is_empty(),
        }
    }

    fn callback(self, env: &EnvConfig) -> String {
        format!(
            "{}/dashboard/connect/{}/callback",
            env.public_base_url,
            self.key()
        )
    }
}

/// Kept in a signed, HTTP-only cookie while the user is at the other site.
#[derive(Serialize, Deserialize)]
struct Pending {
    typ: String,
    service: String,
    /// The account that started, so another login cannot finish it.
    sub: String,
    state: String,
    verifier: String,
    exp: i64,
}

fn random_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn authorize_url(service: Service, env: &EnvConfig, state: &str, verifier: &str) -> String {
    let callback = service.callback(env);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let return_url = format!("{callback}?state={state}");
    let (base, params): (&str, Vec<(&str, &str)>) = match service {
        // OpenRouter has no state parameter; PKCE alone ties the code to this browser.
        Service::Ai => (
            "https://openrouter.ai/auth",
            vec![
                ("callback_url", &callback),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
                ("key_label", "Personal MCP Hub"),
            ],
        ),
        Service::Github => (
            "https://github.com/login/oauth/authorize",
            vec![
                ("client_id", &env.github_oauth_client_id),
                ("redirect_uri", &callback),
                // OAuth apps have no narrower scope that covers private repositories.
                ("scope", "repo"),
                ("state", state),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
            ],
        ),
        Service::Trello => (
            "https://trello.com/1/authorize",
            vec![
                ("key", &env.trello_api_key),
                ("name", "Personal MCP Hub"),
                ("scope", "read,write"),
                ("expiration", "never"),
                ("response_type", "token"),
                ("callback_method", "fragment"),
                ("return_url", &return_url),
            ],
        ),
    };
    let query = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(params)
        .finish();
    format!("{base}?{query}")
}

async fn start(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    Path(service): Path<String>,
) -> Response {
    let Some((_, principal)) = dashboard_session(&jar, &state.env) else {
        return Redirect::to("/dashboard").into_response();
    };
    let service = Service::parse(&service).filter(|s| s.available(&state.env));
    let (Some(service), Some(sub)) = (service, principal.vault_id()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let pending = Pending {
        typ: TOKEN_TYPE.to_string(),
        service: service.key().to_string(),
        sub: sub.to_string(),
        state: random_token(),
        verifier: random_token(),
        exp: chrono::Utc::now().timestamp() + LIFETIME_SECS,
    };
    let url = authorize_url(service, &state.env, &pending.state, &pending.verifier);
    let signed = sign_token(&pending, &state.env.mcp_secret_token);
    let jar = jar.add(build_cookie(
        CONNECT_COOKIE,
        signed,
        &state.env,
        LIFETIME_SECS,
    ));
    (jar, Redirect::to(&url)).into_response()
}

/// The verifier, when this account started this connection in this browser.
fn verify_pending(
    jar: &CookieJar,
    env: &EnvConfig,
    principal: &Principal,
    service: Service,
    returned_state: Option<&str>,
) -> Result<String, String> {
    let pending: Pending = jar
        .get(CONNECT_COOKIE)
        .and_then(|c| verify_signed_token(c.value(), &env.mcp_secret_token, TOKEN_TYPE))
        .ok_or("the request expired, please try again.")?;
    let same_state = service == Service::Ai
        || returned_state.is_some_and(|s| timing_safe_equal_str(s, &pending.state));
    if pending.service != service.key()
        || principal.vault_id() != Some(pending.sub.as_str())
        || !same_state
    {
        return Err("the request did not match, please try again.".to_string());
    }
    Ok(pending.verifier)
}

/// JSON of a token endpoint. Its errors are never passed on, they may echo the request.
async fn token_response(request: reqwest::RequestBuilder) -> Result<Value, String> {
    let failed = |_| "the service could not be reached.".to_string();
    let resp = request
        .header(header::ACCEPT, "application/json")
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(failed)?;
    if !resp.status().is_success() {
        return Err("the service refused the request.".to_string());
    }
    let body = read_text_limited(resp, 64 * 1024)
        .await
        .map_err(|_| "the answer could not be read.".to_string())?;
    serde_json::from_str(&body).map_err(|_| "the answer could not be read.".to_string())
}

fn text_field(body: &Value, name: &str) -> Result<String, String> {
    body[name]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "the service refused the request.".to_string())
}

pub async fn exchange_github(
    http: &reqwest::Client,
    token_url: &str,
    env: &EnvConfig,
    code: &str,
    verifier: &str,
) -> Result<String, String> {
    let callback = Service::Github.callback(env);
    let body = token_response(http.post(token_url).form(&[
        ("client_id", env.github_oauth_client_id.as_str()),
        ("client_secret", env.github_oauth_client_secret.as_str()),
        ("code", code),
        ("redirect_uri", &callback),
        ("code_verifier", verifier),
    ]))
    .await?;
    if !body["expires_in"].is_null() {
        // Saving it would look connected and stop working within hours.
        return Err("the GitHub app issues expiring tokens, turn that off in its settings.".into());
    }
    text_field(&body, "access_token")
}

pub async fn exchange_openrouter(
    http: &reqwest::Client,
    key_url: &str,
    code: &str,
    verifier: &str,
) -> Result<String, String> {
    let body = token_response(http.post(key_url).json(&json!({
        "code": code,
        "code_verifier": verifier,
        "code_challenge_method": "S256",
    })))
    .await?;
    text_field(&body, "key")
}

pub fn save_openrouter(cfg: &mut UserIntegrationConfig, key: &str) -> Result<(), String> {
    apply_ai(
        cfg,
        &AiForm {
            provider: "custom".to_string(),
            base_url: OPENROUTER_BASE.to_string(),
            api_key: key.to_string(),
            model: OPENROUTER_MODEL.to_string(),
        },
    )
}

/// `params` holds what the service sent back: `code` or, for Trello, `token`.
async fn finish(
    state: &AppState,
    jar: &CookieJar,
    principal: &Principal,
    service: Service,
    params: &HashMap<String, String>,
) -> Result<(), String> {
    let env = &state.env;
    let get = |name: &str| {
        params
            .get(name)
            .map(String::as_str)
            .filter(|s| !s.is_empty())
    };
    let verifier = verify_pending(jar, env, principal, service, get("state"))?;
    let field = if service == Service::Trello {
        "token"
    } else {
        "code"
    };
    let granted = get(field).ok_or("access was not granted.")?;

    let secret = match service {
        Service::Ai => {
            exchange_openrouter(&state.http, OPENROUTER_KEY_URL, granted, &verifier).await?
        }
        Service::Github => {
            exchange_github(&state.http, GITHUB_TOKEN_URL, env, granted, &verifier).await?
        }
        Service::Trello => granted.to_string(),
    };
    // Read after the exchange, so a change made meanwhile is kept. An unreadable
    // vault is not an empty one.
    let mut cfg = load_vault(state.db.as_ref(), principal, env)
        .await?
        .unwrap_or_default();
    match service {
        Service::Ai => save_openrouter(&mut cfg, &secret)?,
        Service::Github => cfg.github_token = Some(secret),
        Service::Trello => connections::apply(
            &mut cfg,
            "trello",
            &HashMap::from([
                ("trello_api_key".to_string(), env.trello_api_key.clone()),
                ("trello_token".to_string(), secret),
            ]),
        )?,
    }
    save_vault(state.db.as_ref(), principal, &cfg, env).await
}

async fn complete(
    state: &AppState,
    jar: CookieJar,
    service: &str,
    params: &HashMap<String, String>,
) -> Response {
    let Some((_, principal)) = dashboard_session(&jar, &state.env) else {
        return Redirect::to("/dashboard").into_response();
    };
    let Some(service) = Service::parse(service).filter(|s| s.available(&state.env)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let notice = match finish(state, &jar, &principal, service, params).await {
        Ok(()) => format!("{} connected.", service.name()),
        Err(e) => format!("{} was not connected: {e}", service.name()),
    };
    // Cookies take ASCII without separators only.
    let notice: String = notice
        .chars()
        .filter(|c| c.is_ascii() && !c.is_ascii_control() && !matches!(c, ';' | '"' | '\\'))
        .collect();
    let jar = jar.remove(removal_cookie(CONNECT_COOKIE)).add(build_cookie(
        CONFIG_NOTICE_COOKIE,
        notice,
        &state.env,
        60,
    ));
    (jar, Redirect::to(BACK)).into_response()
}

async fn callback(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    Path(service): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if service != "trello" {
        return complete(&state, jar, &service, &params).await;
    }
    // The token sits in the fragment, which only the browser sees: post it back.
    let page = shell::document(shell::Document {
        title: "Trello | Personal MCP Hub",
        body: r#"<form id="relay" method="POST" action="/dashboard/connect/trello/callback"><input type="hidden" name="token" /><input type="hidden" name="state" /></form>"#,
        script: r#"(function () {
  var form = document.getElementById('relay');
  form.token.value = new URLSearchParams(location.hash.slice(1)).get('token') || '';
  form.state.value = new URLSearchParams(location.search).get('state') || '';
  history.replaceState(null, '', location.pathname);
  form.submit();
})();"#,
        ..Default::default()
    });
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
        Html(page),
    )
        .into_response()
}

async fn trello_token(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    Path(service): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if service != "trello" {
        return StatusCode::NOT_FOUND.into_response();
    }
    complete(&state, jar, &service, &parse_form_or_json(&headers, &body)).await
}

pub(super) fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/dashboard/connect/{service}", get(start))
        .route(
            "/dashboard/connect/{service}/callback",
            get(callback).post(trello_token),
        )
}
