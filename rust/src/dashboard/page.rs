//! The signed-in dashboard page: overview, integrations and activity.

use super::connect::Service;
use super::ui::{Status, Tile, connect_first, field, form, get_key, secret, text};
use super::{NO_VAULT, SAVED_NOTICE, SAVED_NOTICE_ID, automation, icons, integrations};
use crate::config::EnvConfig;
use crate::oauth::escape_html_attr;
use crate::principal::AccessLevel;
use crate::services::db::PersonalTokenRow;
use crate::services::public_catalog::UsageLogEntry;
use crate::services::vault::{
    MaskedUserIntegrationView, UserIntegrationConfig, to_masked_vault_view,
};
use crate::shell::{self, copy_button};
use crate::state::AppState;

const PAGE_JS: &str = include_str!("page.js");

/// Restores the last view before the first paint, so saving a form returns to it.
const VIEW_INIT_SCRIPT: &str = r#"<script>
(function () {
  var views = ['overview', 'integrations', 'activity'];
  var pick = [location.hash.slice(1), sessionStorage.getItem('mcp-view'), 'overview'];
  document.documentElement.setAttribute('data-view', pick.filter(function (v) { return views.indexOf(v) >= 0; })[0]);
})();
</script>"#;

pub(super) struct DashboardPage<'a> {
    pub email: &'a str,
    pub level: AccessLevel,
    pub state: &'a AppState,
    pub tokens: &'a [PersonalTokenRow],
    /// `Err` when the vault cannot be read: never shown as "not connected".
    pub vault: Result<Option<UserIntegrationConfig>, String>,
    pub error: Option<String>,
    pub persistent_total: u64,
    pub new_token: Option<&'a str>,
    pub notice: Option<&'a str>,
}

/// Fixed notices get a translation, the rest is shown as it came.
fn notice_id(notice: &str) -> Option<&'static str> {
    Some(match notice {
        SAVED_NOTICE => SAVED_NOTICE_ID,
        "n8n API settings saved." => "Pengaturan API n8n tersimpan.",
        "n8n API disconnected." => "API n8n diputuskan.",
        "AI provider settings saved." => "Pengaturan penyedia AI tersimpan.",
        "AI provider disconnected." => "Penyedia AI diputuskan.",
        "Connection to n8n succeeded." => "Koneksi ke n8n berhasil.",
        "Connection to AI provider succeeded." => "Koneksi ke penyedia AI berhasil.",
        "GitHub connection succeeded." => "Koneksi ke GitHub berhasil.",
        "Vercel connection succeeded." => "Koneksi ke Vercel berhasil.",
        "Trello connection succeeded." => "Koneksi ke Trello berhasil.",
        "OpenRouter connected." => "OpenRouter terhubung.",
        "GitHub connected." => "GitHub terhubung.",
        "Trello connected." => "Trello terhubung.",
        "Integration disconnected." => "Integrasi diputuskan.",
        "Zotero connected. Reconnect your MCP client to refresh tools." => {
            "Zotero terhubung. Sambungkan ulang klien MCP untuk memuat tool."
        }
        "Zotero disconnected." => "Zotero diputuskan.",
        "Zotero key unchanged." => "Key Zotero tidak berubah.",
        "Zotero connection OK (read and write)." => "Koneksi Zotero berhasil (baca dan tulis).",
        "Zotero connection OK (read only)." => "Koneksi Zotero berhasil (hanya baca).",
        "Test message sent to your Telegram successfully." => {
            "Pesan percobaan sudah dikirim ke Telegram Anda."
        }
        "Your private settings have been deleted." => "Semua pengaturan pribadi sudah dihapus.",
        _ => return None,
    })
}

fn notice_box(notice: &str) -> String {
    let lower = notice.to_lowercase();
    let is_error = [
        "failed",
        "gagal",
        "not saved",
        "not changed",
        "not connected",
        "rejected",
    ]
    .iter()
    .any(|w| lower.contains(w));
    let class = if is_error {
        "notice notice-err"
    } else {
        "notice"
    };
    let shown = escape_html_attr(notice);
    let i18n = notice_id(notice)
        .map(|id| format!(r#" data-i18n-en="{shown}" data-i18n-id="{id}""#))
        .unwrap_or_default();
    format!(r#"<div role="status" class="{class}"{i18n}>{shown}</div>"#)
}

fn endpoint(
    id: &str,
    url: &str,
    title: (&'static str, &'static str),
    help: (&'static str, &'static str),
) -> String {
    format!(
        r#"<div class="endpoint">{}{}<div class="copy-row"><input id="{id}" class="input" type="text" readonly value="{}" aria-label="URL" />{}</div></div>"#,
        text("h3", "", title),
        text("p", "", help),
        escape_html_attr(url),
        copy_button(id),
    )
}

fn token_list(tokens: &[PersonalTokenRow]) -> String {
    let row = |t: &PersonalTokenRow| {
        let action = if t.is_revoked {
            String::new()
        } else {
            format!(
                r#"<form method="POST" action="/dashboard/tokens/{}/revoke">{}</form>"#,
                t.id,
                text(
                    "button",
                    r#"type="submit" class="btn btn-text" data-confirm-en="Revoke this token? Clients that use it lose access." data-confirm-id="Cabut token ini? Klien yang memakainya akan kehilangan akses.""#,
                    ("Revoke", "Cabut"),
                )
            )
        };
        let created = escape_html_attr(&t.created_at);
        format!(
            r#"<li><div><b>{}</b><small><span class="mono">{}...</span> <time datetime="{created}" data-date>{created}</time></small></div>{action}</li>"#,
            escape_html_attr(&t.label),
            escape_html_attr(&t.token_prefix),
        )
    };
    let list = |revoked: bool| -> String {
        tokens
            .iter()
            .filter(|t| t.is_revoked == revoked)
            .map(row)
            .collect()
    };
    let (active, revoked) = (list(false), list(true));
    let mut out = if active.is_empty() {
        text(
            "p",
            r#"class="empty""#,
            (
                "No active token. Create one for a CLI or editor.",
                "Belum ada token aktif. Buat satu untuk CLI atau editor.",
            ),
        )
    } else {
        format!(r#"<ul class="tokens">{active}</ul>"#)
    };
    if !revoked.is_empty() {
        out.push_str(&format!(
            r#"<details class="fold">{}<ul class="tokens">{revoked}</ul></details>"#,
            text("summary", "", ("Revoked tokens", "Token yang dicabut")),
        ));
    }
    out
}

/// Tiles for the services whose fields live in the main settings form.
fn telegram(view: &MaskedUserIntegrationView) -> Tile {
    let ready = view.has_telegram_bot_token && !view.telegram_chat_id.is_empty();
    let fields = secret(
        "tg-token",
        "telegram_bot_token",
        ("Bot token", "Token bot"),
        &view.telegram_bot_token_masked,
        "123456789:ABC...",
    ) + &field(
        "tg-chat",
        "telegram_chat_id",
        "text",
        ("Chat ID", "Chat ID"),
        &view.telegram_chat_id,
        "987654321",
    );
    Tile {
        key: "telegram",
        icon: icons::TELEGRAM,
        title: ("Telegram", "Telegram"),
        about: (
            "Send messages and receive reminders.",
            "Kirim pesan dan terima pengingat.",
        ),
        intro: (
            "Create a bot with @BotFather, send it a message once, then enter its token and your chat ID.",
            "Buat bot lewat @BotFather, kirim satu pesan ke bot itu, lalu isi token dan chat ID Anda.",
        ),
        status: if ready {
            Status::On
        } else if view.has_telegram_bot_token {
            Status::Attention(("Chat ID missing", "Chat ID belum diisi"))
        } else {
            Status::Off
        },
        body: form(
            "/dashboard/config",
            &fields,
            ready.then_some("/dashboard/config/test-telegram"),
            None,
        ),
    }
}

fn github(view: &MaskedUserIntegrationView, env: &EnvConfig) -> Tile {
    let on = view.has_github_token;
    let manual = form(
        "/dashboard/config",
        &secret(
            "gh-token",
            "github_token",
            ("Personal access token", "Personal access token"),
            &view.github_token_masked,
            "github_pat_...",
        ),
        on.then_some("/dashboard/integrations/github/test"),
        on.then_some("/dashboard/integrations/github/disconnect"),
    );
    let body = if on {
        manual
    } else if Service::Github.available(env) {
        connect_first(
            "github",
            ("Connect with GitHub", "Hubungkan dengan GitHub"),
            (
                "GitHub will ask for access to all your repositories. Use a token to limit it to a few.",
                "GitHub akan meminta akses ke semua repo Anda. Pakai token jika ingin membatasi ke beberapa repo.",
            ),
            &manual,
        )
    } else {
        get_key(
            "https://github.com/settings/personal-access-tokens/new?name=Personal%20MCP%20Hub&contents=read&issues=write",
            ("Create a token at GitHub", "Buat token di GitHub"),
        ) + &manual
    };
    Tile {
        key: "github",
        icon: icons::GITHUB,
        title: ("GitHub", "GitHub"),
        about: (
            "Read repositories and open issues.",
            "Baca repo dan buat issue.",
        ),
        intro: (
            "Lets your AI client read your repositories and open issues when you ask.",
            "Klien AI bisa membaca repo dan membuat issue saat Anda minta.",
        ),
        status: Status::from_connected(on),
        body,
    }
}

fn sites(view: &MaskedUserIntegrationView) -> Tile {
    Tile {
        key: "sites",
        icon: icons::SITES,
        title: ("Site health", "Pantauan situs"),
        about: (
            "Sites checked when you ask for a health report.",
            "Situs yang dicek saat Anda minta laporan kesehatan.",
        ),
        intro: (
            "Used by check_services_health when no URL is given. Separate addresses with commas.",
            "Dipakai check_services_health saat URL tidak disebutkan. Pisahkan alamat dengan koma.",
        ),
        status: Status::from_connected(!view.monitored_urls_csv.is_empty()),
        body: form(
            "/dashboard/config",
            &field(
                "mon-urls",
                "monitored_urls",
                "text",
                ("Site addresses", "Alamat situs"),
                &view.monitored_urls_csv,
                "https://mysite.com, https://api.mysite.com",
            ),
            None,
            None,
        ),
    }
}

fn tiles(cfg: Option<&UserIntegrationConfig>, env: &EnvConfig) -> Vec<Tile> {
    let view = to_masked_vault_view(cfg);
    let [n8n, ai] = automation::tiles(&view);
    let [vercel, trello] = integrations::tiles(cfg, env);
    let zotero = crate::research::dashboard::tile(&view.zotero);
    vec![
        telegram(&view),
        n8n,
        ai,
        zotero,
        github(&view, env),
        vercel,
        trello,
        sites(&view),
    ]
}

fn log_row(entry: &UsageLogEntry) -> (bool, String) {
    let tool = entry
        .detail
        .as_deref()
        .and_then(|d| d.strip_prefix("tool:"));
    let name = tool
        .map(|t| t.split(' ').next().unwrap_or(t))
        .unwrap_or(&entry.method);
    let access = if entry.auth_mode == "public" {
        ("Guest", "Tamu")
    } else {
        ("Signed in", "Login")
    };
    let duration = entry
        .duration_ms
        .map(|d| format!("{d} ms"))
        .unwrap_or_else(|| "-".to_string());
    let status = match entry.status_code {
        c if c < 400 => text("span", r#"class="good""#, ("OK", "Berhasil")),
        429 => text("span", r#"class="bad""#, ("Limited", "Dibatasi")),
        404 if tool.is_some() => text("span", r#"class="bad""#, ("Denied", "Ditolak")),
        _ if tool.is_some() => text("span", r#"class="bad""#, ("Failed", "Gagal")),
        c => format!(r#"<span class="bad">HTTP {c}</span>"#),
    };
    let at = escape_html_attr(&entry.timestamp);
    let row = format!(
        r#"<tr data-kind="{kind}"><td class="nowrap muted"><time datetime="{at}">{at}</time></td><td class="mono name">{name}</td><td class="opt">{client}</td><td class="opt">{access}</td><td class="num muted opt">{duration}</td><td class="num">{status}</td></tr>"#,
        kind = if tool.is_some() { "tool" } else { "http" },
        name = escape_html_attr(name),
        client = escape_html_attr(&entry.client),
        access = text("span", "", access),
    );
    (tool.is_some(), row)
}

fn activity(logs: &[UsageLogEntry]) -> String {
    if logs.is_empty() {
        return format!(
            r#"<div class="box panel">{}</div>"#,
            text(
                "p",
                "",
                (
                    "Nothing yet. Tool calls appear here once a client connects.",
                    "Belum ada aktivitas. Pemakaian tool muncul di sini setelah klien tersambung.",
                )
            )
        );
    }
    let rows: Vec<(bool, String)> = logs.iter().map(log_row).collect();
    let has_tools = rows.iter().any(|(tool, _)| *tool);
    let body: String = rows.into_iter().map(|(_, row)| row).collect();
    let filter = if has_tools { "tool" } else { "all" };
    let head: String = [
        ("", ("Time", "Waktu")),
        ("", ("Tool", "Tool")),
        (r#"class="opt""#, ("Client", "Klien")),
        (r#"class="opt""#, ("Access", "Akses")),
        (r#"class="num opt""#, ("Duration", "Durasi")),
        (r#"class="num""#, ("Result", "Hasil")),
    ]
    .iter()
    .map(|(attrs, copy)| text("th", attrs, *copy))
    .collect();
    format!(
        r#"<div class="box log rise" data-filter="{filter}"><table><thead><tr>{head}</tr></thead><tbody>{body}</tbody></table></div>"#
    )
}

pub(super) fn render(page: &DashboardPage<'_>) -> String {
    let usage = page.state.usage.summary();
    let mcp_url = format!("{}/mcp", page.state.env.public_base_url);
    let (level_key, level) = match page.level {
        AccessLevel::Owner => ("owner", ("Access: Owner", "Akses: Owner")),
        _ => ("user", ("Access: Login", "Akses: Login")),
    };

    let mut alerts = String::new();
    if let Some(token) = page.new_token {
        alerts.push_str(&format!(
            r#"<div class="box fresh rise">{}{}<div class="copy-row"><input id="new-tok" class="input" type="text" readonly value="{}" aria-label="Token" />{}</div></div>"#,
            text("h2", "", ("Your new token", "Token baru Anda")),
            text("p", r#"class="muted""#, ("Copy it now, it will not be shown again.", "Salin sekarang, token ini tidak ditampilkan lagi.")),
            escape_html_attr(token),
            copy_button("new-tok"),
        ));
    }
    if let Some(notice) = page.notice {
        alerts.push_str(&notice_box(notice));
    }
    for error in [page.error.as_ref(), page.vault.as_ref().err()]
        .into_iter()
        .flatten()
    {
        alerts.push_str(&format!(
            r#"<div role="alert" class="notice notice-err">{}</div>"#,
            escape_html_attr(error)
        ));
    }

    let (tile_count, integrations_body) = match &page.vault {
        Err(error) => {
            let copy = if error == NO_VAULT {
                (
                    "Integrations are not available for this sign-in method.",
                    "Integrasi tidak tersedia untuk cara login ini.",
                )
            } else {
                (
                    "Your settings could not be read, so nothing can be changed right now. Reload to try again.",
                    "Pengaturan Anda tidak bisa dibaca, jadi belum bisa diubah. Muat ulang untuk mencoba lagi.",
                )
            };
            (
                String::new(),
                format!(r#"<div class="box panel">{}</div>"#, text("p", "", copy)),
            )
        }
        Ok(cfg) => {
            let tiles = tiles(cfg.as_ref(), &page.state.env);
            let on = tiles.iter().filter(|t| t.status != Status::Off).count();
            let grid: String = tiles.iter().enumerate().map(|(i, t)| t.render(i)).collect();
            let vault = if cfg.is_some() {
                format!(
                    r#"<div class="vault">{}<form method="POST" action="/dashboard/config/delete">{}</form></div>"#,
                    text(
                        "p",
                        "",
                        (
                            "Keys are encrypted with AES-256-GCM and are never shown again after saving.",
                            "Semua key dienkripsi dengan AES-256-GCM dan tidak pernah ditampilkan lagi setelah disimpan.",
                        )
                    ),
                    text(
                        "button",
                        r#"type="submit" class="btn btn-text" data-confirm-en="Delete every saved key and setting? This cannot be undone." data-confirm-id="Hapus semua key dan pengaturan yang tersimpan? Ini tidak bisa dibatalkan.""#,
                        ("Delete all settings", "Hapus semua pengaturan")
                    ),
                )
            } else {
                String::new()
            };
            (
                format!(r#"<span class="count">{on}/{}</span>"#, tiles.len()),
                format!(r#"<div class="tiles">{grid}</div>{vault}"#),
            )
        }
    };

    let stat = |value: u64, label, note| {
        format!(
            "<div><b>{value}</b>{}{}</div>",
            text("span", "", label),
            text("small", "", note)
        )
    };
    let restart = ("since the last restart", "sejak server terakhir menyala");
    let stats = stat(
        page.persistent_total.max(usage.total_requests),
        ("Total requests", "Total permintaan"),
        ("all time", "sepanjang waktu"),
    ) + &stat(usage.public_requests, ("Guest", "Tamu"), restart)
        + &stat(usage.bearer_requests, ("Signed in", "Login"), restart)
        + &stat(usage.rate_limited, ("Rate limited", "Dibatasi"), restart);

    let head = |title, about, extra: &str| {
        format!(
            r#"<div class="head"><div>{}{}</div>{extra}</div>"#,
            text("h1", "", title),
            text("p", "", about)
        )
    };
    let filter = if usage.recent_logs.iter().any(|l| l.detail.is_some()) {
        format!(
            r#"<div class="seg" role="group">{}{}</div>"#,
            text(
                "button",
                r#"type="button" data-filter="tool" aria-pressed="true""#,
                ("Tools", "Tool")
            ),
            text(
                "button",
                r#"type="button" data-filter="all" aria-pressed="false""#,
                ("All requests", "Semua permintaan")
            ),
        )
    } else {
        String::new()
    };

    let overview = format!(
        r#"{head}<div class="box stats rise">{stats}</div>
<div class="two"><section class="box panel rise" style="--i:1">{connect}{connect_about}{oauth}{public}</section>
<section class="box panel rise" style="--i:2">{token_title}{token_about}<form class="token-form" method="POST" action="/dashboard/tokens"><input name="label" class="input" type="text" required maxlength="80" aria-label="Token name" placeholder="laptop, vscode, ..." />{generate}</form>{tokens}</section></div>"#,
        head = head(
            ("Overview", "Ringkasan"),
            (
                "Connect a client, then manage what it can reach.",
                "Sambungkan klien, lalu atur apa saja yang bisa diaksesnya."
            ),
            "",
        ),
        connect = text("h2", "", ("Connect a client", "Sambungkan klien")),
        connect_about = text(
            "p",
            "",
            (
                "Paste one of these addresses into your AI client.",
                "Tempel salah satu alamat ini di klien AI Anda."
            )
        ),
        oauth = endpoint(
            "dash-mcp-oauth-url",
            &format!("{mcp_url}/oauth"),
            ("Claude, ChatGPT, Gemini", "Claude, ChatGPT, Gemini"),
            (
                "Asks you to sign in, then opens all your tools.",
                "Meminta Anda login, lalu membuka semua tool Anda."
            ),
        ),
        public = endpoint(
            "dash-mcp-url",
            &mcp_url,
            ("CLI and editors", "CLI dan editor"),
            (
                "Guest tools only, unless you add a Bearer token.",
                "Hanya tool Tamu, kecuali ditambah token Bearer."
            ),
        ),
        token_title = text("h2", "", ("Access tokens", "Token akses")),
        token_about = text(
            "p",
            "",
            (
                "For clients that cannot sign in with a browser.",
                "Untuk klien yang tidak bisa login lewat browser."
            )
        ),
        generate = text(
            "button",
            r#"type="submit" class="btn btn-primary""#,
            ("Create token", "Buat token")
        ),
        tokens = token_list(page.tokens),
    );

    let nav = |view: &str, copy, extra: &str| {
        format!(
            r##"<a href="#{view}">{}{extra}</a>"##,
            text("span", "", copy)
        )
    };
    let tabs = nav("overview", ("Overview", "Ringkasan"), "")
        + &nav("integrations", ("Integrations", "Integrasi"), &tile_count)
        + &nav("activity", ("Activity", "Aktivitas"), "");

    let body = format!(
        r##"<header class="bar"><div class="wrap">
    {brand}
    <nav class="tabs" aria-label="Dashboard">{tabs}</nav>
    <div class="tools">
      {switches}
      <details class="menu"><summary aria-label="Akun / Account">{avatar}</summary><div class="menu-panel">
        <div class="who">{email}</div>
        {level}
        <hr />{home}{logout}
      </div></details>
    </div>
  </div></header>
  <main><div class="wrap">
    {alerts}
    <section id="overview" class="view">{overview}</section>
    <section id="integrations" class="view">{integrations_head}{integrations_body}</section>
    <section id="activity" class="view">{activity_head}{activity}</section>
  </div></main>"##,
        brand = shell::brand(),
        switches = shell::switches(),
        avatar = page
            .email
            .chars()
            .next()
            .filter(char::is_ascii_alphanumeric)
            .unwrap_or('U')
            .to_ascii_uppercase(),
        email = escape_html_attr(page.email),
        level = text(
            "div",
            &format!(r#"class="muted" data-access-level="{level_key}""#),
            level
        ),
        home = text("a", r#"href="/""#, ("Public home", "Beranda publik")),
        logout = text("a", r#"href="/dashboard/logout""#, ("Sign out", "Keluar")),
        integrations_head = head(
            ("Integrations", "Integrasi"),
            (
                "Tools for a service appear in your client once it is connected here.",
                "Tool untuk sebuah layanan muncul di klien Anda setelah terhubung di sini.",
            ),
            "",
        ),
        activity_head = head(
            ("Activity", "Aktivitas"),
            (
                "The latest requests, in your local time.",
                "Permintaan terbaru, dalam waktu lokal Anda."
            ),
            &filter,
        ),
        activity = activity(&usage.recent_logs),
    );
    shell::document(shell::Document {
        title: "Dashboard | Personal MCP Hub",
        listing: None,
        head: VIEW_INIT_SCRIPT,
        body: &body,
        script: PAGE_JS,
    })
}
