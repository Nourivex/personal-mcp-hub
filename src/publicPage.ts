import type { EnvConfig } from './config/env.js';
import { escapeHtmlAttr } from './oauth.js';
import { getUsageSummary, MCP_TOOL_CATALOG } from './services/publicCatalog.js';

const FRIENDLY_TITLES: Record<string, string> = {
  query_curated_tech_feed: 'Riset Berita & Rilis Teknologi Terkini',
  fetch_clean_web: 'Ekstrak & Bersihkan Konten Halaman Web',
  check_services_health: 'Cek Status HTTP & Sertifikat SSL Website',
  send_telegram_digest: 'Kirim Ringkasan & Notifikasi ke Telegram',
  get_telegram_inbox: 'Baca Pesan Masuk dari Bot Telegram',
  check_news_history: 'Cek Riwayat Berita Terkirim (Anti-Duplikasi)',
  trigger_n8n_webhook: 'Jalankan Otomasi Workflow n8n',
  save_project_blueprint: 'Simpan Arsip Rencana Proyek (Markdown)',
};

export function renderPublicHomePage(env: EnvConfig): string {
  const baseUrl = env.PUBLIC_BASE_URL;
  const mcpUrl = `${baseUrl}/mcp`;
  const sseUrl = `${baseUrl}/sse`;
  const usage = getUsageSummary();

  const geminiCliConfig = JSON.stringify(
    {
      mcpServers: {
        'personal-mcp-hub': {
          httpUrl: mcpUrl,
        },
      },
    },
    null,
    2,
  );

  const claudeCodeCmd = `claude mcp add --transport http personal-mcp-hub ${mcpUrl}`;

  const cursorConfig = JSON.stringify(
    {
      mcpServers: {
        'personal-mcp-hub': {
          url: mcpUrl,
        },
      },
    },
    null,
    2,
  );

  const toolsHtml = MCP_TOOL_CATALOG.map((tool) => {
    const friendlyTitle = FRIENDLY_TITLES[tool.name] ?? tool.name;
    const badge =
      tool.access === 'public'
        ? '<span class="badge badge-ok">Gratis / Publik</span>'
        : '<span class="badge badge-auth">Butuh Token</span>';

    const paramsHtml =
      tool.params.length === 0
        ? '<p style="margin:8px 0 0;color:var(--muted);font-size:12.5px;">Tool ini tidak memerlukan parameter tambahan.</p>'
        : `<div class="table-wrap"><table class="param-table">
            <thead><tr><th>Parameter</th><th>Tipe</th><th>Wajib</th><th>Default</th><th>Deskripsi</th></tr></thead>
            <tbody>
              ${tool.params
                .map(
                  (p) => `<tr>
                    <td class="mono">${escapeHtmlAttr(p.name)}</td>
                    <td class="mono accent">${escapeHtmlAttr(p.type)}</td>
                    <td>${p.required ? 'Ya' : 'Tidak'}</td>
                    <td class="mono muted">${escapeHtmlAttr(p.defaultValue ?? '-')}</td>
                    <td class="muted">${escapeHtmlAttr(p.description)}</td>
                  </tr>`,
                )
                .join('')}
            </tbody>
          </table></div>`;

    return `<div class="tool-card">
      <div class="tool-head">
        <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
          <strong style="font-size:15px;">${escapeHtmlAttr(friendlyTitle)}</strong>
          ${badge}
        </div>
        <span class="pill">${escapeHtmlAttr(tool.category)}</span>
      </div>
      <p style="margin:8px 0 10px;color:var(--muted);font-size:13.5px;">${escapeHtmlAttr(tool.description)}</p>
      <details class="tech-details">
        <summary>Lihat Detail Teknis &amp; Parameter (<span class="mono">${escapeHtmlAttr(tool.name)}</span>)</summary>
        ${paramsHtml}
      </details>
    </div>`;
  }).join('');

  return `<!DOCTYPE html>
<html lang="id">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Personal MCP Hub — Asisten AI Terhubung ke Alat Riset &amp; Otomasi</title>
  <link rel="icon" href="/favicon.ico" />
  <link rel="apple-touch-icon" href="/icon.png" />
  <script>
    (function () {
      var saved = localStorage.getItem('mcp-theme');
      var preferDark = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches;
      document.documentElement.setAttribute('data-theme', saved || (preferDark ? 'dark' : 'light'));
    })();
  </script>
  <style>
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
      --warn-bg: #FFFBEB;
      --warn-text: #B45309;
      --warn-border: #FDE68A;
      --mono: 'JetBrains Mono', ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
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
      --warn-bg: rgba(245, 158, 11, 0.12);
      --warn-text: #FBBF24;
      --warn-border: rgba(245, 158, 11, 0.35);
    }
    * { box-sizing: border-box; }
    body { margin: 0; background: var(--bg); color: var(--text); font-family: var(--sans); font-size: 14px; line-height: 1.55; transition: background .15s, color .15s; }
    .container { max-width: 1080px; margin: 0 auto; padding: 20px 18px 60px; }
    .topbar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px; padding: 12px 16px; background: var(--surface); border: 1px solid var(--border); border-radius: 12px; margin-bottom: 20px; }
    .brand { display: flex; align-items: center; gap: 12px; }
    .btn { display: inline-flex; align-items: center; justify-content: center; gap: 6px; padding: 8px 14px; border-radius: 8px; border: 1px solid var(--border); background: var(--surface-2); color: var(--text); font-size: 13px; font-weight: 500; text-decoration: none; cursor: pointer; }
    .btn:hover { opacity: 0.9; }
    .btn-primary { background: var(--primary-bg); color: var(--primary-text); border-color: var(--primary-bg); font-weight: 600; }
    .btn-lg { padding: 12px 20px; font-size: 14px; border-radius: 10px; }
    .hero { background: var(--surface); border: 1px solid var(--border); border-radius: 16px; padding: 28px 24px; margin-bottom: 20px; }
    .hero h1 { margin: 0 0 10px; font-size: 26px; line-height: 1.25; letter-spacing: -0.02em; }
    .hero p { margin: 0 0 18px; color: var(--muted); font-size: 15px; max-width: 760px; }
    .url-bar { display: flex; flex-wrap: wrap; gap: 10px; align-items: center; padding: 10px; border-radius: 12px; background: var(--surface-2); border: 1px solid var(--border); }
    .url-input { flex: 1; min-width: 220px; border: none; background: transparent; color: var(--accent); font-family: var(--mono); font-size: 14px; font-weight: 600; outline: none; padding: 4px 6px; }
    .grid { display: grid; grid-template-columns: repeat(12, minmax(0, 1fr)); gap: 14px; margin-bottom: 20px; }
    .col-4 { grid-column: span 4; }
    .col-12 { grid-column: span 12; }
    @media (max-width: 900px) { .col-4 { grid-column: span 12; } }
    .card { background: var(--surface); border: 1px solid var(--border); border-radius: 12px; padding: 18px; }
    .card h2 { margin: 0 0 10px; font-size: 16px; }
    .tabs { display: flex; gap: 8px; flex-wrap: wrap; margin-bottom: 14px; border-bottom: 1px solid var(--border); padding-bottom: 10px; }
    .tab-btn { padding: 8px 14px; border-radius: 8px; border: 1px solid var(--border); background: var(--surface-2); color: var(--muted); font-size: 13px; font-weight: 600; cursor: pointer; }
    .tab-btn.active { background: var(--primary-bg); color: var(--primary-text); border-color: var(--primary-bg); }
    .tab-panel { display: none; }
    .tab-panel.active { display: block; }
    .steps { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 12px; }
    .step { padding: 14px; border-radius: 10px; background: var(--surface-2); border: 1px solid var(--border); }
    .step-num { display: inline-flex; width: 24px; height: 24px; align-items: center; justify-content: center; border-radius: 999px; background: var(--primary-bg); color: var(--primary-text); font-size: 12px; font-weight: 700; margin-bottom: 8px; }
    .mono { font-family: var(--mono); }
    .muted { color: var(--muted); }
    .accent { color: var(--accent); }
    .pill { display: inline-flex; align-items: center; gap: 6px; padding: 3px 9px; border-radius: 6px; border: 1px solid var(--border); background: var(--surface-2); font-size: 11.5px; color: var(--muted); }
    .badge { display: inline-flex; align-items: center; padding: 2px 8px; border-radius: 6px; font-size: 11px; font-weight: 600; border: 1px solid transparent; }
    .badge-ok { color: var(--ok-text); background: var(--ok-bg); border-color: var(--ok-border); }
    .badge-auth { color: var(--warn-text); background: var(--warn-bg); border-color: var(--warn-border); }
    .code-box { margin: 8px 0 0; padding: 12px; border-radius: 8px; border: 1px solid var(--border); background: var(--surface-2); font-family: var(--mono); font-size: 12px; overflow-x: auto; white-space: pre; }
    .tool-card { background: var(--surface); border: 1px solid var(--border); border-radius: 12px; padding: 16px 18px; margin-bottom: 12px; }
    .tool-head { display: flex; justify-content: space-between; align-items: center; gap: 8px; flex-wrap: wrap; }
    .tech-details { border-top: 1px solid var(--border); padding-top: 10px; margin-top: 8px; }
    .tech-details summary { cursor: pointer; font-size: 12.5px; font-weight: 600; color: var(--accent); user-select: none; }
    .table-wrap { overflow-x: auto; margin-top: 8px; }
    .param-table { width: 100%; border-collapse: collapse; font-size: 12px; }
    .param-table th { text-align: left; font-size: 11px; color: var(--dim); padding: 6px 8px; border-bottom: 1px solid var(--border); text-transform: uppercase; }
    .param-table td { padding: 6px 8px; border-bottom: 1px solid var(--border); vertical-align: top; }
    .param-table tr:last-child td { border-bottom: none; }
  </style>
</head>
<body>
  <div class="container">
    <header class="topbar">
      <div class="brand">
        <img src="/icon.png" alt="Personal MCP Hub" width="38" height="38" style="border-radius:10px;border:1px solid var(--border);" />
        <div>
          <div style="font-size:15px;font-weight:700;">Personal MCP Hub</div>
          <div style="font-size:12px;color:var(--muted);">Gerbang MCP Publik &bull; Gratis Tanpa Login</div>
        </div>
      </div>
      <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
        <span class="badge badge-ok">Online &bull; ${usage.total_requests} req</span>
        <button id="theme-toggle" type="button" class="btn" onclick="toggleTheme()">Theme</button>
        <a href="/dashboard" class="btn btn-primary">Masuk Dashboard</a>
      </div>
    </header>

    <section class="hero">
      <h1>Hubungkan Asisten AI Anda ke Alat Riset, Ekstraksi Web &amp; Otomasi</h1>
      <p>
        Personal MCP Hub adalah server <strong>Model Context Protocol (MCP)</strong> publik yang memungkinkan asisten AI seperti <strong>Gemini, Claude, atau Cursor</strong> mengambil berita teknologi terkini, membaca artikel web tanpa iklan, memeriksa kesehatan website, hingga mengirim notifikasi Telegram dan memicu workflow n8n pribadi Anda.
      </p>
      <div class="url-bar">
        <input id="hero-mcp-url" class="url-input" type="text" readonly value="${escapeHtmlAttr(mcpUrl)}" />
        <button type="button" class="btn btn-primary btn-lg" onclick="copyValue('hero-mcp-url', this)">Salin URL MCP</button>
      </div>
      <div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:12px;">
        <span class="pill">Langsung pakai tanpa akun untuk alat publik</span>
        <span class="pill">Batas aman: ${env.MCP_RATE_LIMIT_MAX} req / ${Math.round(env.MCP_RATE_LIMIT_WINDOW_MS / 1000)} detik</span>
        <span class="pill">Opsional: Tambah token di Dashboard untuk Telegram &amp; n8n</span>
      </div>
    </section>

    <section class="card" style="margin-bottom:20px;">
      <h2>Cara Menggunakan</h2>
      <div class="tabs">
        <button id="btn-tab-user" type="button" class="tab-btn active" onclick="switchTab('user')">Untuk Pengguna Umum / Web AI</button>
        <button id="btn-tab-dev" type="button" class="tab-btn" onclick="switchTab('dev')">Untuk Developer / CLI &amp; IDE</button>
      </div>

      <div id="panel-user" class="tab-panel active">
        <div class="steps">
          <div class="step">
            <div class="step-num">1</div>
            <strong style="display:block;margin-bottom:4px;">Salin URL MCP</strong>
            <span class="muted" style="font-size:13px;">Klik tombol <strong>Salin URL MCP</strong> di bagian atas halaman ini (<span class="mono">${escapeHtmlAttr(mcpUrl)}</span>).</span>
          </div>
          <div class="step">
            <div class="step-num">2</div>
            <strong style="display:block;margin-bottom:4px;">Tempel di Gemini / Claude Web</strong>
            <span class="muted" style="font-size:13px;">Buka menu <em>Connected Apps / Integrations / Connectors</em> di Gemini atau Claude Web, lalu tempelkan URL tersebut tanpa perlu mengisi token.</span>
          </div>
          <div class="step">
            <div class="step-num">3</div>
            <strong style="display:block;margin-bottom:4px;">Mulai Bertanya ke AI</strong>
            <span class="muted" style="font-size:13px;">Minta AI merangkum berita AI terbaru, membaca link artikel, atau mengecek status website. Untuk Telegram/n8n pribadi, login di <a href="/dashboard" style="color:var(--accent);">Dashboard</a>.</span>
          </div>
        </div>
      </div>

      <div id="panel-dev" class="tab-panel">
        <div style="margin-bottom:12px;font-size:13px;color:var(--muted);">
          Endpoint Streamable HTTP: <span class="mono accent">${escapeHtmlAttr(mcpUrl)}</span> &bull; Legacy SSE: <span class="mono accent">${escapeHtmlAttr(sseUrl)}</span>
        </div>
        <div class="grid" style="margin-bottom:0;">
          <div class="card col-4">
            <div style="display:flex;justify-content:space-between;align-items:center;">
              <strong>Gemini CLI</strong>
              <button type="button" class="btn" style="padding:4px 9px;font-size:11.5px;" onclick="copyPre('cfg-gemini', this)">Copy</button>
            </div>
            <div class="muted" style="font-size:12px;margin-top:4px;"><span class="mono">~/.gemini/settings.json</span></div>
            <pre id="cfg-gemini" class="code-box">${escapeHtmlAttr(geminiCliConfig)}</pre>
          </div>
          <div class="card col-4">
            <div style="display:flex;justify-content:space-between;align-items:center;">
              <strong>Claude Code</strong>
              <button type="button" class="btn" style="padding:4px 9px;font-size:11.5px;" onclick="copyPre('cfg-claude', this)">Copy</button>
            </div>
            <div class="muted" style="font-size:12px;margin-top:4px;">Perintah terminal:</div>
            <pre id="cfg-claude" class="code-box">${escapeHtmlAttr(claudeCodeCmd)}</pre>
          </div>
          <div class="card col-4">
            <div style="display:flex;justify-content:space-between;align-items:center;">
              <strong>Cursor</strong>
              <button type="button" class="btn" style="padding:4px 9px;font-size:11.5px;" onclick="copyPre('cfg-cursor', this)">Copy</button>
            </div>
            <div class="muted" style="font-size:12px;margin-top:4px;"><span class="mono">.cursor/mcp.json</span></div>
            <pre id="cfg-cursor" class="code-box">${escapeHtmlAttr(cursorConfig)}</pre>
          </div>
        </div>
      </div>
    </section>

    <section>
      <div style="display:flex;justify-content:space-between;align-items:center;margin:20px 0 12px;flex-wrap:wrap;gap:8px;">
        <h2 style="margin:0;font-size:18px;">Fitur &amp; Daftar Alat MCP</h2>
        <span class="pill">${MCP_TOOL_CATALOG.length} Alat Tersedia</span>
      </div>
      ${toolsHtml}
    </section>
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
    function switchTab(tab) {
      document.getElementById('btn-tab-user').classList.toggle('active', tab === 'user');
      document.getElementById('btn-tab-dev').classList.toggle('active', tab === 'dev');
      document.getElementById('panel-user').classList.toggle('active', tab === 'user');
      document.getElementById('panel-dev').classList.toggle('active', tab === 'dev');
    }
    function copyValue(id, btn) {
      var el = document.getElementById(id);
      if (navigator.clipboard) navigator.clipboard.writeText(el.value);
      var old = btn.textContent;
      btn.textContent = 'Tersalin!';
      setTimeout(function () { btn.textContent = old; }, 1400);
    }
    function copyPre(id, btn) {
      var el = document.getElementById(id);
      if (navigator.clipboard) navigator.clipboard.writeText(el.textContent);
      var old = btn.textContent;
      btn.textContent = 'Tersalin!';
      setTimeout(function () { btn.textContent = old; }, 1400);
    }
    updateThemeBtn();
  </script>
</body>
</html>`;
}
