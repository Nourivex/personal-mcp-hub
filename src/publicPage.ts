import type { EnvConfig } from './config/env.js';
import { escapeHtmlAttr } from './oauth.js';
import { getUsageSummary, MCP_TOOL_CATALOG } from './services/publicCatalog.js';

interface LocalizedToolCopy {
  enTitle: string;
  idTitle: string;
  enDesc: string;
  idDesc: string;
}

const TOOL_COPY: Record<string, LocalizedToolCopy> = {
  query_curated_tech_feed: {
    enTitle: 'Curated Tech News & Release Feed',
    idTitle: 'Riset Berita & Rilis Teknologi Terkini',
    enDesc: 'Fetch the latest releases and articles from curated primary sources (Hacker News, GitHub, ArXiv AI).',
    idDesc: 'Mengambil rilis dan artikel terbaru dari sumber primer terkurasi (Hacker News, GitHub, ArXiv AI).',
  },
  fetch_clean_web: {
    enTitle: 'Clean Web Article Extractor',
    idTitle: 'Ekstrak & Bersihkan Konten Halaman Web',
    enDesc: 'Extract clean Markdown from articles and documentation without ads or clutter.',
    idDesc: 'Mengekstrak konten artikel/dokumentasi web menjadi Markdown bersih tanpa iklan.',
  },
  check_services_health: {
    enTitle: 'Website HTTP & SSL Health Check',
    idTitle: 'Cek Status HTTP & Sertifikat SSL Website',
    enDesc: 'Check HTTP status codes, response latency (ms), and SSL certificate validity.',
    idDesc: 'Memeriksa status HTTP, latensi (ms), dan validitas sertifikat SSL dari endpoint web/API.',
  },
  send_telegram_digest: {
    enTitle: 'Send Telegram Digest & Alerts',
    idTitle: 'Kirim Ringkasan & Notifikasi ke Telegram',
    enDesc: 'Send formatted HTML summaries or notifications directly to your personal Telegram.',
    idDesc: 'Mengirim ringkasan berita atau notifikasi HTML ke Telegram pribadi Anda.',
  },
  get_telegram_inbox: {
    enTitle: 'Read Telegram Bot Inbox',
    idTitle: 'Baca Pesan Masuk dari Bot Telegram',
    enDesc: 'Read incoming messages or notes sent to your personal Telegram bot.',
    idDesc: 'Membaca pesan masuk dari bot Telegram pribadi Anda.',
  },
  check_news_history: {
    enTitle: 'Check Sent News History',
    idTitle: 'Cek Riwayat Berita Terkirim',
    enDesc: 'Check previously sent news items from the last N days to prevent duplicates.',
    idDesc: 'Mengecek riwayat berita terkirim dalam N hari terakhir untuk mencegah duplikasi.',
  },
  trigger_n8n_webhook: {
    enTitle: 'Trigger n8n Automation Webhook',
    idTitle: 'Jalankan Otomasi Workflow n8n',
    enDesc: 'Send a structured JSON payload to trigger your n8n automation workflows.',
    idDesc: 'Memicu workflow otomatisasi n8n pribadi Anda via webhook JSON.',
  },
  save_project_blueprint: {
    enTitle: 'Save Versioned Project Blueprint',
    idTitle: 'Simpan Arsip Rencana Proyek (Markdown)',
    enDesc: 'Store versioned Markdown architecture documents and technical plans.',
    idDesc: 'Menyimpan dokumen blueprint Markdown dengan penomoran versi otomatis.',
  },
};

const SVG_ICONS = {
  copy: '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>',
  sun: '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M4.93 4.93l1.41 1.41m11.32 11.32 1.41 1.41M2 12h2m16 0h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"/></svg>',
  moon: '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></svg>',
  globe: '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/></svg>',
  chevron: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>',
};

export function renderPublicHomePage(env: EnvConfig): string {
  const baseUrl = env.PUBLIC_BASE_URL;
  const mcpUrl = `${baseUrl}/mcp`;
  const sseUrl = `${baseUrl}/sse`;
  const usage = getUsageSummary();

  const geminiCliConfig = JSON.stringify(
    { mcpServers: { 'personal-mcp-hub': { httpUrl: mcpUrl } } },
    null,
    2,
  );
  const claudeCodeCmd = `claude mcp add --transport http personal-mcp-hub ${mcpUrl}`;
  const cursorConfig = JSON.stringify(
    { mcpServers: { 'personal-mcp-hub': { url: mcpUrl } } },
    null,
    2,
  );

  const toolsHtml = MCP_TOOL_CATALOG.map((tool) => {
    const copy = TOOL_COPY[tool.name] ?? {
      enTitle: tool.name,
      idTitle: tool.name,
      enDesc: tool.description,
      idDesc: tool.description,
    };

    const badge =
      tool.access === 'public'
        ? '<span class="badge badge-ok" data-i18n-en="Free / Public" data-i18n-id="Gratis / Publik">Free / Public</span>'
        : '<span class="badge badge-auth" data-i18n-en="Token Optional" data-i18n-id="Butuh Token">Token Optional</span>';

    const paramsHtml =
      tool.params.length === 0
        ? '<p style="margin:8px 0 0;color:var(--muted);font-size:12.5px;" data-i18n-en="No parameters required." data-i18n-id="Tool ini tidak memerlukan parameter tambahan.">No parameters required.</p>'
        : `<div class="table-wrap"><table class="param-table">
            <thead><tr><th>Parameter</th><th>Type</th><th>Required</th><th>Default</th><th>Description</th></tr></thead>
            <tbody>
              ${tool.params
                .map(
                  (p) => `<tr>
                    <td class="mono">${escapeHtmlAttr(p.name)}</td>
                    <td class="mono accent">${escapeHtmlAttr(p.type)}</td>
                    <td>${p.required ? 'Yes' : 'No'}</td>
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
          <strong style="font-size:15px;" data-i18n-en="${escapeHtmlAttr(copy.enTitle)}" data-i18n-id="${escapeHtmlAttr(copy.idTitle)}">${escapeHtmlAttr(copy.enTitle)}</strong>
          ${badge}
        </div>
        <span class="pill">${escapeHtmlAttr(tool.category)}</span>
      </div>
      <p style="margin:8px 0 10px;color:var(--muted);font-size:13.5px;" data-i18n-en="${escapeHtmlAttr(copy.enDesc)}" data-i18n-id="${escapeHtmlAttr(copy.idDesc)}">${escapeHtmlAttr(copy.enDesc)}</p>
      <details class="tech-details">
        <summary>${SVG_ICONS.chevron} <span data-i18n-en="Technical Details &amp; Parameters" data-i18n-id="Lihat Detail Teknis &amp; Parameter">Technical Details &amp; Parameters</span> (<span class="mono">${escapeHtmlAttr(tool.name)}</span>)</summary>
        ${paramsHtml}
      </details>
    </div>`;
  }).join('');

  return `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Personal MCP Hub — Public AI Tools &amp; Automation Gateway</title>
  <link rel="icon" href="/favicon.ico" />
  <link rel="apple-touch-icon" href="/icon.png" />
  <script>
    (function () {
      var savedTheme = localStorage.getItem('mcp-theme');
      var preferDark = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches;
      document.documentElement.setAttribute('data-theme', savedTheme || (preferDark ? 'dark' : 'light'));
      var savedLang = localStorage.getItem('mcp-lang') || 'en';
      document.documentElement.setAttribute('data-lang', savedLang);
      document.documentElement.lang = savedLang;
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
    .btn { display: inline-flex; align-items: center; justify-content: center; gap: 6px; padding: 8px 13px; border-radius: 8px; border: 1px solid var(--border); background: var(--surface-2); color: var(--text); font-size: 13px; font-weight: 500; text-decoration: none; cursor: pointer; }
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
    .tech-details summary { cursor: pointer; font-size: 12.5px; font-weight: 600; color: var(--accent); user-select: none; display: inline-flex; align-items: center; gap: 6px; list-style: none; }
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
          <div style="font-size:12px;color:var(--muted);" data-i18n-en="Public MCP Gateway • Free Without Login" data-i18n-id="Gerbang MCP Publik • Gratis Tanpa Login">Public MCP Gateway • Free Without Login</div>
        </div>
      </div>
      <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
        <span class="badge badge-ok">Online &bull; ${usage.total_requests} req</span>
        <button id="lang-toggle" type="button" class="btn" onclick="toggleLang()">${SVG_ICONS.globe} <span id="lang-label">EN</span></button>
        <button id="theme-toggle" type="button" class="btn" onclick="toggleTheme()"></button>
        <a href="/dashboard" class="btn btn-primary" data-i18n-en="Open Dashboard" data-i18n-id="Masuk Dashboard">Open Dashboard</a>
      </div>
    </header>

    <section class="hero">
      <h1 data-i18n-en="Connect Your AI Assistant to Research, Web Extraction &amp; Automation Tools" data-i18n-id="Hubungkan Asisten AI Anda ke Alat Riset, Ekstraksi Web &amp; Otomasi">Connect Your AI Assistant to Research, Web Extraction &amp; Automation Tools</h1>
      <p data-i18n-en="Personal MCP Hub is a public Model Context Protocol (MCP) server that lets AI assistants like Gemini, Claude, or Cursor fetch curated tech news, extract clean web articles, check website health, and optionally trigger your private Telegram or n8n workflows." data-i18n-id="Personal MCP Hub adalah server Model Context Protocol (MCP) publik yang memungkinkan asisten AI seperti Gemini, Claude, atau Cursor mengambil berita teknologi terkini, membaca artikel web tanpa iklan, memeriksa kesehatan website, hingga mengirim notifikasi Telegram dan memicu workflow n8n pribadi Anda.">
        Personal MCP Hub is a public Model Context Protocol (MCP) server that lets AI assistants like Gemini, Claude, or Cursor fetch curated tech news, extract clean web articles, check website health, and optionally trigger your private Telegram or n8n workflows.
      </p>
      <div class="url-bar">
        <input id="hero-mcp-url" class="url-input" type="text" readonly value="${escapeHtmlAttr(mcpUrl)}" />
        <button id="hero-copy-btn" type="button" class="btn btn-primary btn-lg" onclick="copyValue('hero-mcp-url', this)">${SVG_ICONS.copy} <span data-i18n-en="Copy MCP URL" data-i18n-id="Salin URL MCP">Copy MCP URL</span></button>
      </div>
      <div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:12px;">
        <span class="pill" data-i18n-en="Zero-friction public access (no account required)" data-i18n-id="Langsung pakai tanpa akun untuk alat publik">Zero-friction public access (no account required)</span>
        <span class="pill" data-i18n-en="Rate limit: ${env.MCP_RATE_LIMIT_MAX} req / ${Math.round(env.MCP_RATE_LIMIT_WINDOW_MS / 1000)}s per IP" data-i18n-id="Batas aman: ${env.MCP_RATE_LIMIT_MAX} req / ${Math.round(env.MCP_RATE_LIMIT_WINDOW_MS / 1000)} detik per IP">Rate limit: ${env.MCP_RATE_LIMIT_MAX} req / ${Math.round(env.MCP_RATE_LIMIT_WINDOW_MS / 1000)}s per IP</span>
        <span class="pill" data-i18n-en="Optional: Add personal token in Dashboard for Telegram &amp; n8n" data-i18n-id="Opsional: Tambah token di Dashboard untuk Telegram &amp; n8n">Optional: Add personal token in Dashboard for Telegram &amp; n8n</span>
      </div>
    </section>

    <section class="card" style="margin-bottom:20px;">
      <h2 data-i18n-en="How to Use" data-i18n-id="Cara Menggunakan">How to Use</h2>
      <div class="tabs">
        <button id="btn-tab-user" type="button" class="tab-btn active" onclick="switchTab('user')" data-i18n-en="For General Users / Web AI" data-i18n-id="Untuk Pengguna Umum / Web AI">For General Users / Web AI</button>
        <button id="btn-tab-dev" type="button" class="tab-btn" onclick="switchTab('dev')" data-i18n-en="For Developers / CLI &amp; IDE" data-i18n-id="Untuk Developer / CLI &amp; IDE">For Developers / CLI &amp; IDE</button>
      </div>

      <div id="panel-user" class="tab-panel active">
        <div class="steps">
          <div class="step">
            <div class="step-num">1</div>
            <strong style="display:block;margin-bottom:4px;" data-i18n-en="Copy MCP URL" data-i18n-id="Salin URL MCP">Copy MCP URL</strong>
            <span class="muted" style="font-size:13px;" data-i18n-en="Click the Copy MCP URL button at the top of this page." data-i18n-id="Klik tombol Salin URL MCP di bagian atas halaman ini.">Click the Copy MCP URL button at the top of this page.</span>
          </div>
          <div class="step">
            <div class="step-num">2</div>
            <strong style="display:block;margin-bottom:4px;" data-i18n-en="Paste in Gemini / Claude Web" data-i18n-id="Tempel di Gemini / Claude Web">Paste in Gemini / Claude Web</strong>
            <span class="muted" style="font-size:13px;" data-i18n-en="Open Connected Apps / Connectors in Gemini or Claude Web and paste the URL. No token required." data-i18n-id="Buka menu Connected Apps / Connectors di Gemini atau Claude Web lalu tempelkan URL tanpa perlu mengisi token.">Open Connected Apps / Connectors in Gemini or Claude Web and paste the URL. No token required.</span>
          </div>
          <div class="step">
            <div class="step-num">3</div>
            <strong style="display:block;margin-bottom:4px;" data-i18n-en="Start Asking Your AI" data-i18n-id="Mulai Bertanya ke AI">Start Asking Your AI</strong>
            <span class="muted" style="font-size:13px;" data-i18n-en="Ask AI to summarize tech news, read an article URL, or check website status. Sign in on Dashboard for private Telegram/n8n." data-i18n-id="Minta AI merangkum berita AI terbaru, membaca link artikel, atau mengecek status website. Masuk ke Dashboard untuk Telegram/n8n pribadi.">Ask AI to summarize tech news, read an article URL, or check website status. Sign in on Dashboard for private Telegram/n8n.</span>
          </div>
        </div>
      </div>

      <div id="panel-dev" class="tab-panel">
        <div style="margin-bottom:12px;font-size:13px;color:var(--muted);">
          Streamable HTTP: <span class="mono accent">${escapeHtmlAttr(mcpUrl)}</span> &bull; Legacy SSE: <span class="mono accent">${escapeHtmlAttr(sseUrl)}</span>
        </div>
        <div class="grid" style="margin-bottom:0;">
          <div class="card col-4">
            <div style="display:flex;justify-content:space-between;align-items:center;">
              <strong>Gemini CLI</strong>
              <button type="button" class="btn" style="padding:4px 9px;font-size:11.5px;" onclick="copyPre('cfg-gemini', this)">${SVG_ICONS.copy} Copy</button>
            </div>
            <div class="muted" style="font-size:12px;margin-top:4px;"><span class="mono">~/.gemini/settings.json</span></div>
            <pre id="cfg-gemini" class="code-box">${escapeHtmlAttr(geminiCliConfig)}</pre>
          </div>
          <div class="card col-4">
            <div style="display:flex;justify-content:space-between;align-items:center;">
              <strong>Claude Code</strong>
              <button type="button" class="btn" style="padding:4px 9px;font-size:11.5px;" onclick="copyPre('cfg-claude', this)">${SVG_ICONS.copy} Copy</button>
            </div>
            <div class="muted" style="font-size:12px;margin-top:4px;">Terminal command:</div>
            <pre id="cfg-claude" class="code-box">${escapeHtmlAttr(claudeCodeCmd)}</pre>
          </div>
          <div class="card col-4">
            <div style="display:flex;justify-content:space-between;align-items:center;">
              <strong>Cursor</strong>
              <button type="button" class="btn" style="padding:4px 9px;font-size:11.5px;" onclick="copyPre('cfg-cursor', this)">${SVG_ICONS.copy} Copy</button>
            </div>
            <div class="muted" style="font-size:12px;margin-top:4px;"><span class="mono">.cursor/mcp.json</span></div>
            <pre id="cfg-cursor" class="code-box">${escapeHtmlAttr(cursorConfig)}</pre>
          </div>
        </div>
      </div>
    </section>

    <section>
      <div style="display:flex;justify-content:space-between;align-items:center;margin:20px 0 12px;flex-wrap:wrap;gap:8px;">
        <h2 style="margin:0;font-size:18px;" data-i18n-en="Available Tools &amp; Capabilities" data-i18n-id="Fitur &amp; Daftar Alat MCP">Available Tools &amp; Capabilities</h2>
        <span class="pill">${MCP_TOOL_CATALOG.length} Tools</span>
      </div>
      ${toolsHtml}
    </section>
  </div>

  <script>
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
      document.getElementById('lang-label').textContent = lang.toUpperCase();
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
    function switchTab(tab) {
      document.getElementById('btn-tab-user').classList.toggle('active', tab === 'user');
      document.getElementById('btn-tab-dev').classList.toggle('active', tab === 'dev');
      document.getElementById('panel-user').classList.toggle('active', tab === 'user');
      document.getElementById('panel-dev').classList.toggle('active', tab === 'dev');
    }
    function copyValue(id, btn) {
      var el = document.getElementById(id);
      if (navigator.clipboard) navigator.clipboard.writeText(el.value);
      var old = btn.innerHTML;
      btn.textContent = (document.documentElement.getAttribute('data-lang') === 'id') ? 'Tersalin!' : 'Copied!';
      setTimeout(function () { btn.innerHTML = old; }, 1400);
    }
    function copyPre(id, btn) {
      var el = document.getElementById(id);
      if (navigator.clipboard) navigator.clipboard.writeText(el.textContent);
      var old = btn.innerHTML;
      btn.textContent = (document.documentElement.getAttribute('data-lang') === 'id') ? 'Tersalin!' : 'Copied!';
      setTimeout(function () { btn.innerHTML = old; }, 1400);
    }
    updateThemeBtn();
    applyLang(document.documentElement.getAttribute('data-lang') || 'en');
  </script>
</body>
</html>`;
}
