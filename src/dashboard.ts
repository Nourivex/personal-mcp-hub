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

function renderAuthPage(params: { error?: string; notice?: string } = {}): string {
  const errBox = params.error
    ? `<div style="background:rgba(239,68,68,0.1);border:1px solid rgba(239,68,68,0.35);color:#FCA5A5;padding:10px 12px;border-radius:8px;margin-bottom:14px;font-size:12.5px;">${escapeHtmlAttr(params.error)}</div>`
    : '';
  const okBox = params.notice
    ? `<div style="background:rgba(16,185,129,0.1);border:1px solid rgba(16,185,129,0.35);color:#6EE7B7;padding:10px 12px;border-radius:8px;margin-bottom:14px;font-size:12.5px;">${escapeHtmlAttr(params.notice)}</div>`
    : '';

  return `<!DOCTYPE html>
<html lang="id">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Login / Register — Personal MCP Hub</title>
  <link rel="icon" href="/favicon.ico" />
  <style>
    * { box-sizing: border-box; }
    body { margin: 0; font-family: system-ui, -apple-system, sans-serif; background: #09090B; color: #FAFAFA; display: flex; align-items: center; justify-content: center; min-height: 100vh; padding: 18px; }
    .box { background: #111113; border: 1px solid #27272A; border-radius: 14px; max-width: 440px; width: 100%; padding: 26px; }
    label { display: block; font-size: 12px; font-weight: 600; color: #A1A1AA; margin-bottom: 5px; }
    input { width: 100%; padding: 9px 11px; border-radius: 8px; border: 1px solid #27272A; background: #09090B; color: #FAFAFA; font-size: 13px; margin-bottom: 12px; }
    .btn { width: 100%; padding: 10px; border-radius: 8px; border: 1px solid #E4E4E7; background: #FAFAFA; color: #09090B; font-size: 13px; font-weight: 600; cursor: pointer; }
    .btn-alt { width: 100%; padding: 9px; border-radius: 8px; border: 1px solid #27272A; background: #18181B; color: #FAFAFA; font-size: 13px; font-weight: 600; cursor: pointer; }
    hr { border: none; border-top: 1px solid #27272A; margin: 18px 0; }
  </style>
</head>
<body>
  <div class="box">
    <div style="display:flex;align-items:center;gap:12px;margin-bottom:16px;">
      <img src="/icon.png" alt="MCP Hub" width="40" height="40" style="border-radius:10px;border:1px solid #27272A;" />
      <div>
        <div style="font-size:16px;font-weight:700;">Personal MCP Dashboard</div>
        <div style="font-size:12px;color:#A1A1AA;">Kelola Personal Access Token &amp; Statistik</div>
      </div>
    </div>
    ${errBox}
    ${okBox}
    <form method="POST" action="/dashboard/auth/login">
      <label for="login-email">Email (atau kosongkan jika pakai Passkey Admin)</label>
      <input id="login-email" name="email" type="email" placeholder="user@example.com" />
      <label for="login-pass">Password atau Admin Passkey (MCP_SECRET_TOKEN)</label>
      <input id="login-pass" name="password" type="password" required placeholder="••••••••" />
      <button type="submit" class="btn">Masuk</button>
    </form>
    <hr />
    <div style="font-size:12px;font-weight:600;color:#A1A1AA;margin-bottom:10px;">Daftar Akun Baru (Supabase Auth)</div>
    <form method="POST" action="/dashboard/auth/register">
      <label for="reg-email">Email</label>
      <input id="reg-email" name="email" type="email" required placeholder="user@example.com" />
      <label for="reg-pass">Password (minimal 6 karakter)</label>
      <input id="reg-pass" name="password" type="password" minlength="6" required placeholder="••••••••" />
      <button type="submit" class="btn-alt">Daftar Akun</button>
    </form>
    <div style="margin-top:14px;text-align:center;">
      <a href="/" style="font-size:12px;color:#A1A1AA;text-decoration:none;">&larr; Kembali ke Dokumentasi Publik</a>
    </div>
  </div>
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
  const flashBox = params.newToken
    ? `<div style="background:rgba(16,185,129,0.1);border:1px solid rgba(16,185,129,0.35);padding:12px 14px;border-radius:10px;margin-bottom:16px;">
        <div style="font-size:12px;font-weight:600;color:#6EE7B7;margin-bottom:6px;">Token Baru Dibuat (salin sekarang, tidak ditampilkan lagi):</div>
        <div style="display:flex;gap:8px;">
          <input id="new-tok" class="input-mono" type="text" readonly value="${escapeHtmlAttr(params.newToken)}" />
          <button type="button" class="btn" onclick="copyById('new-tok', this)">Copy</button>
        </div>
      </div>`
    : '';

  const noticeBox = params.notice
    ? `<div style="background:rgba(16,185,129,0.1);border:1px solid rgba(16,185,129,0.35);color:#6EE7B7;padding:10px 12px;border-radius:8px;margin-bottom:16px;font-size:12.5px;">${escapeHtmlAttr(params.notice)}</div>`
    : '';

  const errBox = params.error
    ? `<div style="background:rgba(239,68,68,0.1);border:1px solid rgba(239,68,68,0.35);color:#FCA5A5;padding:10px 12px;border-radius:8px;margin-bottom:16px;font-size:12.5px;">${escapeHtmlAttr(params.error)}</div>`
    : '';

  const tokenRows =
    params.tokens.length === 0
      ? '<tr><td colspan="5" style="color:var(--dim);">Belum ada Personal Access Token yang dibuat.</td></tr>'
      : params.tokens
          .map(
            (t) => `<tr>
              <td style="font-weight:600;">${escapeHtmlAttr(t.label)}</td>
              <td class="mono" style="color:#38BDF8;">${escapeHtmlAttr(t.token_prefix)}...</td>
              <td>${t.is_revoked ? '<span class="badge badge-err">Revoked</span>' : '<span class="badge badge-ok">Active</span>'}</td>
              <td class="mono" style="color:var(--dim);font-size:11px;">${escapeHtmlAttr(t.created_at)}</td>
              <td style="text-align:right;">
                ${
                  t.is_revoked
                    ? '-'
                    : `<form method="POST" action="/dashboard/tokens/${t.id}/revoke" style="margin:0;">
                        <button type="submit" class="btn btn-sm">Revoke</button>
                      </form>`
                }
              </td>
            </tr>`,
          )
          .join('');

  const logRows =
    usage.recent_logs.length === 0
      ? '<tr><td colspan="5" style="color:var(--dim);">Belum ada aktivitas request MCP tercatat.</td></tr>'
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
  <style>
    :root { --bg:#09090B; --surface:#111113; --surface-2:#18181B; --border:#27272A; --text:#FAFAFA; --muted:#A1A1AA; --dim:#71717A; --mono: ui-monospace, SFMono-Regular, Menlo, monospace; }
    * { box-sizing: border-box; }
    body { margin:0; background:var(--bg); color:var(--text); font-family: system-ui, -apple-system, sans-serif; font-size:13px; }
    .container { max-width: 1120px; margin: 0 auto; padding: 20px 18px 48px; }
    .topbar { display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:12px; padding:12px 16px; background:var(--surface); border:1px solid var(--border); border-radius:10px; margin-bottom:18px; }
    .grid { display:grid; grid-template-columns: repeat(12, minmax(0, 1fr)); gap:14px; }
    .col-6 { grid-column: span 6; }
    .col-12 { grid-column: span 12; }
    @media (max-width: 860px) { .col-6 { grid-column: span 12; } }
    .card { background:var(--surface); border:1px solid var(--border); border-radius:10px; padding:16px; }
    .card h2 { margin:0 0 12px; font-size:15px; }
    .mono { font-family: var(--mono); }
    .pill { display:inline-block; padding:2px 8px; border-radius:6px; border:1px solid var(--border); background:var(--surface-2); font-family:var(--mono); font-size:11px; color:var(--muted); }
    .badge { display:inline-block; padding:2px 8px; border-radius:6px; font-family:var(--mono); font-size:11px; font-weight:600; }
    .badge-ok { color:#34D399; background:rgba(16,185,129,0.1); border:1px solid rgba(16,185,129,0.3); }
    .badge-err { color:#F87171; background:rgba(239,68,68,0.1); border:1px solid rgba(239,68,68,0.3); }
    .btn { display:inline-flex; align-items:center; gap:6px; padding:7px 12px; border-radius:7px; border:1px solid var(--border); background:var(--surface-2); color:var(--text); font-size:12px; font-weight:600; cursor:pointer; text-decoration:none; }
    .btn:hover { background:#27272A; }
    .btn-primary { background:#FAFAFA; color:#09090B; border-color:#E4E4E7; }
    .btn-sm { padding:4px 8px; font-size:11px; }
    .input-mono { width:100%; padding:8px 10px; border-radius:7px; border:1px solid var(--border); background:var(--bg); color:#38BDF8; font-family:var(--mono); font-size:12px; }
    table { width:100%; border-collapse:collapse; font-size:12px; }
    th { text-align:left; font-size:11px; color:var(--dim); padding:6px 8px; border-bottom:1px solid var(--border); text-transform:uppercase; }
    td { padding:8px; border-bottom:1px solid #1C1C1F; }
    tr:last-child td { border-bottom:none; }
  </style>
</head>
<body>
  <div class="container">
    <header class="topbar">
      <div style="display:flex;align-items:center;gap:10px;">
        <img src="/icon.png" alt="MCP Hub" width="32" height="32" style="border-radius:8px;border:1px solid var(--border);" />
        <span style="font-weight:700;font-size:15px;">Personal MCP Dashboard</span>
        <span class="pill">${escapeHtmlAttr(params.role)}</span>
      </div>
      <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
        <span class="pill">${escapeHtmlAttr(params.email)}</span>
        <a href="/" class="btn btn-sm">Docs Publik</a>
        <a href="/dashboard/logout" class="btn btn-sm">Logout</a>
      </div>
    </header>

    ${flashBox}
    ${noticeBox}
    ${errBox}

    <div class="grid">
      <div class="card col-12">
        <div style="display:flex;justify-content:space-between;align-items:center;flex-wrap:wrap;gap:8px;margin-bottom:10px;">
          <h2 style="margin:0;">Pengaturan Integrasi Privat (Encrypted Private Vault • AES-256-GCM)</h2>
          <span class="badge badge-ok">Zero-Visibility Encryption</span>
        </div>
        <p style="margin:0 0 14px;color:var(--muted);font-size:12.5px;">
          Kredensial Anda dienkripsi dengan <span class="mono">AES-256-GCM</span> sebelum disimpan ke database. Secret yang tersimpan tidak pernah dikirim kembali ke browser dalam bentuk plaintext. Kosongkan field secret jika tidak ingin mengubah nilai yang sudah tersimpan.
        </p>
        <form method="POST" action="/dashboard/config" style="display:grid;grid-template-columns:repeat(auto-fit,minmax(260px,1fr));gap:12px;">
          <div>
            <div style="display:flex;justify-content:space-between;margin-bottom:4px;font-size:12px;color:var(--muted);">
              <label for="tg-token">TELEGRAM_BOT_TOKEN</label>
              ${params.vaultView.has_telegram_bot_token ? `<span class="mono" style="color:#34D399;">Tersimpan (${escapeHtmlAttr(params.vaultView.telegram_bot_token_masked)})</span>` : '<span style="color:var(--dim);">Belum diatur</span>'}
            </div>
            <input id="tg-token" name="telegram_bot_token" class="input-mono" style="color:var(--text);" type="password" placeholder="${params.vaultView.has_telegram_bot_token ? '•••••••• (kosongkan jika tetap)' : '123456789:ABC...'}" />
          </div>
          <div>
            <label for="tg-chat" style="display:block;margin-bottom:4px;font-size:12px;color:var(--muted);">TELEGRAM_CHAT_ID</label>
            <input id="tg-chat" name="telegram_chat_id" class="input-mono" style="color:var(--text);" type="text" value="${escapeHtmlAttr(params.vaultView.telegram_chat_id)}" placeholder="987654321" />
          </div>
          <div>
            <label for="n8n-url" style="display:block;margin-bottom:4px;font-size:12px;color:var(--muted);">N8N_WEBHOOK_BASE_URL</label>
            <input id="n8n-url" name="n8n_webhook_base_url" class="input-mono" style="color:var(--text);" type="url" value="${escapeHtmlAttr(params.vaultView.n8n_webhook_base_url)}" placeholder="https://n8n.example.com" />
          </div>
          <div>
            <div style="display:flex;justify-content:space-between;margin-bottom:4px;font-size:12px;color:var(--muted);">
              <label for="n8n-sec">N8N_WEBHOOK_SECRET (Opsional)</label>
              ${params.vaultView.has_n8n_webhook_secret ? `<span class="mono" style="color:#34D399;">Tersimpan (${escapeHtmlAttr(params.vaultView.n8n_webhook_secret_masked)})</span>` : '<span style="color:var(--dim);">Opsional</span>'}
            </div>
            <input id="n8n-sec" name="n8n_webhook_secret" class="input-mono" style="color:var(--text);" type="password" placeholder="${params.vaultView.has_n8n_webhook_secret ? '•••••••• (kosongkan jika tetap)' : 'secret-header'}" />
          </div>
          <div style="grid-column:1 / -1;">
            <label for="mon-urls" style="display:block;margin-bottom:4px;font-size:12px;color:var(--muted);">MONITORED_URLS (dipisahkan koma)</label>
            <input id="mon-urls" name="monitored_urls" class="input-mono" style="color:var(--text);" type="text" value="${escapeHtmlAttr(params.vaultView.monitored_urls_csv)}" placeholder="https://example.com, https://api.example.com" />
          </div>
          <div style="grid-column:1 / -1;display:flex;gap:8px;flex-wrap:wrap;">
            <button type="submit" class="btn btn-primary">Simpan Konfigurasi Terenkripsi</button>
          </div>
        </form>
        <div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:10px;">
          <form method="POST" action="/dashboard/config/test-telegram" style="margin:0;">
            <button type="submit" class="btn">Test Koneksi Telegram</button>
          </form>
          <form method="POST" action="/dashboard/config/delete" style="margin:0;">
            <button type="submit" class="btn" style="color:#F87171;">Hapus Konfigurasi</button>
          </form>
        </div>
      </div>
      <div class="card col-6">
        <h2>Generate Personal Access Token (Opsional)</h2>
        <p style="margin:0 0 12px;color:var(--muted);font-size:12.5px;">
          Endpoint <span class="mono">/mcp</span> terbuka publik tanpa token. Gunakan token di bawah secara opsional untuk membuka akses tools privat (Telegram, Blueprint, n8n).
        </p>
        <form method="POST" action="/dashboard/tokens" style="display:flex;gap:8px;margin-bottom:14px;">
          <input name="label" class="input-mono" style="color:var(--text);" type="text" required placeholder="Label token (misal: claude-laptop)" />
          <button type="submit" class="btn btn-primary">Generate</button>
        </form>
        <div style="overflow-x:auto;">
          <table>
            <thead><tr><th>Label</th><th>Prefix</th><th>Status</th><th>Dibuat</th><th></th></tr></thead>
            <tbody>${tokenRows}</tbody>
          </table>
        </div>
      </div>

      <div class="card col-6">
        <h2>Statistik &amp; Konfigurasi Lanjutan</h2>
        <div style="display:grid;grid-template-columns:1fr 1fr;gap:10px;margin-bottom:14px;">
          <div style="padding:10px;border:1px solid var(--border);border-radius:8px;background:var(--bg);">
            <div style="font-size:11px;color:var(--dim);">Total MCP Requests</div>
            <div class="mono" style="font-size:18px;font-weight:700;">${usage.total_requests}</div>
          </div>
          <div style="padding:10px;border:1px solid var(--border);border-radius:8px;background:var(--bg);">
            <div style="font-size:11px;color:var(--dim);">Rate Limited (429)</div>
            <div class="mono" style="font-size:18px;font-weight:700;">${usage.rate_limited}</div>
          </div>
        </div>
        <div style="font-size:12px;color:var(--muted);line-height:1.7;">
          <div><strong>Public Base URL:</strong> <span class="mono">${escapeHtmlAttr(params.env.PUBLIC_BASE_URL)}</span></div>
          <div><strong>Rate Limit:</strong> <span class="mono">${params.env.MCP_RATE_LIMIT_MAX} req / ${params.env.MCP_RATE_LIMIT_WINDOW_MS}ms per IP</span></div>
          <div><strong>Login Session:</strong> <span class="mono">${escapeHtmlAttr(params.loginAt)}</span></div>
          <div><strong>Isolasi:</strong> Terisolasi penuh dari infrastruktur lokal workstation.</div>
        </div>
      </div>

      <div class="card col-12">
        <h2>Log Pemakaian Terbaru</h2>
        <div style="overflow-x:auto;">
          <table>
            <thead><tr><th>Timestamp</th><th>Method</th><th>Auth Mode</th><th>IP Hash</th><th>HTTP Status</th></tr></thead>
            <tbody>${logRows}</tbody>
          </table>
        </div>
      </div>
    </div>
  </div>
  <script>
    function copyById(id, btn) {
      var el = document.getElementById(id);
      if (navigator.clipboard) navigator.clipboard.writeText(el.value);
      var old = btn.textContent;
      btn.textContent = 'Copied';
      setTimeout(function () { btn.textContent = old; }, 1200);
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
      return c.html(renderAuthPage());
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
      'Konfigurasi berhasil dienkripsi (AES-256-GCM) dan disimpan.',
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
        'Gagal tes Telegram: TELEGRAM_BOT_TOKEN dan TELEGRAM_CHAT_ID belum diisi.',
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

  router.post('/dashboard/auth/login', async (c) => {
    const env = getEnv();
    const body = await c.req.parseBody();
    const email = typeof body.email === 'string' ? body.email.trim().toLowerCase() : '';
    const password = typeof body.password === 'string' ? body.password : '';

    // 1. Owner passkey login via MCP_SECRET_TOKEN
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
      return c.html(renderAuthPage({ error: 'Email dan password wajib diisi.' }), 400);
    }

    // 2. Supabase Auth password login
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
        return c.html(renderAuthPage({ error: 'Email atau password salah.' }), 401);
      }
      const token = createDashboardSessionToken(email, 'user', env.MCP_SECRET_TOKEN);
      setCookie(c, DASH_SESSION_COOKIE, token, cookieOpts(env, 7 * 86400));
      return c.redirect('/dashboard', 302);
    } catch (err) {
      return c.html(
        renderAuthPage({
          error: `Gagal login: ${err instanceof Error ? err.message : String(err)}`,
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
        renderAuthPage({ error: 'Email valid dan password minimal 6 karakter wajib diisi.' }),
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
        return c.html(renderAuthPage({ error: `Registrasi gagal: ${txt}` }), 400);
      }
      return c.html(
        renderAuthPage({ notice: 'Registrasi berhasil. Silakan login dengan akun Anda.' }),
      );
    } catch (err) {
      return c.html(
        renderAuthPage({
          error: `Gagal registrasi: ${err instanceof Error ? err.message : String(err)}`,
        }),
        502,
      );
    }
  });

  router.get('/dashboard/logout', (c) => {
    deleteCookie(c, DASH_SESSION_COOKIE, { path: '/' });
    deleteCookie(c, NEW_TOKEN_FLASH_COOKIE, { path: '/' });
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
