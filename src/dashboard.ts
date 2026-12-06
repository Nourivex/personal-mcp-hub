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

const THEME_INIT_SCRIPT = `<script>
(function () {
  var saved = localStorage.getItem('mcp-theme');
  var preferDark = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches;
  document.documentElement.setAttribute('data-theme', saved || (preferDark ? 'dark' : 'light'));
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
        <div style="font-size:12px;font-weight:600;color:var(--muted);margin-bottom:8px;">Akses Pengelola</div>
        <form method="POST" action="/dashboard/auth/login">
          <input name="email" type="hidden" value="admin@mcp.nour.web.id" />
          <label for="admin-pass">Passkey</label>
          <input id="admin-pass" name="password" type="password" required placeholder="Masukkan passkey pengelola" />
          <button type="submit" class="btn-alt">Masuk sebagai Pengelola</button>
        </form>
      </div>`
    : '';

  return `<!DOCTYPE html>
<html lang="id">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Masuk — Personal MCP Hub</title>
  <link rel="icon" href="/favicon.ico" />
  ${THEME_INIT_SCRIPT}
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
    <div style="display:flex;align-items:center;justify-content:space-between;margin-bottom:16px;">
      <div style="display:flex;align-items:center;gap:12px;">
        <img src="/icon.png" alt="MCP Hub" width="40" height="40" style="border-radius:10px;border:1px solid var(--border);" />
        <div>
          <div style="font-size:16px;font-weight:700;">Personal MCP Dashboard</div>
          <div style="font-size:12px;color:var(--muted);">Kelola Token &amp; Integrasi Pribadi</div>
        </div>
      </div>
      <button id="theme-toggle" type="button" class="btn-alt" style="width:auto;padding:6px 10px;font-size:12px;" onclick="toggleTheme()">Theme</button>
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
      Masuk dengan Google
    </a>

    <div class="tabs">
      <button id="tab-login" type="button" class="tab-btn active" onclick="switchAuthTab('login')">Masuk dengan Email</button>
      <button id="tab-reg" type="button" class="tab-btn" onclick="switchAuthTab('reg')">Daftar Akun Baru</button>
    </div>

    <div id="panel-login" class="panel active">
      <form method="POST" action="/dashboard/auth/login" autocomplete="on">
        <label for="login-email">Alamat Email</label>
        <input id="login-email" name="email" type="email" autocomplete="email" required placeholder="nama@email.com" />
        <label for="login-pass">Kata Sandi</label>
        <input id="login-pass" name="password" type="password" autocomplete="current-password" required placeholder="••••••••" />
        <button type="submit" class="btn">Masuk</button>
      </form>
    </div>

    <div id="panel-reg" class="panel">
      <form method="POST" action="/dashboard/auth/register" autocomplete="on">
        <label for="reg-email">Alamat Email</label>
        <input id="reg-email" name="email" type="email" autocomplete="email" required placeholder="nama@email.com" />
        <label for="reg-pass">Buat Kata Sandi (minimal 6 karakter)</label>
        <input id="reg-pass" name="password" type="password" autocomplete="new-password" minlength="6" required placeholder="••••••••" />
        <button type="submit" class="btn">Buat Akun</button>
      </form>
    </div>

    ${adminSection}

    <div style="margin-top:16px;text-align:center;">
      <a href="/" style="font-size:12.5px;color:var(--muted);text-decoration:none;">&larr; Kembali ke Beranda</a>
    </div>
  </div>
  <script>
    function updateThemeBtn() {
      var cur = document.documentElement.getAttribute('data-theme') || 'light';
      document.getElementById('theme-toggle').textContent = cur === 'dark' ? '☀️ Light' : '🌙 Dark';
    }
    function toggleTheme() {
      var cur = document.documentElement.getAttribute('data-theme') || 'light';
      var next = cur === 'dark' ? 'light' : 'dark';
      document.documentElement.setAttribute('data-theme', next);
      localStorage.setItem('mcp-theme', next);
      updateThemeBtn();
    }
    function switchAuthTab(mode) {
      document.getElementById('tab-login').classList.toggle('active', mode === 'login');
      document.getElementById('tab-reg').classList.toggle('active', mode === 'reg');
      document.getElementById('panel-login').classList.toggle('active', mode === 'login');
      document.getElementById('panel-reg').classList.toggle('active', mode === 'reg');
    }
    updateThemeBtn();
  </script>
</body>
</html>`;
}

function renderGoogleCallbackBridgeHtml(): string {
  return `<!DOCTYPE html>
<html lang="id">
<head>
  <meta charset="utf-8" />
  <title>Memverifikasi Akun Google...</title>
  ${THEME_INIT_SCRIPT}
  <style>${SHARED_THEME_CSS}</style>
</head>
<body style="font-family:var(--sans);background:var(--bg);color:var(--text);display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0;">
  <div id="status" style="font-size:14px;color:var(--muted);">Menyelesaikan login Google...</div>
  <script>
    (function () {
      var hash = window.location.hash ? window.location.hash.substring(1) : '';
      var params = new URLSearchParams(hash);
      var accessToken = params.get('access_token');
      var err = params.get('error_description') || params.get('error');
      if (accessToken) {
        window.location.replace('/dashboard/auth/callback?access_token=' + encodeURIComponent(accessToken));
      } else if (err) {
        document.getElementById('status').textContent = 'Login Google dibatalkan: ' + err;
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
        <div style="font-size:12.5px;font-weight:600;color:var(--ok-text);margin-bottom:6px;">Token Baru Dibuat (salin sekarang, tidak ditampilkan ulang):</div>
        <div style="display:flex;gap:8px;">
          <input id="new-tok" class="input-mono" type="text" readonly value="${escapeHtmlAttr(params.newToken)}" />
          <button type="button" class="btn" onclick="copyById('new-tok', this)">Salin</button>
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
      ? '<tr><td colspan="5" style="color:var(--dim);">Belum ada token aktif. Buat token di Kartu 1 untuk membuka akses integrasi pribadi.</td></tr>'
      : params.tokens
          .map(
            (t) => `<tr>
              <td style="font-weight:600;">${escapeHtmlAttr(t.label)}</td>
              <td class="mono accent">${escapeHtmlAttr(t.token_prefix)}...</td>
              <td>${t.is_revoked ? '<span class="badge badge-err">Dicabut</span>' : '<span class="badge badge-ok">Aktif</span>'}</td>
              <td class="mono" style="color:var(--dim);font-size:11px;">${escapeHtmlAttr(t.created_at)}</td>
              <td style="text-align:right;">
                ${
                  t.is_revoked
                    ? '-'
                    : `<form method="POST" action="/dashboard/tokens/${t.id}/revoke" style="margin:0;">
                        <button type="submit" class="btn btn-sm">Cabut</button>
                      </form>`
                }
              </td>
            </tr>`,
          )
          .join('');

  const logRows =
    usage.recent_logs.length === 0
      ? '<tr><td colspan="5" style="color:var(--dim);">Belum ada aktivitas pemakaian tercatat.</td></tr>'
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
<html lang="id">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Dashboard — Personal MCP Hub</title>
  <link rel="icon" href="/favicon.ico" />
  ${THEME_INIT_SCRIPT}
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
    .badge { display:inline-block; padding:2px 8px; border-radius:6px; font-size:11px; font-weight:600; border:1px solid transparent; }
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
          <div style="font-weight:700;font-size:15px;">Dashboard Personal MCP</div>
          <div style="font-size:11.5px;color:var(--muted);">${escapeHtmlAttr(params.email)}</div>
        </div>
      </div>
      <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
        <button id="theme-toggle" type="button" class="btn btn-sm" onclick="toggleTheme()">Theme</button>
        <a href="/" class="btn btn-sm">Beranda Publik</a>
        <a href="/dashboard/logout" class="btn btn-sm">Keluar</a>
      </div>
    </header>

    ${flashBox}
    ${noticeBox}
    ${errBox}

    <div class="stack">
      <!-- Kartu 1: Quick Connect -->
      <section class="card">
        <h2>1. Quick Connect &amp; Personal Access Token</h2>
        <p style="margin:0 0 12px;color:var(--muted);">
          Tempelkan URL MCP di bawah ini ke aplikasi AI Anda. Jika Anda ingin menggunakan alat pribadi (Telegram, n8n, atau arsip blueprint), buat token di bawah lalu masukkan sebagai header <span class="mono">Authorization: Bearer &lt;token&gt;</span>.
        </p>
        <div style="display:grid;grid-template-columns:repeat(auto-fit,minmax(280px,1fr));gap:14px;align-items:end;">
          <div>
            <label style="display:block;font-size:11.5px;color:var(--dim);margin-bottom:4px;">URL Server MCP</label>
            <div style="display:flex;gap:8px;">
              <input id="dash-mcp-url" class="input-mono accent" type="text" readonly value="${escapeHtmlAttr(mcpUrl)}" />
              <button type="button" class="btn" onclick="copyById('dash-mcp-url', this)">Salin</button>
            </div>
          </div>
          <form method="POST" action="/dashboard/tokens" style="display:flex;gap:8px;align-items:end;margin:0;">
            <div style="flex:1;">
              <label for="tok-label" style="display:block;font-size:11.5px;color:var(--dim);margin-bottom:4px;">Buat Token Baru</label>
              <input id="tok-label" name="label" class="input-mono" type="text" required placeholder="Nama perangkat (misal: laptop-kerja)" />
            </div>
            <button type="submit" class="btn btn-primary">Buat Token</button>
          </form>
        </div>
      </section>

      <!-- Kartu 2: Pengaturan Integrasi Privat Terenkripsi -->
      <section class="card">
        <div style="display:flex;justify-content:space-between;align-items:center;flex-wrap:wrap;gap:8px;margin-bottom:8px;">
          <h2 style="margin:0;">2. Pengaturan Integrasi Privat Terenkripsi</h2>
          <span class="badge badge-ok">Terenkripsi AES-256-GCM</span>
        </div>
        <p style="margin:0 0 14px;color:var(--muted);">
          Semua token di sini dienkripsi sebelum disimpan. Nilai yang sudah tersimpan tidak akan pernah ditampilkan ulang secara terbuka. Kosongkan kolom token jika tidak ingin mengubahnya.
        </p>
        <form method="POST" action="/dashboard/config" style="display:grid;grid-template-columns:repeat(auto-fit,minmax(260px,1fr));gap:12px;">
          <div>
            <div style="display:flex;justify-content:space-between;margin-bottom:4px;font-size:12px;color:var(--muted);">
              <label for="tg-token">Telegram Bot Token</label>
              ${params.vaultView.has_telegram_bot_token ? `<span class="mono" style="color:var(--ok-text);">Tersimpan (${escapeHtmlAttr(params.vaultView.telegram_bot_token_masked)})</span>` : '<span style="color:var(--dim);">Belum diatur</span>'}
            </div>
            <input id="tg-token" name="telegram_bot_token" class="input-mono" type="password" placeholder="${params.vaultView.has_telegram_bot_token ? '•••••••• (kosongkan jika tetap)' : '123456789:ABC...'}" />
          </div>
          <div>
            <label for="tg-chat" style="display:block;margin-bottom:4px;font-size:12px;color:var(--muted);">Telegram Chat ID</label>
            <input id="tg-chat" name="telegram_chat_id" class="input-mono" type="text" value="${escapeHtmlAttr(params.vaultView.telegram_chat_id)}" placeholder="987654321" />
          </div>
          <div>
            <label for="n8n-url" style="display:block;margin-bottom:4px;font-size:12px;color:var(--muted);">n8n Webhook Base URL</label>
            <input id="n8n-url" name="n8n_webhook_base_url" class="input-mono" type="url" value="${escapeHtmlAttr(params.vaultView.n8n_webhook_base_url)}" placeholder="https://n8n.domainanda.com" />
          </div>
          <div>
            <div style="display:flex;justify-content:space-between;margin-bottom:4px;font-size:12px;color:var(--muted);">
              <label for="n8n-sec">n8n Webhook Secret (Opsional)</label>
              ${params.vaultView.has_n8n_webhook_secret ? `<span class="mono" style="color:var(--ok-text);">Tersimpan (${escapeHtmlAttr(params.vaultView.n8n_webhook_secret_masked)})</span>` : '<span style="color:var(--dim);">Opsional</span>'}
            </div>
            <input id="n8n-sec" name="n8n_webhook_secret" class="input-mono" type="password" placeholder="${params.vaultView.has_n8n_webhook_secret ? '•••••••• (kosongkan jika tetap)' : 'Secret header opsional'}" />
          </div>
          <div style="grid-column:1 / -1;">
            <label for="mon-urls" style="display:block;margin-bottom:4px;font-size:12px;color:var(--muted);">Daftar URL Pemantauan Pribadi (pisahkan dengan koma)</label>
            <input id="mon-urls" name="monitored_urls" class="input-mono" type="text" value="${escapeHtmlAttr(params.vaultView.monitored_urls_csv)}" placeholder="https://websiteku.com, https://api.websiteku.com" />
          </div>
          <div style="grid-column:1 / -1;display:flex;gap:8px;flex-wrap:wrap;">
            <button type="submit" class="btn btn-primary">Simpan Konfigurasi</button>
          </div>
        </form>
        <div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:10px;">
          <form method="POST" action="/dashboard/config/test-telegram" style="margin:0;">
            <button type="submit" class="btn">Test Koneksi Telegram</button>
          </form>
          <form method="POST" action="/dashboard/config/delete" style="margin:0;">
            <button type="submit" class="btn" style="color:var(--err-text);">Hapus Konfigurasi</button>
          </form>
        </div>
      </section>

      <!-- Kartu 3: Daftar Token Aktif & Log Penggunaan Terbaru -->
      <section class="card">
        <h2>3. Daftar Token Aktif &amp; Log Penggunaan Terbaru</h2>
        <div style="display:flex;gap:12px;flex-wrap:wrap;margin-bottom:14px;">
          <span class="pill">Total Requests: ${usage.total_requests}</span>
          <span class="pill">Public: ${usage.public_requests}</span>
          <span class="pill">Bearer Token: ${usage.bearer_requests}</span>
          <span class="pill">Rate Limited (429): ${usage.rate_limited}</span>
        </div>
        <h3 style="font-size:13px;color:var(--muted);margin:0 0 8px;">Token Pribadi Anda</h3>
        <div style="overflow-x:auto;margin-bottom:18px;">
          <table>
            <thead><tr><th>Label</th><th>Prefix</th><th>Status</th><th>Dibuat</th><th></th></tr></thead>
            <tbody>${tokenRows}</tbody>
          </table>
        </div>
        <h3 style="font-size:13px;color:var(--muted);margin:0 0 8px;">Aktivitas Request Terbaru</h3>
        <div style="overflow-x:auto;">
          <table>
            <thead><tr><th>Waktu</th><th>Method</th><th>Mode</th><th>IP Hash</th><th>Status</th></tr></thead>
            <tbody>${logRows}</tbody>
          </table>
        </div>
      </section>
    </div>
  </div>
  <script>
    function updateThemeBtn() {
      var cur = document.documentElement.getAttribute('data-theme') || 'light';
      document.getElementById('theme-toggle').textContent = cur === 'dark' ? '☀️ Light' : '🌙 Dark';
    }
    function toggleTheme() {
      var cur = document.documentElement.getAttribute('data-theme') || 'light';
      var next = cur === 'dark' ? 'light' : 'dark';
      document.documentElement.setAttribute('data-theme', next);
      localStorage.setItem('mcp-theme', next);
      updateThemeBtn();
    }
    function copyById(id, btn) {
      var el = document.getElementById(id);
      if (navigator.clipboard) navigator.clipboard.writeText(el.value);
      var old = btn.textContent;
      btn.textContent = 'Tersalin!';
      setTimeout(function () { btn.textContent = old; }, 1200);
    }
    updateThemeBtn();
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
      return c.html(
        renderAuthPage({
          googleUrl: buildSupabaseGoogleLoginUrl(env),
          showAdmin,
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
            error: 'Verifikasi sesi Google gagal. Silakan coba masuk lagi.',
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
            error: 'Alamat email tidak ditemukan pada akun Google Anda.',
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
          error: `Gagal memverifikasi login Google: ${err instanceof Error ? err.message : String(err)}`,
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
          error: 'Email dan kata sandi wajib diisi.',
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
            error: 'Email atau kata sandi salah.',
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
          error: `Gagal masuk: ${err instanceof Error ? err.message : String(err)}`,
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
          error: 'Email valid dan kata sandi minimal 6 karakter wajib diisi.',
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
            error: `Registrasi gagal: ${txt}`,
          }),
          400,
        );
      }
      return c.html(
        renderAuthPage({
          googleUrl: buildSupabaseGoogleLoginUrl(env),
          notice: 'Akun berhasil dibuat. Silakan masuk dengan email dan kata sandi Anda.',
        }),
      );
    } catch (err) {
      return c.html(
        renderAuthPage({
          googleUrl: buildSupabaseGoogleLoginUrl(env),
          error: `Gagal mendaftar: ${err instanceof Error ? err.message : String(err)}`,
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
      'Konfigurasi berhasil dienkripsi dan disimpan.',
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
        'Gagal tes Telegram: Telegram Bot Token dan Chat ID belum diisi.',
        cookieOpts(env, 60),
      );
      return c.redirect('/dashboard', 302);
    }

    try {
      await sendTelegramMessage({
        title: 'Tes Koneksi Personal MCP Hub',
        bodyHtml: `Koneksi Telegram untuk akun <code>${escapeHtmlAttr(session.email)}</code> berhasil!`,
        botToken: cfg.telegram_bot_token,
        chatId: cfg.telegram_chat_id,
      });
      setCookie(
        c,
        CONFIG_NOTICE_COOKIE,
        'Pesan tes berhasil dikirim ke Telegram Anda.',
        cookieOpts(env, 60),
      );
    } catch (err) {
      setCookie(
        c,
        CONFIG_NOTICE_COOKIE,
        `Gagal mengirim tes Telegram: ${err instanceof Error ? err.message : String(err)}`,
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

    setCookie(c, CONFIG_NOTICE_COOKIE, 'Konfigurasi privat Anda telah dihapus.', cookieOpts(env, 60));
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
