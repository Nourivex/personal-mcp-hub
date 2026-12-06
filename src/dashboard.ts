import type { HttpBindings } from '@hono/node-server';
import { Hono } from 'hono';
import { deleteCookie, getCookie, setCookie } from 'hono/cookie';
import { type EnvConfig, getEnv } from './config/env.js';
import {
  createDashboardSessionToken,
  createPersonalAccessToken,
  escapeHtmlAttr,
  hashToken,
  timingSafeEqualStr,
  verifyDashboardSessionToken,
} from './oauth.js';
import { getDatabase, type PersonalTokenRow } from './services/db.js';
import { getUsageSummary } from './services/publicCatalog.js';
import { sendTelegramMessage } from './services/telegramBot.js';
import {
  deleteUserVaultConfig,
  getUserVaultConfig,
  type MaskedUserIntegrationView,
  saveUserVaultConfig,
  toMaskedVaultView,
  type UserIntegrationConfig,
} from './services/vault.js';

const DASH_SESSION_COOKIE = 'mcp_pub_session';
const NEW_TOKEN_FLASH_COOKIE = 'mcp_new_token_flash';
const CONFIG_NOTICE_COOKIE = 'mcp_cfg_notice';

const SVG_ICONS = {
  sun: '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M4.93 4.93l1.41 1.41m11.32 11.32 1.41 1.41M2 12h2m16 0h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"/></svg>',
  moon: '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></svg>',
  globe: '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/></svg>',
  copy: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>',
  shield: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/></svg>',
};

function cookieOpts(env: EnvConfig, maxAgeSec: number) {
  return {
    httpOnly: true,
    sameSite: 'Lax' as const,
    path: '/',
    maxAge: maxAgeSec,
    secure: env.PUBLIC_BASE_URL.startsWith('https://'),
  };
}

function buildSupabaseGoogleLoginUrl(env: EnvConfig): string {
  const base = env.SUPABASE_URL.replace(/\/+$/, '');
  const redirectTo = `${env.PUBLIC_BASE_URL}/dashboard/auth/callback`;
  return `${base}/auth/v1/authorize?provider=google&redirect_to=${encodeURIComponent(redirectTo)}`;
}

const THEME_LANG_INIT_SCRIPT = `<script>
(function () {
  var savedTheme = localStorage.getItem('mcp-theme');
  var preferDark = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches;
  document.documentElement.setAttribute('data-theme', savedTheme || (preferDark ? 'dark' : 'light'));
  var savedLang = localStorage.getItem('mcp-lang') || 'en';
  document.documentElement.setAttribute('data-lang', savedLang);
  document.documentElement.lang = savedLang;
})();
</script>`;

const SHARED_THEME_CSS = `
  :root {
    --bg: #F8FAFC;
    --surface: #FFFFFF;
    --surface-2: #F1F5F9;
    --border: #E2E8F0;
    --text: #0F172A;
    --muted: #475569;
    --dim: #64748B;
    --accent: #0284C7;
    --primary-bg: #0F172A;
    --primary-text: #FFFFFF;
    --ok-bg: #ECFDF5;
    --ok-text: #047857;
    --ok-border: #A7F3D0;
    --err-bg: #FEF2F2;
    --err-text: #B91C1C;
    --err-border: #FECACA;
    --mono: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    --sans: system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;
  }
  html[data-theme="dark"] {
    --bg: #09090B;
    --surface: #111113;
    --surface-2: #18181B;
    --border: #27272A;
    --text: #FAFAFA;
    --muted: #A1A1AA;
    --dim: #71717A;
    --accent: #38BDF8;
    --primary-bg: #FAFAFA;
    --primary-text: #09090B;
    --ok-bg: rgba(16, 185, 129, 0.12);
    --ok-text: #34D399;
    --ok-border: rgba(16, 185, 129, 0.35);
    --err-bg: rgba(239, 68, 68, 0.12);
    --err-text: #F87171;
    --err-border: rgba(239, 68, 68, 0.35);
  }
`;

const I18N_CLIENT_SCRIPT = `
  var SUN_SVG = '${SVG_ICONS.sun}';
  var MOON_SVG = '${SVG_ICONS.moon}';
  function updateThemeBtn() {
    var cur = document.documentElement.getAttribute('data-theme') || 'light';
    document.getElementById('theme-toggle').innerHTML = cur === 'dark' ? (SUN_SVG + ' Light') : (MOON_SVG + ' Dark');
  }
  function toggleTheme() {
    var cur = document.documentElement.getAttribute('data-theme') || 'light';
    var next = cur === 'dark' ? 'light' : 'dark';
    document.documentElement.setAttribute('data-theme', next);
    localStorage.setItem('mcp-theme', next);
    updateThemeBtn();
  }
  function applyLang(lang) {
    document.documentElement.setAttribute('data-lang', lang);
    document.documentElement.lang = lang;
    var lbl = document.getElementById('lang-label');
    if (lbl) lbl.textContent = lang.toUpperCase();
    var nodes = document.querySelectorAll('[data-i18n-en]');
    for (var i = 0; i < nodes.length; i++) {
      var el = nodes[i];
      var val = el.getAttribute('data-i18n-' + lang);
      if (val !== null) el.textContent = val;
    }
  }
  function toggleLang() {
    var cur = document.documentElement.getAttribute('data-lang') || 'en';
    var next = cur === 'en' ? 'id' : 'en';
    localStorage.setItem('mcp-lang', next);
    applyLang(next);
  }
  updateThemeBtn();
  applyLang(document.documentElement.getAttribute('data-lang') || 'en');
`;

function renderAuthPage(params: {
  googleUrl: string;
  showAdmin?: boolean;
  error?: string;
  notice?: string;
}): string {
  const errBox = params.error
    ? `<div style="background:var(--err-bg);border:1px solid var(--err-border);color:var(--err-text);padding:10px 12px;border-radius:8px;margin-bottom:14px;font-size:12.5px;">${escapeHtmlAttr(params.error)}</div>`
    : '';
  const okBox = params.notice
    ? `<div style="background:var(--ok-bg);border:1px solid var(--ok-border);color:var(--ok-text);padding:10px 12px;border-radius:8px;margin-bottom:14px;font-size:12.5px;">${escapeHtmlAttr(params.notice)}</div>`
    : '';

  const adminSection = params.showAdmin
    ? `<div style="margin-top:18px;padding-top:16px;border-top:1px dashed var(--border);">
        <div style="font-size:12px;font-weight:600;color:var(--muted);margin-bottom:8px;">Owner Access</div>
        <form method="POST" action="/dashboard/auth/login">
          <input name="email" type="hidden" value="admin@mcp.nour.web.id" />
          <label for="admin-pass">Passkey</label>
          <input id="admin-pass" name="password" type="password" required placeholder="Enter owner passkey" />
          <button type="submit" class="btn-alt">Sign in as Owner</button>
        </form>
      </div>`
    : '';

  return `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Sign In — Personal MCP Hub</title>
  <link rel="icon" href="/favicon.ico" />
  ${THEME_LANG_INIT_SCRIPT}
  <style>
    ${SHARED_THEME_CSS}
    * { box-sizing: border-box; }
    body { margin: 0; font-family: var(--sans); background: var(--bg); color: var(--text); display: flex; align-items: center; justify-content: center; min-height: 100vh; padding: 18px; }
    .box { background: var(--surface); border: 1px solid var(--border); border-radius: 16px; max-width: 440px; width: 100%; padding: 26px; }
    label { display: block; font-size: 12px; font-weight: 600; color: var(--muted); margin-bottom: 5px; }
    input { width: 100%; padding: 10px 12px; border-radius: 8px; border: 1px solid var(--border); background: var(--surface-2); color: var(--text); font-size: 13px; margin-bottom: 12px; }
    .btn { width: 100%; padding: 10px 14px; border-radius: 8px; border: 1px solid var(--primary-bg); background: var(--primary-bg); color: var(--primary-text); font-size: 13.5px; font-weight: 600; cursor: pointer; }
    .btn-alt { width: 100%; padding: 10px 14px; border-radius: 8px; border: 1px solid var(--border); background: var(--surface-2); color: var(--text); font-size: 13.5px; font-weight: 600; cursor: pointer; text-decoration: none; display: inline-flex; align-items: center; justify-content: center; gap: 10px; }
    .tabs { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; margin: 16px 0; background: var(--surface-2); padding: 4px; border-radius: 10px; border: 1px solid var(--border); }
    .tab-btn { padding: 8px; border: none; border-radius: 7px; background: transparent; color: var(--muted); font-size: 13px; font-weight: 600; cursor: pointer; }
    .tab-btn.active { background: var(--surface); color: var(--text); box-shadow: 0 1px 2px rgba(0,0,0,0.08); }
    .panel { display: none; }
    .panel.active { display: block; }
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
        <button id="lang-toggle" type="button" class="btn-alt" style="width:auto;padding:6px 9px;font-size:12px;" onclick="toggleLang()">${SVG_ICONS.globe} <span id="lang-label">EN</span></button>
        <button id="theme-toggle" type="button" class="btn-alt" style="width:auto;padding:6px 9px;font-size:12px;" onclick="toggleTheme()"></button>
      </div>
    </div>

    ${errBox}
    ${okBox}

    <a href="${escapeHtmlAttr(params.googleUrl)}" class="btn-alt" style="margin-bottom:4px;">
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

    ${adminSection}

    <div style="margin-top:16px;text-align:center;">
      <a href="/" style="font-size:12.5px;color:var(--muted);text-decoration:none;" data-i18n-en="← Back to Home" data-i18n-id="← Kembali ke Beranda">&larr; Back to Home</a>
    </div>
  </div>
  <script>
    ${I18N_CLIENT_SCRIPT}
    function switchAuthTab(mode) {
      document.getElementById('tab-login').classList.toggle('active', mode === 'login');
      document.getElementById('tab-reg').classList.toggle('active', mode === 'reg');
      document.getElementById('panel-login').classList.toggle('active', mode === 'login');
      document.getElementById('panel-reg').classList.toggle('active', mode === 'reg');
    }
  </script>
</body>
</html>`;
}

function renderGoogleCallbackBridgeHtml(): string {
  return `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <title>Completing Google Sign-In...</title>
  ${THEME_LANG_INIT_SCRIPT}
  <style>${SHARED_THEME_CSS}</style>
</head>
<body style="font-family:var(--sans);background:var(--bg);color:var(--text);display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0;">
  <div id="status" style="font-size:14px;color:var(--muted);">Completing Google sign-in...</div>
  <script>
    (function () {
      var hash = window.location.hash ? window.location.hash.substring(1) : '';
      var params = new URLSearchParams(hash);
      var accessToken = params.get('access_token');
      var err = params.get('error_description') || params.get('error');
      if (accessToken) {
        window.location.replace('/dashboard/auth/callback?access_token=' + encodeURIComponent(accessToken));
      } else if (err) {
        window.location.replace('/dashboard?auth_error=' + encodeURIComponent(err));
      } else {
        window.location.replace('/dashboard');
      }
    })();
  </script>
</body>
</html>`;
}

function renderDashboardHtml(params: {
  email: string;
  role: 'admin' | 'user';
  loginAt: string;
  env: EnvConfig;
  tokens: PersonalTokenRow[];
  vaultView: MaskedUserIntegrationView;
  newToken?: string;
  notice?: string;
  error?: string;
}): string {
  const usage = getUsageSummary();
  const mcpUrl = `${params.env.PUBLIC_BASE_URL}/mcp`;

  const flashBox = params.newToken
    ? `<div style="background:var(--ok-bg);border:1px solid var(--ok-border);padding:14px;border-radius:10px;margin-bottom:16px;">
        <div style="font-size:12.5px;font-weight:600;color:var(--ok-text);margin-bottom:6px;" data-i18n-en="New Token Created (copy now, it won't be shown again):" data-i18n-id="Token Baru Dibuat (salin sekarang, tidak ditampilkan ulang):">New Token Created (copy now, it won't be shown again):</div>
        <div style="display:flex;gap:8px;">
          <input id="new-tok" class="input-mono" type="text" readonly value="${escapeHtmlAttr(params.newToken)}" />
          <button type="button" class="btn" onclick="copyById('new-tok', this)">${SVG_ICONS.copy} <span data-i18n-en="Copy" data-i18n-id="Salin">Copy</span></button>
        </div>
      </div>`
    : '';

  const noticeBox = params.notice
    ? `<div style="background:var(--ok-bg);border:1px solid var(--ok-border);color:var(--ok-text);padding:10px 12px;border-radius:8px;margin-bottom:16px;font-size:12.5px;">${escapeHtmlAttr(params.notice)}</div>`
    : '';

  const errBox = params.error
    ? `<div style="background:var(--err-bg);border:1px solid var(--err-border);color:var(--err-text);padding:10px 12px;border-radius:8px;margin-bottom:16px;font-size:12.5px;">${escapeHtmlAttr(params.error)}</div>`
    : '';

  const tokenRows =
    params.tokens.length === 0
      ? '<tr><td colspan="5" style="color:var(--dim);" data-i18n-en="No tokens yet. Create one in Card 1 to unlock private integrations." data-i18n-id="Belum ada token aktif. Buat token di Kartu 1 untuk membuka akses integrasi pribadi.">No tokens yet. Create one in Card 1 to unlock private integrations.</td></tr>'
      : params.tokens
          .map(
            (t) => `<tr>
              <td style="font-weight:600;">${escapeHtmlAttr(t.label)}</td>
              <td class="mono accent">${escapeHtmlAttr(t.token_prefix)}...</td>
              <td>${t.is_revoked ? '<span class="badge badge-err" data-i18n-en="Revoked" data-i18n-id="Dicabut">Revoked</span>' : '<span class="badge badge-ok" data-i18n-en="Active" data-i18n-id="Aktif">Active</span>'}</td>
              <td class="mono" style="color:var(--dim);font-size:11px;">${escapeHtmlAttr(t.created_at)}</td>
              <td style="text-align:right;">
                ${
                  t.is_revoked
                    ? '-'
                    : `<form method="POST" action="/dashboard/tokens/${t.id}/revoke" style="margin:0;">
                        <button type="submit" class="btn btn-sm" data-i18n-en="Revoke" data-i18n-id="Cabut">Revoke</button>
                      </form>`
                }
              </td>
            </tr>`,
          )
          .join('');

  const logRows =
    usage.recent_logs.length === 0
      ? '<tr><td colspan="5" style="color:var(--dim);" data-i18n-en="No recent usage logs recorded." data-i18n-id="Belum ada aktivitas pemakaian tercatat.">No recent usage logs recorded.</td></tr>'
      : usage.recent_logs
          .slice(0, 15)
          .map(
            (l) => `<tr>
              <td class="mono" style="font-size:11px;color:var(--dim);">${escapeHtmlAttr(l.timestamp)}</td>
              <td class="mono">${escapeHtmlAttr(l.method)}</td>
              <td><span class="pill">${escapeHtmlAttr(l.auth_mode)}</span></td>
              <td class="mono" style="color:var(--muted);">${escapeHtmlAttr(l.ip_hash)}</td>
              <td class="mono">${l.status_code}</td>
            </tr>`,
          )
          .join('');

  return `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Dashboard — Personal MCP Hub</title>
  <link rel="icon" href="/favicon.ico" />
  ${THEME_LANG_INIT_SCRIPT}
  <style>
    ${SHARED_THEME_CSS}
    * { box-sizing: border-box; }
    body { margin:0; background:var(--bg); color:var(--text); font-family: var(--sans); font-size:13.5px; }
    .container { max-width: 1120px; margin: 0 auto; padding: 20px 18px 56px; }
    .topbar { display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:12px; padding:12px 16px; background:var(--surface); border:1px solid var(--border); border-radius:12px; margin-bottom:18px; }
    .stack { display:flex; flex-direction:column; gap:16px; }
    .card { background:var(--surface); border:1px solid var(--border); border-radius:12px; padding:18px 20px; }
    .card h2 { margin:0 0 10px; font-size:16px; }
    .mono { font-family: var(--mono); }
    .accent { color: var(--accent); }
    .pill { display:inline-block; padding:2px 8px; border-radius:6px; border:1px solid var(--border); background:var(--surface-2); font-family:var(--mono); font-size:11px; color:var(--muted); }
    .badge { display:inline-flex; align-items:center; gap:5px; padding:2px 8px; border-radius:6px; font-size:11px; font-weight:600; border:1px solid transparent; }
    .badge-ok { color:var(--ok-text); background:var(--ok-bg); border-color:var(--ok-border); }
    .badge-err { color:var(--err-text); background:var(--err-bg); border-color:var(--err-border); }
    .btn { display:inline-flex; align-items:center; gap:6px; padding:8px 13px; border-radius:8px; border:1px solid var(--border); background:var(--surface-2); color:var(--text); font-size:12.5px; font-weight:600; cursor:pointer; text-decoration:none; }
    .btn:hover { opacity:0.9; }
    .btn-primary { background:var(--primary-bg); color:var(--primary-text); border-color:var(--primary-bg); }
    .btn-sm { padding:5px 10px; font-size:11.5px; }
    .input-mono { width:100%; padding:8px 10px; border-radius:8px; border:1px solid var(--border); background:var(--surface-2); color:var(--text); font-family:var(--mono); font-size:12.5px; }
    table { width:100%; border-collapse:collapse; font-size:12.5px; }
    th { text-align:left; font-size:11px; color:var(--dim); padding:7px 8px; border-bottom:1px solid var(--border); text-transform:uppercase; }
    td { padding:8px; border-bottom:1px solid var(--border); }
    tr:last-child td { border-bottom:none; }
  </style>
</head>
<body>
  <div class="container">
    <header class="topbar">
      <div style="display:flex;align-items:center;gap:10px;">
        <img src="/icon.png" alt="MCP Hub" width="34" height="34" style="border-radius:8px;border:1px solid var(--border);" />
        <div>
          <div style="font-weight:700;font-size:15px;">Personal MCP Dashboard</div>
          <div style="font-size:11.5px;color:var(--muted);">${escapeHtmlAttr(params.email)}</div>
        </div>
      </div>
      <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
        <button id="lang-toggle" type="button" class="btn btn-sm" onclick="toggleLang()">${SVG_ICONS.globe} <span id="lang-label">EN</span></button>
        <button id="theme-toggle" type="button" class="btn btn-sm" onclick="toggleTheme()"></button>
        <a href="/" class="btn btn-sm" data-i18n-en="Public Home" data-i18n-id="Beranda Publik">Public Home</a>
        <a href="/dashboard/logout" class="btn btn-sm" data-i18n-en="Sign Out" data-i18n-id="Keluar">Sign Out</a>
      </div>
    </header>

    ${flashBox}
    ${noticeBox}
    ${errBox}

    <div class="stack">
      <!-- Card 1: Quick Connect -->
      <section class="card">
        <h2 data-i18n-en="1. Quick Connect &amp; Personal Access Token" data-i18n-id="1. Quick Connect &amp; Personal Access Token">1. Quick Connect &amp; Personal Access Token</h2>
        <p style="margin:0 0 12px;color:var(--muted);" data-i18n-en="Paste this MCP URL into your AI client. To unlock private tools (Telegram, n8n, or project blueprints), generate a token below and pass it in the Authorization: Bearer &lt;token&gt; header." data-i18n-id="Tempelkan URL MCP di bawah ini ke aplikasi AI Anda. Untuk membuka alat pribadi (Telegram, n8n, atau arsip blueprint), buat token di bawah lalu kirim melalui header Authorization: Bearer &lt;token&gt;.">
          Paste this MCP URL into your AI client. To unlock private tools (Telegram, n8n, or project blueprints), generate a token below and pass it in the <span class="mono">Authorization: Bearer &lt;token&gt;</span> header.
        </p>
        <div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(280px,1fr));gap:14px;align-items:end;">
          <div>
            <label style="display:block;font-size:11.5px;color:var(--dim);margin-bottom:4px;" data-i18n-en="Public / CLI MCP URL (Zero-Auth + Bearer Header)" data-i18n-id="URL MCP Publik / CLI (Zero-Auth + Header Bearer)">Public / CLI MCP URL (Zero-Auth + Bearer Header)</label>
            <div style="display:flex;gap:8px;">
              <input id="dash-mcp-url" class="input-mono accent" type="text" readonly value="${escapeHtmlAttr(mcpUrl)}" />
              <button type="button" class="btn" onclick="copyById('dash-mcp-url', this)">${SVG_ICONS.copy} <span data-i18n-en="Copy" data-i18n-id="Salin">Copy</span></button>
            </div>
          </div>
          <div>
            <label style="display:block;font-size:11.5px;color:var(--dim);margin-bottom:4px;" data-i18n-en="Web AI OAuth URL (Gemini Connected Apps / Claude Web)" data-i18n-id="URL OAuth Web AI (Gemini Connected Apps / Claude Web)">Web AI OAuth URL (Gemini Connected Apps / Claude Web)</label>
            <div style="display:flex;gap:8px;">
              <input id="dash-mcp-oauth-url" class="input-mono accent" type="text" readonly value="${escapeHtmlAttr(`${mcpUrl}/oauth`)}" />
              <button type="button" class="btn" onclick="copyById('dash-mcp-oauth-url', this)">${SVG_ICONS.copy} <span data-i18n-en="Copy" data-i18n-id="Salin">Copy</span></button>
            </div>
          </div>
          <form method="POST" action="/dashboard/tokens" style="display:flex;gap:8px;align-items:end;margin:0;">
            <div style="flex:1;">
              <label for="tok-label" style="display:block;font-size:11.5px;color:var(--dim);margin-bottom:4px;" data-i18n-en="Create New Token" data-i18n-id="Buat Token Baru">Create New Token</label>
              <input id="tok-label" name="label" class="input-mono" type="text" required placeholder="Device label (e.g. work-laptop)" />
            </div>
            <button type="submit" class="btn btn-primary" data-i18n-en="Generate Token" data-i18n-id="Buat Token">Generate Token</button>
          </form>
        </div>
      </section>

      <!-- Card 2: Encrypted Private Integration Settings -->
      <section class="card">
        <div style="display:flex;justify-content:space-between;align-items:center;flex-wrap:wrap;gap:8px;margin-bottom:8px;">
          <h2 style="margin:0;" data-i18n-en="2. Encrypted Private Integration Settings" data-i18n-id="2. Pengaturan Integrasi Privat Terenkripsi">2. Encrypted Private Integration Settings</h2>
          <span class="badge badge-ok">${SVG_ICONS.shield} <span data-i18n-en="AES-256-GCM Encrypted" data-i18n-id="Terenkripsi AES-256-GCM">AES-256-GCM Encrypted</span></span>
        </div>
        <p style="margin:0 0 14px;color:var(--muted);" data-i18n-en="All credentials are encrypted with AES-256-GCM before storage and are never sent back in plaintext. Leave secret fields blank to keep existing values." data-i18n-id="Semua token di sini dienkripsi dengan AES-256-GCM sebelum disimpan dan tidak pernah dikirim ulang secara terbuka. Kosongkan kolom token jika tidak ingin mengubahnya.">
          All credentials are encrypted with AES-256-GCM before storage and are never sent back in plaintext. Leave secret fields blank to keep existing values.
        </p>
        <form method="POST" action="/dashboard/config" style="display:grid;grid-template-columns:repeat(auto-fit,minmax(260px,1fr));gap:12px;">
          <div>
            <div style="display:flex;justify-content:space-between;margin-bottom:4px;font-size:12px;color:var(--muted);">
              <label for="tg-token">Telegram Bot Token</label>
              ${params.vaultView.has_telegram_bot_token ? `<span class="mono" style="color:var(--ok-text);">Saved (${escapeHtmlAttr(params.vaultView.telegram_bot_token_masked)})</span>` : '<span style="color:var(--dim);">Not set</span>'}
            </div>
            <input id="tg-token" name="telegram_bot_token" class="input-mono" type="password" placeholder="${params.vaultView.has_telegram_bot_token ? '•••••••• (leave blank to keep)' : '123456789:ABC...'}" />
          </div>
          <div>
            <label for="tg-chat" style="display:block;margin-bottom:4px;font-size:12px;color:var(--muted);">Telegram Chat ID</label>
            <input id="tg-chat" name="telegram_chat_id" class="input-mono" type="text" value="${escapeHtmlAttr(params.vaultView.telegram_chat_id)}" placeholder="987654321" />
          </div>
          <div>
            <label for="n8n-url" style="display:block;margin-bottom:4px;font-size:12px;color:var(--muted);">n8n Webhook Base URL</label>
            <input id="n8n-url" name="n8n_webhook_base_url" class="input-mono" type="url" value="${escapeHtmlAttr(params.vaultView.n8n_webhook_base_url)}" placeholder="https://n8n.yourdomain.com" />
          </div>
          <div>
            <div style="display:flex;justify-content:space-between;margin-bottom:4px;font-size:12px;color:var(--muted);">
              <label for="n8n-sec">n8n Webhook Secret (Optional)</label>
              ${params.vaultView.has_n8n_webhook_secret ? `<span class="mono" style="color:var(--ok-text);">Saved (${escapeHtmlAttr(params.vaultView.n8n_webhook_secret_masked)})</span>` : '<span style="color:var(--dim);">Optional</span>'}
            </div>
            <input id="n8n-sec" name="n8n_webhook_secret" class="input-mono" type="password" placeholder="${params.vaultView.has_n8n_webhook_secret ? '•••••••• (leave blank to keep)' : 'Optional secret header'}" />
          </div>
          <div style="grid-column:1 / -1;">
            <label for="mon-urls" style="display:block;margin-bottom:4px;font-size:12px;color:var(--muted);" data-i18n-en="Monitored URLs (comma-separated)" data-i18n-id="Daftar URL Pemantauan Pribadi (pisahkan dengan koma)">Monitored URLs (comma-separated)</label>
            <input id="mon-urls" name="monitored_urls" class="input-mono" type="text" value="${escapeHtmlAttr(params.vaultView.monitored_urls_csv)}" placeholder="https://mysite.com, https://api.mysite.com" />
          </div>
          <div style="grid-column:1 / -1;display:flex;gap:8px;flex-wrap:wrap;">
            <button type="submit" class="btn btn-primary" data-i18n-en="Save Settings" data-i18n-id="Simpan Konfigurasi">Save Settings</button>
          </div>
        </form>
        <div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:10px;">
          <form method="POST" action="/dashboard/config/test-telegram" style="margin:0;">
            <button type="submit" class="btn" data-i18n-en="Test Telegram Connection" data-i18n-id="Test Koneksi Telegram">Test Telegram Connection</button>
          </form>
          <form method="POST" action="/dashboard/config/delete" style="margin:0;">
            <button type="submit" class="btn" style="color:var(--err-text);" data-i18n-en="Delete Settings" data-i18n-id="Hapus Konfigurasi">Delete Settings</button>
          </form>
        </div>
      </section>

      <!-- Card 3: Active Tokens & Usage Logs -->
      <section class="card">
        <h2 data-i18n-en="3. Active Tokens &amp; Recent Usage Logs" data-i18n-id="3. Daftar Token Aktif &amp; Log Penggunaan Terbaru">3. Active Tokens &amp; Recent Usage Logs</h2>
        <div style="display:flex;gap:12px;flex-wrap:wrap;margin-bottom:14px;">
          <span class="pill">Total Requests: ${usage.total_requests}</span>
          <span class="pill">Public: ${usage.public_requests}</span>
          <span class="pill">Bearer Token: ${usage.bearer_requests}</span>
          <span class="pill">Rate Limited (429): ${usage.rate_limited}</span>
        </div>
        <h3 style="font-size:13px;color:var(--muted);margin:0 0 8px;" data-i18n-en="Your Personal Tokens" data-i18n-id="Token Pribadi Anda">Your Personal Tokens</h3>
        <div style="overflow-x:auto;margin-bottom:18px;">
          <table>
            <thead><tr><th>Label</th><th>Prefix</th><th>Status</th><th>Created</th><th></th></tr></thead>
            <tbody>${tokenRows}</tbody>
          </table>
        </div>
        <h3 style="font-size:13px;color:var(--muted);margin:0 0 8px;" data-i18n-en="Recent Request Activity" data-i18n-id="Aktivitas Request Terbaru">Recent Request Activity</h3>
        <div style="overflow-x:auto;">
          <table>
            <thead><tr><th>Timestamp</th><th>Method</th><th>Mode</th><th>IP Hash</th><th>Status</th></tr></thead>
            <tbody>${logRows}</tbody>
          </table>
        </div>
      </section>
    </div>
  </div>
  <script>
    ${I18N_CLIENT_SCRIPT}
    function copyById(id, btn) {
      var el = document.getElementById(id);
      if (navigator.clipboard) navigator.clipboard.writeText(el.value);
      var old = btn.innerHTML;
      btn.textContent = (document.documentElement.getAttribute('data-lang') === 'id') ? 'Tersalin!' : 'Copied!';
      setTimeout(function () { btn.innerHTML = old; }, 1200);
    }
  </script>
</body>
</html>`;
}

export function createDashboardRouter(): Hono<{ Bindings: HttpBindings }> {
  const router = new Hono<{ Bindings: HttpBindings }>();

  router.get('/dashboard', async (c) => {
    const env = getEnv();
    const rawSession = getCookie(c, DASH_SESSION_COOKIE);
    const session = rawSession
      ? verifyDashboardSessionToken(rawSession, env.MCP_SECRET_TOKEN)
      : null;

    if (!session) {
      const showAdmin = c.req.query('admin') === '1';
      const authError = c.req.query('auth_error');
      return c.html(
        renderAuthPage({
          googleUrl: buildSupabaseGoogleLoginUrl(env),
          showAdmin,
          ...(authError ? { error: authError } : {}),
        }),
      );
    }

    const newToken = getCookie(c, NEW_TOKEN_FLASH_COOKIE);
    if (newToken) {
      deleteCookie(c, NEW_TOKEN_FLASH_COOKIE, { path: '/' });
    }

    const notice = getCookie(c, CONFIG_NOTICE_COOKIE);
    if (notice) {
      deleteCookie(c, CONFIG_NOTICE_COOKIE, { path: '/' });
    }

    let tokens: PersonalTokenRow[] = [];
    let vaultView = toMaskedVaultView(null);
    let dbError: string | undefined;
    try {
      const [toks, userCfg] = await Promise.all([
        getDatabase().listPersonalTokens(session.email),
        getUserVaultConfig(session.email, env),
      ]);
      tokens = toks;
      vaultView = toMaskedVaultView(userCfg);
    } catch (err) {
      dbError = err instanceof Error ? err.message : String(err);
    }

    return c.html(
      renderDashboardHtml({
        email: session.email,
        role: session.role,
        loginAt: session.loginAt,
        env,
        tokens,
        vaultView,
        newToken,
        notice,
        error: dbError,
      }),
    );
  });

  router.get('/dashboard/auth/callback', async (c) => {
    const env = getEnv();
    const queryErr = c.req.query('error_description') || c.req.query('error');
    if (queryErr) {
      return c.html(
        renderAuthPage({
          googleUrl: buildSupabaseGoogleLoginUrl(env),
          error: `Google sign-in failed: ${queryErr}`,
        }),
        400,
      );
    }

    const accessToken = c.req.query('access_token');
    if (!accessToken) {
      return c.html(renderGoogleCallbackBridgeHtml());
    }

    try {
      const apiKey = env.SUPABASE_ANON_KEY || env.SUPABASE_SERVICE_ROLE_KEY;
      const userRes = await fetch(`${env.SUPABASE_URL.replace(/\/+$/, '')}/auth/v1/user`, {
        headers: {
          Authorization: `Bearer ${accessToken}`,
          apikey: apiKey,
        },
        signal: AbortSignal.timeout(10_000),
      });

      if (!userRes.ok) {
        return c.html(
          renderAuthPage({
            googleUrl: buildSupabaseGoogleLoginUrl(env),
            error: 'Google session verification failed. Please try signing in again.',
          }),
          401,
        );
      }

      const userData = (await userRes.json()) as { email?: string };
      const email = (userData.email ?? '').trim().toLowerCase();
      if (!email) {
        return c.html(
          renderAuthPage({
            googleUrl: buildSupabaseGoogleLoginUrl(env),
            error: 'Email address was not returned by your Google account.',
          }),
          400,
        );
      }

      const sessionToken = createDashboardSessionToken(email, 'user', env.MCP_SECRET_TOKEN);
      setCookie(c, DASH_SESSION_COOKIE, sessionToken, cookieOpts(env, 7 * 86400));
      return c.redirect('/dashboard', 302);
    } catch (err) {
      return c.html(
        renderAuthPage({
          googleUrl: buildSupabaseGoogleLoginUrl(env),
          error: `Failed to verify Google sign-in: ${err instanceof Error ? err.message : String(err)}`,
        }),
        502,
      );
    }
  });

  router.post('/dashboard/auth/login', async (c) => {
    const env = getEnv();
    const body = await c.req.parseBody();
    const email = typeof body.email === 'string' ? body.email.trim().toLowerCase() : '';
    const password = typeof body.password === 'string' ? body.password : '';

    if (password && timingSafeEqualStr(password, env.MCP_SECRET_TOKEN)) {
      const token = createDashboardSessionToken(
        email || 'admin@mcp.nour.web.id',
        'admin',
        env.MCP_SECRET_TOKEN,
      );
      setCookie(c, DASH_SESSION_COOKIE, token, cookieOpts(env, 7 * 86400));
      return c.redirect('/dashboard', 302);
    }

    if (!email || !password) {
      return c.html(
        renderAuthPage({
          googleUrl: buildSupabaseGoogleLoginUrl(env),
          error: 'Email and password are required.',
        }),
        400,
      );
    }

    try {
      const apiKey = env.SUPABASE_ANON_KEY || env.SUPABASE_SERVICE_ROLE_KEY;
      const res = await fetch(
        `${env.SUPABASE_URL.replace(/\/+$/, '')}/auth/v1/token?grant_type=password`,
        {
          method: 'POST',
          headers: {
            'Content-Type': 'application/json',
            apikey: apiKey,
          },
          body: JSON.stringify({ email, password }),
          signal: AbortSignal.timeout(10_000),
        },
      );
      if (!res.ok) {
        return c.html(
          renderAuthPage({
            googleUrl: buildSupabaseGoogleLoginUrl(env),
            error: 'Invalid email or password.',
          }),
          401,
        );
      }
      const token = createDashboardSessionToken(email, 'user', env.MCP_SECRET_TOKEN);
      setCookie(c, DASH_SESSION_COOKIE, token, cookieOpts(env, 7 * 86400));
      return c.redirect('/dashboard', 302);
    } catch (err) {
      return c.html(
        renderAuthPage({
          googleUrl: buildSupabaseGoogleLoginUrl(env),
          error: `Sign in failed: ${err instanceof Error ? err.message : String(err)}`,
        }),
        502,
      );
    }
  });

  router.post('/dashboard/auth/register', async (c) => {
    const env = getEnv();
    const body = await c.req.parseBody();
    const email = typeof body.email === 'string' ? body.email.trim().toLowerCase() : '';
    const password = typeof body.password === 'string' ? body.password : '';

    if (!email || password.length < 6) {
      return c.html(
        renderAuthPage({
          googleUrl: buildSupabaseGoogleLoginUrl(env),
          error: 'Valid email and password (minimum 6 characters) are required.',
        }),
        400,
      );
    }

    try {
      const apiKey = env.SUPABASE_ANON_KEY || env.SUPABASE_SERVICE_ROLE_KEY;
      const res = await fetch(`${env.SUPABASE_URL.replace(/\/+$/, '')}/auth/v1/signup`, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          apikey: apiKey,
        },
        body: JSON.stringify({ email, password }),
        signal: AbortSignal.timeout(10_000),
      });
      if (!res.ok) {
        const txt = await res.text();
        return c.html(
          renderAuthPage({
            googleUrl: buildSupabaseGoogleLoginUrl(env),
            error: `Registration failed: ${txt}`,
          }),
          400,
        );
      }
      return c.html(
        renderAuthPage({
          googleUrl: buildSupabaseGoogleLoginUrl(env),
          notice: 'Account created successfully. Please sign in with your email and password.',
        }),
      );
    } catch (err) {
      return c.html(
        renderAuthPage({
          googleUrl: buildSupabaseGoogleLoginUrl(env),
          error: `Registration failed: ${err instanceof Error ? err.message : String(err)}`,
        }),
        502,
      );
    }
  });

  router.get('/dashboard/logout', (c) => {
    deleteCookie(c, DASH_SESSION_COOKIE, { path: '/' });
    deleteCookie(c, NEW_TOKEN_FLASH_COOKIE, { path: '/' });
    deleteCookie(c, CONFIG_NOTICE_COOKIE, { path: '/' });
    return c.redirect('/dashboard', 302);
  });

  router.post('/dashboard/config', async (c) => {
    const env = getEnv();
    const rawSession = getCookie(c, DASH_SESSION_COOKIE);
    const session = rawSession
      ? verifyDashboardSessionToken(rawSession, env.MCP_SECRET_TOKEN)
      : null;

    if (!session) {
      return c.json({ error: 'Unauthorized' }, 401);
    }

    const contentType = c.req.header('content-type') ?? '';
    let input: Record<string, string> = {};
    if (contentType.includes('application/json')) {
      const json = (await c.req.json()) as Record<string, unknown>;
      for (const [k, v] of Object.entries(json)) {
        if (typeof v === 'string') input[k] = v;
      }
    } else {
      const body = await c.req.parseBody();
      for (const [k, v] of Object.entries(body)) {
        if (typeof v === 'string') input[k] = v;
      }
    }

    const existing = (await getUserVaultConfig(session.email, env)) ?? {};
    const newTgToken = input.telegram_bot_token?.trim();
    const newN8nSecret = input.n8n_webhook_secret?.trim();
    const monitoredUrls = (input.monitored_urls ?? '')
      .split(',')
      .map((u) => u.trim())
      .filter((u) => u.length > 0);

    const updated: UserIntegrationConfig = {
      telegram_bot_token: newTgToken || existing.telegram_bot_token,
      telegram_chat_id: input.telegram_chat_id?.trim() ?? existing.telegram_chat_id ?? '',
      n8n_webhook_base_url:
        input.n8n_webhook_base_url?.trim() ?? existing.n8n_webhook_base_url ?? '',
      n8n_webhook_secret: newN8nSecret || existing.n8n_webhook_secret,
      monitored_urls: monitoredUrls,
    };

    await saveUserVaultConfig(session.email, updated, env);

    const accept = c.req.header('accept') ?? '';
    if (accept.includes('application/json')) {
      return c.json({ saved: true, view: toMaskedVaultView(updated) });
    }

    setCookie(
      c,
      CONFIG_NOTICE_COOKIE,
      'Settings encrypted and saved successfully.',
      cookieOpts(env, 60),
    );
    return c.redirect('/dashboard', 302);
  });

  router.post('/dashboard/config/test-telegram', async (c) => {
    const env = getEnv();
    const rawSession = getCookie(c, DASH_SESSION_COOKIE);
    const session = rawSession
      ? verifyDashboardSessionToken(rawSession, env.MCP_SECRET_TOKEN)
      : null;

    if (!session) {
      return c.json({ error: 'Unauthorized' }, 401);
    }

    const cfg = await getUserVaultConfig(session.email, env);
    if (!cfg?.telegram_bot_token || !cfg?.telegram_chat_id) {
      setCookie(
        c,
        CONFIG_NOTICE_COOKIE,
        'Telegram test failed: Telegram Bot Token and Chat ID are not configured.',
        cookieOpts(env, 60),
      );
      return c.redirect('/dashboard', 302);
    }

    try {
      await sendTelegramMessage({
        title: 'Personal MCP Hub Connection Test',
        bodyHtml: `Telegram connection for <code>${escapeHtmlAttr(session.email)}</code> succeeded!`,
        botToken: cfg.telegram_bot_token,
        chatId: cfg.telegram_chat_id,
      });
      setCookie(
        c,
        CONFIG_NOTICE_COOKIE,
        'Test message sent to your Telegram successfully.',
        cookieOpts(env, 60),
      );
    } catch (err) {
      setCookie(
        c,
        CONFIG_NOTICE_COOKIE,
        `Failed to send Telegram test: ${err instanceof Error ? err.message : String(err)}`,
        cookieOpts(env, 60),
      );
    }
    return c.redirect('/dashboard', 302);
  });

  router.post('/dashboard/config/delete', async (c) => {
    const env = getEnv();
    const rawSession = getCookie(c, DASH_SESSION_COOKIE);
    const session = rawSession
      ? verifyDashboardSessionToken(rawSession, env.MCP_SECRET_TOKEN)
      : null;

    if (!session) {
      return c.json({ error: 'Unauthorized' }, 401);
    }

    await deleteUserVaultConfig(session.email);

    const accept = c.req.header('accept') ?? '';
    if (accept.includes('application/json')) {
      return c.json({ deleted: true });
    }

    setCookie(c, CONFIG_NOTICE_COOKIE, 'Your private settings have been deleted.', cookieOpts(env, 60));
    return c.redirect('/dashboard', 302);
  });

  router.post('/dashboard/tokens', async (c) => {
    const env = getEnv();
    const rawSession = getCookie(c, DASH_SESSION_COOKIE);
    const session = rawSession
      ? verifyDashboardSessionToken(rawSession, env.MCP_SECRET_TOKEN)
      : null;

    if (!session) {
      return c.json({ error: 'Unauthorized' }, 401);
    }

    const contentType = c.req.header('content-type') ?? '';
    let label = 'default-token';
    if (contentType.includes('application/json')) {
      const json = (await c.req.json()) as { label?: string };
      if (json.label?.trim()) label = json.label.trim();
    } else {
      const body = await c.req.parseBody();
      if (typeof body.label === 'string' && body.label.trim()) label = body.label.trim();
    }

    const rawToken = createPersonalAccessToken(session.email, env.MCP_SECRET_TOKEN);
    const record = await getDatabase().createPersonalTokenRecord({
      user_email: session.email,
      label,
      token_hash: hashToken(rawToken),
      token_prefix: rawToken.slice(0, 12),
    });

    const accept = c.req.header('accept') ?? '';
    if (accept.includes('application/json')) {
      return c.json({ token: rawToken, record }, 201);
    }

    setCookie(c, NEW_TOKEN_FLASH_COOKIE, rawToken, cookieOpts(env, 60));
    return c.redirect('/dashboard', 302);
  });

  router.post('/dashboard/tokens/:id/revoke', async (c) => {
    const env = getEnv();
    const rawSession = getCookie(c, DASH_SESSION_COOKIE);
    const session = rawSession
      ? verifyDashboardSessionToken(rawSession, env.MCP_SECRET_TOKEN)
      : null;

    if (!session) {
      return c.json({ error: 'Unauthorized' }, 401);
    }

    const tokenId = Number(c.req.param('id'));
    if (!Number.isInteger(tokenId) || tokenId <= 0) {
      return c.json({ error: 'Invalid token ID' }, 400);
    }

    const revoked = await getDatabase().revokePersonalToken(tokenId, session.email);

    const accept = c.req.header('accept') ?? '';
    if (accept.includes('application/json')) {
      return c.json({ revoked, id: tokenId });
    }
    return c.redirect('/dashboard', 302);
  });

  return router;
}
