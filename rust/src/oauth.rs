use std::collections::HashMap;
use std::sync::Arc;

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use axum_extra::extract::CookieJar;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::Utc;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::config::EnvConfig;
use crate::principal::{ADMIN_EMAIL, OwnerMarker, Principal};
use crate::services::db::DatabaseBackend;
use crate::state::AppState;

type HmacSha256 = Hmac<Sha256>;

const AUTH_CODE_TTL_SEC: i64 = 300;
const ACCESS_TOKEN_TTL_SEC: i64 = 86400;
const REFRESH_TOKEN_TTL_SEC: i64 = 30 * 86400;
const PERSONAL_TOKEN_TTL_SEC: i64 = 90 * 86400;
const DASH_SESSION_TTL_SEC: i64 = 7 * 86400;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AuthCodePayload {
    typ: String,
    client_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sub: Option<String>,
    redirect_uri: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    code_challenge: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    code_challenge_method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    own: Option<OwnerMarker>,
    exp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AccessTokenPayload {
    typ: String,
    client_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sub: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    own: Option<OwnerMarker>,
    exp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RefreshTokenPayload {
    typ: String,
    client_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sub: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    own: Option<OwnerMarker>,
    exp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersonalTokenPayload {
    typ: String,
    sub: String,
    jti: String,
    iat: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    own: Option<OwnerMarker>,
    exp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DashboardSessionPayload {
    typ: String,
    sub: String,
    role: String,
    login_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    own: Option<OwnerMarker>,
    exp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct GoogleOAuthStatePayload {
    typ: String,
    state: String,
    nonce: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    return_to: Option<String>,
    exp: i64,
}

pub fn timing_safe_equal_str(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

pub fn escape_html_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

fn sign_token<T: Serialize>(payload: &T, secret: &str) -> String {
    let json = serde_json::to_vec(payload).unwrap_or_default();
    let encoded = URL_SAFE_NO_PAD.encode(json);
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key size");
    mac.update(encoded.as_bytes());
    let sig = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    format!("{encoded}.{sig}")
}

fn verify_signed_token<T: for<'de> Deserialize<'de>>(
    token: &str,
    secret: &str,
    expected_type: &str,
) -> Option<T> {
    let (encoded, sig) = token.split_once('.')?;
    if encoded.is_empty() || sig.is_empty() {
        return None;
    }

    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).ok()?;
    mac.update(encoded.as_bytes());
    let expected_sig = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    if !timing_safe_equal_str(sig, &expected_sig) {
        return None;
    }

    let raw = URL_SAFE_NO_PAD.decode(encoded).ok()?;
    let val: serde_json::Value = serde_json::from_slice(&raw).ok()?;
    let typ = val.get("typ")?.as_str()?;
    let exp = val.get("exp")?.as_i64()?;
    let now = Utc::now().timestamp();
    if typ != expected_type || exp <= now {
        return None;
    }

    serde_json::from_value(val).ok()
}

fn derive_dynamic_client_secret(client_id: &str, secret: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key size");
    mac.update(format!("dcr:{client_id}").as_bytes());
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

fn is_allowed_client_id(client_id: &str) -> bool {
    !client_id.trim().is_empty()
}

fn validate_client_credentials(
    client_id: &str,
    client_secret: Option<&str>,
    env: &EnvConfig,
) -> bool {
    if !is_allowed_client_id(client_id) {
        return false;
    }

    if !env.mcp_oauth_client_id.is_empty() && timing_safe_equal_str(client_id, &env.mcp_oauth_client_id) {
        if !env.mcp_oauth_client_secret.is_empty() {
            return client_secret
                .map(|s| timing_safe_equal_str(s, &env.mcp_oauth_client_secret))
                .unwrap_or(false);
        }
        return true;
    }

    if client_id.starts_with("dyn_") {
        if let Some(sec) = client_secret.filter(|s| !s.is_empty()) {
            let expected = derive_dynamic_client_secret(client_id, &env.mcp_secret_token);
            return timing_safe_equal_str(sec, &expected);
        }
        return true;
    }

    true
}

pub fn create_personal_access_token(
    email: &str,
    owner: Option<OwnerMarker>,
    secret: &str,
) -> String {
    let now = Utc::now().timestamp();
    sign_token(
        &PersonalTokenPayload {
            typ: "personal".to_string(),
            sub: email.to_string(),
            jti: Uuid::new_v4().to_string(),
            iat: now,
            own: owner,
            exp: now + PERSONAL_TOKEN_TTL_SEC,
        },
        secret,
    )
}

pub fn create_dashboard_session_token(
    email: &str,
    role: &str,
    owner: Option<OwnerMarker>,
    secret: &str,
) -> String {
    let now = Utc::now().timestamp();
    sign_token(
        &DashboardSessionPayload {
            typ: "dash_session".to_string(),
            sub: email.to_string(),
            role: role.to_string(),
            login_at: Utc::now().to_rfc3339(),
            own: owner,
            exp: now + DASH_SESSION_TTL_SEC,
        },
        secret,
    )
}

pub struct DashboardSession {
    pub email: String,
    pub role: String,
    pub login_at: String,
    pub owner: Option<OwnerMarker>,
}

pub fn verify_dashboard_session_token(token: &str, secret: &str) -> Option<DashboardSession> {
    let p: DashboardSessionPayload = verify_signed_token(token, secret, "dash_session")?;
    Some(DashboardSession {
        email: p.sub,
        role: p.role,
        login_at: p.login_at,
        owner: p.own,
    })
}

pub fn sanitize_relative_return_to(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    if s.starts_with('/') && !s.starts_with("//") && !s.contains('\r') && !s.contains('\n') {
        Some(s.to_string())
    } else {
        None
    }
}

pub fn create_google_oauth_state_token(
    state: &str,
    nonce: &str,
    return_to: Option<&str>,
    secret: &str,
) -> String {
    let now = Utc::now().timestamp();
    sign_token(
        &GoogleOAuthStatePayload {
            typ: "google_state".to_string(),
            state: state.to_string(),
            nonce: nonce.to_string(),
            return_to: sanitize_relative_return_to(return_to),
            exp: now + 600,
        },
        secret,
    )
}

pub fn verify_google_oauth_state_token(
    token: &str,
    secret: &str,
) -> Option<(String, String, Option<String>)> {
    let p: GoogleOAuthStatePayload = verify_signed_token(token, secret, "google_state")?;
    Some((p.state, p.nonce, p.return_to))
}

/// None means the token is invalid or revoked.
pub async fn resolve_bearer_principal(
    token: &str,
    env: &EnvConfig,
    db: &dyn DatabaseBackend,
) -> Option<Principal> {
    if token.is_empty() {
        return None;
    }

    if timing_safe_equal_str(token, &env.mcp_secret_token) {
        return Some(Principal::resolve(ADMIN_EMAIL, Some(OwnerMarker::Secret), env));
    }

    if let Some(p) = verify_signed_token::<PersonalTokenPayload>(token, &env.mcp_secret_token, "personal") {
        if db.is_token_revoked(&hash_token(token)).await {
            return None;
        }
        return Some(Principal::resolve(&p.sub, p.own, env));
    }

    let p = verify_signed_token::<AccessTokenPayload>(token, &env.mcp_secret_token, "access")?;
    Some(Principal::resolve(&p.sub.unwrap_or(p.client_id), p.own, env))
}

#[allow(clippy::too_many_arguments)]
fn render_authorize_html(
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
    code_challenge_method: &str,
    scope: &str,
    signed_in_email: Option<&str>,
    has_direct_google: bool,
    error: Option<&str>,
) -> String {
    let return_to = format!(
        "/oauth/authorize?response_type=code&client_id={}&redirect_uri={}&state={}&code_challenge={}&code_challenge_method={}&scope={}",
        urlencoding::encode(client_id),
        urlencoding::encode(redirect_uri),
        urlencoding::encode(state),
        urlencoding::encode(code_challenge),
        urlencoding::encode(code_challenge_method),
        urlencoding::encode(scope),
    );
    let switch_url = format!(
        "/dashboard/logout?return_to={}",
        urlencoding::encode(&return_to)
    );
    let google_direct_url = format!(
        "/dashboard/auth/google?return_to={}",
        urlencoding::encode(&return_to)
    );

    let error_banner = error
        .map(|e| {
            format!(
                r#"<div style="background:var(--err-bg);border:1px solid var(--err-border);color:var(--err-text);padding:10px 12px;border-radius:10px;margin-bottom:16px;font-size:12.5px;">{}</div>"#,
                escape_html_attr(e)
            )
        })
        .unwrap_or_default();

    let auth_section = match signed_in_email {
        Some(email) => format!(
            r#"
      <div style="background:var(--ok-bg);border:1px solid var(--ok-border);color:var(--ok-text);padding:12px 14px;border-radius:12px;margin-bottom:16px;font-size:13px;display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap;">
        <div>
          <div style="font-size:11px;opacity:0.85;" data-i18n-en="Signed in as" data-i18n-id="Masuk sebagai">Signed in as</div>
          <strong>{}</strong>
        </div>
        <a href="{}" style="padding:5px 10px;border-radius:8px;border:1px solid var(--ok-border);background:var(--surface-solid);color:var(--text);text-decoration:none;font-size:11.5px;font-weight:600;white-space:nowrap;" data-i18n-en="Switch account" data-i18n-id="Ganti akun">Switch account</a>
      </div>
      <button type="submit" class="btn-primary" data-i18n-en="Approve &amp; Connect" data-i18n-id="Setujui &amp; Hubungkan">Approve &amp; Connect</button>
    "#,
            escape_html_attr(email),
            escape_html_attr(&switch_url),
        ),
        None => {
            let google_btn = if has_direct_google {
                format!(
                    r##"<a href="{}" class="btn-alt" style="margin-bottom:10px;">
        <svg width="16" height="16" viewBox="0 0 48 48" aria-hidden="true">
          <path fill="#EA4335" d="M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z"/>
          <path fill="#4285F4" d="M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z"/>
          <path fill="#FBBC05" d="M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z"/>
          <path fill="#34A853" d="M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z"/>
        </svg>
        <span data-i18n-en="Continue with Google" data-i18n-id="Masuk dengan Google">Continue with Google</span>
      </a>"##,
                    escape_html_attr(&google_direct_url)
                )
            } else {
                String::new()
            };

            format!(
                r#"
      {google_btn}
      <a href="/dashboard" target="_blank" rel="noopener noreferrer" class="btn-alt" style="margin-bottom:14px;" data-i18n-en="Open Dashboard (Email / Passkey) ↗" data-i18n-id="Buka Dashboard (Email / Passkey) ↗">Open Dashboard (Email / Passkey) ↗</a>
      <div style="border-top:1px solid var(--border);padding-top:14px;">
        <label for="admin_token" style="display:block;font-size:12px;font-weight:600;margin-bottom:6px;color:var(--muted);" data-i18n-en="Or paste Personal Access Token" data-i18n-id="Atau tempel Personal Access Token">Or paste Personal Access Token</label>
        <input
          id="admin_token"
          name="admin_token"
          type="password"
          required
          autocomplete="current-password"
          placeholder="Paste token from /dashboard"
          class="input-field"
        />
        <button type="submit" class="btn-primary" data-i18n-en="Approve &amp; Continue" data-i18n-id="Setujui &amp; Lanjutkan">Approve &amp; Continue</button>
      </div>
    "#
            )
        }
    };

    format!(
        r##"<!DOCTYPE html>
<html lang="en" data-theme="light">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Authorize — Personal MCP Hub</title>
  <link rel="icon" type="image/png" href="/icon.png" />
  <style>
    :root, [data-theme="light"] {{
      --bg: #F6F8FC;
      --bg-glow: radial-gradient(ellipse 80% 50% at 50% -10%, rgba(56,189,248,0.14), transparent);
      --card: rgba(255,255,255,0.92);
      --surface-solid: #FFFFFF;
      --text: #0F172A;
      --muted: #475569;
      --border: rgba(15,23,42,0.1);
      --input-bg: #F1F5F9;
      --accent: #0284C7;
      --accent-2: #4F46E5;
      --ok-bg: rgba(16,185,129,0.1);
      --ok-text: #059669;
      --ok-border: rgba(16,185,129,0.28);
      --err-bg: rgba(239,68,68,0.1);
      --err-text: #DC2626;
      --err-border: rgba(239,68,68,0.28);
    }}
    [data-theme="dark"] {{
      --bg: #07090E;
      --bg-glow: radial-gradient(ellipse 80% 50% at 50% -10%, rgba(56,189,248,0.16), transparent);
      --card: rgba(17,20,28,0.88);
      --surface-solid: #11141C;
      --text: #F8FAFC;
      --muted: #94A3B8;
      --border: rgba(255,255,255,0.1);
      --input-bg: #181C27;
      --accent: #38BDF8;
      --accent-2: #818CF8;
      --ok-bg: rgba(16,185,129,0.12);
      --ok-text: #34D399;
      --ok-border: rgba(16,185,129,0.3);
      --err-bg: rgba(239,68,68,0.12);
      --err-text: #F87171;
      --err-border: rgba(239,68,68,0.3);
    }}
    * {{ box-sizing: border-box; }}
    body {{ font-family: 'Inter', system-ui, -apple-system, sans-serif; background-color: var(--bg); background-image: var(--bg-glow); background-attachment: fixed; color: var(--text); display: flex; align-items: center; justify-content: center; min-height: 100vh; margin: 0; padding: 16px; -webkit-font-smoothing: antialiased; }}
    .card {{ position: relative; overflow: hidden; background: var(--card); backdrop-filter: blur(14px); -webkit-backdrop-filter: blur(14px); border: 1px solid var(--border); border-radius: 20px; max-width: 450px; width: 100%; padding: 28px; box-shadow: 0 12px 32px rgba(0,0,0,0.12); }}
    .card::before {{ content: ""; position: absolute; top: 0; left: 0; right: 0; height: 3px; background: linear-gradient(90deg, var(--accent), var(--accent-2)); }}
    .btn-primary {{ width: 100%; padding: 11px 16px; border: none; border-radius: 10px; background: linear-gradient(135deg, var(--accent), var(--accent-2)); color: #FFFFFF; font-size: 14px; font-weight: 600; cursor: pointer; }}
    .btn-alt {{ display: flex; align-items: center; justify-content: center; gap: 9px; width: 100%; padding: 10px 14px; border-radius: 10px; border: 1px solid var(--border); background: var(--input-bg); color: var(--text); text-decoration: none; font-size: 13px; font-weight: 600; cursor: pointer; }}
    .input-field {{ width: 100%; padding: 10px 12px; border-radius: 10px; border: 1px solid var(--border); background: var(--input-bg); color: var(--text); font-size: 13.5px; margin-bottom: 14px; outline: none; font-family: ui-monospace, monospace; }}
    .input-field:focus {{ border-color: var(--accent); }}
    .client-pill {{ display: inline-block; padding: 2px 8px; border-radius: 6px; background: var(--input-bg); border: 1px solid var(--border); font-family: ui-monospace, monospace; font-size: 12px; color: var(--accent); word-break: break-all; }}
  </style>
</head>
<body>
  <div class="card">
    <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;margin-bottom:16px;">
      <div style="display:flex;align-items:center;gap:10px;">
        <img src="/icon.png" alt="MCP" width="34" height="34" style="border-radius:9px;border:1px solid var(--border);" />
        <div>
          <h1 style="margin:0;font-size:16.5px;color:var(--text);letter-spacing:-0.01em;" data-i18n-en="Authorize Personal MCP Hub" data-i18n-id="Otorisasi Personal MCP Hub">Authorize Personal MCP Hub</h1>
          <div style="font-size:11.5px;color:var(--muted);">OAuth 2.1 &bull; Scope: <span style="font-family:ui-monospace,monospace;">{scope_attr}</span></div>
        </div>
      </div>
      <button type="button" onclick="toggleLang()" id="lang-btn" style="padding:5px 9px;border-radius:8px;border:1px solid var(--border);background:var(--input-bg);color:var(--text);font-size:12px;font-weight:600;cursor:pointer;">ID</button>
    </div>
    <p style="margin:0 0 18px;font-size:13.5px;color:var(--muted);line-height:1.55;">
      <span data-i18n-en="Application" data-i18n-id="Aplikasi">Application</span>
      <span class="client-pill">{client_id_attr}</span>
      <span data-i18n-en="is requesting access to your MCP Hub tools." data-i18n-id="meminta izin akses ke tools MCP Hub Anda.">is requesting access to your MCP Hub tools.</span>
    </p>
    {error_banner}
    <form method="POST" action="/oauth/authorize">
      <input type="hidden" name="client_id" value="{client_id_attr}" />
      <input type="hidden" name="redirect_uri" value="{redirect_uri_attr}" />
      <input type="hidden" name="state" value="{state_attr}" />
      <input type="hidden" name="code_challenge" value="{code_challenge_attr}" />
      <input type="hidden" name="code_challenge_method" value="{code_challenge_method_attr}" />
      <input type="hidden" name="scope" value="{scope_attr}" />
      {auth_section}
    </form>
  </div>
  <script>
    (function() {{
      var t = localStorage.getItem('mcp-theme') || (window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light');
      document.documentElement.setAttribute('data-theme', t);
      var lang = localStorage.getItem('mcp-lang') || 'en';
      applyLang(lang);
    }})();
    function applyLang(lang) {{
      document.documentElement.lang = lang;
      var els = document.querySelectorAll('[data-i18n-en]');
      for (var i = 0; i < els.length; i++) {{
        var val = els[i].getAttribute(lang === 'id' ? 'data-i18n-id' : 'data-i18n-en');
        if (val) els[i].textContent = val;
      }}
      var btn = document.getElementById('lang-btn');
      if (btn) btn.textContent = lang === 'id' ? 'EN' : 'ID';
    }}
    function toggleLang() {{
      var next = (document.documentElement.lang || 'en') === 'id' ? 'en' : 'id';
      localStorage.setItem('mcp-lang', next);
      applyLang(next);
    }}
  </script>
</body>
</html>"##,
        client_id_attr = escape_html_attr(client_id),
        redirect_uri_attr = escape_html_attr(redirect_uri),
        state_attr = escape_html_attr(state),
        code_challenge_attr = escape_html_attr(code_challenge),
        code_challenge_method_attr = escape_html_attr(code_challenge_method),
        scope_attr = escape_html_attr(scope),
    )
}

fn parse_basic_auth_header(headers: &HeaderMap) -> (Option<String>, Option<String>) {
    let Some(val) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) else {
        return (None, None);
    };
    let Some(b64) = val.strip_prefix("Basic ") else {
        return (None, None);
    };
    use base64::engine::general_purpose::STANDARD;
    let Ok(bytes) = STANDARD.decode(b64.trim()) else {
        return (None, None);
    };
    let Ok(decoded) = String::from_utf8(bytes) else {
        return (None, None);
    };
    let Some((id, sec)) = decoded.split_once(':') else {
        return (None, None);
    };
    (
        urlencoding::decode(id).ok().map(|s| s.into_owned()),
        urlencoding::decode(sec).ok().map(|s| s.into_owned()),
    )
}

fn parse_body_params(headers: &HeaderMap, body: &Bytes) -> HashMap<String, String> {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let mut map = HashMap::new();
    if content_type.contains("application/json") {
        if let Ok(serde_json::Value::Object(obj)) = serde_json::from_slice(body) {
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    map.insert(k, s.to_string());
                }
            }
        }
    } else if let Ok(text) = std::str::from_utf8(body) {
        for (k, v) in url::form_urlencoded::parse(text.as_bytes()) {
            map.insert(k.into_owned(), v.into_owned());
        }
    }
    map
}

async fn protected_resource_default(State(state): State<Arc<AppState>>) -> Response {
    let base_url = &state.env.public_base_url;
    Json(serde_json::json!({
        "resource": format!("{base_url}/mcp"),
        "authorization_servers": [base_url],
        "bearer_methods_supported": ["header"],
    }))
    .into_response()
}

async fn protected_resource_oauth(State(state): State<Arc<AppState>>) -> Response {
    let base_url = &state.env.public_base_url;
    Json(serde_json::json!({
        "resource": format!("{base_url}/mcp/oauth"),
        "authorization_servers": [base_url],
        "bearer_methods_supported": ["header"],
    }))
    .into_response()
}

async fn auth_server_metadata(State(state): State<Arc<AppState>>) -> Response {
    let base_url = &state.env.public_base_url;
    Json(serde_json::json!({
        "issuer": base_url,
        "authorization_endpoint": format!("{base_url}/oauth/authorize"),
        "token_endpoint": format!("{base_url}/oauth/token"),
        "registration_endpoint": format!("{base_url}/oauth/register"),
        "logo_uri": format!("{base_url}/icon.png"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": [
            "client_secret_post",
            "client_secret_basic",
            "none",
        ],
    }))
    .into_response()
}

async fn oauth_register(State(state): State<Arc<AppState>>, body: Bytes) -> Response {
    let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(&body) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": "invalid_client_metadata",
                "error_description": "Invalid JSON",
            })),
        )
            .into_response();
    };

    let client_id = format!("dyn_{}", Uuid::new_v4());
    let client_secret = derive_dynamic_client_secret(&client_id, &state.env.mcp_secret_token);
    let client_name = parsed
        .get("client_name")
        .and_then(|v| v.as_str())
        .unwrap_or("MCP Client");
    let redirect_uris = parsed
        .get("redirect_uris")
        .filter(|v| v.is_array())
        .cloned()
        .unwrap_or_else(|| serde_json::json!([]));
    let auth_method = parsed
        .get("token_endpoint_auth_method")
        .and_then(|v| v.as_str())
        .unwrap_or("client_secret_post");

    (
        StatusCode::CREATED,
        Json(serde_json::json!({
            "client_id": client_id,
            "client_secret": client_secret,
            "client_id_issued_at": Utc::now().timestamp(),
            "client_secret_expires_at": 0,
            "client_name": client_name,
            "redirect_uris": redirect_uris,
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": auth_method,
        })),
    )
        .into_response()
}

async fn oauth_authorize_get(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let response_type = q.get("response_type").map(String::as_str).unwrap_or("");
    let client_id = q.get("client_id").map(String::as_str).unwrap_or("");
    let redirect_uri = q.get("redirect_uri").map(String::as_str).unwrap_or("");
    let req_state = q.get("state").map(String::as_str).unwrap_or("");
    let code_challenge = q.get("code_challenge").map(String::as_str).unwrap_or("");
    let code_challenge_method = q
        .get("code_challenge_method")
        .map(String::as_str)
        .unwrap_or("");
    let scope = q.get("scope").map(String::as_str).unwrap_or("mcp:tools");

    if response_type != "code" {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "unsupported_response_type" })),
        )
            .into_response();
    }
    if !is_allowed_client_id(client_id) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "unauthorized_client" })),
        )
            .into_response();
    }
    match url::Url::parse(redirect_uri) {
        Ok(u) if u.scheme() == "https" || u.scheme() == "http" => {}
        _ => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": "invalid_redirect_uri" })),
            )
                .into_response();
        }
    }
    if !code_challenge.is_empty() && code_challenge_method != "S256" {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": "invalid_request",
                "error_description": "Only S256 PKCE is supported",
            })),
        )
            .into_response();
    }

    let session = jar
        .get("mcp_dash_session")
        .or_else(|| jar.get("mcp_pub_session"))
        .and_then(|c| verify_dashboard_session_token(c.value(), &state.env.mcp_secret_token));

    let has_direct_google = !state.env.google_oauth_client_id.is_empty()
        && !state.env.google_oauth_client_secret.is_empty();

    Html(render_authorize_html(
        client_id,
        redirect_uri,
        req_state,
        code_challenge,
        code_challenge_method,
        scope,
        session.as_ref().map(|s| s.email.as_str()),
        has_direct_google,
        None,
    ))
    .into_response()
}

async fn oauth_authorize_post(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let form = parse_body_params(&headers, &body);
    let client_id = form.get("client_id").map(String::as_str).unwrap_or("");
    let redirect_uri = form.get("redirect_uri").map(String::as_str).unwrap_or("");
    let req_state = form.get("state").map(String::as_str).unwrap_or("");
    let code_challenge = form.get("code_challenge").map(String::as_str).unwrap_or("");
    let code_challenge_method = form
        .get("code_challenge_method")
        .map(String::as_str)
        .unwrap_or("");
    let scope = form.get("scope").map(String::as_str).unwrap_or("mcp:tools");
    let admin_token = form
        .get("admin_token")
        .map(|s| s.trim())
        .unwrap_or("");

    if !is_allowed_client_id(client_id) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "unauthorized_client" })),
        )
            .into_response();
    }

    let session = jar
        .get("mcp_dash_session")
        .or_else(|| jar.get("mcp_pub_session"))
        .and_then(|c| verify_dashboard_session_token(c.value(), &state.env.mcp_secret_token));

    // (subject, owner marker) of whoever approves this request
    let mut authorized: Option<(String, Option<OwnerMarker>)> = None;
    if !admin_token.is_empty() {
        if timing_safe_equal_str(admin_token, &state.env.mcp_secret_token) {
            authorized = Some((ADMIN_EMAIL.to_string(), Some(OwnerMarker::Secret)));
        } else if let Some(p) = verify_signed_token::<PersonalTokenPayload>(
            admin_token,
            &state.env.mcp_secret_token,
            "personal",
        ) {
            if !state.db.is_token_revoked(&hash_token(admin_token)).await {
                authorized = Some((p.sub, p.own));
            }
        }
    } else if let Some(ref s) = session {
        authorized = Some((s.email.clone(), s.owner));
    }

    let has_direct_google = !state.env.google_oauth_client_id.is_empty()
        && !state.env.google_oauth_client_secret.is_empty();

    let Some((sub, owner)) = authorized else {
        return (
            StatusCode::FORBIDDEN,
            Html(render_authorize_html(
                client_id,
                redirect_uri,
                req_state,
                code_challenge,
                code_challenge_method,
                scope,
                session.as_ref().map(|s| s.email.as_str()),
                has_direct_google,
                Some("Invalid token. Please sign in at /dashboard or enter a valid Personal Access Token."),
            )),
        )
            .into_response();
    };

    let Ok(mut redirect_target) = url::Url::parse(redirect_uri) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "invalid_redirect_uri" })),
        )
            .into_response();
    };

    let now = Utc::now().timestamp();
    let code = sign_token(
        &AuthCodePayload {
            typ: "auth_code".to_string(),
            client_id: client_id.to_string(),
            sub: Some(sub),
            redirect_uri: redirect_uri.to_string(),
            code_challenge: (!code_challenge.is_empty()).then(|| code_challenge.to_string()),
            code_challenge_method: (!code_challenge_method.is_empty())
                .then(|| code_challenge_method.to_string()),
            scope: Some(scope.to_string()),
            own: owner,
            exp: now + AUTH_CODE_TTL_SEC,
        },
        &state.env.mcp_secret_token,
    );

    {
        let mut qp = redirect_target.query_pairs_mut();
        qp.append_pair("code", &code);
        if !req_state.is_empty() {
            qp.append_pair("state", req_state);
        }
    }

    Redirect::to(redirect_target.as_str()).into_response()
}

async fn oauth_token(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let params = parse_body_params(&headers, &body);
    let (basic_id, basic_secret) = parse_basic_auth_header(&headers);
    let client_id = basic_id
        .as_deref()
        .or_else(|| params.get("client_id").map(String::as_str))
        .unwrap_or("");
    let client_secret = basic_secret
        .as_deref()
        .or_else(|| params.get("client_secret").map(String::as_str));
    let grant_type = params.get("grant_type").map(String::as_str).unwrap_or("");

    let mut resp_headers = HeaderMap::new();
    resp_headers.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    resp_headers.insert(header::PRAGMA, "no-cache".parse().unwrap());

    if grant_type == "authorization_code" {
        let code = params.get("code").map(String::as_str).unwrap_or("");
        let redirect_uri = params.get("redirect_uri").map(String::as_str).unwrap_or("");
        let code_verifier = params.get("code_verifier").map(String::as_str).unwrap_or("");

        let Some(payload) = verify_signed_token::<AuthCodePayload>(
            code,
            &state.env.mcp_secret_token,
            "auth_code",
        ) else {
            return (
                StatusCode::BAD_REQUEST,
                resp_headers,
                Json(serde_json::json!({
                    "error": "invalid_grant",
                    "error_description": "Invalid or expired code",
                })),
            )
                .into_response();
        };

        if payload.client_id != client_id || payload.redirect_uri != redirect_uri {
            return (
                StatusCode::BAD_REQUEST,
                resp_headers,
                Json(serde_json::json!({
                    "error": "invalid_grant",
                    "error_description": "Client or redirect_uri mismatch",
                })),
            )
                .into_response();
        }

        if !validate_client_credentials(client_id, client_secret, &state.env) {
            return (
                StatusCode::UNAUTHORIZED,
                resp_headers,
                Json(serde_json::json!({ "error": "invalid_client" })),
            )
                .into_response();
        }

        if let Some(challenge) = &payload.code_challenge {
            if code_verifier.is_empty() {
                return (
                    StatusCode::BAD_REQUEST,
                    resp_headers,
                    Json(serde_json::json!({
                        "error": "invalid_grant",
                        "error_description": "Missing code_verifier",
                    })),
                )
                    .into_response();
            }
            let mut hasher = Sha256::new();
            hasher.update(code_verifier.as_bytes());
            let computed = URL_SAFE_NO_PAD.encode(hasher.finalize());
            if !timing_safe_equal_str(&computed, challenge) {
                return (
                    StatusCode::BAD_REQUEST,
                    resp_headers,
                    Json(serde_json::json!({
                        "error": "invalid_grant",
                        "error_description": "Invalid PKCE code_verifier",
                    })),
                )
                    .into_response();
            }
        }

        let now = Utc::now().timestamp();
        let access_token = sign_token(
            &AccessTokenPayload {
                typ: "access".to_string(),
                client_id: client_id.to_string(),
                sub: payload.sub.clone(),
                scope: payload.scope.clone(),
                own: payload.own,
                exp: now + ACCESS_TOKEN_TTL_SEC,
            },
            &state.env.mcp_secret_token,
        );
        let refresh_token = sign_token(
            &RefreshTokenPayload {
                typ: "refresh".to_string(),
                client_id: client_id.to_string(),
                sub: payload.sub,
                scope: payload.scope.clone(),
                own: payload.own,
                exp: now + REFRESH_TOKEN_TTL_SEC,
            },
            &state.env.mcp_secret_token,
        );

        return (
            StatusCode::OK,
            resp_headers,
            Json(serde_json::json!({
                "access_token": access_token,
                "token_type": "Bearer",
                "expires_in": ACCESS_TOKEN_TTL_SEC,
                "refresh_token": refresh_token,
                "scope": payload.scope.unwrap_or_else(|| "mcp:tools".to_string()),
            })),
        )
            .into_response();
    }

    if grant_type == "refresh_token" {
        let incoming_refresh = params.get("refresh_token").map(String::as_str).unwrap_or("");
        let Some(payload) = verify_signed_token::<RefreshTokenPayload>(
            incoming_refresh,
            &state.env.mcp_secret_token,
            "refresh",
        ) else {
            return (
                StatusCode::BAD_REQUEST,
                resp_headers,
                Json(serde_json::json!({
                    "error": "invalid_grant",
                    "error_description": "Invalid or expired refresh_token",
                })),
            )
                .into_response();
        };

        let effective_client_id = if client_id.is_empty() {
            payload.client_id.as_str()
        } else {
            client_id
        };
        if effective_client_id != payload.client_id {
            return (
                StatusCode::BAD_REQUEST,
                resp_headers,
                Json(serde_json::json!({
                    "error": "invalid_grant",
                    "error_description": "Client mismatch",
                })),
            )
                .into_response();
        }
        if !validate_client_credentials(effective_client_id, client_secret, &state.env) {
            return (
                StatusCode::UNAUTHORIZED,
                resp_headers,
                Json(serde_json::json!({ "error": "invalid_client" })),
            )
                .into_response();
        }

        let now = Utc::now().timestamp();
        let access_token = sign_token(
            &AccessTokenPayload {
                typ: "access".to_string(),
                client_id: effective_client_id.to_string(),
                sub: payload.sub.clone(),
                scope: payload.scope.clone(),
                own: payload.own,
                exp: now + ACCESS_TOKEN_TTL_SEC,
            },
            &state.env.mcp_secret_token,
        );
        let refresh_token = sign_token(
            &RefreshTokenPayload {
                typ: "refresh".to_string(),
                client_id: effective_client_id.to_string(),
                sub: payload.sub,
                scope: payload.scope.clone(),
                own: payload.own,
                exp: now + REFRESH_TOKEN_TTL_SEC,
            },
            &state.env.mcp_secret_token,
        );

        return (
            StatusCode::OK,
            resp_headers,
            Json(serde_json::json!({
                "access_token": access_token,
                "token_type": "Bearer",
                "expires_in": ACCESS_TOKEN_TTL_SEC,
                "refresh_token": refresh_token,
                "scope": payload.scope.unwrap_or_else(|| "mcp:tools".to_string()),
            })),
        )
            .into_response();
    }

    (
        StatusCode::BAD_REQUEST,
        resp_headers,
        Json(serde_json::json!({ "error": "unsupported_grant_type" })),
    )
        .into_response()
}

pub fn oauth_routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/.well-known/oauth-protected-resource", get(protected_resource_default))
        .route(
            "/.well-known/oauth-protected-resource/mcp",
            get(protected_resource_default),
        )
        .route(
            "/.well-known/oauth-protected-resource/mcp/oauth",
            get(protected_resource_oauth),
        )
        .route(
            "/.well-known/oauth-authorization-server",
            get(auth_server_metadata),
        )
        .route("/.well-known/openid-configuration", get(auth_server_metadata))
        .route("/oauth/register", post(oauth_register))
        .route(
            "/oauth/authorize",
            get(oauth_authorize_get).post(oauth_authorize_post),
        )
        .route("/oauth/token", post(oauth_token))
}
