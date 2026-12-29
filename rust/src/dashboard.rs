use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};

use crate::config::EnvConfig;
use crate::oauth::{
    create_dashboard_session_token, create_google_oauth_state_token, create_personal_access_token,
    DashboardSession, escape_html_attr, hash_token, sanitize_relative_return_to, timing_safe_equal_str,
    verify_dashboard_session_token, verify_google_oauth_state_token,
};
use crate::principal::{ADMIN_EMAIL, AccessLevel, OwnerMarker, Principal};
use crate::services::db::{NewPersonalToken, PersonalTokenRow};
use crate::services::telegram_bot::{SendTelegramOptions, send_telegram_message};
use crate::services::vault::{
    MaskedUserIntegrationView, UserIntegrationConfig, delete_vault, load_vault, save_vault,
    to_masked_vault_view,
};
use crate::state::AppState;

/// GitHub, Vercel and Trello cards.
mod integrations;

const DASH_SESSION_COOKIE: &str = "mcp_pub_session";
const NEW_TOKEN_FLASH_COOKIE: &str = "mcp_new_token_flash";
pub(crate) const CONFIG_NOTICE_COOKIE: &str = "mcp_cfg_notice";
const GOOGLE_OAUTH_STATE_COOKIE: &str = "mcp_google_oauth_state";

const SAVED_NOTICE: &str = "Settings saved. Reconnect your MCP client if its tool list does not update.";
const SAVED_NOTICE_ID: &str = "Konfigurasi tersimpan. Sambungkan ulang klien MCP bila daftar tool belum berubah.";
mod automation;

const NO_VAULT: &str = "This sign-in method has no access to a vault for this address. Sign in with Google or the passkey.";

const SVG_SUN: &str = r#"<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M4.93 4.93l1.41 1.41m11.32 11.32 1.41 1.41M2 12h2m16 0h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"/></svg>"#;
const SVG_MOON: &str = r#"<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></svg>"#;
const SVG_GLOBE: &str = r#"<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/></svg>"#;
const SVG_COPY: &str = r#"<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>"#;
const SVG_SHIELD: &str = r#"<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/></svg>"#;

pub(crate) fn build_cookie<'a>(name: &'a str, value: String, env: &EnvConfig, max_age_sec: i64) -> Cookie<'a> {
    let mut c = Cookie::new(name, value);
    c.set_http_only(true);
    c.set_same_site(SameSite::Lax);
    c.set_path("/");
    c.set_max_age(time::Duration::seconds(max_age_sec));
    c.set_secure(env.public_base_url.starts_with("https://"));
    c
}

fn removal_cookie<'a>(name: &'a str) -> Cookie<'a> {
    let mut c = Cookie::from(name);
    c.set_path("/");
    c
}

/// The signed-in session with the same owner check as bearer tokens.
pub(crate) fn dashboard_session(jar: &CookieJar, env: &EnvConfig) -> Option<(DashboardSession, Principal)> {
    let cookie = jar.get(DASH_SESSION_COOKIE)?;
    let session = verify_dashboard_session_token(cookie.value(), &env.mcp_secret_token)?;
    let principal = Principal::resolve(&session.email, session.owner, env);
    Some((session, principal))
}

fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({ "error": "Unauthorized" })),
    )
        .into_response()
}

fn server_error(message: String) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(serde_json::json!({ "error": message })),
    )
        .into_response()
}

fn build_supabase_google_login_url(env: &EnvConfig) -> String {
    let base = env.supabase_url.trim_end_matches('/');
    let redirect_to = format!("{}/dashboard/auth/callback", env.public_base_url);
    format!(
        "{base}/auth/v1/authorize?provider=google&redirect_to={}",
        urlencoding::encode(&redirect_to)
    )
}

fn build_google_login_url(env: &EnvConfig) -> String {
    if !env.google_oauth_client_id.is_empty() && !env.google_oauth_client_secret.is_empty() {
        "/dashboard/auth/google".to_string()
    } else {
        build_supabase_google_login_url(env)
    }
}

pub(crate) fn parse_form_or_json(headers: &HeaderMap, body: &Bytes) -> HashMap<String, String> {
    let ct = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let mut map = HashMap::new();
    if ct.contains("application/json") {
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

const THEME_LANG_INIT_SCRIPT: &str = r#"<script>
(function () {
  var savedTheme = localStorage.getItem('mcp-theme');
  var preferDark = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches;
  document.documentElement.setAttribute('data-theme', savedTheme || (preferDark ? 'dark' : 'light'));
  var savedLang = localStorage.getItem('mcp-lang') || 'en';
  document.documentElement.setAttribute('data-lang', savedLang);
  document.documentElement.lang = savedLang;
})();
</script>"#;

const SHARED_THEME_CSS: &str = r#"
  :root {
    --bg: #F6F8FC;
    --bg-glow: radial-gradient(ellipse 80% 50% at 50% -10%, rgba(56, 189, 248, 0.14), transparent);
    --surface: rgba(255, 255, 255, 0.9);
    --surface-solid: #FFFFFF;
    --surface-2: #F1F5F9;
    --border: rgba(15, 23, 42, 0.09);
    --border-strong: rgba(15, 23, 42, 0.16);
    --text: #0F172A;
    --muted: #475569;
    --dim: #64748B;
    --accent: #0284C7;
    --accent-2: #4F46E5;
    --primary-bg: #0F172A;
    --primary-text: #FFFFFF;
    --ok-bg: rgba(16, 185, 129, 0.1);
    --ok-text: #059669;
    --ok-border: rgba(16, 185, 129, 0.28);
    --err-bg: rgba(239, 68, 68, 0.1);
    --err-text: #DC2626;
    --err-border: rgba(239, 68, 68, 0.28);
    --shadow: 0 1px 2px rgba(15, 23, 42, 0.04), 0 8px 24px rgba(15, 23, 42, 0.04);
    --mono: 'JetBrains Mono', ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    --sans: 'Inter', system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;
  }
  html[data-theme="dark"] {
    --bg: #07090E;
    --bg-glow: radial-gradient(ellipse 80% 50% at 50% -10%, rgba(56, 189, 248, 0.16), transparent);
    --surface: rgba(17, 20, 28, 0.84);
    --surface-solid: #11141C;
    --surface-2: #181C27;
    --border: rgba(255, 255, 255, 0.09);
    --border-strong: rgba(255, 255, 255, 0.16);
    --text: #F8FAFC;
    --muted: #94A3B8;
    --dim: #64748B;
    --accent: #38BDF8;
    --accent-2: #818CF8;
    --primary-bg: #F8FAFC;
    --primary-text: #09090B;
    --ok-bg: rgba(16, 185, 129, 0.12);
    --ok-text: #34D399;
    --ok-border: rgba(16, 185, 129, 0.3);
    --err-bg: rgba(239, 68, 68, 0.12);
    --err-text: #F87171;
    --err-border: rgba(239, 68, 68, 0.3);
    --shadow: 0 1px 2px rgba(0, 0, 0, 0.3), 0 12px 32px rgba(0, 0, 0, 0.35);
  }
"#;

fn i18n_client_script() -> String {
    format!(
        r#"
  var SUN_SVG = '{SVG_SUN}';
  var MOON_SVG = '{SVG_MOON}';
  function updateThemeBtn() {{
    var cur = document.documentElement.getAttribute('data-theme') || 'light';
    document.getElementById('theme-toggle').innerHTML = cur === 'dark' ? (SUN_SVG + ' Light') : (MOON_SVG + ' Dark');
  }}
  function toggleTheme() {{
    var cur = document.documentElement.getAttribute('data-theme') || 'light';
    var next = cur === 'dark' ? 'light' : 'dark';
    document.documentElement.setAttribute('data-theme', next);
    localStorage.setItem('mcp-theme', next);
    updateThemeBtn();
  }}
  function applyLang(lang) {{
    document.documentElement.setAttribute('data-lang', lang);
    document.documentElement.lang = lang;
    var lbl = document.getElementById('lang-label');
    if (lbl) lbl.textContent = lang.toUpperCase();
    var nodes = document.querySelectorAll('[data-i18n-en]');
    for (var i = 0; i < nodes.length; i++) {{
      var el = nodes[i];
      var val = el.getAttribute('data-i18n-' + lang);
      if (val !== null) el.textContent = val;
    }}
  }}
  function toggleLang() {{
    var cur = document.documentElement.getAttribute('data-lang') || 'en';
    var next = cur === 'en' ? 'id' : 'en';
    localStorage.setItem('mcp-lang', next);
    applyLang(next);
  }}
  updateThemeBtn();
  applyLang(document.documentElement.getAttribute('data-lang') || 'en');
"#
    )
}

fn render_auth_page(
    google_url: &str,
    show_admin: bool,
    error: Option<&str>,
    notice: Option<&str>,
) -> String {
    let err_box = error
        .map(|e| format!(r#"<div style="background:var(--err-bg);border:1px solid var(--err-border);color:var(--err-text);padding:10px 12px;border-radius:8px;margin-bottom:14px;font-size:12.5px;">{}</div>"#, escape_html_attr(e)))
        .unwrap_or_default();
    let ok_box = notice
        .map(|n| format!(r#"<div style="background:var(--ok-bg);border:1px solid var(--ok-border);color:var(--ok-text);padding:10px 12px;border-radius:8px;margin-bottom:14px;font-size:12.5px;">{}</div>"#, escape_html_attr(n)))
        .unwrap_or_default();

    let admin_section = if show_admin {
        r#"<div style="margin-top:18px;padding-top:16px;border-top:1px dashed var(--border);">
        <div style="font-size:12px;font-weight:600;color:var(--muted);margin-bottom:8px;">Owner Access</div>
        <form method="POST" action="/dashboard/auth/login">
          <input name="email" type="hidden" value="admin@mcp.nour.web.id" />
          <label for="admin-pass">Passkey</label>
          <input id="admin-pass" name="password" type="password" required placeholder="Enter owner passkey" />
          <button type="submit" class="btn-alt">Sign in as Owner</button>
        </form>
      </div>"#
    } else {
        ""
    };

    let client_script = i18n_client_script();

    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Sign In — Personal MCP Hub</title>
  <link rel="icon" href="/favicon.ico" />
  {THEME_LANG_INIT_SCRIPT}
  <style>
    {SHARED_THEME_CSS}
    * {{ box-sizing: border-box; }}
    body {{ margin: 0; font-family: var(--sans); background-color: var(--bg); background-image: var(--bg-glow); background-attachment: fixed; color: var(--text); display: flex; align-items: center; justify-content: center; min-height: 100vh; padding: 18px; -webkit-font-smoothing: antialiased; }}
    .box {{ background: var(--surface); backdrop-filter: blur(14px); -webkit-backdrop-filter: blur(14px); border: 1px solid var(--border); border-radius: 20px; max-width: 440px; width: 100%; padding: 28px; box-shadow: var(--shadow); }}
    label {{ display: block; font-size: 12px; font-weight: 600; color: var(--muted); margin-bottom: 5px; }}
    input {{ width: 100%; padding: 10px 12px; border-radius: 10px; border: 1px solid var(--border); background: var(--surface-2); color: var(--text); font-size: 13px; margin-bottom: 12px; outline: none; }}
    input:focus {{ border-color: var(--accent); }}
    .btn {{ width: 100%; padding: 10px 14px; border-radius: 10px; border: none; background: linear-gradient(135deg, var(--accent), var(--accent-2)); color: #FFFFFF; font-size: 13.5px; font-weight: 600; cursor: pointer; }}
    .btn-alt {{ width: 100%; padding: 10px 14px; border-radius: 10px; border: 1px solid var(--border); background: var(--surface-2); color: var(--text); font-size: 13.5px; font-weight: 600; cursor: pointer; text-decoration: none; display: inline-flex; align-items: center; justify-content: center; gap: 10px; }}
    .tabs {{ display: grid; grid-template-columns: 1fr 1fr; gap: 6px; margin: 16px 0; background: var(--surface-2); padding: 4px; border-radius: 11px; border: 1px solid var(--border); }}
    .tab-btn {{ padding: 8px; border: none; border-radius: 8px; background: transparent; color: var(--muted); font-size: 13px; font-weight: 600; cursor: pointer; }}
    .tab-btn.active {{ background: var(--surface-solid); color: var(--text); box-shadow: 0 1px 3px rgba(0,0,0,0.08); }}
    .panel {{ display: none; }}
    .panel.active {{ display: block; }}
  </style>
</head>
<body>
  <div class="box">
    <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;margin-bottom:16px;">
      <div style="display:flex;align-items:center;gap:10px;">
        <img src="/icon.png" alt="MCP Hub" width="38" height="38" style="border-radius:10px;border:1px solid var(--border);" />
        <div>
          <div style="font-size:15.5px;font-weight:700;">Personal MCP Dashboard</div>
          <div style="font-size:12px;color:var(--muted);" data-i18n-en="Manage Tokens &amp; Private Integrations" data-i18n-id="Kelola Token &amp; Integrasi Pribadi">Manage Tokens &amp; Private Integrations</div>
        </div>
      </div>
      <div style="display:flex;gap:6px;">
        <button id="lang-toggle" type="button" class="btn-alt" style="width:auto;padding:6px 9px;font-size:12px;" onclick="toggleLang()">{SVG_GLOBE} <span id="lang-label">EN</span></button>
        <button id="theme-toggle" type="button" class="btn-alt" style="width:auto;padding:6px 9px;font-size:12px;" onclick="toggleTheme()"></button>
      </div>
    </div>

    {err_box}
    {ok_box}

    <a href="{google_url_attr}" class="btn-alt" style="margin-bottom:4px;">
      <svg width="16" height="16" viewBox="0 0 48 48" aria-hidden="true">
        <path fill="#EA4335" d="M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z"/>
        <path fill="#4285F4" d="M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z"/>
        <path fill="#FBBC05" d="M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z"/>
        <path fill="#34A853" d="M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z"/>
      </svg>
      <span data-i18n-en="Continue with Google" data-i18n-id="Masuk dengan Google">Continue with Google</span>
    </a>

    <div class="tabs">
      <button id="tab-login" type="button" class="tab-btn active" onclick="switchAuthTab('login')" data-i18n-en="Sign In with Email" data-i18n-id="Masuk dengan Email">Sign In with Email</button>
      <button id="tab-reg" type="button" class="tab-btn" onclick="switchAuthTab('reg')" data-i18n-en="Create Account" data-i18n-id="Daftar Akun Baru">Create Account</button>
    </div>

    <div id="panel-login" class="panel active">
      <form method="POST" action="/dashboard/auth/login" autocomplete="on">
        <label for="login-email" data-i18n-en="Email Address" data-i18n-id="Alamat Email">Email Address</label>
        <input id="login-email" name="email" type="email" autocomplete="email" required placeholder="you@example.com" />
        <label for="login-pass" data-i18n-en="Password" data-i18n-id="Kata Sandi">Password</label>
        <input id="login-pass" name="password" type="password" autocomplete="current-password" required placeholder="••••••••" />
        <button type="submit" class="btn" data-i18n-en="Sign In" data-i18n-id="Masuk">Sign In</button>
      </form>
    </div>

    <div id="panel-reg" class="panel">
      <form method="POST" action="/dashboard/auth/register" autocomplete="on">
        <label for="reg-email" data-i18n-en="Email Address" data-i18n-id="Alamat Email">Email Address</label>
        <input id="reg-email" name="email" type="email" autocomplete="email" required placeholder="you@example.com" />
        <label for="reg-pass" data-i18n-en="Create Password (min. 6 characters)" data-i18n-id="Buat Kata Sandi (minimal 6 karakter)">Create Password (min. 6 characters)</label>
        <input id="reg-pass" name="password" type="password" autocomplete="new-password" minlength="6" required placeholder="••••••••" />
        <button type="submit" class="btn" data-i18n-en="Create Account" data-i18n-id="Buat Akun">Create Account</button>
      </form>
    </div>

    {admin_section}

    <div style="margin-top:16px;text-align:center;">
      <a href="/" style="font-size:12.5px;color:var(--muted);text-decoration:none;" data-i18n-en="← Back to Home" data-i18n-id="← Kembali ke Beranda">&larr; Back to Home</a>
    </div>
  </div>
  <script>
    {client_script}
    function switchAuthTab(mode) {{
      document.getElementById('tab-login').classList.toggle('active', mode === 'login');
      document.getElementById('tab-reg').classList.toggle('active', mode === 'reg');
      document.getElementById('panel-login').classList.toggle('active', mode === 'login');
      document.getElementById('panel-reg').classList.toggle('active', mode === 'reg');
    }}
  </script>
</body>
</html>"##,
        google_url_attr = escape_html_attr(google_url),
    )
}

fn render_google_callback_bridge_html() -> String {
    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <title>Completing Google Sign-In...</title>
  {THEME_LANG_INIT_SCRIPT}
  <style>{SHARED_THEME_CSS}</style>
</head>
<body style="font-family:var(--sans);background:var(--bg);color:var(--text);display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0;">
  <div id="status" style="font-size:14px;color:var(--muted);">Completing Google sign-in...</div>
  <script>
    (function () {{
      var hash = window.location.hash ? window.location.hash.substring(1) : '';
      var params = new URLSearchParams(hash);
      var accessToken = params.get('access_token');
      var err = params.get('error_description') || params.get('error');
      if (accessToken) {{
        window.location.replace('/dashboard/auth/callback?access_token=' + encodeURIComponent(accessToken));
      }} else if (err) {{
        window.location.replace('/dashboard?auth_error=' + encodeURIComponent(err));
      }} else {{
        window.location.replace('/dashboard');
      }}
    }})();
  </script>
</body>
</html>"##
    )
}

#[allow(clippy::too_many_arguments)]
fn render_dashboard_html(
    email: &str,
    level: AccessLevel,
    state: &AppState,
    tokens: &[PersonalTokenRow],
    vault_view: &MaskedUserIntegrationView,
    persistent_total: u64,
    new_token: Option<&str>,
    notice: Option<&str>,
    error: Option<&str>,
    extra_cards: &str,
) -> String {
    let usage = state.usage.summary();
    let mcp_url = format!("{}/mcp", state.env.public_base_url);
    let mcp_oauth_url = format!("{mcp_url}/oauth");

    let flash_box = new_token
        .map(|tok| format!(
            r#"<div style="background:var(--ok-bg);border:1px solid var(--ok-border);padding:14px;border-radius:10px;margin-bottom:16px;">
        <div style="font-size:12.5px;font-weight:600;color:var(--ok-text);margin-bottom:6px;" data-i18n-en="New Token Created (copy now, it won't be shown again):" data-i18n-id="Token Baru Dibuat (salin sekarang, tidak ditampilkan ulang):">New Token Created (copy now, it won't be shown again):</div>
        <div style="display:flex;gap:8px;">
          <input id="new-tok" class="input-mono" type="text" readonly value="{}" />
          <button type="button" class="btn" onclick="copyById('new-tok', this)">{SVG_COPY} <span data-i18n-en="Copy" data-i18n-id="Salin">Copy</span></button>
        </div>
      </div>"#,
            escape_html_attr(tok)
        ))
        .unwrap_or_default();

    let (level_key, level_en, level_id) = match level {
        AccessLevel::Owner => ("owner", "Access: Owner", "Akses: Owner"),
        _ => ("user", "Access: Login", "Akses: Login"),
    };

    let notice_box = notice
        .map(|n| {
            let is_err = n.to_lowercase().contains("failed") || n.to_lowercase().contains("gagal");
            if is_err {
                format!(r#"<div style="background:var(--err-bg);border:1px solid var(--err-border);color:var(--err-text);padding:11px 14px;border-radius:11px;margin-bottom:16px;font-size:12.5px;font-weight:500;">{}</div>"#, escape_html_attr(n))
            } else {
                let translated = if n == SAVED_NOTICE {
                    format!(r#" data-i18n-en="{SAVED_NOTICE}" data-i18n-id="{SAVED_NOTICE_ID}""#)
                } else {
                    String::new()
                };
                format!(r#"<div{translated} style="background:var(--ok-bg);border:1px solid var(--ok-border);color:var(--ok-text);padding:11px 14px;border-radius:11px;margin-bottom:16px;font-size:12.5px;font-weight:500;">{}</div>"#, escape_html_attr(n))
            }
        })
        .unwrap_or_default();

    let err_box = error
        .map(|e| format!(r#"<div style="background:var(--err-bg);border:1px solid var(--err-border);color:var(--err-text);padding:10px 12px;border-radius:8px;margin-bottom:16px;font-size:12.5px;">{}</div>"#, escape_html_attr(e)))
        .unwrap_or_default();

    let token_rows = if tokens.is_empty() {
        r#"<tr><td colspan="5" style="color:var(--dim);" data-i18n-en="No tokens yet. Create one in Card 1 to unlock private integrations." data-i18n-id="Belum ada token aktif. Buat token di Kartu 1 untuk membuka akses integrasi pribadi.">No tokens yet. Create one in Card 1 to unlock private integrations.</td></tr>"#.to_string()
    } else {
        tokens
            .iter()
            .map(|t| {
                let status_badge = if t.is_revoked {
                    r#"<span class="badge badge-err" data-i18n-en="Revoked" data-i18n-id="Dicabut">Revoked</span>"#
                } else {
                    r#"<span class="badge badge-ok" data-i18n-en="Active" data-i18n-id="Aktif">Active</span>"#
                };
                let action = if t.is_revoked {
                    "-".to_string()
                } else {
                    format!(
                        r#"<form method="POST" action="/dashboard/tokens/{}/revoke" style="margin:0;">
                        <button type="submit" class="btn btn-sm" data-i18n-en="Revoke" data-i18n-id="Cabut">Revoke</button>
                      </form>"#,
                        t.id
                    )
                };
                format!(
                    r#"<tr>
              <td style="font-weight:600;">{}</td>
              <td class="mono accent">{}...</td>
              <td>{status_badge}</td>
              <td class="mono" style="color:var(--dim);font-size:11px;">{}</td>
              <td style="text-align:right;">{action}</td>
            </tr>"#,
                    escape_html_attr(&t.label),
                    escape_html_attr(&t.token_prefix),
                    escape_html_attr(&t.created_at),
                )
            })
            .collect::<Vec<_>>()
            .join("")
    };

    let avatar_char = email
        .chars()
        .next()
        .unwrap_or('U')
        .to_ascii_uppercase();

    let log_rows = if usage.recent_logs.is_empty() {
        r#"<tr><td colspan="7" style="color:var(--dim);" data-i18n-en="No recent usage logs recorded." data-i18n-id="Belum ada aktivitas pemakaian tercatat.">No recent usage logs recorded.</td></tr>"#.to_string()
    } else {
        usage
            .recent_logs
            .iter()
            .take(25)
            .map(|l| {
                let detail_str = l.detail.as_deref().unwrap_or("-");
                let dur_str = l
                    .duration_ms
                    .map(|d| format!("{d} ms"))
                    .unwrap_or_else(|| "-".to_string());
                let status_badge = if l.status_code >= 400 {
                    format!(r#"<span class="badge badge-err mono">{}</span>"#, l.status_code)
                } else {
                    format!(r#"<span class="badge badge-ok mono">{}</span>"#, l.status_code)
                };
                format!(
                    r#"<tr>
              <td class="mono" style="font-size:11px;color:var(--dim);">{}</td>
              <td><span class="pill">{}</span></td>
              <td class="mono">{}</td>
              <td class="mono accent">{}</td>
              <td><span class="pill">{}</span></td>
              <td class="mono" style="color:var(--muted);">{}</td>
              <td>{status_badge}</td>
            </tr>"#,
                    escape_html_attr(&l.timestamp),
                    escape_html_attr(&l.client),
                    escape_html_attr(&l.method),
                    escape_html_attr(detail_str),
                    escape_html_attr(&l.auth_mode),
                    escape_html_attr(&dur_str),
                )
            })
            .collect::<Vec<_>>()
            .join("")
    };

    let tg_status = if vault_view.has_telegram_bot_token {
        format!(
            r#"<span class="mono" style="color:var(--ok-text);">Saved ({})</span>"#,
            escape_html_attr(&vault_view.telegram_bot_token_masked)
        )
    } else {
        r#"<span style="color:var(--dim);">Not set</span>"#.to_string()
    };
    let tg_placeholder = if vault_view.has_telegram_bot_token {
        "•••••••• (leave blank to keep)"
    } else {
        "123456789:ABC..."
    };

    let n8n_status = if vault_view.has_n8n_webhook_secret {
        format!(
            r#"<span class="mono" style="color:var(--ok-text);">Saved ({})</span>"#,
            escape_html_attr(&vault_view.n8n_webhook_secret_masked)
        )
    } else {
        r#"<span style="color:var(--dim);">Optional</span>"#.to_string()
    };
    let n8n_placeholder = if vault_view.has_n8n_webhook_secret {
        "•••••••• (leave blank to keep)"
    } else {
        "Optional secret header"
    };

    let gh_status = if vault_view.has_github_token {
        format!(
            r#"<span class="mono" style="color:var(--ok-text);">Saved ({})</span>"#,
            escape_html_attr(&vault_view.github_token_masked)
        )
    } else {
        r#"<span style="color:var(--dim);">Optional</span>"#.to_string()
    };
    let gh_placeholder = if vault_view.has_github_token {
        "•••••••• (leave blank to keep)"
    } else {
        "ghp_... / github_pat_..."
    };

    let client_script = i18n_client_script();
    let zotero_card = crate::research::dashboard::zotero_card(&vault_view.zotero);

    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Dashboard — Personal MCP Hub</title>
  <link rel="icon" href="/favicon.ico" />
  {THEME_LANG_INIT_SCRIPT}
  <style>
    {SHARED_THEME_CSS}
    * {{ box-sizing: border-box; }}
    body {{ margin:0; background-color:var(--bg); background-image:var(--bg-glow); background-attachment:fixed; color:var(--text); font-family: var(--sans); font-size:13.5px; -webkit-font-smoothing:antialiased; }}
    .container {{ max-width: 1120px; margin: 0 auto; padding: 16px 20px 64px; }}
    .topbar {{ position:sticky; top:12px; z-index:20; display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:12px; padding:10px 16px; background:var(--surface); backdrop-filter:blur(14px); -webkit-backdrop-filter:blur(14px); border:1px solid var(--border); border-radius:14px; box-shadow:var(--shadow); margin-bottom:20px; }}
    .stack {{ display:flex; flex-direction:column; gap:18px; }}
    .bento {{ display:grid; grid-template-columns:repeat(12, minmax(0, 1fr)); gap:18px; align-items:start; }}
    .col-5 {{ grid-column:span 5; }}
    .col-7 {{ grid-column:span 7; }}
    @media (max-width: 920px) {{ .col-5, .col-7 {{ grid-column:span 12; }} }}
    .avatar {{ width:34px; height:34px; border-radius:10px; background:linear-gradient(135deg, var(--accent), var(--accent-2)); color:#FFFFFF; font-weight:700; font-size:14px; display:flex; align-items:center; justify-content:center; }}
    .kpi-grid {{ display:grid; grid-template-columns:repeat(auto-fit,minmax(190px,1fr)); gap:12px; }}
    .kpi-card {{ background:var(--surface); border:1px solid var(--border); border-radius:14px; padding:16px 18px; box-shadow:var(--shadow); position:relative; overflow:hidden; }}
    .kpi-card::after {{ content:""; position:absolute; top:0; left:0; right:0; height:2px; background:linear-gradient(90deg, var(--accent), var(--accent-2)); opacity:0.55; }}
    .kpi-label {{ font-size:11.5px; color:var(--dim); font-weight:600; text-transform:uppercase; letter-spacing:0.04em; }}
    .kpi-val {{ font-size:24px; font-weight:800; letter-spacing:-0.02em; margin-top:4px; }}
    .card {{ background:var(--surface); border:1px solid var(--border); border-radius:16px; padding:20px 22px; box-shadow:var(--shadow); }}
    .card h2 {{ margin:0 0 10px; font-size:16px; letter-spacing:-0.015em; }}
    .mono {{ font-family: var(--mono); }}
    .accent {{ color: var(--accent); }}
    .pill {{ display:inline-block; padding:3px 9px; border-radius:999px; border:1px solid var(--border); background:var(--surface-2); font-family:var(--mono); font-size:11px; color:var(--muted); }}
    .badge {{ display:inline-flex; align-items:center; gap:5px; padding:3px 9px; border-radius:999px; font-size:11px; font-weight:600; border:1px solid transparent; }}
    .badge-ok {{ color:var(--ok-text); background:var(--ok-bg); border-color:var(--ok-border); }}
    .badge-err {{ color:var(--err-text); background:var(--err-bg); border-color:var(--err-border); }}
    .btn {{ display:inline-flex; align-items:center; gap:6px; padding:8px 13px; border-radius:9px; border:1px solid var(--border); background:var(--surface-2); color:var(--text); font-size:12.5px; font-weight:600; cursor:pointer; text-decoration:none; transition:border-color .15s ease, transform .12s ease; }}
    .btn:hover {{ border-color:var(--border-strong); transform:translateY(-1px); }}
    .btn-primary {{ background:linear-gradient(135deg, var(--accent), var(--accent-2)); color:#FFFFFF; border-color:transparent; }}
    .btn-sm {{ padding:5px 10px; font-size:11.5px; }}
    .input-mono {{ width:100%; padding:9px 11px; border-radius:9px; border:1px solid var(--border); background:var(--surface-2); color:var(--text); font-family:var(--mono); font-size:12.5px; outline:none; }}
    .input-mono:focus {{ border-color:var(--accent); }}
    table {{ width:100%; border-collapse:collapse; font-size:12.5px; }}
    th {{ text-align:left; font-size:10.5px; color:var(--dim); padding:8px; border-bottom:1px solid var(--border); text-transform:uppercase; letter-spacing:0.04em; }}
    td {{ padding:9px 8px; border-bottom:1px solid var(--border); }}
    tr:last-child td {{ border-bottom:none; }}
  </style>
</head>
<body>
  <div class="container">
    <header class="topbar">
      <div style="display:flex;align-items:center;gap:11px;">
        <img src="/icon.png" alt="MCP Hub" width="34" height="34" style="border-radius:9px;border:1px solid var(--border);" />
        <div>
          <div style="font-weight:700;font-size:14.5px;letter-spacing:-0.01em;">Personal MCP Dashboard</div>
          <div style="font-size:11.5px;color:var(--muted);">Rust Stateless Console</div>
        </div>
      </div>
      <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
        <div style="display:inline-flex;align-items:center;gap:8px;padding:4px 10px 4px 4px;border-radius:11px;background:var(--surface-2);border:1px solid var(--border);">
          <div class="avatar" style="width:26px;height:26px;border-radius:7px;font-size:12px;">{avatar_char}</div>
          <span style="font-size:12px;font-weight:600;">{email_attr}</span>
        </div>
        <span class="badge badge-ok" data-access-level="{level_key}" data-i18n-en="{level_en}" data-i18n-id="{level_id}">{level_en}</span>
        <button id="lang-toggle" type="button" class="btn btn-sm" onclick="toggleLang()">{SVG_GLOBE} <span id="lang-label">EN</span></button>
        <button id="theme-toggle" type="button" class="btn btn-sm" onclick="toggleTheme()"></button>
        <a href="/" class="btn btn-sm" data-i18n-en="Public Home" data-i18n-id="Beranda">Public Home</a>
        <a href="/dashboard/logout" class="btn btn-sm" data-i18n-en="Sign Out" data-i18n-id="Keluar">Sign Out</a>
      </div>
    </header>

    {flash_box}
    {notice_box}
    {err_box}

    <div class="stack">
      <div class="kpi-grid">
        <div class="kpi-card">
          <div class="kpi-label" data-i18n-en="Total Requests" data-i18n-id="Total Permintaan">Total Requests</div>
          <div class="kpi-val">{total_req}</div>
        </div>
        <div class="kpi-card">
          <div class="kpi-label" data-i18n-en="Public Access" data-i18n-id="Akses Publik">Public Access</div>
          <div class="kpi-val accent">{public_req}</div>
        </div>
        <div class="kpi-card">
          <div class="kpi-label" data-i18n-en="Bearer / OAuth" data-i18n-id="Token / OAuth">Bearer / OAuth</div>
          <div class="kpi-val" style="color:var(--ok-text);">{bearer_req}</div>
        </div>
        <div class="kpi-card">
          <div class="kpi-label" data-i18n-en="Rate Limited (429)" data-i18n-id="Dibatasi (429)">Rate Limited (429)</div>
          <div class="kpi-val" style="color:var(--err-text);">{rl_req}</div>
        </div>
      </div>

      <div class="bento">
        <section class="card col-5">
          <h2 data-i18n-en="Quick Connect &amp; Access Tokens" data-i18n-id="Koneksi Cepat &amp; Token Akses">Quick Connect &amp; Access Tokens</h2>
          <p style="margin:0 0 14px;color:var(--muted);font-size:12.5px;" data-i18n-en="Use Public MCP for zero-auth tools, or OAuth / Bearer token for private integrations." data-i18n-id="Gunakan MCP Publik untuk tool terbuka, atau OAuth / token Bearer untuk integrasi pribadi.">
            Use Public MCP for zero-auth tools, or OAuth / Bearer token for private integrations.
          </p>

          <div style="display:flex;flex-direction:column;gap:12px;margin-bottom:18px;">
            <div>
              <label style="display:block;font-size:11px;font-weight:600;color:var(--dim);margin-bottom:4px;text-transform:uppercase;letter-spacing:0.04em;" data-i18n-en="Public / CLI Endpoint" data-i18n-id="Endpoint Publik / CLI">Public / CLI Endpoint</label>
              <div style="display:flex;gap:8px;">
                <input id="dash-mcp-url" class="input-mono accent" type="text" readonly value="{mcp_url_attr}" />
                <button type="button" class="btn" onclick="copyById('dash-mcp-url', this)">{SVG_COPY} <span data-i18n-en="Copy" data-i18n-id="Salin">Copy</span></button>
              </div>
            </div>
            <div>
              <label style="display:block;font-size:11px;font-weight:600;color:var(--dim);margin-bottom:4px;text-transform:uppercase;letter-spacing:0.04em;" data-i18n-en="Web AI OAuth Endpoint" data-i18n-id="Endpoint OAuth Web AI">Web AI OAuth Endpoint</label>
              <div style="display:flex;gap:8px;">
                <input id="dash-mcp-oauth-url" class="input-mono accent" type="text" readonly value="{mcp_oauth_url_attr}" />
                <button type="button" class="btn" onclick="copyById('dash-mcp-oauth-url', this)">{SVG_COPY} <span data-i18n-en="Copy" data-i18n-id="Salin">Copy</span></button>
              </div>
            </div>
          </div>

          <div style="border-top:1px solid var(--border);padding-top:16px;">
            <form method="POST" action="/dashboard/tokens" style="display:flex;gap:8px;align-items:end;margin:0 0 14px;">
              <div style="flex:1;">
                <label for="tok-label" style="display:block;font-size:11px;font-weight:600;color:var(--dim);margin-bottom:4px;text-transform:uppercase;letter-spacing:0.04em;" data-i18n-en="New Personal Token" data-i18n-id="Buat Token Baru">New Personal Token</label>
                <input id="tok-label" name="label" class="input-mono" type="text" required placeholder="e.g. work-laptop" />
              </div>
              <button type="submit" class="btn btn-primary" data-i18n-en="Generate" data-i18n-id="Buat">Generate</button>
            </form>
            <div style="overflow-x:auto;">
              <table>
                <thead><tr><th>Label</th><th>Prefix</th><th>Status</th><th>Created</th><th></th></tr></thead>
                <tbody>{token_rows}</tbody>
              </table>
            </div>
          </div>
        </section>

        <section class="card col-7">
          <div style="display:flex;justify-content:space-between;align-items:center;flex-wrap:wrap;gap:8px;margin-bottom:8px;">
            <h2 style="margin:0;" data-i18n-en="Encrypted Private Vault" data-i18n-id="Vault Integrasi Terenkripsi">Encrypted Private Vault</h2>
            <span class="badge badge-ok">{SVG_SHIELD} <span data-i18n-en="AES-256-GCM" data-i18n-id="AES-256-GCM">AES-256-GCM</span></span>
          </div>
          <p style="margin:0 0 16px;color:var(--muted);font-size:12.5px;" data-i18n-en="Credentials are encrypted before storage and never returned in plaintext. Leave secret fields blank to keep existing values." data-i18n-id="Kredensial dienkripsi sebelum disimpan dan tidak pernah dikirim ulang secara terbuka. Kosongkan kolom rahasia jika tidak ingin mengubahnya.">
            Credentials are encrypted before storage and never returned in plaintext. Leave secret fields blank to keep existing values.
          </p>
          <form id="vault-form" method="POST" action="/dashboard/config" autocomplete="off" style="display:grid;grid-template-columns:repeat(auto-fit,minmax(230px,1fr));gap:12px;">
            <div>
              <div style="display:flex;justify-content:space-between;margin-bottom:4px;font-size:12px;color:var(--muted);">
                <label for="tg-token">Telegram Bot Token</label>
                {tg_status}
              </div>
              <input id="tg-token" name="telegram_bot_token" class="input-mono" type="password" autocomplete="new-password" data-lpignore="true" data-1p-ignore="true" placeholder="{tg_placeholder}" />
            </div>
            <div>
              <label for="tg-chat" style="display:block;margin-bottom:4px;font-size:12px;color:var(--muted);">Telegram Chat ID</label>
              <input id="tg-chat" name="telegram_chat_id" class="input-mono" type="text" autocomplete="off" data-lpignore="true" value="{tg_chat_attr}" placeholder="987654321" />
            </div>
            <div>
              <label for="n8n-url" style="display:block;margin-bottom:4px;font-size:12px;color:var(--muted);">n8n Webhook Base URL</label>
              <input id="n8n-url" name="n8n_webhook_base_url" class="input-mono" type="url" autocomplete="off" value="{n8n_url_attr}" placeholder="https://n8n.yourdomain.com" />
            </div>
            <div>
              <div style="display:flex;justify-content:space-between;margin-bottom:4px;font-size:12px;color:var(--muted);">
                <label for="n8n-sec">n8n Webhook Secret</label>
                {n8n_status}
              </div>
              <input id="n8n-sec" name="n8n_webhook_secret" class="input-mono" type="password" autocomplete="new-password" data-lpignore="true" data-1p-ignore="true" placeholder="{n8n_placeholder}" />
            </div>
            <div style="grid-column:1 / -1;">
              <div style="display:flex;justify-content:space-between;margin-bottom:4px;font-size:12px;color:var(--muted);">
                <label for="gh-tok">GitHub Personal Token (Private Repos)</label>
                {gh_status}
              </div>
              <input id="gh-tok" name="github_token" class="input-mono" type="password" autocomplete="new-password" data-lpignore="true" data-1p-ignore="true" placeholder="{gh_placeholder}" />
            </div>
            <div style="grid-column:1 / -1;">
              <label for="mon-urls" style="display:block;margin-bottom:4px;font-size:12px;color:var(--muted);" data-i18n-en="Monitored URLs (comma-separated)" data-i18n-id="Daftar URL Pemantauan (pisahkan dengan koma)">Monitored URLs (comma-separated)</label>
              <input id="mon-urls" name="monitored_urls" class="input-mono" type="text" autocomplete="off" value="{mon_urls_attr}" placeholder="https://mysite.com, https://api.mysite.com" />
            </div>
          </form>
          <div style="display:flex;justify-content:space-between;align-items:center;gap:10px;flex-wrap:wrap;margin-top:16px;padding-top:14px;border-top:1px solid var(--border);">
            <div style="display:flex;gap:8px;flex-wrap:wrap;">
              <button type="submit" form="vault-form" class="btn btn-primary" data-i18n-en="Save Settings" data-i18n-id="Simpan Konfigurasi">Save Settings</button>
              <form method="POST" action="/dashboard/config/test-telegram" style="margin:0;">
                <button type="submit" class="btn" data-i18n-en="Test Telegram" data-i18n-id="Test Telegram">Test Telegram</button>
              </form>
            </div>
            <form method="POST" action="/dashboard/config/delete" style="margin:0;">
              <button type="submit" class="btn" style="color:var(--err-text);border-color:var(--err-border);background:var(--err-bg);" data-i18n-en="Delete Vault" data-i18n-id="Hapus Vault">Delete Vault</button>
            </form>
          </div>
        </section>
      </div>

      {automation_cards}
      {extra_cards}
      {zotero_card}

      <section class="card">
        <div style="display:flex;justify-content:space-between;align-items:center;flex-wrap:wrap;gap:8px;margin-bottom:12px;">
          <h2 style="margin:0;" data-i18n-en="Live Request &amp; Tool Telemetry" data-i18n-id="Telemetri Request &amp; Tool Live">Live Request &amp; Tool Telemetry</h2>
          <span class="pill" data-i18n-en="Latest 25 events" data-i18n-id="25 aktivitas terbaru">Latest 25 events</span>
        </div>
        <div style="overflow-x:auto;">
          <table>
            <thead><tr><th>Timestamp</th><th>Client</th><th>Method</th><th>Tool / Detail</th><th>Mode</th><th>Duration</th><th>Status</th></tr></thead>
            <tbody>{log_rows}</tbody>
          </table>
        </div>
      </section>
    </div>
  </div>
  <script>
    {client_script}
    function copyById(id, btn) {{
      var el = document.getElementById(id);
      if (navigator.clipboard) navigator.clipboard.writeText(el.value);
      var old = btn.innerHTML;
      btn.textContent = (document.documentElement.getAttribute('data-lang') === 'id') ? 'Tersalin!' : 'Copied!';
      setTimeout(function () {{ btn.innerHTML = old; }}, 1200);
    }}
  </script>
</body>
</html>"##,
        automation_cards = automation::cards(vault_view),
        email_attr = escape_html_attr(email),
        mcp_url_attr = escape_html_attr(&mcp_url),
        mcp_oauth_url_attr = escape_html_attr(&mcp_oauth_url),
        tg_chat_attr = escape_html_attr(&vault_view.telegram_chat_id),
        n8n_url_attr = escape_html_attr(&vault_view.n8n_webhook_base_url),
        mon_urls_attr = escape_html_attr(&vault_view.monitored_urls_csv),
        total_req = persistent_total.max(usage.total_requests),
        public_req = usage.public_requests,
        bearer_req = usage.bearer_requests,
        rl_req = usage.rate_limited,
    )
}

async fn dashboard_get(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let session = dashboard_session(&jar, &state.env);

    let Some((session, principal)) = session else {
        let show_admin = q.get("admin").map(String::as_str) == Some("1");
        let auth_error = q.get("auth_error").map(String::as_str);
        return Html(render_auth_page(
            &build_google_login_url(&state.env),
            show_admin,
            auth_error,
            None,
        ))
        .into_response();
    };

    let mut jar = jar;
    let new_token = jar.get(NEW_TOKEN_FLASH_COOKIE).map(|c| c.value().to_string());
    if new_token.is_some() {
        jar = jar.remove(removal_cookie(NEW_TOKEN_FLASH_COOKIE));
    }

    let notice = jar.get(CONFIG_NOTICE_COOKIE).map(|c| c.value().to_string());
    if notice.is_some() {
        jar = jar.remove(removal_cookie(CONFIG_NOTICE_COOKIE));
    }

    let mut tokens = Vec::new();
    let mut vault_view = to_masked_vault_view(None);
    let mut db_error: Option<String> = None;
    let mut extra_cards = String::new();

    let (tok_res, cfg_res, stats_res) = tokio::join!(
        state.db.list_personal_tokens(&session.email),
        load_vault(state.db.as_ref(), &principal, &state.env),
        state.db.get_persistent_usage_stats(),
    );
    match (tok_res, cfg_res) {
        (Ok(toks), Ok(cfg)) => {
            tokens = toks;
            vault_view = to_masked_vault_view(cfg.as_ref());
            extra_cards = integrations::cards(cfg.as_ref());
        }
        (Err(e), _) | (_, Err(e)) => {
            db_error = Some(e);
        }
    }
    if principal.vault_id().is_none() {
        db_error = Some(NO_VAULT.to_string());
    }
    let persistent_total = stats_res.map(|(t, _)| t).unwrap_or(0);

    let html = render_dashboard_html(
        &session.email,
        principal.level(),
        &state,
        &tokens,
        &vault_view,
        persistent_total,
        new_token.as_deref(),
        notice.as_deref(),
        db_error.as_deref(),
        &extra_cards,
    );

    (jar, Html(html)).into_response()
}

async fn dashboard_google_oauth_start(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if state.env.google_oauth_client_id.is_empty() || state.env.google_oauth_client_secret.is_empty() {
        return Redirect::to(&build_supabase_google_login_url(&state.env)).into_response();
    }

    let oauth_state = uuid::Uuid::new_v4().to_string();
    let nonce = uuid::Uuid::new_v4().to_string();
    let signed_cookie = create_google_oauth_state_token(
        &oauth_state,
        &nonce,
        q.get("return_to").map(String::as_str),
        &state.env.mcp_secret_token,
    );

    let auth_url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&state={}&nonce={}",
        urlencoding::encode(&state.env.google_oauth_client_id),
        urlencoding::encode(&state.env.google_oauth_redirect_uri),
        urlencoding::encode("openid email profile"),
        urlencoding::encode(&oauth_state),
        urlencoding::encode(&nonce),
    );

    let jar = jar.add(build_cookie(
        GOOGLE_OAUTH_STATE_COOKIE,
        signed_cookie,
        &state.env,
        600,
    ));
    (jar, Redirect::to(&auth_url)).into_response()
}

/// Payload of a JWT, without signature verification.
fn decode_jwt_claims(jwt: &str) -> Option<serde_json::Value> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let raw = URL_SAFE_NO_PAD.decode(jwt.split('.').nth(1)?).ok()?;
    serde_json::from_slice(&raw).ok()
}

fn is_true(value: Option<&serde_json::Value>) -> bool {
    value.is_some_and(|v| v.as_bool() == Some(true) || v.as_str() == Some("true"))
}

/// (email, dashboard session) for a direct Google login.
/// Only pass an ID token received straight from Google's token endpoint over TLS:
/// its signature is not checked here.
pub fn google_login_session(
    id_token: &str,
    env: &EnvConfig,
) -> Result<(String, String), &'static str> {
    let claims = decode_jwt_claims(id_token).unwrap_or_default();
    let email = claims["email"]
        .as_str()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .ok_or("Email address was not returned by your Google account.")?;
    if !is_true(claims.get("email_verified")) {
        return Err("Your Google email address is not verified.");
    }
    let owner = env.is_owner_email(&email).then_some(OwnerMarker::Email);
    let token = create_dashboard_session_token(&email, "user", owner, &env.mcp_secret_token);
    Ok((email, token))
}

async fn dashboard_google_oauth_callback(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let google_url = build_google_login_url(&state.env);
    let state_cookie_val = jar.get(GOOGLE_OAUTH_STATE_COOKIE).map(|c| c.value().to_string());
    let clean_jar = jar.remove(removal_cookie(GOOGLE_OAUTH_STATE_COOKIE));

    if let Some(err) = q.get("error_description").or_else(|| q.get("error")) {
        return (
            StatusCode::BAD_REQUEST,
            clean_jar,
            Html(render_auth_page(
                &google_url,
                false,
                Some(&format!("Google sign-in failed: {err}")),
                None,
            )),
        )
            .into_response();
    }

    let code = q.get("code").map(String::as_str).unwrap_or("");
    let incoming_state = q.get("state").map(String::as_str).unwrap_or("");
    if code.is_empty() || incoming_state.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            clean_jar,
            Html(render_auth_page(
                &google_url,
                false,
                Some("Missing authorization code or state from Google."),
                None,
            )),
        )
            .into_response();
    }

    let Some((expected_state, nonce, return_to)) = state_cookie_val
        .as_deref()
        .and_then(|v| verify_google_oauth_state_token(v, &state.env.mcp_secret_token))
    else {
        return (
            StatusCode::BAD_REQUEST,
            clean_jar,
            Html(render_auth_page(
                &google_url,
                false,
                Some("Google OAuth session expired or invalid. Please try again."),
                None,
            )),
        )
            .into_response();
    };

    if !timing_safe_equal_str(incoming_state, &expected_state) {
        return (
            StatusCode::BAD_REQUEST,
            clean_jar,
            Html(render_auth_page(
                &google_url,
                false,
                Some("Google OAuth state mismatch. Please try again."),
                None,
            )),
        )
            .into_response();
    }

    // 1. Exchange code at Google for id_token
    let token_res = state
        .http
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("code", code),
            ("client_id", state.env.google_oauth_client_id.as_str()),
            ("client_secret", state.env.google_oauth_client_secret.as_str()),
            ("redirect_uri", state.env.google_oauth_redirect_uri.as_str()),
            ("grant_type", "authorization_code"),
        ])
        .timeout(Duration::from_secs(10))
        .send()
        .await;

    let Ok(token_resp) = token_res else {
        return (
            StatusCode::BAD_GATEWAY,
            clean_jar,
            Html(render_auth_page(
                &google_url,
                false,
                Some("Failed to contact Google token endpoint."),
                None,
            )),
        )
            .into_response();
    };

    if !token_resp.status().is_success() {
        return (
            StatusCode::UNAUTHORIZED,
            clean_jar,
            Html(render_auth_page(
                &google_url,
                false,
                Some("Google token exchange failed. Please check OAuth credentials."),
                None,
            )),
        )
            .into_response();
    }

    #[derive(serde::Deserialize)]
    struct GoogleTokenResp {
        id_token: Option<String>,
    }
    let g_tok: GoogleTokenResp = token_resp.json().await.unwrap_or(GoogleTokenResp { id_token: None });
    let Some(id_token) = g_tok.id_token else {
        return (
            StatusCode::UNAUTHORIZED,
            clean_jar,
            Html(render_auth_page(
                &google_url,
                false,
                Some("Google did not return an ID token."),
                None,
            )),
        )
            .into_response();
    };

    let session_token = match google_login_session(&id_token, &state.env) {
        Ok((_, token)) => token,
        Err(msg) => {
            return (
                StatusCode::FORBIDDEN,
                clean_jar,
                Html(render_auth_page(&google_url, false, Some(msg), None)),
            )
                .into_response();
        }
    };

    // 2. Register/sign-in user in Supabase Auth via id_token
    let api_key = if state.env.supabase_anon_key.is_empty() {
        &state.env.supabase_service_role_key
    } else {
        &state.env.supabase_anon_key
    };
    let supa_url = format!(
        "{}/auth/v1/token?grant_type=id_token",
        state.env.supabase_url.trim_end_matches('/')
    );
    let _ = state
        .http
        .post(&supa_url)
        .header("apikey", api_key)
        .json(&serde_json::json!({
            "provider": "google",
            "id_token": id_token,
            "nonce": nonce,
        }))
        .timeout(Duration::from_secs(10))
        .send()
        .await;

    let jar = clean_jar.add(build_cookie(
        DASH_SESSION_COOKIE,
        session_token,
        &state.env,
        7 * 86400,
    ));
    let dest = sanitize_relative_return_to(return_to.as_deref())
        .unwrap_or_else(|| "/dashboard".to_string());
    (jar, Redirect::to(&dest)).into_response()
}

/// `user` is Supabase's answer for `access_token`. Rejects email/password sessions
/// and accounts without a verified Google identity for this address.
fn is_verified_google_login(user: &serde_json::Value, email: &str, access_token: &str) -> bool {
    let used_password = decode_jwt_claims(access_token)
        .and_then(|c| c["amr"].as_array().cloned())
        .is_some_and(|amr| amr.iter().any(|m| m["method"] == "password"));
    let verified_identity = user["identities"].as_array().is_some_and(|ids| {
        ids.iter().any(|id| {
            let data = &id["identity_data"];
            id["provider"] == "google"
                && data["email"]
                    .as_str()
                    .is_some_and(|e| e.eq_ignore_ascii_case(email))
                && is_true(data.get("email_verified"))
        })
    });
    verified_identity && !used_password
}

async fn dashboard_auth_callback(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let google_url = build_supabase_google_login_url(&state.env);
    if let Some(err) = q.get("error_description").or_else(|| q.get("error")) {
        return (
            StatusCode::BAD_REQUEST,
            Html(render_auth_page(
                &google_url,
                false,
                Some(&format!("Google sign-in failed: {err}")),
                None,
            )),
        )
            .into_response();
    }

    let Some(access_token) = q.get("access_token") else {
        return Html(render_google_callback_bridge_html()).into_response();
    };

    let api_key = if state.env.supabase_anon_key.is_empty() {
        &state.env.supabase_service_role_key
    } else {
        &state.env.supabase_anon_key
    };
    let url = format!("{}/auth/v1/user", state.env.supabase_url.trim_end_matches('/'));
    let res = state
        .http
        .get(&url)
        .header("Authorization", format!("Bearer {access_token}"))
        .header("apikey", api_key)
        .timeout(Duration::from_secs(10))
        .send()
        .await;

    let Ok(resp) = res else {
        return (
            StatusCode::BAD_GATEWAY,
            Html(render_auth_page(
                &google_url,
                false,
                Some("Failed to verify Google sign-in"),
                None,
            )),
        )
            .into_response();
    };

    if !resp.status().is_success() {
        return (
            StatusCode::UNAUTHORIZED,
            Html(render_auth_page(
                &google_url,
                false,
                Some("Google session verification failed. Please try signing in again."),
                None,
            )),
        )
            .into_response();
    }

    let user_data: serde_json::Value = resp.json().await.unwrap_or_default();
    let email = user_data["email"].as_str().unwrap_or_default().trim().to_lowercase();
    if email.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Html(render_auth_page(
                &google_url,
                false,
                Some("Email address was not returned by your Google account."),
                None,
            )),
        )
            .into_response();
    }

    if !is_verified_google_login(&user_data, &email, access_token) {
        return (
            StatusCode::FORBIDDEN,
            Html(render_auth_page(
                &google_url,
                false,
                Some("A Google account with a verified email address is required."),
                None,
            )),
        )
            .into_response();
    }

    // Never an owner grant: that needs the direct Google flow or the passkey.
    let token = create_dashboard_session_token(&email, "user", None, &state.env.mcp_secret_token);
    let jar = jar.add(build_cookie(DASH_SESSION_COOKIE, token, &state.env, 7 * 86400));
    (jar, Redirect::to("/dashboard")).into_response()
}

async fn dashboard_auth_login(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let form = parse_form_or_json(&headers, &body);
    let email = form
        .get("email")
        .map(|s| s.trim().to_lowercase())
        .unwrap_or_default();
    let password = form.get("password").cloned().unwrap_or_default();
    let google_url = build_supabase_google_login_url(&state.env);

    if !password.is_empty() && timing_safe_equal_str(&password, &state.env.mcp_secret_token) {
        let sub = if email.is_empty() {
            ADMIN_EMAIL
        } else {
            &email
        };
        let token = create_dashboard_session_token(
            sub,
            "admin",
            Some(OwnerMarker::Secret),
            &state.env.mcp_secret_token,
        );
        let jar = jar.add(build_cookie(DASH_SESSION_COOKIE, token, &state.env, 7 * 86400));
        return (jar, Redirect::to("/dashboard")).into_response();
    }

    if email.is_empty() || password.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Html(render_auth_page(
                &google_url,
                false,
                Some("Email and password are required."),
                None,
            )),
        )
            .into_response();
    }

    if state.env.is_reserved_email(&email) {
        return (
            StatusCode::FORBIDDEN,
            Html(render_auth_page(
                &google_url,
                false,
                Some("Invalid email or password."),
                None,
            )),
        )
            .into_response();
    }

    let api_key = if state.env.supabase_anon_key.is_empty() {
        &state.env.supabase_service_role_key
    } else {
        &state.env.supabase_anon_key
    };
    let url = format!(
        "{}/auth/v1/token?grant_type=password",
        state.env.supabase_url.trim_end_matches('/')
    );
    let res = state
        .http
        .post(&url)
        .header("apikey", api_key)
        .json(&serde_json::json!({ "email": email, "password": password }))
        .timeout(Duration::from_secs(10))
        .send()
        .await;

    let Ok(resp) = res else {
        return (
            StatusCode::BAD_GATEWAY,
            Html(render_auth_page(&google_url, false, Some("Sign in failed"), None)),
        )
            .into_response();
    };

    if !resp.status().is_success() {
        return (
            StatusCode::UNAUTHORIZED,
            Html(render_auth_page(
                &google_url,
                false,
                Some("Invalid email or password."),
                None,
            )),
        )
            .into_response();
    }

    let token = create_dashboard_session_token(&email, "user", None, &state.env.mcp_secret_token);
    let jar = jar.add(build_cookie(DASH_SESSION_COOKIE, token, &state.env, 7 * 86400));
    (jar, Redirect::to("/dashboard")).into_response()
}

async fn dashboard_auth_register(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let form = parse_form_or_json(&headers, &body);
    let email = form
        .get("email")
        .map(|s| s.trim().to_lowercase())
        .unwrap_or_default();
    let password = form.get("password").cloned().unwrap_or_default();
    let google_url = build_supabase_google_login_url(&state.env);

    if email.is_empty() || password.len() < 6 {
        return (
            StatusCode::BAD_REQUEST,
            Html(render_auth_page(
                &google_url,
                false,
                Some("Valid email and password (minimum 6 characters) are required."),
                None,
            )),
        )
            .into_response();
    }

    if state.env.is_reserved_email(&email) {
        return (
            StatusCode::FORBIDDEN,
            Html(render_auth_page(&google_url, false, Some("Registration failed"), None)),
        )
            .into_response();
    }

    let api_key = if state.env.supabase_anon_key.is_empty() {
        &state.env.supabase_service_role_key
    } else {
        &state.env.supabase_anon_key
    };
    let url = format!("{}/auth/v1/signup", state.env.supabase_url.trim_end_matches('/'));
    let res = state
        .http
        .post(&url)
        .header("apikey", api_key)
        .json(&serde_json::json!({ "email": email, "password": password }))
        .timeout(Duration::from_secs(10))
        .send()
        .await;

    let Ok(resp) = res else {
        return (
            StatusCode::BAD_GATEWAY,
            Html(render_auth_page(
                &google_url,
                false,
                Some("Registration failed"),
                None,
            )),
        )
            .into_response();
    };

    if !resp.status().is_success() {
        let txt = resp.text().await.unwrap_or_default();
        return (
            StatusCode::BAD_REQUEST,
            Html(render_auth_page(
                &google_url,
                false,
                Some(&format!("Registration failed: {txt}")),
                None,
            )),
        )
            .into_response();
    }

    Html(render_auth_page(
        &google_url,
        false,
        None,
        Some("Account created successfully. Please sign in with your email and password."),
    ))
    .into_response()
}

async fn dashboard_logout(
    jar: CookieJar,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let jar = jar
        .remove(removal_cookie(DASH_SESSION_COOKIE))
        .remove(removal_cookie(NEW_TOKEN_FLASH_COOKIE))
        .remove(removal_cookie(CONFIG_NOTICE_COOKIE));
    let dest = sanitize_relative_return_to(q.get("return_to").map(String::as_str))
        .unwrap_or_else(|| "/dashboard".to_string());
    (jar, Redirect::to(&dest)).into_response()
}

async fn dashboard_config_save(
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
    // An unreadable vault is not an empty one: saving over it would destroy secrets.
    let existing = match load_vault(state.db.as_ref(), &principal, &state.env).await {
        Ok(cfg) => cfg.unwrap_or_default(),
        Err(e) => return server_error(format!("Settings not saved: {e}")),
    };

    let new_tg_token = input
        .get("telegram_bot_token")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let new_n8n_secret = input
        .get("n8n_webhook_secret")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let new_gh_token = input
        .get("github_token")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let monitored_urls: Vec<String> = input
        .get("monitored_urls")
        .map(|s| {
            s.split(',')
                .map(|u| u.trim().to_string())
                .filter(|u| !u.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let updated = UserIntegrationConfig {
        telegram_bot_token: new_tg_token.or(existing.telegram_bot_token),
        telegram_chat_id: Some(
            input
                .get("telegram_chat_id")
                .map(|s| s.trim().to_string())
                .or(existing.telegram_chat_id)
                .unwrap_or_default(),
        ),
        n8n_webhook_base_url: Some(
            input
                .get("n8n_webhook_base_url")
                .map(|s| s.trim().to_string())
                .or(existing.n8n_webhook_base_url)
                .unwrap_or_default(),
        ),
        n8n_webhook_secret: new_n8n_secret.or(existing.n8n_webhook_secret),
        github_token: new_gh_token.or(existing.github_token),
        monitored_urls: Some(monitored_urls),
        automation: existing.automation,
        developer: existing.developer,
        // Managed by their own forms.
        zotero: existing.zotero,
    };

    if let Err(e) = save_vault(state.db.as_ref(), &principal, &updated, &state.env).await {
        return server_error(e);
    }

    let accept = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if accept.contains("application/json") {
        return Json(serde_json::json!({
            "saved": true,
            "view": to_masked_vault_view(Some(&updated)),
        }))
        .into_response();
    }

    let jar = jar.add(build_cookie(
        CONFIG_NOTICE_COOKIE,
        SAVED_NOTICE.to_string(),
        &state.env,
        60,
    ));
    (jar, Redirect::to("/dashboard")).into_response()
}

async fn dashboard_config_test_telegram(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
) -> Response {
    let Some((session, principal)) = dashboard_session(&jar, &state.env) else {
        return unauthorized();
    };

    let cfg = load_vault(state.db.as_ref(), &principal, &state.env).await;
    let unreadable = cfg.is_err();

    let notice = match cfg.ok().flatten() {
        Some(c)
            if c.telegram_bot_token.as_deref().is_some_and(|s| !s.is_empty())
                && c.telegram_chat_id.as_deref().is_some_and(|s| !s.is_empty()) =>
        {
            let body_html = format!(
                "Telegram connection for <code>{}</code> succeeded!",
                escape_html_attr(&session.email)
            );
            match send_telegram_message(
                &state.http,
                &state.env,
                SendTelegramOptions {
                    title: Some("Personal MCP Hub Connection Test"),
                    body_html: &body_html,
                    disable_preview: true,
                    chat_id: c.telegram_chat_id.as_deref(),
                    bot_token: c.telegram_bot_token.as_deref(),
                },
            )
            .await
            {
                Ok(_) => "Test message sent to your Telegram successfully.".to_string(),
                Err(e) => format!("Failed to send Telegram test: {e}"),
            }
        }
        _ if unreadable => "Telegram test failed: the vault could not be read.".to_string(),
        _ => "Telegram test failed: Telegram Bot Token and Chat ID are not configured.".to_string(),
    };

    let jar = jar.add(build_cookie(CONFIG_NOTICE_COOKIE, notice, &state.env, 60));
    (jar, Redirect::to("/dashboard")).into_response()
}

async fn dashboard_config_delete(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    headers: HeaderMap,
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
    if let Err(e) = delete_vault(state.db.as_ref(), &principal, &state.env).await {
        return server_error(format!("Settings not deleted: {e}"));
    }

    let accept = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if accept.contains("application/json") {
        return Json(serde_json::json!({ "deleted": true })).into_response();
    }

    let jar = jar.add(build_cookie(
        CONFIG_NOTICE_COOKIE,
        "Your private settings have been deleted.".to_string(),
        &state.env,
        60,
    ));
    (jar, Redirect::to("/dashboard")).into_response()
}

async fn dashboard_tokens_create(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some((session, _)) = dashboard_session(&jar, &state.env) else {
        return unauthorized();
    };

    let input = parse_form_or_json(&headers, &body);
    let label = input
        .get("label")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "default-token".to_string());

    let raw_token = create_personal_access_token(&session.email, session.owner, &state.env.mcp_secret_token);
    let prefix: String = raw_token.chars().take(12).collect();

    let record = match state
        .db
        .create_personal_token_record(NewPersonalToken {
            user_email: session.email,
            label,
            token_hash: hash_token(&raw_token),
            token_prefix: prefix,
        })
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": e })),
            )
                .into_response();
        }
    };

    let accept = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if accept.contains("application/json") {
        return (
            StatusCode::CREATED,
            Json(serde_json::json!({ "token": raw_token, "record": record })),
        )
            .into_response();
    }

    let jar = jar.add(build_cookie(NEW_TOKEN_FLASH_COOKIE, raw_token, &state.env, 60));
    (jar, Redirect::to("/dashboard")).into_response()
}

async fn dashboard_tokens_revoke(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    headers: HeaderMap,
    Path(id_str): Path<String>,
) -> Response {
    let Some((session, _)) = dashboard_session(&jar, &state.env) else {
        return unauthorized();
    };

    let Ok(token_id) = id_str.parse::<i64>() else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "Invalid token ID" })),
        )
            .into_response();
    };
    if token_id <= 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "Invalid token ID" })),
        )
            .into_response();
    }

    let revoked = state
        .db
        .revoke_personal_token(token_id, &session.email)
        .await
        .unwrap_or(false);

    let accept = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if accept.contains("application/json") {
        return Json(serde_json::json!({ "revoked": revoked, "id": token_id })).into_response();
    }

    Redirect::to("/dashboard").into_response()
}

pub fn dashboard_routes() -> Router<Arc<AppState>> {
    Router::new()
        .merge(crate::research::dashboard::routes())
        .route("/dashboard", get(dashboard_get))
        .route("/dashboard/auth/google", get(dashboard_google_oauth_start))
        .route(
            "/dashboard/auth/google/callback",
            get(dashboard_google_oauth_callback),
        )
        .route("/dashboard/auth/callback", get(dashboard_auth_callback))
        .route("/dashboard/auth/login", post(dashboard_auth_login))
        .route("/dashboard/auth/register", post(dashboard_auth_register))
        .route("/dashboard/logout", get(dashboard_logout))
        .route("/dashboard/config", post(dashboard_config_save))
        .route(
            "/dashboard/config/test-telegram",
            post(dashboard_config_test_telegram),
        )
        .route("/dashboard/config/delete", post(dashboard_config_delete))
        .route("/dashboard/tokens", post(dashboard_tokens_create))
        .route("/dashboard/tokens/{id}/revoke", post(dashboard_tokens_revoke))
        .merge(automation::routes())
        .merge(integrations::routes())
}
