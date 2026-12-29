use crate::oauth::escape_html_attr;
use crate::services::public_catalog::{MCP_TOOL_CATALOG, ToolAccess};
use crate::state::AppState;

pub(crate) struct LocalizedToolCopy {
    pub(crate) en_title: &'static str,
    pub(crate) id_title: &'static str,
    pub(crate) en_desc: &'static str,
    pub(crate) id_desc: &'static str,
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
        "fetch_rss_feed" => Some(LocalizedToolCopy {
            en_title: "RSS / Atom Feed Reader",
            id_title: "Pembaca RSS / Atom Feed",
            en_desc: "Fetch and parse latest posts from any RSS 2.0 or Atom feed URL.",
            id_desc: "Mengambil dan mem-parsing artikel terbaru dari URL RSS atau Atom feed.",
        }),
        "check_services_health" => Some(LocalizedToolCopy {
            en_title: "Website HTTP & SSL Health Check",
            id_title: "Cek Status HTTP & Sertifikat SSL Website",
            en_desc: "Check HTTP status codes, response latency (ms), and SSL certificate validity.",
            id_desc: "Memeriksa status HTTP, latensi (ms), dan validitas sertifikat SSL dari endpoint web/API.",
        }),
        "inspect_web_headers" => Some(LocalizedToolCopy {
            en_title: "HTTP & Security Headers Inspector",
            id_title: "Pemeriksa Header HTTP & Keamanan",
            en_desc: "Inspect HTTP status, redirect target, latency, and security headers for any URL.",
            id_desc: "Memeriksa status HTTP, tujuan redirect, latensi, dan header keamanan suatu URL.",
        }),
        "fetch_github_repo_info" => Some(LocalizedToolCopy {
            en_title: "GitHub Repository & Private Repo Inspector",
            id_title: "Inspektor Repo GitHub (Publik & Privat)",
            en_desc: "Fetch GitHub repo stats, latest release, and README. Supports private repos when signed in with a GitHub Token in Dashboard.",
            id_desc: "Mengambil info repo GitHub, release terbaru, dan README. Mendukung repo private jika login & mengisi GitHub Token di Dashboard.",
        }),
        "check_package_registry" => Some(LocalizedToolCopy {
            en_title: "Package Registry Version Checker",
            id_title: "Cek Versi Terbaru Paket (npm / crates / PyPI)",
            en_desc: "Check the latest version and metadata of any package on npm, crates.io, or PyPI.",
            id_desc: "Mengecek versi terbaru dan metadata paket di npm, crates.io, atau PyPI.",
        }),
        "fetch_wikipedia_summary" => Some(LocalizedToolCopy {
            en_title: "Wikipedia Article Summary",
            id_title: "Ringkasan Artikel Wikipedia",
            en_desc: "Fetch concise Wikipedia article summaries in English or Indonesian.",
            id_desc: "Mengambil ringkasan artikel Wikipedia dalam bahasa Indonesia atau Inggris.",
        }),
        "dns_lookup" => Some(LocalizedToolCopy {
            en_title: "DNS Record Lookup (Cloudflare DoH)",
            id_title: "Cek DNS Record Domain (Cloudflare DoH)",
            en_desc: "Query A, AAAA, CNAME, MX, TXT, or NS DNS records for any domain.",
            id_desc: "Mengecek DNS record A, AAAA, CNAME, MX, TXT, atau NS suatu domain.",
        }),
        "convert_currency" => Some(LocalizedToolCopy {
            en_title: "Real-Time Currency Converter",
            id_title: "Konversi Mata Uang Real-Time",
            en_desc: "Convert amounts between global currencies (USD, IDR, EUR, JPY, etc.) using live exchange rates.",
            id_desc: "Mengonversi nominal antar mata uang dunia (USD, IDR, EUR, JPY, dll.) dengan kurs terkini.",
        }),
        "get_weather_forecast" => Some(LocalizedToolCopy {
            en_title: "City Weather & 3-Day Forecast",
            id_title: "Cuaca Kota & Prakiraan 3 Hari",
            en_desc: "Get current weather conditions and 3-day forecasts for any city via Open-Meteo.",
            id_desc: "Mengambil kondisi cuaca terkini dan prakiraan 3 hari untuk kota mana saja.",
        }),
        "fetch_youtube_info" => Some(LocalizedToolCopy {
            en_title: "YouTube Video Metadata",
            id_title: "Metadata Video YouTube",
            en_desc: "Fetch video title, channel name, and thumbnail URL from any YouTube link or ID.",
            id_desc: "Mengambil judul video, nama channel, dan URL thumbnail dari link atau ID YouTube.",
        }),
        "get_world_time" => Some(LocalizedToolCopy {
            en_title: "World Time & Timezone Converter",
            id_title: "Jam Dunia & Zona Waktu",
            en_desc: "Get the current time, formatted date, and Unix timestamp for any IANA timezone.",
            id_desc: "Mengambil waktu saat ini dan Unix timestamp untuk zona waktu IANA mana saja.",
        }),
        "generate_qr_code" => Some(LocalizedToolCopy {
            en_title: "QR Code Generator",
            id_title: "Pembuat QR Code Instan",
            en_desc: "Generate a QR code image URL and Markdown embed for any text or link.",
            id_desc: "Membuat URL gambar QR Code dan embed Markdown untuk teks atau tautan.",
        }),
        "lookup_ip_info" => Some(LocalizedToolCopy {
            en_title: "Public IP & ASN Lookup",
            id_title: "Cek Geolokasi & ISP Alamat IP",
            en_desc: "Inspect country, city, ISP, ASN, and timezone for any public IPv4 or IPv6 address.",
            id_desc: "Mengecek negara, kota, ISP, ASN, dan zona waktu dari sebuah alamat IP publik.",
        }),
        "expand_short_url" => Some(LocalizedToolCopy {
            en_title: "Short URL Redirect Inspector",
            id_title: "Pelacak Tujuan Link Singkat",
            en_desc: "Safely trace redirect hops of shortened links (bit.ly, t.co, s.id) to reveal the final destination.",
            id_desc: "Menelusuri rantai redirect tautan singkat untuk melihat URL tujuan akhirnya secara aman.",
        }),
        "check_package_vulnerabilities" => Some(LocalizedToolCopy {
            en_title: "Package & CVE Vulnerability Scanner",
            id_title: "Pemindai Kerentanan Paket & CVE",
            en_desc: "Check known CVEs and security advisories for npm, PyPI, crates.io, Go packages, or CVE IDs via OSV.dev.",
            id_desc: "Mengecek kerentanan CVE/GHSA pada paket npm, PyPI, crates.io, Go, atau ID CVE spesifik.",
        }),
        "send_telegram_digest" => Some(LocalizedToolCopy {
            en_title: "Send Telegram Digest & Alerts",
            id_title: "Kirim Ringkasan & Notifikasi ke Telegram",
            en_desc: "Send formatted HTML summaries or notifications directly to your personal Telegram.",
            id_desc: "Mengirim ringkasan berita atau notifikasi HTML ke Telegram pribadi Anda.",
        }),
        "send_telegram_photo" => Some(LocalizedToolCopy {
            en_title: "Send Photo to Telegram",
            id_title: "Kirim Gambar ke Telegram",
            en_desc: "Send an image (URL or base64) to your own Telegram.",
            id_desc: "Mengirim gambar (URL atau base64) ke Telegram milik Anda.",
        }),
        "send_telegram_document" => Some(LocalizedToolCopy {
            en_title: "Send Document to Telegram",
            id_title: "Kirim Dokumen ke Telegram",
            en_desc: "Send a text file or document to your own Telegram.",
            id_desc: "Mengirim file teks atau dokumen ke Telegram milik Anda.",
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
        _ => crate::tools::automation::page_copy(name)
            .map(|[a, b, c, d]| (a, b, c, d))
            .or_else(|| crate::tools::personal::catalog::page_copy(name))
            .map(|(en_title, id_title, en_desc, id_desc)| LocalizedToolCopy {
                en_title,
                id_title,
                en_desc,
                id_desc,
            })
            .or_else(|| crate::research::catalog::tool_copy(name)),
    }
}

const SVG_COPY: &str = r#"<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>"#;
const SVG_SUN: &str = r#"<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M4.93 4.93l1.41 1.41m11.32 11.32 1.41 1.41M2 12h2m16 0h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"/></svg>"#;
const SVG_MOON: &str = r#"<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></svg>"#;
const SVG_GLOBE: &str = r#"<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/></svg>"#;
const SVG_CHEVRON: &str = r#"<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;
const SVG_ARROW: &str = r#"<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="m12 5 7 7-7 7"/></svg>"#;
const SVG_SEARCH: &str = r#"<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>"#;
const SVG_ACTIVITY: &str = r#"<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M22 12h-2.48a2 2 0 0 0-1.93 1.46l-2.35 8.36a.25.25 0 0 1-.48 0L9.24 2.18a.25.25 0 0 0-.48 0l-2.35 8.36A2 2 0 0 1 4.49 12H2"/></svg>"#;
const SVG_USERS: &str = r#"<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M22 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/></svg>"#;
const SVG_LAYERS: &str = r#"<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83Z"/><path d="m22 17.65-9.17 4.16a2 2 0 0 1-1.66 0L2 17.65"/><path d="m22 12.65-9.17 4.16a2 2 0 0 1-1.66 0L2 12.65"/></svg>"#;
const SVG_SHIELD: &str = r#"<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/></svg>"#;

pub fn render_public_home_page(
    state: &AppState,
    persistent_total: u64,
    unique_users: u64,
) -> String {
    let base_url = &state.env.public_base_url;
    let mcp_url = format!("{base_url}/mcp");
    let mcp_oauth_url = format!("{base_url}/mcp/oauth");
    let sse_url = format!("{base_url}/sse");
    let total_requests = persistent_total.max(state.usage.summary().total_requests);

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

        let access_key = match tool.access {
            ToolAccess::Public => "public",
            ToolAccess::Authenticated | ToolAccess::Owner => "authenticated",
        };
        let badge = match tool.access {
            ToolAccess::Public => {
                r#"<span class="badge badge-ok" data-i18n-en="Guest" data-i18n-id="Tamu">Guest</span>"#
            }
            ToolAccess::Authenticated => {
                r#"<span class="badge badge-auth" data-i18n-en="Login" data-i18n-id="Login">Login</span>"#
            }
            ToolAccess::Owner => {
                r#"<span class="badge badge-auth" data-i18n-en="Owner only" data-i18n-id="Khusus Owner">Owner only</span>"#
            }
        };

        let params_html = if tool.params.is_empty() {
            r#"<p class="muted" style="margin:8px 0 0;font-size:12.5px;" data-i18n-en="No parameters required." data-i18n-id="Tool ini tidak memerlukan parameter tambahan.">No parameters required.</p>"#.to_string()
        } else {
            let mut rows = String::new();
            for p in tool.params {
                rows.push_str(&format!(
                    r#"<tr>
                    <td class="mono" style="font-weight:600;">{}</td>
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
            <thead><tr><th>Parameter</th><th>Type</th><th>Req</th><th>Default</th><th>Description</th></tr></thead>
            <tbody>{rows}</tbody>
          </table></div>"#
            )
        };

        let search_blob = format!(
            "{} {} {} {} {}",
            tool.name, tool.category, copy.en_title, copy.id_title, copy.en_desc
        )
        .to_lowercase();

        tools_html.push_str(&format!(
            r#"<div class="tool-card" data-access="{access_key}" data-search="{search_attr}">
      <div class="tool-head">
        <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
          <strong style="font-size:14.5px;letter-spacing:-0.01em;" data-i18n-en="{en_t}" data-i18n-id="{id_t}">{en_t}</strong>
          {badge}
        </div>
        <span class="pill">{cat}</span>
      </div>
      <p class="tool-desc" data-i18n-en="{en_d}" data-i18n-id="{id_d}">{en_d}</p>
      <details class="tech-details">
        <summary>{SVG_CHEVRON} <span data-i18n-en="Schema &amp; Parameters" data-i18n-id="Skema &amp; Parameter">Schema &amp; Parameters</span> <code class="tool-fn">{tname}</code></summary>
        {params_html}
      </details>
    </div>"#,
            search_attr = escape_html_attr(&search_blob),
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
        r##"<!DOCTYPE html>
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
      --bg: #F6F8FC;
      --bg-glow: radial-gradient(ellipse 80% 50% at 50% -10%, rgba(56, 189, 248, 0.14), transparent);
      --surface: rgba(255, 255, 255, 0.88);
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
      --warn-bg: rgba(245, 158, 11, 0.1);
      --warn-text: #D97706;
      --warn-border: rgba(245, 158, 11, 0.28);
      --shadow: 0 1px 2px rgba(15, 23, 42, 0.04), 0 8px 24px rgba(15, 23, 42, 0.04);
      --mono: 'JetBrains Mono', ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
      --sans: 'Inter', system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;
    }}
    html[data-theme="dark"] {{
      --bg: #07090E;
      --bg-glow: radial-gradient(ellipse 80% 50% at 50% -10%, rgba(56, 189, 248, 0.16), transparent);
      --surface: rgba(17, 20, 28, 0.82);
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
      --warn-bg: rgba(245, 158, 11, 0.12);
      --warn-text: #FBBF24;
      --warn-border: rgba(245, 158, 11, 0.3);
      --shadow: 0 1px 2px rgba(0, 0, 0, 0.3), 0 12px 32px rgba(0, 0, 0, 0.35);
    }}
    * {{ box-sizing: border-box; }}
    body {{
      margin: 0;
      background-color: var(--bg);
      background-image: var(--bg-glow);
      background-attachment: fixed;
      color: var(--text);
      font-family: var(--sans);
      font-size: 14px;
      line-height: 1.6;
      -webkit-font-smoothing: antialiased;
    }}
    .container {{ max-width: 1120px; margin: 0 auto; padding: 16px 20px 72px; }}
    .topbar {{
      position: sticky; top: 12px; z-index: 20;
      display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px;
      padding: 10px 16px;
      background: var(--surface);
      backdrop-filter: blur(14px);
      -webkit-backdrop-filter: blur(14px);
      border: 1px solid var(--border);
      border-radius: 14px;
      box-shadow: var(--shadow);
      margin-bottom: 24px;
    }}
    .brand {{ display: flex; align-items: center; gap: 11px; }}
    .brand-icon {{ width: 36px; height: 36px; border-radius: 10px; border: 1px solid var(--border); }}
    .btn {{
      display: inline-flex; align-items: center; justify-content: center; gap: 6px;
      padding: 7px 12px; border-radius: 9px;
      border: 1px solid var(--border); background: var(--surface-2); color: var(--text);
      font-size: 12.5px; font-weight: 500; text-decoration: none; cursor: pointer;
      transition: transform .12s ease, border-color .15s ease, opacity .15s ease;
    }}
    .btn:hover {{ border-color: var(--border-strong); transform: translateY(-1px); }}
    .btn-primary {{
      background: linear-gradient(135deg, var(--accent), var(--accent-2));
      color: #FFFFFF; border-color: transparent; font-weight: 600;
    }}
    .btn-dark {{ background: var(--primary-bg); color: var(--primary-text); border-color: transparent; font-weight: 600; }}
    .hero {{
      position: relative; overflow: hidden;
      background: var(--surface); border: 1px solid var(--border); border-radius: 20px;
      padding: 36px 32px; margin-bottom: 24px; box-shadow: var(--shadow);
    }}
    .hero-eyebrow {{
      display: inline-flex; align-items: center; gap: 8px;
      padding: 4px 11px; border-radius: 999px;
      background: var(--surface-2); border: 1px solid var(--border);
      font-size: 12px; font-weight: 600; color: var(--muted); margin-bottom: 14px;
    }}
    .dot-live {{
      width: 7px; height: 7px; border-radius: 999px; background: #10B981;
      box-shadow: 0 0 0 3px rgba(16, 185, 129, 0.22);
    }}
    .hero h1 {{
      margin: 0 0 12px; font-size: clamp(24px, 3.6vw, 34px);
      line-height: 1.18; letter-spacing: -0.03em; font-weight: 800;
    }}
    .grad-text {{
      background: linear-gradient(135deg, var(--accent), var(--accent-2));
      -webkit-background-clip: text; -webkit-text-fill-color: transparent;
    }}
    .hero p {{ margin: 0 0 22px; color: var(--muted); font-size: 15px; max-width: 740px; }}
    .endpoint-switch {{ display: inline-flex; gap: 4px; padding: 3px; border-radius: 9px; background: var(--surface-2); border: 1px solid var(--border); margin-bottom: 10px; }}
    .ep-btn {{
      padding: 5px 11px; border: none; border-radius: 7px; background: transparent;
      color: var(--muted); font-size: 12px; font-weight: 600; cursor: pointer;
    }}
    .ep-btn.active {{ background: var(--surface-solid); color: var(--text); box-shadow: 0 1px 2px rgba(0,0,0,0.08); }}
    .url-bar {{
      display: flex; flex-wrap: wrap; gap: 10px; align-items: center;
      padding: 8px 10px; border-radius: 13px;
      background: var(--surface-2); border: 1px solid var(--border);
    }}
    .url-input {{
      flex: 1; min-width: 220px; border: none; background: transparent;
      color: var(--accent); font-family: var(--mono); font-size: 13.5px; font-weight: 600; outline: none; padding: 4px 6px;
    }}
    .meta-row {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 12px; margin-top: 20px; }}
    .stat-card {{
      position: relative; overflow: hidden;
      display: flex; align-items: center; gap: 12px;
      padding: 14px 16px; border-radius: 14px;
      background: var(--surface-solid); border: 1px solid var(--border);
      transition: transform .16s ease, border-color .16s ease, box-shadow .16s ease;
    }}
    .stat-card:hover {{ transform: translateY(-2px); border-color: var(--border-strong); box-shadow: var(--shadow); }}
    .stat-icon {{
      width: 38px; height: 38px; border-radius: 11px; flex-shrink: 0;
      display: flex; align-items: center; justify-content: center;
    }}
    .stat-icon.sky {{ background: rgba(2, 132, 199, 0.12); color: var(--accent); }}
    .stat-icon.emerald {{ background: rgba(16, 185, 129, 0.12); color: var(--ok-text); }}
    .stat-icon.indigo {{ background: rgba(79, 70, 229, 0.12); color: var(--accent-2); }}
    .stat-icon.amber {{ background: rgba(245, 158, 11, 0.12); color: var(--warn-text); }}
    .stat-val {{ font-size: 18px; font-weight: 800; letter-spacing: -0.02em; line-height: 1.2; }}
    .stat-lbl {{ font-size: 11.5px; font-weight: 600; color: var(--muted); }}
    .stat-sub {{ font-size: 11px; color: var(--dim); margin-top: 1px; }}
    .card {{ background: var(--surface); border: 1px solid var(--border); border-radius: 16px; padding: 22px; box-shadow: var(--shadow); }}
    .card h2 {{ margin: 0 0 14px; font-size: 17px; letter-spacing: -0.015em; }}
    .tabs {{ display: inline-flex; gap: 4px; padding: 4px; border-radius: 10px; background: var(--surface-2); border: 1px solid var(--border); margin-bottom: 16px; }}
    .tab-btn {{ padding: 7px 14px; border-radius: 7px; border: none; background: transparent; color: var(--muted); font-size: 12.5px; font-weight: 600; cursor: pointer; }}
    .tab-btn.active {{ background: var(--surface-solid); color: var(--text); box-shadow: 0 1px 3px rgba(0,0,0,0.08); }}
    .tab-panel {{ display: none; }}
    .tab-panel.active {{ display: block; }}
    .steps {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(230px, 1fr)); gap: 12px; }}
    .step {{ padding: 16px; border-radius: 12px; background: var(--surface-2); border: 1px solid var(--border); }}
    .step-num {{
      display: inline-flex; width: 24px; height: 24px; align-items: center; justify-content: center;
      border-radius: 7px; background: linear-gradient(135deg, var(--accent), var(--accent-2));
      color: #FFFFFF; font-size: 12px; font-weight: 700; margin-bottom: 10px;
    }}
    .dev-grid {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(290px, 1fr)); gap: 12px; }}
    .dev-card {{ background: var(--surface-2); border: 1px solid var(--border); border-radius: 12px; padding: 14px; min-width: 0; }}
    .code-box {{
      margin: 8px 0 0; padding: 12px; border-radius: 9px;
      border: 1px solid var(--border); background: var(--surface-solid);
      font-family: var(--mono); font-size: 11.8px; line-height: 1.5;
      overflow-x: auto; white-space: pre-wrap; word-break: break-word;
    }}
    .mono {{ font-family: var(--mono); }}
    .muted {{ color: var(--muted); }}
    .accent {{ color: var(--accent); }}
    .pill {{
      display: inline-flex; align-items: center; gap: 6px; padding: 3px 10px;
      border-radius: 999px; border: 1px solid var(--border); background: var(--surface-2);
      font-size: 11.5px; color: var(--muted); font-weight: 500;
    }}
    .badge {{ display: inline-flex; align-items: center; padding: 2px 8px; border-radius: 999px; font-size: 11px; font-weight: 600; border: 1px solid transparent; }}
    .badge-ok {{ color: var(--ok-text); background: var(--ok-bg); border-color: var(--ok-border); }}
    .badge-auth {{ color: var(--warn-text); background: var(--warn-bg); border-color: var(--warn-border); }}
    .tools-toolbar {{
      display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px;
      margin: 26px 0 14px;
    }}
    .filter-group {{ display: flex; gap: 6px; flex-wrap: wrap; align-items: center; }}
    .filter-btn {{
      padding: 6px 12px; border-radius: 999px; border: 1px solid var(--border);
      background: var(--surface); color: var(--muted); font-size: 12px; font-weight: 600; cursor: pointer;
    }}
    .filter-btn.active {{ background: var(--primary-bg); color: var(--primary-text); border-color: transparent; }}
    .search-wrap {{
      display: flex; align-items: center; gap: 7px; padding: 6px 12px;
      border-radius: 999px; border: 1px solid var(--border); background: var(--surface);
      min-width: 210px;
    }}
    .search-wrap input {{ border: none; background: transparent; color: var(--text); font-size: 12.5px; outline: none; width: 100%; }}
    .tools-grid {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(340px, 1fr)); gap: 12px; }}
    .tool-card {{
      background: var(--surface); border: 1px solid var(--border); border-radius: 14px;
      padding: 16px 18px; box-shadow: var(--shadow); transition: border-color .15s ease;
    }}
    .tool-card:hover {{ border-color: var(--border-strong); }}
    .tool-head {{ display: flex; justify-content: space-between; align-items: flex-start; gap: 8px; flex-wrap: wrap; }}
    .tool-desc {{ margin: 8px 0 12px; color: var(--muted); font-size: 13px; }}
    .tool-fn {{ font-family: var(--mono); font-size: 11.5px; padding: 2px 6px; border-radius: 5px; background: var(--surface-2); border: 1px solid var(--border); color: var(--text); }}
    .tech-details {{ border-top: 1px solid var(--border); padding-top: 10px; }}
    .tech-details summary {{ cursor: pointer; font-size: 12px; font-weight: 600; color: var(--accent); user-select: none; display: inline-flex; align-items: center; gap: 6px; list-style: none; }}
    .table-wrap {{ overflow-x: auto; margin-top: 10px; }}
    .param-table {{ width: 100%; border-collapse: collapse; font-size: 12px; }}
    .param-table th {{ text-align: left; font-size: 10.5px; color: var(--dim); padding: 6px 8px; border-bottom: 1px solid var(--border); text-transform: uppercase; letter-spacing: 0.04em; }}
    .param-table td {{ padding: 6px 8px; border-bottom: 1px solid var(--border); vertical-align: top; }}
    .param-table tr:last-child td {{ border-bottom: none; }}
    @media (max-width: 640px) {{
      .hero {{ padding: 24px 18px; }}
      .tools-grid {{ grid-template-columns: 1fr; }}
    }}
  </style>
</head>
<body>
  <div class="container">
    <header class="topbar">
      <div class="brand">
        <img src="/icon.png" alt="Personal MCP Hub" class="brand-icon" />
        <div>
          <div style="font-size:14.5px;font-weight:700;letter-spacing:-0.01em;">Personal MCP Hub</div>
          <div style="font-size:11.5px;color:var(--muted);" data-i18n-en="Rust MCP Gateway • Free &amp; Private" data-i18n-id="Gerbang MCP Rust • Publik &amp; Privat">Rust MCP Gateway • Free &amp; Private</div>
        </div>
      </div>
      <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
        <span class="badge badge-ok"><span class="dot-live" style="margin-right:6px;"></span>Online &bull; {total_requests} req</span>
        <button id="lang-toggle" type="button" class="btn" onclick="toggleLang()">{SVG_GLOBE} <span id="lang-label">EN</span></button>
        <button id="theme-toggle" type="button" class="btn" onclick="toggleTheme()"></button>
        <a href="/dashboard" class="btn btn-primary"><span data-i18n-en="Dashboard" data-i18n-id="Dashboard">Dashboard</span> {SVG_ARROW}</a>
      </div>
    </header>

    <section class="hero">
      <div class="hero-eyebrow"><span class="dot-live"></span> <span data-i18n-en="Model Context Protocol • Stateless Rust Engine" data-i18n-id="Model Context Protocol • Engine Rust Stateless">Model Context Protocol • Stateless Rust Engine</span></div>
      <h1><span data-i18n-en="Connect Your AI to" data-i18n-id="Hubungkan AI Anda ke">Connect Your AI to</span> <span class="grad-text" data-i18n-en="Research, Web &amp; Automation" data-i18n-id="Riset, Web &amp; Otomasi">Research, Web &amp; Automation</span></h1>
      <p data-i18n-en="A fast, zero-friction MCP gateway for Gemini, Claude, ChatGPT, and Cursor. Fetch curated tech feeds, extract clean Markdown from the web, inspect SSL/headers, or unlock private Telegram, n8n, and cloud blueprint tools via OAuth." data-i18n-id="Gerbang MCP cepat tanpa login untuk Gemini, Claude, ChatGPT, dan Cursor. Ambil berita teknologi, ekstrak artikel web ke Markdown bersih, cek SSL/header, atau buka alat Telegram, n8n, dan cloud blueprint privat via OAuth.">
        A fast, zero-friction MCP gateway for Gemini, Claude, ChatGPT, and Cursor. Fetch curated tech feeds, extract clean Markdown from the web, inspect SSL/headers, or unlock private Telegram, n8n, and cloud blueprint tools via OAuth.
      </p>

      <div>
        <div class="endpoint-switch">
          <button id="ep-public" type="button" class="ep-btn active" onclick="setEndpoint('public')" data-i18n-en="Public MCP (Zero-Auth)" data-i18n-id="MCP Publik (Tanpa Login)">Public MCP (Zero-Auth)</button>
          <button id="ep-oauth" type="button" class="ep-btn" onclick="setEndpoint('oauth')" data-i18n-en="OAuth MCP (Web AI)" data-i18n-id="MCP OAuth (Web AI)">OAuth MCP (Web AI)</button>
        </div>
        <div class="url-bar">
          <input id="hero-mcp-url" class="url-input" type="text" readonly value="{mcp_url_attr}" />
          <button id="hero-copy-btn" type="button" class="btn btn-dark" onclick="copyValue('hero-mcp-url', this)">{SVG_COPY} <span data-i18n-en="Copy URL" data-i18n-id="Salin URL">Copy URL</span></button>
        </div>
      </div>

      <div class="meta-row">
        <div class="stat-card">
          <div class="stat-icon sky">{SVG_ACTIVITY}</div>
          <div>
            <div class="stat-val">{total_requests}</div>
            <div class="stat-lbl" data-i18n-en="Total Requests" data-i18n-id="Total Request">Total Requests</div>
            <div class="stat-sub" data-i18n-en="Persistent counter" data-i18n-id="Tersimpan permanen">Persistent counter</div>
          </div>
        </div>
        <div class="stat-card">
          <div class="stat-icon emerald">{SVG_USERS}</div>
          <div>
            <div class="stat-val">{unique_users}</div>
            <div class="stat-lbl" data-i18n-en="Unique Users" data-i18n-id="Pengguna Unik">Unique Users</div>
            <div class="stat-sub" data-i18n-en="Active AI clients" data-i18n-id="Klien AI aktif">Active AI clients</div>
          </div>
        </div>
        <div class="stat-card">
          <div class="stat-icon indigo">{SVG_LAYERS}</div>
          <div>
            <div class="stat-val">{tool_count} Tools</div>
            <div class="stat-lbl" data-i18n-en="Built-in Capabilities" data-i18n-id="Fitur Siap Pakai">Built-in Capabilities</div>
            <div class="stat-sub" data-i18n-en="Public &amp; OAuth Vault" data-i18n-id="Publik &amp; OAuth Vault">Public &amp; OAuth Vault</div>
          </div>
        </div>
        <div class="stat-card">
          <div class="stat-icon amber">{SVG_SHIELD}</div>
          <div>
            <div class="stat-val">{rl_max} / {window_secs}s</div>
            <div class="stat-lbl" data-i18n-en="Rate Limit &amp; Vault" data-i18n-id="Batas Aman &amp; Vault">Rate Limit &amp; Vault</div>
            <div class="stat-sub">AES-256-GCM Encrypted</div>
          </div>
        </div>
      </div>
    </section>

    <section class="card">
      <div style="display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:12px;margin-bottom:8px;">
        <h2 style="margin:0;" data-i18n-en="Quick Setup" data-i18n-id="Cara Pakai Cepat">Quick Setup</h2>
        <div class="tabs" style="margin:0;">
          <button id="btn-tab-user" type="button" class="tab-btn active" onclick="switchTab('user')" data-i18n-en="Web AI / Connectors" data-i18n-id="Web AI / Connectors">Web AI / Connectors</button>
          <button id="btn-tab-dev" type="button" class="tab-btn" onclick="switchTab('dev')" data-i18n-en="CLI &amp; IDE Config" data-i18n-id="Konfigurasi CLI &amp; IDE">CLI &amp; IDE Config</button>
        </div>
      </div>

      <div id="panel-user" class="tab-panel active">
        <div class="steps">
          <div class="step">
            <div class="step-num">1</div>
            <strong style="display:block;margin-bottom:4px;" data-i18n-en="Copy MCP Endpoint" data-i18n-id="Salin Endpoint MCP">Copy MCP Endpoint</strong>
            <span class="muted" style="font-size:13px;" data-i18n-en="Use Public MCP for instant access, or OAuth MCP for your private tools." data-i18n-id="Gunakan MCP Publik untuk akses instan, atau MCP OAuth untuk alat pribadi Anda.">Use Public MCP for instant access, or OAuth MCP for your private tools.</span>
          </div>
          <div class="step">
            <div class="step-num">2</div>
            <strong style="display:block;margin-bottom:4px;" data-i18n-en="Add to Gemini / Claude" data-i18n-id="Tempel di Gemini / Claude">Add to Gemini / Claude</strong>
            <span class="muted" style="font-size:13px;" data-i18n-en="Paste the URL into Connected Apps or Connectors. OAuth handles login automatically." data-i18n-id="Tempelkan URL di menu Connected Apps atau Connectors. OAuth akan memandu login otomatis.">Paste the URL into Connected Apps or Connectors. OAuth handles login automatically.</span>
          </div>
          <div class="step">
            <div class="step-num">3</div>
            <strong style="display:block;margin-bottom:4px;" data-i18n-en="Configure Vault (Optional)" data-i18n-id="Atur Vault (Opsional)">Configure Vault (Optional)</strong>
            <span class="muted" style="font-size:13px;" data-i18n-en="Sign in to Dashboard to save encrypted Telegram, n8n, and monitored URLs." data-i18n-id="Masuk ke Dashboard untuk menyimpan kredensial Telegram, n8n, dan URL pantauan secara terenkripsi.">Sign in to Dashboard to save encrypted Telegram, n8n, and monitored URLs.</span>
          </div>
        </div>
      </div>

      <div id="panel-dev" class="tab-panel">
        <div style="margin-bottom:12px;font-size:12.5px;color:var(--muted);">
          Streamable HTTP: <span class="mono accent">{mcp_url_attr}</span> &bull; Legacy SSE: <span class="mono accent">{sse_url_attr}</span>
        </div>
        <div class="dev-grid">
          <div class="dev-card">
            <div style="display:flex;justify-content:space-between;align-items:center;">
              <strong>Gemini CLI</strong>
              <button type="button" class="btn" style="padding:4px 9px;font-size:11.5px;" onclick="copyPre('cfg-gemini', this)">{SVG_COPY} Copy</button>
            </div>
            <div class="muted" style="font-size:11.5px;margin-top:2px;"><span class="mono">~/.gemini/settings.json</span></div>
            <pre id="cfg-gemini" class="code-box">{gemini_cfg}</pre>
          </div>
          <div class="dev-card">
            <div style="display:flex;justify-content:space-between;align-items:center;">
              <strong>Claude Code</strong>
              <button type="button" class="btn" style="padding:4px 9px;font-size:11.5px;" onclick="copyPre('cfg-claude', this)">{SVG_COPY} Copy</button>
            </div>
            <div class="muted" style="font-size:11.5px;margin-top:2px;">Terminal command</div>
            <pre id="cfg-claude" class="code-box">{claude_cmd}</pre>
          </div>
          <div class="dev-card">
            <div style="display:flex;justify-content:space-between;align-items:center;">
              <strong>Cursor</strong>
              <button type="button" class="btn" style="padding:4px 9px;font-size:11.5px;" onclick="copyPre('cfg-cursor', this)">{SVG_COPY} Copy</button>
            </div>
            <div class="muted" style="font-size:11.5px;margin-top:2px;"><span class="mono">.cursor/mcp.json</span></div>
            <pre id="cfg-cursor" class="code-box">{cursor_cfg}</pre>
          </div>
        </div>
      </div>
    </section>

    <section class="card" style="margin-top:18px;">
      <h2 data-i18n-en="Guest or Login" data-i18n-id="Tamu atau Login">Guest or Login</h2>
      <div class="steps">
        <div class="step">
          <span class="badge badge-ok" data-i18n-en="Guest" data-i18n-id="Tamu">Guest</span>
          <strong style="display:block;margin:8px 0 4px;">{guest_count} Tools</strong>
          <span class="muted" style="font-size:13px;" data-i18n-en="No account needed. Public research, web and utility tools. Limited per IP address." data-i18n-id="Tanpa akun. Tool publik untuk riset, web, dan utilitas. Batas per alamat IP.">No account needed. Public research, web and utility tools. Limited per IP address.</span>
        </div>
        <div class="step">
          <span class="badge badge-auth" data-i18n-en="Login" data-i18n-id="Login">Login</span>
          <strong style="display:block;margin:8px 0 4px;" data-i18n-en="Guest tools plus your own data" data-i18n-id="Tool tamu ditambah data Anda">Guest tools plus your own data</strong>
          <span class="muted" style="font-size:13px;" data-i18n-en="Private blueprints and news history. Telegram and n8n tools appear after you connect your own in the Dashboard. Limited per account." data-i18n-id="Blueprint dan riwayat berita pribadi. Tool Telegram dan n8n muncul setelah milik Anda dihubungkan di Dashboard. Batas per akun.">Private blueprints and news history. Telegram and n8n tools appear after you connect your own in the Dashboard. Limited per account.</span>
        </div>
      </div>
    </section>

    <section>
      <div class="tools-toolbar">
        <div>
          <h2 style="margin:0;font-size:18px;letter-spacing:-0.015em;" data-i18n-en="Available Tools" data-i18n-id="Daftar Tools MCP">Available Tools</h2>
        </div>
        <div class="filter-group">
          <button type="button" class="filter-btn active" onclick="filterTools('all', this)" data-i18n-en="All ({tool_count})" data-i18n-id="Semua ({tool_count})">All ({tool_count})</button>
          <button type="button" class="filter-btn" onclick="filterTools('public', this)" data-i18n-en="Guest" data-i18n-id="Tamu">Guest</button>
          <button type="button" class="filter-btn" onclick="filterTools('authenticated', this)" data-i18n-en="Login" data-i18n-id="Login">Login</button>
          <div class="search-wrap">
            {SVG_SEARCH}
            <input id="tool-search" type="search" placeholder="Filter tools..." oninput="applyToolFilters()" />
          </div>
        </div>
      </div>
      <div id="tools-grid" class="tools-grid">
        {tools_html}
      </div>
    </section>

    <footer style="margin-top:40px;padding-top:18px;border-top:1px solid var(--border);display:flex;flex-wrap:wrap;justify-content:space-between;align-items:center;gap:12px;font-size:12.5px;color:var(--muted);">
      <div>
        Built by <strong style="color:var(--text);">Muhammad Affif | NOURIVEX</strong> &bull;
        <a href="https://nour.web.id" target="_blank" rel="noopener noreferrer" style="color:var(--accent);text-decoration:none;">nour.web.id</a>
      </div>
      <div style="display:flex;gap:14px;">
        <a href="https://github.com/Nourivex/personal-mcp-hub" target="_blank" rel="noopener noreferrer" style="color:var(--muted);text-decoration:none;">GitHub</a>
        <a href="/privacy" style="color:var(--muted);text-decoration:none;">Privacy</a>
        <a href="/terms" style="color:var(--muted);text-decoration:none;">Terms</a>
      </div>
    </footer>
  </div>

  <script>
    var SUN_SVG = '{SVG_SUN}';
    var MOON_SVG = '{SVG_MOON}';
    var PUBLIC_MCP_URL = '{mcp_url_js}';
    var OAUTH_MCP_URL = '{mcp_oauth_url_js}';
    var activeAccessFilter = 'all';

    function setEndpoint(mode) {{
      document.getElementById('ep-public').classList.toggle('active', mode === 'public');
      document.getElementById('ep-oauth').classList.toggle('active', mode === 'oauth');
      document.getElementById('hero-mcp-url').value = mode === 'oauth' ? OAUTH_MCP_URL : PUBLIC_MCP_URL;
    }}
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
    function filterTools(access, btn) {{
      activeAccessFilter = access;
      var btns = document.querySelectorAll('.filter-btn');
      for (var i = 0; i < btns.length; i++) btns[i].classList.remove('active');
      if (btn) btn.classList.add('active');
      applyToolFilters();
    }}
    function applyToolFilters() {{
      var q = (document.getElementById('tool-search').value || '').trim().toLowerCase();
      var cards = document.querySelectorAll('#tools-grid .tool-card');
      for (var i = 0; i < cards.length; i++) {{
        var c = cards[i];
        var matchAccess = activeAccessFilter === 'all' || c.getAttribute('data-access') === activeAccessFilter;
        var matchSearch = !q || (c.getAttribute('data-search') || '').indexOf(q) !== -1;
        c.style.display = (matchAccess && matchSearch) ? '' : 'none';
      }}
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
</html>"##,
        total_requests = total_requests,
        unique_users = unique_users,
        mcp_url_attr = escape_html_attr(&mcp_url),
        sse_url_attr = escape_html_attr(&sse_url),
        mcp_url_js = escape_html_attr(&mcp_url),
        mcp_oauth_url_js = escape_html_attr(&mcp_oauth_url),
        rl_max = state.env.mcp_rate_limit_max,
        gemini_cfg = escape_html_attr(&gemini_cli_config),
        claude_cmd = escape_html_attr(&claude_code_cmd),
        cursor_cfg = escape_html_attr(&cursor_config),
        tool_count = MCP_TOOL_CATALOG.len(),
        guest_count = MCP_TOOL_CATALOG
            .iter()
            .filter(|t| t.access == ToolAccess::Public)
            .count(),
    )
}

pub fn render_legal_page(state: &AppState, is_privacy: bool) -> String {
    let base_url = escape_html_attr(&state.env.public_base_url);
    let title = if is_privacy {
        "Privacy Policy — Personal MCP Hub"
    } else {
        "Terms of Service — Personal MCP Hub"
    };
    let heading = if is_privacy {
        "Privacy Policy"
    } else {
        "Terms of Service"
    };
    let body_html = if is_privacy {
        r#"
        <p><strong>Personal MCP Hub</strong> respects your privacy and minimizes data collection to what is strictly necessary to operate the MCP gateway.</p>
        <h3>1. Authentication Data</h3>
        <p>When you sign in via Google OAuth or email, we only store your email address to identify your dashboard session, Personal Access Tokens, and encrypted integration vault.</p>
        <h3>2. Encrypted Integration Vault</h3>
        <p>Optional credentials you save in <code>/dashboard</code> (such as Telegram Bot Token, n8n Webhook URL/Secret, GitHub Token, or Monitored URLs) are encrypted using <strong>AES-256-GCM</strong> before storage and are never returned in plaintext.</p>
        <h3>3. Telemetry &amp; Rate Limiting</h3>
        <p>Public MCP requests are rate-limited by IP using a one-way SHA-256 hash prefix in memory. Recent tool call telemetry in the dashboard is kept in memory only.</p>
        <h3>4. Contact</h3>
        <p>For data deletion or questions, you can delete your vault directly from <code>/dashboard</code> or contact the owner at <code>admin@mcp.nour.web.id</code>.</p>
        "#
    } else {
        r#"
        <p>By accessing <strong>Personal MCP Hub</strong>, you agree to use the public and authenticated MCP tools responsibly.</p>
        <h3>1. Acceptable Use</h3>
        <p>Public tools are provided free of charge subject to per-IP rate limits. Automated abuse, scraping attacks, or attempts to bypass rate limits may result in temporary IP throttling.</p>
        <h3>2. Private Integrations</h3>
        <p>You are responsible for the tokens and webhooks you configure inside your encrypted vault in <code>/dashboard</code>. You may revoke Personal Access Tokens or delete your vault at any time.</p>
        <h3>3. Availability</h3>
        <p>The service is provided on an "as-is" basis without uptime guarantees.</p>
        "#
    };

    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{title}</title>
  <link rel="icon" href="/favicon.ico" />
  <script>
    (function () {{
      var t = localStorage.getItem('mcp-theme') || 'light';
      document.documentElement.setAttribute('data-theme', t);
    }})();
  </script>
  <style>
    :root {{ --bg:#F6F8FC; --card:#FFFFFF; --text:#0F172A; --muted:#475569; --border:rgba(15,23,42,0.1); --accent:#0284C7; }}
    html[data-theme="dark"] {{ --bg:#07090E; --card:#11141C; --text:#F8FAFC; --muted:#94A3B8; --border:rgba(255,255,255,0.1); --accent:#38BDF8; }}
    body {{ margin:0; font-family:'Inter',system-ui,-apple-system,sans-serif; background:var(--bg); color:var(--text); line-height:1.65; padding:32px 18px; }}
    .wrap {{ max-width:740px; margin:0 auto; background:var(--card); border:1px solid var(--border); border-radius:18px; padding:28px 32px; }}
    h1 {{ margin:0 0 6px; font-size:24px; }}
    h3 {{ margin:20px 0 6px; font-size:15px; }}
    p {{ margin:0 0 12px; color:var(--muted); font-size:14px; }}
    code {{ font-family:ui-monospace,monospace; font-size:12.5px; color:var(--accent); }}
    a {{ color:var(--accent); text-decoration:none; font-weight:600; font-size:13px; }}
  </style>
</head>
<body>
  <div class="wrap">
    <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;margin-bottom:18px;padding-bottom:14px;border-bottom:1px solid var(--border);">
      <div style="display:flex;align-items:center;gap:10px;">
        <img src="/icon.png" alt="MCP Hub" width="32" height="32" style="border-radius:8px;" />
        <div>
          <h1>{heading}</h1>
          <div style="font-size:12px;color:var(--muted);">{base_url}</div>
        </div>
      </div>
      <a href="/">&larr; Back to Home</a>
    </div>
    {body_html}
  </div>
</body>
</html>"##
    )
}
