use crate::dashboard::ui::{Copy2, text};
use crate::oauth::escape_html_attr;
use crate::services::public_catalog::{MCP_TOOL_CATALOG, PublicToolDoc, ToolAccess};
use crate::shell::{self, Listing, copy_button};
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

const VERSIONS: &[(&str, &str)] = &[("en", "/"), ("id", "/id"), ("x-default", "/")];

const FILTER_JS: &str = include_str!("public_page.js");

/// The Private suffix of a category repeats what the access label already says.
fn category(tool: &PublicToolDoc) -> &'static str {
    tool.category.trim_end_matches(" (Private)")
}

fn category_id(name: &'static str) -> &'static str {
    match name {
        "Automation" => "Otomasi",
        "Infrastructure" => "Infrastruktur",
        "Knowledge" => "Pengetahuan",
        "Research" => "Riset",
        "Security" => "Keamanan",
        "Storage" => "Penyimpanan",
        "Utility" => "Utilitas",
        "Web Extractor" => "Ekstraksi web",
        "Memory" => "Memori",
        "Reminders" => "Pengingat",
        "Developer" => "Developer",
        other => other,
    }
}

fn params_table(tool: &PublicToolDoc) -> String {
    if tool.params.is_empty() {
        return text(
            "p",
            r#"class="muted""#,
            ("No parameters.", "Tanpa parameter."),
        );
    }
    let head: String = [
        ("Parameter", "Parameter"),
        ("Type", "Tipe"),
        ("Required", "Wajib"),
        ("Default", "Bawaan"),
        ("Description", "Keterangan"),
    ]
    .into_iter()
    .map(|copy| text("th", "", copy))
    .collect();
    let rows: String = tool
        .params
        .iter()
        .map(|p| {
            format!(
                r#"<tr><td class="mono">{}</td><td class="mono">{}</td>{}<td class="mono">{}</td><td>{}</td></tr>"#,
                escape_html_attr(p.name),
                escape_html_attr(p.param_type),
                text("td", "", if p.required { ("Yes", "Ya") } else { ("No", "Tidak") }),
                escape_html_attr(p.default_value.unwrap_or("-")),
                escape_html_attr(p.description),
            )
        })
        .collect();
    format!("<table><thead><tr>{head}</tr></thead><tbody>{rows}</tbody></table>")
}

fn tool_row(tool: &PublicToolDoc) -> String {
    let copy = tool_copy(tool.name).unwrap_or(LocalizedToolCopy {
        en_title: tool.name,
        id_title: tool.name,
        en_desc: tool.description,
        id_desc: tool.description,
    });
    let (access, level, label): (_, _, Copy2) = match tool.access {
        ToolAccess::Public => ("public", "public", ("Guest", "Tamu")),
        ToolAccess::Authenticated => ("authenticated", "login", ("Login", "Login")),
        ToolAccess::Owner => ("authenticated", "owner", ("Owner only", "Khusus Owner")),
    };
    let search = format!(
        "{} {} {} {} {} {}",
        tool.name, tool.category, copy.en_title, copy.id_title, copy.en_desc, copy.id_desc
    )
    .to_lowercase();
    let both = |tag: &str, en: &str, id: &str| {
        let (en, id) = (escape_html_attr(en), escape_html_attr(id));
        format!(r#"<{tag} data-i18n-en="{en}" data-i18n-id="{id}">{en}</{tag}>"#)
    };
    format!(
        r#"<details class="tool" data-access="{access}" data-search="{}"><summary><div>{}{}</div>{}</summary><div class="params"><span class="mono">{}</span>{}</div></details>"#,
        escape_html_attr(&search),
        both("b", copy.en_title, copy.id_title),
        text("span", &format!(r#"class="lvl lvl-{level}""#), label),
        both("p", copy.en_desc, copy.id_desc),
        escape_html_attr(tool.name),
        params_table(tool),
    )
}

/// Tools grouped by category, in catalog order.
fn tool_groups() -> String {
    let mut groups: Vec<(&'static str, String)> = Vec::new();
    for tool in MCP_TOOL_CATALOG {
        let name = category(tool);
        let row = tool_row(tool);
        match groups.iter_mut().find(|(n, _)| *n == name) {
            Some((_, rows)) => rows.push_str(&row),
            None => groups.push((name, row)),
        }
    }
    groups
        .into_iter()
        .map(|(name, rows)| {
            format!(
                r#"<section class="kind">{}<div class="toolset">{rows}</div></section>"#,
                text("h3", "", (name, category_id(name)))
            )
        })
        .collect()
}

fn header(dashboard: bool) -> String {
    let link = if dashboard {
        text(
            "a",
            r#"class="btn btn-primary" href="/dashboard""#,
            ("Open dashboard", "Buka dashboard"),
        )
    } else {
        String::new()
    };
    format!(
        r#"<header class="bar"><div class="wrap">{}<div class="tools">{}{link}</div></div></header>"#,
        shell::brand(),
        shell::switches()
    )
}

const FOOTER: &str = r#"<footer class="foot"><div class="wrap"><span>Muhammad Affif | <a href="https://nour.web.id">NOURIVEX</a></span><nav><a href="/" hreflang="en">English</a><a href="/id" hreflang="id">Bahasa Indonesia</a><a href="https://github.com/Nourivex/personal-mcp-hub">GitHub</a><a href="/privacy" data-i18n-en="Privacy" data-i18n-id="Privasi">Privacy</a><a href="/terms" data-i18n-en="Terms" data-i18n-id="Ketentuan">Terms</a></nav></div></footer>"#;

fn code_card(id: &str, title: &str, place: Copy2, code: &str) -> String {
    format!(
        r#"<div class="box code"><header><div><h3>{title}</h3>{}</div>{}</header><pre id="{id}">{}</pre></div>"#,
        text("small", "", place),
        copy_button(id),
        escape_html_attr(code)
    )
}

pub fn render_public_home_page(
    state: &AppState,
    persistent_total: u64,
    unique_users: u64,
    indonesian: bool,
) -> String {
    let mcp_url = format!("{}/mcp", state.env.public_base_url);
    let total = persistent_total.max(state.usage.summary().total_requests);
    let tool_count = MCP_TOOL_CATALOG.len();
    let guest_count = MCP_TOOL_CATALOG
        .iter()
        .filter(|t| t.access == ToolAccess::Public)
        .count();
    let login_count = MCP_TOOL_CATALOG
        .iter()
        .filter(|t| t.access != ToolAccess::Owner)
        .count();
    let window_secs = (state.env.mcp_rate_limit_window_ms as f64 / 1000.0).round() as u64;
    let config = |key: &str| {
        serde_json::to_string_pretty(&serde_json::json!({
            "mcpServers": { "personal-mcp-hub": { key: mcp_url } }
        }))
        .unwrap_or_default()
    };

    let endpoint = |panel: &str, id: &str, url: &str, hint: Copy2, hidden: &str| {
        format!(
            r#"<div id="{panel}"{hidden}><div class="copy-row"><input id="{id}" class="input" type="text" readonly value="{}" aria-label="URL" />{}</div>{}</div>"#,
            escape_html_attr(url),
            copy_button(id),
            text("p", r#"class="hint""#, hint),
        )
    };
    let asks: String = [
        (
            (
                "Is this DOI real, and who wrote it?",
                "DOI ini benar ada? Siapa penulisnya?",
            ),
            "verify_doi",
        ),
        (
            (
                "Find recent papers about soil moisture sensors.",
                "Carikan paper terbaru tentang sensor kelembapan tanah.",
            ),
            "search_papers",
        ),
        (
            (
                "Turn this article into clean Markdown.",
                "Ubah artikel ini jadi Markdown yang bersih.",
            ),
            "fetch_clean_web",
        ),
        (
            (
                "What is wrong with the SEO of my page?",
                "Apa yang kurang dari SEO halamanku?",
            ),
            "audit_seo_page",
        ),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (ask, tool))| {
        format!(
            r#"<li class="rise" style="--i:{}">{}<span class="mono">{tool}</span></li>"#,
            i + 2,
            text("b", "", ask)
        )
    })
    .collect();

    let stat = |value: String, label: Copy2, note: Copy2| {
        format!(
            "<div><b>{value}</b>{}{}</div>",
            text("span", "", label),
            text("small", "", note)
        )
    };
    let stats = stat(
        total.to_string(),
        ("Total Requests", "Total permintaan"),
        ("all time", "sepanjang waktu"),
    ) + &stat(
        unique_users.to_string(),
        ("Unique Users", "Pengguna unik"),
        ("all time", "sepanjang waktu"),
    ) + &stat(
        tool_count.to_string(),
        ("Tools", "Tool"),
        ("guest and login", "tamu dan login"),
    ) + &stat(
        state.env.mcp_rate_limit_max.to_string(),
        ("Requests per window", "Batas permintaan"),
        ("per guest or account", "per tamu atau akun"),
    )
    .replace(
        "Requests per window",
        &format!("Requests per {window_secs}s"),
    )
    .replace(
        "Batas permintaan",
        &format!("Permintaan per {window_secs} detik"),
    );

    let steps: String = [
        (
            ("Copy the address", "Salin alamatnya"),
            (
                "Take the login address above if you want your own tools as well.",
                "Pilih alamat login di atas jika ingin memakai tool pribadi juga.",
            ),
        ),
        (
            ("Add a connector", "Tambahkan konektor"),
            (
                "In Claude, ChatGPT or Gemini, open the connector settings and paste it.",
                "Di Claude, ChatGPT, atau Gemini, buka pengaturan konektor lalu tempel.",
            ),
        ),
        (
            ("Connect your services", "Hubungkan layanan Anda"),
            (
                "Optional. Add Zotero, GitHub, n8n and others in the dashboard.",
                "Opsional. Tambahkan Zotero, GitHub, n8n, dan lainnya di dashboard.",
            ),
        ),
    ]
    .into_iter()
    .map(|(title, body)| {
        format!(
            "<li>{}{}</li>",
            text("b", "", title),
            text("span", "", body)
        )
    })
    .collect();

    let access_panel = |title: Copy2, count: String, body: Copy2| {
        format!(
            r#"<div class="box panel">{}<p><b>{count}</b></p>{}</div>"#,
            text("h3", "", title),
            text("p", "", body)
        )
    };
    let faq: String = [
        (
            ("What is an MCP server?", "Apa itu server MCP?"),
            (
                "MCP, the Model Context Protocol, is an open standard that lets an AI app call outside tools. An MCP server is the address that offers those tools.",
                "MCP atau Model Context Protocol adalah standar terbuka agar aplikasi AI bisa memanggil tool dari luar. Server MCP adalah alamat yang menyediakan tool tersebut.",
            ),
        ),
        (
            ("Is it free?", "Apakah gratis?"),
            (
                "Yes. Guest tools need no account. Services you connect, such as an AI provider, may charge you on their side.",
                "Ya. Tool tamu tidak butuh akun. Layanan yang Anda hubungkan, misalnya penyedia AI, bisa mengenakan biaya sendiri.",
            ),
        ),
        (
            ("Which apps work with it?", "Aplikasi apa saja yang bisa dipakai?"),
            (
                "Any app that supports remote MCP servers, including Claude, ChatGPT, Gemini CLI, Claude Code and Cursor.",
                "Semua aplikasi yang mendukung server MCP jarak jauh, termasuk Claude, ChatGPT, Gemini CLI, Claude Code, dan Cursor.",
            ),
        ),
        (
            ("Can others see my data?", "Apakah orang lain bisa melihat data saya?"),
            (
                "No. Keys and notes belong to your account, and saved keys are encrypted with AES-256-GCM.",
                "Tidak. Key dan catatan terikat ke akun Anda, dan key yang tersimpan dienkripsi dengan AES-256-GCM.",
            ),
        ),
    ]
    .into_iter()
    .map(|(q, a)| format!("<div>{}{}</div>", text("h3", "", q), text("p", "", a)))
    .collect();
    let filters: String = [
        ("all", ("All", "Semua"), true),
        ("public", ("Guest", "Tamu"), false),
        ("authenticated", ("Login", "Login"), false),
    ]
    .into_iter()
    .map(|(key, copy, on)| {
        text(
            "button",
            &format!(r#"type="button" data-access-filter="{key}" aria-pressed="{on}""#),
            copy,
        )
    })
    .collect();

    let body = format!(
        r#"{header}<main><div class="wrap home">
<section class="hero"><div>{title}{lead}{switch}{guest_url}{login_url}</div><ul class="box asks rise" style="--i:1">{asks}</ul></section>
<div class="box stats">{stats}</div>
<section class="block"><div class="head">{setup_title}{setup_switch}</div>
<div id="setup-web"><ol class="box steps">{steps}</ol></div>
<div id="setup-cli" class="three" hidden>{claude}{gemini}{cursor}</div></section>
<section class="block">{access_title}<div class="two">{guest_panel}{login_panel}</div></section>
<section class="block" id="tools"><div class="head">{tools_title}<div class="find"><input id="tool-search" class="input" type="search" aria-label="Cari tool / Search tools" placeholder="telegram, doi, ssl" /><div class="seg" role="group">{filters}</div></div></div>
{groups}{none}</section>
<section class="block">{faq_title}<div class="box faq">{faq}</div></section>
</div></main>{FOOTER}"#,
        header = header(true),
        title = text(
            "h1",
            "",
            ("Give your AI real tools", "Beri AI Anda tool yang nyata")
        ),
        lead = text(
            "p",
            r#"class="lead""#,
            (
                "Personal MCP Hub is one MCP server for Claude, ChatGPT, Gemini and Cursor. Research and web tools are free to use, and your own services open up after you sign in.",
                "Personal MCP Hub adalah satu server MCP untuk Claude, ChatGPT, Gemini, dan Cursor. Tool riset dan web gratis dipakai, dan layanan milik Anda terbuka setelah login.",
            )
        ),
        switch = shell::segments(&[
            ("url-guest", ("Guest", "Tamu")),
            ("url-login", ("With login", "Dengan login")),
        ]),
        guest_url = endpoint(
            "url-guest",
            "hero-mcp-url",
            &mcp_url,
            ("No account needed.", "Tidak perlu akun."),
            "",
        ),
        login_url = endpoint(
            "url-login",
            "hero-oauth-url",
            &format!("{mcp_url}/oauth"),
            (
                "Your AI app asks you to sign in once.",
                "Aplikasi AI akan meminta Anda login sekali.",
            ),
            " hidden",
        ),
        setup_title = text("h2", "", ("Set it up", "Cara memasang")),
        setup_switch = shell::segments(&[
            ("setup-web", ("Web apps", "Aplikasi web")),
            ("setup-cli", ("CLI and editors", "CLI dan editor")),
        ]),
        claude = code_card(
            "cfg-claude",
            "Claude Code",
            ("Terminal", "Terminal"),
            &format!("claude mcp add --transport http personal-mcp-hub {mcp_url}"),
        ),
        gemini = code_card(
            "cfg-gemini",
            "Gemini CLI",
            ("~/.gemini/settings.json", "~/.gemini/settings.json"),
            &config("httpUrl"),
        ),
        cursor = code_card(
            "cfg-cursor",
            "Cursor",
            (".cursor/mcp.json", ".cursor/mcp.json"),
            &config("url"),
        ),
        access_title = text("h2", "", ("Guest or login", "Tamu atau login")),
        guest_panel = access_panel(
            ("Guest", "Tamu"),
            format!("{guest_count} tool"),
            (
                "Research, web and utility tools without an account. The limit counts per IP address.",
                "Tool riset, web, dan utilitas tanpa akun. Batas pemakaian dihitung per alamat IP.",
            ),
        ),
        login_panel = access_panel(
            ("Login", "Login"),
            format!("{login_count} tool"),
            (
                "Adds memory, reminders and blueprints that only you can see. Tools for a service appear once you connect it.",
                "Ditambah memori, pengingat, dan blueprint yang hanya bisa Anda lihat. Tool sebuah layanan muncul setelah dihubungkan.",
            ),
        ),
        faq_title = text("h2", "", ("Questions", "Pertanyaan")),
        tools_title = text("h2", "", ("All tools", "Semua tool")),
        groups = tool_groups(),
        none = text(
            "p",
            r#"id="no-tools" class="muted" hidden"#,
            ("No tool matches.", "Tidak ada tool yang cocok.")
        ),
    );
    let base_url = state.env.public_base_url.as_str();
    let (title, description, path) = if indonesian {
        (
            "Personal MCP Hub | Server MCP gratis untuk Claude, ChatGPT, dan Gemini",
            "Server MCP gratis untuk Claude, ChatGPT, Gemini, dan Cursor. Cari paper, cek DOI, baca halaman web, audit SEO, dan hubungkan Zotero, GitHub, n8n, atau Telegram.",
            "/id",
        )
    } else {
        (
            "Personal MCP Hub | Free MCP server for Claude, ChatGPT and Gemini",
            "Free MCP server for Claude, ChatGPT, Gemini and Cursor. Search papers, check DOIs, read web pages, audit SEO, and connect Zotero, GitHub, n8n or Telegram.",
            "/",
        )
    };
    // `<` would end the script element early.
    let structured = structured_data(base_url)
        .to_string()
        .replace('<', "\\u003c");
    let page = shell::document(shell::Document {
        title,
        listing: Some(Listing {
            base_url,
            path,
            description,
            versions: VERSIONS,
        }),
        head: &format!(r#"<script type="application/ld+json">{structured}</script>"#),
        body: &body,
        script: FILTER_JS,
    });
    if indonesian {
        shell::in_indonesian(&page)
    } else {
        page
    }
}

fn structured_data(base_url: &str) -> serde_json::Value {
    let home = format!("{base_url}/");
    let author = serde_json::json!({
        "@type": "Person", "name": "Muhammad Affif", "url": "https://nour.web.id"
    });
    serde_json::json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "WebSite",
                "name": "Personal MCP Hub",
                "alternateName": ["Personal MCP", "Nourivex MCP"],
                "url": home,
                "inLanguage": ["en", "id"],
                "publisher": author,
            },
            {
                "@type": "SoftwareApplication",
                "name": "Personal MCP Hub",
                "url": home,
                "image": format!("{base_url}/og.png"),
                "applicationCategory": "DeveloperApplication",
                "operatingSystem": "Web",
                "offers": { "@type": "Offer", "price": "0", "priceCurrency": "USD" },
                "author": author,
                "sameAs": "https://github.com/Nourivex/personal-mcp-hub",
            },
        ],
    })
}

pub fn render_robots(base_url: &str) -> String {
    format!(
        "User-agent: *\nDisallow: /mcp\nDisallow: /sse\nDisallow: /messages\nDisallow: /webhook/\n\nSitemap: {base_url}/sitemap.xml\n"
    )
}

pub fn render_sitemap(base_url: &str) -> String {
    let base = escape_html_attr(base_url);
    let versions: String = VERSIONS
        .iter()
        .map(|(lang, path)| {
            format!(r#"<xhtml:link rel="alternate" hreflang="{lang}" href="{base}{path}"/>"#)
        })
        .collect();
    let urls: String = [
        ("/", versions.as_str()),
        ("/id", &versions),
        ("/privacy", ""),
        ("/terms", ""),
    ]
    .iter()
    .map(|(path, links)| format!("<url><loc>{base}{path}</loc>{links}</url>"))
    .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">{urls}</urlset>"#
    )
}

pub fn render_legal_page(base_url: &str, is_privacy: bool) -> String {
    let heading = if is_privacy {
        "Privacy Policy"
    } else {
        "Terms of Service"
    };
    let body_html = if is_privacy {
        r#"
        <p><strong>Personal MCP Hub</strong> respects your privacy and minimizes data collection to what is strictly necessary to operate the MCP gateway.</p>
        <h2>1. Authentication Data</h2>
        <p>When you sign in via Google OAuth or email, we only store your email address to identify your dashboard session, Personal Access Tokens, and encrypted integration vault.</p>
        <h2>2. Encrypted Integration Vault</h2>
        <p>Optional credentials you save in <code>/dashboard</code> (such as Telegram Bot Token, n8n Webhook URL/Secret, GitHub Token, or Monitored URLs) are encrypted using <strong>AES-256-GCM</strong> before storage and are never returned in plaintext.</p>
        <h2>3. Telemetry &amp; Rate Limiting</h2>
        <p>Public MCP requests are rate-limited by IP using a one-way SHA-256 hash prefix in memory. Recent tool call telemetry in the dashboard is kept in memory only.</p>
        <h2>4. Contact</h2>
        <p>For data deletion or questions, you can delete your vault directly from <code>/dashboard</code> or contact the owner at <code>admin@mcp.nour.web.id</code>.</p>
        "#
    } else {
        r#"
        <p>By accessing <strong>Personal MCP Hub</strong>, you agree to use the public and authenticated MCP tools responsibly.</p>
        <h2>1. Acceptable Use</h2>
        <p>Public tools are provided free of charge subject to per-IP rate limits. Automated abuse, scraping attacks, or attempts to bypass rate limits may result in temporary IP throttling.</p>
        <h2>2. Private Integrations</h2>
        <p>You are responsible for the tokens and webhooks you configure inside your encrypted vault in <code>/dashboard</code>. You may revoke Personal Access Tokens or delete your vault at any time.</p>
        <h2>3. Availability</h2>
        <p>The service is provided on an "as-is" basis without uptime guarantees.</p>
        "#
    };

    let body = format!(
        r#"{}<main><div class="wrap"><article class="prose"><h1>{heading}</h1>{body_html}</article></div></main>{FOOTER}"#,
        header(false)
    );
    shell::document(shell::Document {
        title: &format!("{heading} | Personal MCP Hub"),
        listing: Some(Listing {
            base_url,
            path: if is_privacy { "/privacy" } else { "/terms" },
            description: if is_privacy {
                "What Personal MCP Hub stores about you, and how your keys are protected."
            } else {
                "Terms for using the public and signed-in tools of Personal MCP Hub."
            },
            versions: &[],
        }),
        body: &body,
        ..Default::default()
    })
}
