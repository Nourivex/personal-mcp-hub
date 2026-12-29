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
use crate::principal::{ADMIN_EMAIL, OwnerMarker, Principal};
use crate::services::db::NewPersonalToken;
use crate::services::telegram_bot::{SendTelegramOptions, send_telegram_message};
use crate::services::vault::{
    UserIntegrationConfig, delete_vault, load_vault, save_vault,
    to_masked_vault_view,
};
use crate::state::AppState;

mod automation;
pub(crate) mod icons;
/// GitHub, Vercel and Trello.
mod integrations;
mod page;
pub(crate) mod ui;

const DASH_SESSION_COOKIE: &str = "mcp_pub_session";
const NEW_TOKEN_FLASH_COOKIE: &str = "mcp_new_token_flash";
pub(crate) const CONFIG_NOTICE_COOKIE: &str = "mcp_cfg_notice";
const GOOGLE_OAUTH_STATE_COOKIE: &str = "mcp_google_oauth_state";

const SAVED_NOTICE: &str = "Settings saved. Reconnect your MCP client if its tool list does not update.";
const SAVED_NOTICE_ID: &str = "Konfigurasi tersimpan. Sambungkan ulang klien MCP bila daftar tool belum berubah.";

const NO_VAULT: &str = "This sign-in method has no access to a vault for this address. Sign in with Google or the passkey.";

const SVG_SUN: &str = r#"<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M4.93 4.93l1.41 1.41m11.32 11.32 1.41 1.41M2 12h2m16 0h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"/></svg>"#;
const SVG_MOON: &str = r#"<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></svg>"#;
const SVG_GLOBE: &str = r#"<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/></svg>"#;
const SVG_COPY: &str = r#"<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>"#;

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

    let (tokens, vault, stats) = tokio::join!(
        state.db.list_personal_tokens(&session.email),
        load_vault(state.db.as_ref(), &principal, &state.env),
        state.db.get_persistent_usage_stats(),
    );
    let vault = if principal.vault_id().is_none() {
        Err(NO_VAULT.to_string())
    } else {
        vault
    };
    let error = tokens.as_ref().err().cloned();
    let html = page::render(&page::DashboardPage {
        email: &session.email,
        level: principal.level(),
        state: &state,
        tokens: tokens.as_deref().unwrap_or_default(),
        vault,
        error,
        persistent_total: stats.map(|(total, _)| total).unwrap_or(0),
        new_token: new_token.as_deref(),
        notice: notice.as_deref(),
    });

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

    // Each dashboard form sends only its own fields; an absent field keeps its value.
    let monitored_urls = match input.get("monitored_urls") {
        Some(s) => Some(
            s.split(',')
                .map(|u| u.trim().to_string())
                .filter(|u| !u.is_empty())
                .collect(),
        ),
        None => existing.monitored_urls,
    };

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
        monitored_urls,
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
