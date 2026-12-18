use crate::oauth::escape_html_attr;
use crate::services::public_catalog::{MCP_TOOL_CATALOG, ToolAccess};
use crate::state::AppState;

struct LocalizedToolCopy {
    en_title: &'static str,
    id_title: &'static str,
    en_desc: &'static str,
    id_desc: &'static str,
}

fn tool_copy(name: &str) -> Option<LocalizedToolCopy> {
    match name {
        "query_curated_tech_feed" => Some(LocalizedToolCopy {
            en_title: "Curated Tech News & Release Feed",
            id_title: "Riset Berita & Rilis Teknologi Terkini",
            en_desc: "Fetch the latest releases and articles from curated primary sources (Hacker News, GitHub, ArXiv AI).",
            id_desc: "Mengambil rilis dan artikel terbaru dari sumber primer terkurasi (Hacker News, GitHub, ArXiv AI).",
        }),
        "fetch_clean_web" => Some(LocalizedToolCopy {
            en_title: "Clean Web Article Extractor",
            id_title: "Ekstrak & Bersihkan Konten Halaman Web",
            en_desc: "Extract clean Markdown from articles and documentation without ads or clutter.",
            id_desc: "Mengekstrak konten artikel/dokumentasi web menjadi Markdown bersih tanpa iklan.",
        }),
        "check_services_health" => Some(LocalizedToolCopy {
            en_title: "Website HTTP & SSL Health Check",
            id_title: "Cek Status HTTP & Sertifikat SSL Website",
            en_desc: "Check HTTP status codes, response latency (ms), and SSL certificate validity.",
            id_desc: "Memeriksa status HTTP, latensi (ms), dan validitas sertifikat SSL dari endpoint web/API.",
        }),
        "send_telegram_digest" => Some(LocalizedToolCopy {
            en_title: "Send Telegram Digest & Alerts",
            id_title: "Kirim Ringkasan & Notifikasi ke Telegram",
            en_desc: "Send formatted HTML summaries or notifications directly to your personal Telegram.",
            id_desc: "Mengirim ringkasan berita atau notifikasi HTML ke Telegram pribadi Anda.",
        }),
        "get_telegram_inbox" => Some(LocalizedToolCopy {
            en_title: "Read Telegram Bot Inbox",
            id_title: "Baca Pesan Masuk dari Bot Telegram",
            en_desc: "Read incoming messages or notes sent to your personal Telegram bot.",
            id_desc: "Membaca pesan masuk dari bot Telegram pribadi Anda.",
        }),
        "check_news_history" => Some(LocalizedToolCopy {
            en_title: "Check Sent News History",
            id_title: "Cek Riwayat Berita Terkirim",
            en_desc: "Check previously sent news items from the last N days to prevent duplicates.",
            id_desc: "Mengecek riwayat berita terkirim dalam N hari terakhir untuk mencegah duplikasi.",
        }),
        "trigger_n8n_webhook" => Some(LocalizedToolCopy {
            en_title: "Trigger n8n Automation Webhook",
            id_title: "Jalankan Otomasi Workflow n8n",
            en_desc: "Send a structured JSON payload to trigger your n8n automation workflows.",
            id_desc: "Memicu workflow otomatisasi n8n pribadi Anda via webhook JSON.",
        }),
        "save_project_blueprint" => Some(LocalizedToolCopy {
            en_title: "Save Versioned Project Blueprint",
            id_title: "Simpan Arsip Rencana Proyek (Markdown)",
            en_desc: "Store versioned Markdown architecture documents and technical plans.",
            id_desc: "Menyimpan dokumen blueprint Markdown dengan penomoran versi otomatis.",
        }),
        "list_project_blueprints" => Some(LocalizedToolCopy {
            en_title: "List Saved Project Blueprints",
            id_title: "Lihat Daftar Blueprint Proyek Tersimpan",
            en_desc: "List project blueprints and cloud notes stored in Supabase.",
            id_desc: "Menampilkan daftar blueprint dan catatan proyek yang tersimpan di Supabase.",
        }),
        "read_project_blueprint" => Some(LocalizedToolCopy {
            en_title: "Read Saved Project Blueprint",
            id_title: "Baca Isi Blueprint Proyek",
            en_desc: "Read the full Markdown content of a saved blueprint by slug and optional version.",
            id_desc: "Membaca isi Markdown lengkap dari blueprint tersimpan berdasarkan slug.",
        }),
        "fetch_rss_feed" => Some(LocalizedToolCopy {
            en_title: "RSS / Atom Feed Reader",
            id_title: "Pembaca RSS / Atom Feed",
            en_desc: "Fetch and parse latest posts from any RSS 2.0 or Atom feed URL.",
            id_desc: "Mengambil dan mem-parsing artikel terbaru dari URL RSS atau Atom feed.",
        }),
        "inspect_web_headers" => Some(LocalizedToolCopy {
            en_title: "HTTP & Security Headers Inspector",
            id_title: "Pemeriksa Header HTTP & Keamanan",
            en_desc: "Inspect HTTP status, redirect target, latency, and security headers for any URL.",
            id_desc: "Memeriksa status HTTP, tujuan redirect, latensi, dan header keamanan suatu URL.",
        }),
        _ => None,
    }
}

const SVG_COPY: &str = r#"<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>"#;
const SVG_SUN: &str = r#"<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M4.93 4.93l1.41 1.41m11.32 11.32 1.41 1.41M2 12h2m16 0h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"/></svg>"#;
const SVG_MOON: &str = r#"<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></svg>"#;
const SVG_GLOBE: &str = r#"<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/></svg>"#;
const SVG_CHEVRON: &str = r#"<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;

pub fn render_public_home_page(state: &AppState) -> String {
    let base_url = &state.env.public_base_url;
    let mcp_url = format!("{base_url}/mcp");
    let sse_url = format!("{base_url}/sse");
    let usage = state.usage.summary();

    let gemini_cli_config = serde_json::to_string_pretty(&serde_json::json!({
        "mcpServers": {
            "personal-mcp-hub": { "httpUrl": mcp_url }
        }
    }))
    .unwrap_or_default();
    let claude_code_cmd = format!("claude mcp add --transport http personal-mcp-hub {mcp_url}");
    let cursor_config = serde_json::to_string_pretty(&serde_json::json!({
        "mcpServers": {
            "personal-mcp-hub": { "url": mcp_url }
        }
    }))
    .unwrap_or_default();

    let mut tools_html = String::new();
    for tool in MCP_TOOL_CATALOG {
        let copy = tool_copy(tool.name).unwrap_or(LocalizedToolCopy {
            en_title: tool.name,
            id_title: tool.name,
            en_desc: tool.description,
            id_desc: tool.description,
        });

        let badge = match tool.access {
            ToolAccess::Public => {
                r#"<span class="badge badge-ok" data-i18n-en="Free / Public" data-i18n-id="Gratis / Publik">Free / Public</span>"#
            }
            ToolAccess::Authenticated => {
                r#"<span class="badge badge-auth" data-i18n-en="Token Optional" data-i18n-id="Butuh Token">Token Optional</span>"#
            }
        };

        let params_html = if tool.params.is_empty() {
            r#"<p style="margin:8px 0 0;color:var(--muted);font-size:12.5px;" data-i18n-en="No parameters required." data-i18n-id="Tool ini tidak memerlukan parameter tambahan.">No parameters required.</p>"#.to_string()
        } else {
            let mut rows = String::new();
            for p in tool.params {
                rows.push_str(&format!(
                    r#"<tr>
                    <td class="mono">{}</td>
                    <td class="mono accent">{}</td>
                    <td>{}</td>
                    <td class="mono muted">{}</td>
                    <td class="muted">{}</td>
                  </tr>"#,
                    escape_html_attr(p.name),
                    escape_html_attr(p.param_type),
                    if p.required { "Yes" } else { "No" },
                    escape_html_attr(p.default_value.unwrap_or("-")),
                    escape_html_attr(p.description),
                ));
            }
            format!(
                r#"<div class="table-wrap"><table class="param-table">
            <thead><tr><th>Parameter</th><th>Type</th><th>Required</th><th>Default</th><th>Description</th></tr></thead>
            <tbody>{rows}</tbody>
          </table></div>"#
            )
        };

        tools_html.push_str(&format!(
            r#"<div class="tool-card">
      <div class="tool-head">
        <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
          <strong style="font-size:15px;" data-i18n-en="{en_t}" data-i18n-id="{id_t}">{en_t}</strong>
          {badge}
        </div>
        <span class="pill">{cat}</span>
      </div>
      <p style="margin:8px 0 10px;color:var(--muted);font-size:13.5px;" data-i18n-en="{en_d}" data-i18n-id="{id_d}">{en_d}</p>
      <details class="tech-details">
        <summary>{SVG_CHEVRON} <span data-i18n-en="Technical Details &amp; Parameters" data-i18n-id="Lihat Detail Teknis &amp; Parameter">Technical Details &amp; Parameters</span> (<span class="mono">{tname}</span>)</summary>
        {params_html}
      </details>
    </div>"#,
            en_t = escape_html_attr(copy.en_title),
            id_t = escape_html_attr(copy.id_title),
            en_d = escape_html_attr(copy.en_desc),
            id_d = escape_html_attr(copy.id_desc),
            cat = escape_html_attr(tool.category),
            tname = escape_html_attr(tool.name),
        ));
    }

    let window_secs = (state.env.mcp_rate_limit_window_ms as f64 / 1000.0).round() as u64;

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Personal MCP Hub — Public AI Tools &amp; Automation Gateway</title>
  <link rel="icon" href="/favicon.ico" />
  <link rel="apple-touch-icon" href="/icon.png" />
  <script>
    (function () {{
      var savedTheme = localStorage.getItem('mcp-theme');
      var preferDark = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches;
      document.documentElement.setAttribute('data-theme', savedTheme || (preferDark ? 'dark' : 'light'));
      var savedLang = localStorage.getItem('mcp-lang') || 'en';
      document.documentElement.setAttribute('data-lang', savedLang);
      document.documentElement.lang = savedLang;
    }})();
  </script>
  <style>
    :root {{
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
    }}
    html[data-theme="dark"] {{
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
    }}
    * {{ box-sizing: border-box; }}
    body {{ margin: 0; background: var(--bg); color: var(--text); font-family: var(--sans); font-size: 14px; line-height: 1.55; transition: background .15s, color .15s; }}
    .container {{ max-width: 1080px; margin: 0 auto; padding: 20px 18px 60px; }}
    .topbar {{ display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px; padding: 12px 16px; background: var(--surface); border: 1px solid var(--border); border-radius: 12px; margin-bottom: 20px; }}
    .brand {{ display: flex; align-items: center; gap: 12px; }}
    .btn {{ display: inline-flex; align-items: center; justify-content: center; gap: 6px; padding: 8px 13px; border-radius: 8px; border: 1px solid var(--border); background: var(--surface-2); color: var(--text); font-size: 13px; font-weight: 500; text-decoration: none; cursor: pointer; }}
    .btn:hover {{ opacity: 0.9; }}
    .btn-primary {{ background: var(--primary-bg); color: var(--primary-text); border-color: var(--primary-bg); font-weight: 600; }}
    .btn-lg {{ padding: 12px 20px; font-size: 14px; border-radius: 10px; }}
    .hero {{ background: var(--surface); border: 1px solid var(--border); border-radius: 16px; padding: 28px 24px; margin-bottom: 20px; }}
    .hero h1 {{ margin: 0 0 10px; font-size: 26px; line-height: 1.25; letter-spacing: -0.02em; }}
    .hero p {{ margin: 0 0 18px; color: var(--muted); font-size: 15px; max-width: 760px; }}
    .url-bar {{ display: flex; flex-wrap: wrap; gap: 10px; align-items: center; padding: 10px; border-radius: 12px; background: var(--surface-2); border: 1px solid var(--border); }}
    .url-input {{ flex: 1; min-width: 220px; border: none; background: transparent; color: var(--accent); font-family: var(--mono); font-size: 14px; font-weight: 600; outline: none; padding: 4px 6px; }}
    .grid {{ display: grid; grid-template-columns: repeat(12, minmax(0, 1fr)); gap: 14px; margin-bottom: 20px; }}
    .col-4 {{ grid-column: span 4; }}
    @media (max-width: 900px) {{ .col-4 {{ grid-column: span 12; }} }}
    .card {{ background: var(--surface); border: 1px solid var(--border); border-radius: 12px; padding: 18px; }}
    .card h2 {{ margin: 0 0 10px; font-size: 16px; }}
    .tabs {{ display: flex; gap: 8px; flex-wrap: wrap; margin-bottom: 14px; border-bottom: 1px solid var(--border); padding-bottom: 10px; }}
    .tab-btn {{ padding: 8px 14px; border-radius: 8px; border: 1px solid var(--border); background: var(--surface-2); color: var(--muted); font-size: 13px; font-weight: 600; cursor: pointer; }}
    .tab-btn.active {{ background: var(--primary-bg); color: var(--primary-text); border-color: var(--primary-bg); }}
    .tab-panel {{ display: none; }}
    .tab-panel.active {{ display: block; }}
    .steps {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 12px; }}
    .step {{ padding: 14px; border-radius: 10px; background: var(--surface-2); border: 1px solid var(--border); }}
    .step-num {{ display: inline-flex; width: 24px; height: 24px; align-items: center; justify-content: center; border-radius: 999px; background: var(--primary-bg); color: var(--primary-text); font-size: 12px; font-weight: 700; margin-bottom: 8px; }}
    .mono {{ font-family: var(--mono); }}
    .muted {{ color: var(--muted); }}
    .accent {{ color: var(--accent); }}
    .pill {{ display: inline-flex; align-items: center; gap: 6px; padding: 3px 9px; border-radius: 6px; border: 1px solid var(--border); background: var(--surface-2); font-size: 11.5px; color: var(--muted); }}
    .badge {{ display: inline-flex; align-items: center; padding: 2px 8px; border-radius: 6px; font-size: 11px; font-weight: 600; border: 1px solid transparent; }}
    .badge-ok {{ color: var(--ok-text); background: var(--ok-bg); border-color: var(--ok-border); }}
    .badge-auth {{ color: var(--warn-text); background: var(--warn-bg); border-color: var(--warn-border); }}
    .code-box {{ margin: 8px 0 0; padding: 12px; border-radius: 8px; border: 1px solid var(--border); background: var(--surface-2); font-family: var(--mono); font-size: 12px; overflow-x: auto; white-space: pre; }}
    .tool-card {{ background: var(--surface); border: 1px solid var(--border); border-radius: 12px; padding: 16px 18px; margin-bottom: 12px; }}
    .tool-head {{ display: flex; justify-content: space-between; align-items: center; gap: 8px; flex-wrap: wrap; }}
    .tech-details {{ border-top: 1px solid var(--border); padding-top: 10px; margin-top: 8px; }}
    .tech-details summary {{ cursor: pointer; font-size: 12.5px; font-weight: 600; color: var(--accent); user-select: none; display: inline-flex; align-items: center; gap: 6px; list-style: none; }}
    .table-wrap {{ overflow-x: auto; margin-top: 8px; }}
    .param-table {{ width: 100%; border-collapse: collapse; font-size: 12px; }}
    .param-table th {{ text-align: left; font-size: 11px; color: var(--dim); padding: 6px 8px; border-bottom: 1px solid var(--border); text-transform: uppercase; }}
    .param-table td {{ padding: 6px 8px; border-bottom: 1px solid var(--border); vertical-align: top; }}
    .param-table tr:last-child td {{ border-bottom: none; }}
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
        <span class="badge badge-ok">Online &bull; {total_requests} req</span>
        <button id="lang-toggle" type="button" class="btn" onclick="toggleLang()">{SVG_GLOBE} <span id="lang-label">EN</span></button>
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
        <input id="hero-mcp-url" class="url-input" type="text" readonly value="{mcp_url_attr}" />
        <button id="hero-copy-btn" type="button" class="btn btn-primary btn-lg" onclick="copyValue('hero-mcp-url', this)">{SVG_COPY} <span data-i18n-en="Copy MCP URL" data-i18n-id="Salin URL MCP">Copy MCP URL</span></button>
      </div>
      <div style="display:flex;gap:8px;flex-wrap:wrap;margin-top:12px;">
        <span class="pill" data-i18n-en="Zero-friction public access (no account required)" data-i18n-id="Langsung pakai tanpa akun untuk alat publik">Zero-friction public access (no account required)</span>
        <span class="pill" data-i18n-en="Rate limit: {rl_max} req / {window_secs}s per IP" data-i18n-id="Batas aman: {rl_max} req / {window_secs} detik per IP">Rate limit: {rl_max} req / {window_secs}s per IP</span>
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
          Streamable HTTP: <span class="mono accent">{mcp_url_attr}</span> &bull; Legacy SSE: <span class="mono accent">{sse_url_attr}</span>
        </div>
        <div class="grid" style="margin-bottom:0;">
          <div class="card col-4">
            <div style="display:flex;justify-content:space-between;align-items:center;">
              <strong>Gemini CLI</strong>
              <button type="button" class="btn" style="padding:4px 9px;font-size:11.5px;" onclick="copyPre('cfg-gemini', this)">{SVG_COPY} Copy</button>
            </div>
            <div class="muted" style="font-size:12px;margin-top:4px;"><span class="mono">~/.gemini/settings.json</span></div>
            <pre id="cfg-gemini" class="code-box">{gemini_cfg}</pre>
          </div>
          <div class="card col-4">
            <div style="display:flex;justify-content:space-between;align-items:center;">
              <strong>Claude Code</strong>
              <button type="button" class="btn" style="padding:4px 9px;font-size:11.5px;" onclick="copyPre('cfg-claude', this)">{SVG_COPY} Copy</button>
            </div>
            <div class="muted" style="font-size:12px;margin-top:4px;">Terminal command:</div>
            <pre id="cfg-claude" class="code-box">{claude_cmd}</pre>
          </div>
          <div class="card col-4">
            <div style="display:flex;justify-content:space-between;align-items:center;">
              <strong>Cursor</strong>
              <button type="button" class="btn" style="padding:4px 9px;font-size:11.5px;" onclick="copyPre('cfg-cursor', this)">{SVG_COPY} Copy</button>
            </div>
            <div class="muted" style="font-size:12px;margin-top:4px;"><span class="mono">.cursor/mcp.json</span></div>
            <pre id="cfg-cursor" class="code-box">{cursor_cfg}</pre>
          </div>
        </div>
      </div>
    </section>

    <section>
      <div style="display:flex;justify-content:space-between;align-items:center;margin:20px 0 12px;flex-wrap:wrap;gap:8px;">
        <h2 style="margin:0;font-size:18px;" data-i18n-en="Available Tools &amp; Capabilities" data-i18n-id="Fitur &amp; Daftar Alat MCP">Available Tools &amp; Capabilities</h2>
        <span class="pill">{tool_count} Tools</span>
      </div>
      {tools_html}
    </section>
  </div>

  <script>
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
      document.getElementById('lang-label').textContent = lang.toUpperCase();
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
    function switchTab(tab) {{
      document.getElementById('btn-tab-user').classList.toggle('active', tab === 'user');
      document.getElementById('btn-tab-dev').classList.toggle('active', tab === 'dev');
      document.getElementById('panel-user').classList.toggle('active', tab === 'user');
      document.getElementById('panel-dev').classList.toggle('active', tab === 'dev');
    }}
    function copyValue(id, btn) {{
      var el = document.getElementById(id);
      if (navigator.clipboard) navigator.clipboard.writeText(el.value);
      var old = btn.innerHTML;
      btn.textContent = (document.documentElement.getAttribute('data-lang') === 'id') ? 'Tersalin!' : 'Copied!';
      setTimeout(function () {{ btn.innerHTML = old; }}, 1400);
    }}
    function copyPre(id, btn) {{
      var el = document.getElementById(id);
      if (navigator.clipboard) navigator.clipboard.writeText(el.textContent);
      var old = btn.innerHTML;
      btn.textContent = (document.documentElement.getAttribute('data-lang') === 'id') ? 'Tersalin!' : 'Copied!';
      setTimeout(function () {{ btn.innerHTML = old; }}, 1400);
    }}
    updateThemeBtn();
    applyLang(document.documentElement.getAttribute('data-lang') || 'en');
  </script>
</body>
</html>"#,
        total_requests = usage.total_requests,
        mcp_url_attr = escape_html_attr(&mcp_url),
        sse_url_attr = escape_html_attr(&sse_url),
        rl_max = state.env.mcp_rate_limit_max,
        gemini_cfg = escape_html_attr(&gemini_cli_config),
        claude_cmd = escape_html_attr(&claude_code_cmd),
        cursor_cfg = escape_html_attr(&cursor_config),
        tool_count = MCP_TOOL_CATALOG.len(),
    )
}
