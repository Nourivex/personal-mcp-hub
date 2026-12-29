use serde_json::{Value, json};

use crate::principal::{AccessLevel, Principal};
use crate::services::automation_config::{ai_target, n8n_target};
use crate::services::security::SafeFetcher;
use crate::services::vault::{UserIntegrationConfig, load_vault};
use crate::state::AppState;
use crate::tools::{
    ToolCallResult, automation, infra, news, personal, storage, telegram, utility,
};

/// Account settings a tool cannot work without.
#[derive(Debug, Clone, Copy)]
enum Integration {
    Telegram,
    N8n,
    N8nApi,
    AiProvider,
    GitHub,
    Vercel,
    Trello,
    Zotero,
    /// Zotero with a key that may write.
    ZoteroWrite,
}

impl Integration {
    fn label(self) -> &'static str {
        match self {
            Self::Telegram => "Telegram",
            Self::N8n => "n8n",
            Self::N8nApi => "n8n API",
            Self::AiProvider => "Penyedia AI",
            Self::GitHub => "GitHub",
            Self::Vercel => "Vercel",
            Self::Trello => "Trello",
            Self::Zotero | Self::ZoteroWrite => "Zotero",
        }
    }

    fn is_connected(self, cfg: &UserIntegrationConfig) -> bool {
        let set = |v: &Option<String>| v.as_deref().is_some_and(|s| !s.trim().is_empty());
        match self {
            Self::Telegram => set(&cfg.telegram_bot_token) && set(&cfg.telegram_chat_id),
            Self::N8n => set(&cfg.n8n_webhook_base_url),
            Self::N8nApi => n8n_target(cfg).is_some(),
            Self::AiProvider => ai_target(cfg).is_some(),
            Self::GitHub => set(&cfg.github_token),
            Self::Vercel => set(&cfg.developer.vercel_token),
            Self::Trello => {
                set(&cfg.developer.trello_api_key) && set(&cfg.developer.trello_token)
            }
            Self::Zotero => cfg.zotero.is_some(),
            Self::ZoteroWrite => cfg.zotero.as_ref().is_some_and(|z| z.can_write),
        }
    }
}

/// The one place a tool declares its minimum level and required integration.
/// Unregistered names are neither listed nor callable.
fn tool_rule(name: &str) -> Option<(AccessLevel, Option<Integration>)> {
    use AccessLevel::{Guest, Owner, User};
    use Integration::{
        AiProvider, GitHub, N8n, N8nApi, Telegram, Trello, Vercel, Zotero, ZoteroWrite,
    };
    Some(match name {
        "query_curated_tech_feed" | "fetch_clean_web" | "check_services_health"
        | "fetch_rss_feed" | "inspect_web_headers" | "fetch_github_repo_info"
        | "check_package_registry" | "fetch_wikipedia_summary" | "dns_lookup"
        | "convert_currency" | "get_weather_forecast" | "fetch_youtube_info"
        | "get_world_time" | "generate_qr_code" | "lookup_ip_info" | "expand_short_url"
        | "check_package_vulnerabilities" => (Guest, None),
        "check_news_history" | "save_project_blueprint" | "list_project_blueprints"
        | "read_project_blueprint" => (User, None),
        "trigger_n8n_webhook" => (User, Some(N8n)),
        "send_telegram_digest" | "send_telegram_photo" | "send_telegram_document" => {
            (User, Some(Telegram))
        }
        "get_telegram_inbox" => (Owner, Some(Telegram)),
        n if automation::is_n8n_tool(n) => (User, Some(N8nApi)),
        n if automation::is_ai_tool(n) => (User, Some(AiProvider)),
        // Personal tools (tools/personal)
        "save_memory" | "search_memory" | "delete_memory" | "search_blueprints" => (User, None),
        "create_reminder" | "list_reminders" | "cancel_reminder" => (User, Some(Telegram)),
        "github_list_activity" | "github_read_file" | "github_create_issue" => {
            (User, Some(GitHub))
        }
        "get_deploy_status" => (User, Some(Vercel)),
        "list_trello_cards" | "create_trello_card" => (User, Some(Trello)),
        "search_papers" | "verify_doi" | "audit_seo_page" => (Guest, None),
        "search_zotero" | "list_zotero_collections" | "get_zotero_item"
        | "export_zotero_bibliography" => (User, Some(Zotero)),
        "add_zotero_by_doi" | "add_zotero_note" => (User, Some(ZoteroWrite)),
        _ => return None,
    })
}

pub async fn list_tools_json(state: &AppState, principal: &Principal) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "query_curated_tech_feed",
            "description": "Mengambil rilis dan artikel terbaru dari sumber primer terkurasi (Hacker News, GitHub, ArXiv AI).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "topic": {
                        "type": "string",
                        "enum": ["ai-llm", "comfyui-genai", "golang-laravel", "cybersec", "linux-infra", "all"],
                        "default": "all",
                        "description": "Topik riset"
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 25,
                        "default": 10,
                        "description": "Jumlah item maksimum"
                    }
                }
            }
        }),
        json!({
            "name": "fetch_clean_web",
            "description": "Mengekstrak konten artikel atau dokumentasi web menjadi Markdown bersih menggunakan Readability + Markdown (dengan fallback Jina Reader).",
            "inputSchema": {
                "type": "object",
                "required": ["url"],
                "properties": {
                    "url": {
                        "type": "string",
                        "format": "uri",
                        "description": "URL halaman web yang akan diekstrak"
                    },
                    "max_chars": {
                        "type": "integer",
                        "minimum": 1,
                        "default": 15000,
                        "description": "Batas maksimum karakter Markdown yang dikembalikan"
                    }
                }
            }
        }),
        json!({
            "name": "check_services_health",
            "description": "Memeriksa status HTTP, waktu respons (ms), dan validitas sertifikat SSL dari daftar layanan web/API.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "targets": {
                        "type": "array",
                        "items": { "type": "string", "format": "uri" },
                        "description": "Daftar URL target; jika kosong menggunakan MONITORED_URLS dari profil /dashboard Anda"
                    }
                }
            }
        }),
        json!({
            "name": "fetch_rss_feed",
            "description": "Mengambil dan mem-parsing daftar artikel terbaru dari URL RSS 2.0 atau Atom feed (dengan cache 5 menit).",
            "inputSchema": {
                "type": "object",
                "required": ["url"],
                "properties": {
                    "url": {
                        "type": "string",
                        "format": "uri",
                        "description": "URL RSS atau Atom feed"
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 30,
                        "default": 10,
                        "description": "Jumlah maksimum item feed"
                    }
                }
            }
        }),
        json!({
            "name": "inspect_web_headers",
            "description": "Memeriksa HTTP status, final URL setelah redirect, latensi, serta daftar security/cache headers dari suatu endpoint.",
            "inputSchema": {
                "type": "object",
                "required": ["url"],
                "properties": {
                    "url": {
                        "type": "string",
                        "format": "uri",
                        "description": "URL target yang akan diperiksa"
                    }
                }
            }
        }),
        json!({
            "name": "fetch_github_repo_info",
            "description": "Mengambil metadata, release terbaru, dan README repo GitHub (mendukung repo publik gratis; repo private aktif jika login dan menyimpan GitHub Token di /dashboard).",
            "inputSchema": {
                "type": "object",
                "required": ["repo"],
                "properties": {
                    "repo": {
                        "type": "string",
                        "description": "Format 'owner/repo' atau URL https://github.com/owner/repo"
                    },
                    "include_readme": {
                        "type": "boolean",
                        "default": true,
                        "description": "Sertakan isi README.md (maks 6000 karakter)"
                    }
                }
            }
        }),
        json!({
            "name": "check_package_registry",
            "description": "Mengecek versi terbaru dan metadata paket pada registry npm, crates.io (Rust), atau PyPI (Python).",
            "inputSchema": {
                "type": "object",
                "required": ["ecosystem", "package"],
                "properties": {
                    "ecosystem": {
                        "type": "string",
                        "enum": ["npm", "crates", "pypi"],
                        "description": "Registry target"
                    },
                    "package": {
                        "type": "string",
                        "minLength": 1,
                        "description": "Nama paket"
                    }
                }
            }
        }),
        json!({
            "name": "fetch_wikipedia_summary",
            "description": "Mengambil ringkasan artikel Wikipedia dalam bahasa Indonesia ('id') atau Inggris ('en').",
            "inputSchema": {
                "type": "object",
                "required": ["title"],
                "properties": {
                    "title": {
                        "type": "string",
                        "minLength": 1,
                        "description": "Judul artikel Wikipedia"
                    },
                    "lang": {
                        "type": "string",
                        "enum": ["en", "id"],
                        "default": "en",
                        "description": "Bahasa Wikipedia"
                    }
                }
            }
        }),
        json!({
            "name": "dns_lookup",
            "description": "Mengecek DNS record (A, AAAA, CNAME, MX, TXT, NS) suatu domain lewat Cloudflare DNS-over-HTTPS.",
            "inputSchema": {
                "type": "object",
                "required": ["domain"],
                "properties": {
                    "domain": {
                        "type": "string",
                        "minLength": 1,
                        "description": "Nama domain (misal nour.web.id)"
                    },
                    "record_type": {
                        "type": "string",
                        "enum": ["A", "AAAA", "CNAME", "MX", "TXT", "NS"],
                        "default": "A",
                        "description": "Tipe DNS record"
                    }
                }
            }
        }),
        json!({
            "name": "convert_currency",
            "description": "Konversi mata uang real-time (misal USD ke IDR, EUR, JPY) via API kurs publik.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "amount": { "type": "number", "default": 1.0, "description": "Jumlah nominal" },
                    "from": { "type": "string", "default": "USD", "description": "Kode mata uang asal (3 huruf ISO)" },
                    "to": { "type": "string", "default": "IDR", "description": "Kode mata uang tujuan (3 huruf ISO)" }
                }
            }
        }),
        json!({
            "name": "get_weather_forecast",
            "description": "Mengambil cuaca saat ini dan prakiraan 3 hari untuk kota mana saja via Open-Meteo.",
            "inputSchema": {
                "type": "object",
                "required": ["city"],
                "properties": {
                    "city": { "type": "string", "minLength": 1, "description": "Nama kota (misal Tegal, Jakarta, Tokyo)" }
                }
            }
        }),
        json!({
            "name": "fetch_youtube_info",
            "description": "Mengambil metadata video YouTube (judul, channel, thumbnail) dari URL atau Video ID.",
            "inputSchema": {
                "type": "object",
                "required": ["url"],
                "properties": {
                    "url": { "type": "string", "minLength": 1, "description": "URL YouTube atau Video ID" }
                }
            }
        }),
        json!({
            "name": "get_world_time",
            "description": "Mengambil waktu saat ini pada zona waktu IANA tertentu (default Asia/Jakarta) beserta Unix timestamp.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "timezone": { "type": "string", "default": "Asia/Jakarta", "description": "Timezone IANA (misal Asia/Jakarta, UTC, Asia/Tokyo)" }
                }
            }
        }),
        json!({
            "name": "generate_qr_code",
            "description": "Membuat URL gambar QR Code presisi dan embed Markdown untuk teks atau tautan apa saja. PENTING: Selalu gunakan tool ini untuk membuat QR Code yang valid (JANGAN gunakan image generator AI). Jika user terautentikasi dan ingin QR dikirim ke Telegram, set 'send_to_telegram: true' agar gambar QR beserta link-nya otomatis terkirim sekaligus.",
            "inputSchema": {
                "type": "object",
                "required": ["data"],
                "properties": {
                    "data": { "type": "string", "minLength": 1, "description": "Teks atau URL untuk QR Code" },
                    "size": { "type": "integer", "minimum": 64, "maximum": 1000, "default": 256, "description": "Ukuran piksel" },
                    "send_to_telegram": { "type": "boolean", "default": false, "description": "Jika true dan user login, otomatis kirim gambar QR + link ke Telegram" }
                }
            }
        }),
        json!({
            "name": "lookup_ip_info",
            "description": "Mengecek geolokasi, ISP, ASN, dan zona waktu dari sebuah alamat IP publik.",
            "inputSchema": {
                "type": "object",
                "required": ["ip"],
                "properties": {
                    "ip": { "type": "string", "minLength": 1, "description": "Alamat IPv4 atau IPv6" }
                }
            }
        }),
        json!({
            "name": "expand_short_url",
            "description": "Menelusuri rantai redirect tautan singkat (bit.ly, t.co, s.id, dll.) untuk melihat URL tujuan akhir secara aman.",
            "inputSchema": {
                "type": "object",
                "required": ["url"],
                "properties": {
                    "url": { "type": "string", "format": "uri", "description": "URL singkat yang ingin diperiksa" }
                }
            }
        }),
        json!({
            "name": "check_package_vulnerabilities",
            "description": "Mengecek kerentanan keamanan (CVE/GHSA) pada paket npm, PyPI, crates.io, Go, atau detail CVE ID via OSV.dev.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "cve_id": { "type": "string", "description": "Opsional: ID kerentanan spesifik (misal CVE-2024-3094 atau GHSA-...)" },
                    "ecosystem": { "type": "string", "description": "npm, PyPI, crates.io, Go, atau Packagist" },
                    "package": { "type": "string", "description": "Nama paket" },
                    "version": { "type": "string", "description": "Versi opsional paket" }
                }
            }
        }),
    ];

    tools.extend([
            json!({
                "name": "check_news_history",
                "description": "Mengambil daftar berita atau topik yang sudah dikirim dalam N hari terakhir agar AI tidak mengirimkan informasi duplikat.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "days": {
                            "type": "integer",
                            "minimum": 1,
                            "maximum": 30,
                            "default": 7,
                            "description": "Rentang hari ke belakang (1-30)"
                        },
                        "keyword": {
                            "type": "string",
                            "description": "Kata kunci filter opsional"
                        }
                    }
                }
            }),
            json!({
                "name": "trigger_n8n_webhook",
                "description": "Mengirimkan payload JSON terstruktur ke webhook n8n menggunakan konfigurasi terenkripsi dari /dashboard.",
                "inputSchema": {
                    "type": "object",
                    "required": ["webhook_path", "payload"],
                    "properties": {
                        "webhook_path": {
                            "type": "string",
                            "minLength": 1,
                            "description": "Path/ID webhook n8n yang terdaftar"
                        },
                        "payload": {
                            "type": "object",
                            "description": "Payload JSON yang dikirim ke webhook"
                        }
                    }
                }
            }),
            json!({
                "name": "send_telegram_digest",
                "description": "Mengirim pesan, ringkasan berita, atau notifikasi langsung ke Telegram pengguna menggunakan konfigurasi terenkripsi dari /dashboard.",
                "inputSchema": {
                    "type": "object",
                    "required": ["title", "body_html"],
                    "properties": {
                        "title": { "type": "string", "minLength": 1, "description": "Judul utama pesan (diformat tebal)" },
                        "body_html": { "type": "string", "minLength": 1, "description": "Isi pesan menggunakan tag HTML Telegram yang valid" },
                        "category": { "type": "string", "enum": ["news", "alert", "blueprint", "chat"], "default": "chat" },
                        "disable_preview": { "type": "boolean", "default": true },
                        "news_items": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "required": ["url", "title"],
                                "properties": {
                                    "url": { "type": "string", "format": "uri" },
                                    "title": { "type": "string", "minLength": 1 }
                                }
                            }
                        }
                    }
                }
            }),
            json!({
                "name": "get_telegram_inbox",
                "description": "Membaca pesan balasan atau catatan yang dikirim pengguna melalui bot Telegram sejak sesi terakhir.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "unread_only": { "type": "boolean", "default": true },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50, "default": 10 },
                        "mark_as_read": { "type": "boolean", "default": true }
                    }
                }
            }),
            json!({
                "name": "send_telegram_photo",
                "description": "Mengirim gambar (dari URL atau base64) ke Telegram pengguna menggunakan konfigurasi terenkripsi dari /dashboard. Jika mengirim QR Code, selalu ambil 'qr_image_url' dari 'generate_qr_code' dan masukkan ke 'photo_url'.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "photo_url": { "type": "string", "format": "uri" },
                        "base64_data": { "type": "string" },
                        "caption": { "type": "string" },
                        "disable_notification": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "send_telegram_document",
                "description": "Mengirim file dokumen/kode (dari string teks atau base64) ke Telegram pengguna menggunakan konfigurasi terenkripsi dari /dashboard.",
                "inputSchema": {
                    "type": "object",
                    "required": ["filename"],
                    "properties": {
                        "filename": { "type": "string", "minLength": 1 },
                        "content": { "type": "string" },
                        "base64_data": { "type": "string" },
                        "caption": { "type": "string" }
                    }
                }
            }),
            json!({
                "name": "save_project_blueprint",
                "description": "Menyimpan dokumen rencana proyek atau spesifikasi teknis dalam format Markdown ke Supabase (mcp_project_blueprints) dengan penomoran versi otomatis.",
                "inputSchema": {
                    "type": "object",
                    "required": ["slug", "title", "markdown_content"],
                    "properties": {
                        "slug": { "type": "string", "pattern": "^[a-z0-9-]+$" },
                        "title": { "type": "string", "minLength": 1 },
                        "markdown_content": { "type": "string", "minLength": 1 },
                        "notify_telegram": { "type": "boolean", "default": true }
                    }
                }
            }),
            json!({
                "name": "list_project_blueprints",
                "description": "Menampilkan daftar blueprint/catatan proyek yang tersimpan di Supabase (mcp_project_blueprints).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "slug": { "type": "string", "description": "Filter opsional berdasarkan slug proyek" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50, "default": 20 }
                    }
                }
            }),
            json!({
                "name": "read_project_blueprint",
                "description": "Membaca isi Markdown lengkap dari blueprint/catatan proyek di Supabase berdasarkan slug (versi terbaru atau versi tertentu).",
                "inputSchema": {
                    "type": "object",
                    "required": ["slug"],
                    "properties": {
                        "slug": { "type": "string", "minLength": 1 },
                        "version": { "type": "integer", "minimum": 1, "description": "Versi opsional; jika kosong ambil versi terbaru" }
                    }
                }
            }),
        ]);

    tools.extend(automation::definitions());
    tools.extend(personal::definitions());
    tools.extend(crate::research::definitions::tool_definitions());

    // An unreadable vault only hides the integration tools.
    let vault = load_vault(state.db.as_ref(), principal, &state.env)
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    tools.retain(|t| {
        tool_rule(t["name"].as_str().unwrap_or("")).is_some_and(|(level, needs)| {
            principal.level() >= level && needs.is_none_or(|i| i.is_connected(&vault))
        })
    });
    tools
}

pub async fn call_tool(
    state: &AppState,
    principal: &Principal,
    name: &str,
    args: &Value,
) -> Result<ToolCallResult, (i64, String)> {
    let not_found = || (-32601, format!("Tool not found: {name}"));
    let Some((level, needs)) = tool_rule(name) else {
        return Err(not_found());
    };
    let url = &state.env.public_base_url;
    if principal.level() < level {
        let message = if principal.is_authenticated() {
            format!("Akses ditolak: tool {name} hanya untuk Owner hub ini.")
        } else {
            format!(
                "Tool {name} memerlukan login. Buka {url}/dashboard untuk login dan membuat token."
            )
        };
        return Err((-32601, message));
    }
    if let Some(integration) = needs {
        match load_vault(state.db.as_ref(), principal, &state.env).await {
            Err(e) => return Ok(ToolCallResult::error(e)),
            Ok(cfg)
                if matches!(integration, Integration::ZoteroWrite)
                    && cfg.as_ref().is_some_and(|c| {
                        Integration::Zotero.is_connected(c) && !integration.is_connected(c)
                    }) =>
            {
                return Ok(ToolCallResult::error(format!(
                    "API key Zotero Anda hanya punya izin baca. Buat key dengan izin tulis lalu simpan di {url}/dashboard."
                )));
            }
            Ok(cfg) if !cfg.as_ref().is_some_and(|c| integration.is_connected(c)) => {
                return Ok(ToolCallResult::error(format!(
                    "Integrasi {} belum terhubung. Hubungkan di {url}/dashboard, lalu sambungkan ulang klien MCP bila daftar tool belum berubah.",
                    integration.label()
                )));
            }
            Ok(_) => {}
        }
    }
    // Guest-level tools ignore this; every other level has an owner_id.
    let owner_id = principal.owner_id().unwrap_or_default();

    match name {
        "query_curated_tech_feed" => Ok(news::query_curated_tech_feed(state, args).await),
        "fetch_clean_web" => Ok(news::fetch_clean_web(state, args).await),
        "fetch_rss_feed" => Ok(news::fetch_rss_feed(state, args).await),
        "fetch_github_repo_info" => Ok(news::fetch_github_repo_info(state, principal, args).await),
        "check_package_registry" => Ok(news::check_package_registry(state, args).await),
        "fetch_wikipedia_summary" => Ok(news::fetch_wikipedia_summary(state, args).await),
        "check_services_health" => Ok(infra::check_services_health(state, principal, args).await),
        "inspect_web_headers" => Ok(infra::inspect_web_headers(state, args).await),
        "dns_lookup" => Ok(infra::dns_lookup(state, args).await),
        "lookup_ip_info" => Ok(infra::lookup_ip_info(state, args).await),
        "expand_short_url" => Ok(infra::expand_short_url(state, args).await),
        "check_package_vulnerabilities" => Ok(news::check_package_vulnerabilities(state, args).await),
        "convert_currency" => Ok(utility::convert_currency(state, args).await),
        "get_weather_forecast" => Ok(utility::get_weather_forecast(state, args).await),
        "fetch_youtube_info" => Ok(utility::fetch_youtube_info(state, args).await),
        "get_world_time" => Ok(utility::get_world_time(args)),
        "generate_qr_code" => Ok(utility::generate_qr_code(state, principal, args).await),
        "check_news_history" => Ok(news::check_news_history(state, owner_id, args).await),
        "trigger_n8n_webhook" => {
            Ok(infra::trigger_n8n_webhook(state, principal, args).await)
        }
        "send_telegram_digest" => {
            Ok(telegram::send_telegram_digest(state, principal, args).await)
        }
        "get_telegram_inbox" => {
            Ok(telegram::get_telegram_inbox(state, principal, args).await)
        }
        "send_telegram_photo" => {
            Ok(telegram::tool_send_telegram_photo(state, principal, args).await)
        }
        "send_telegram_document" => {
            Ok(telegram::tool_send_telegram_document(state, principal, args).await)
        }
        "save_project_blueprint" => {
            Ok(storage::save_project_blueprint(state, principal, args).await)
        }
        "list_project_blueprints" => {
            Ok(storage::list_project_blueprints(state, principal, args).await)
        }
        "read_project_blueprint" => {
            Ok(storage::read_project_blueprint(state, principal, args).await)
        }
        name if crate::research::is_tool(name) => {
            Ok(crate::research::call(state, principal, name, args).await)
        }
        n if automation::is_n8n_tool(n) || automation::is_ai_tool(n) => {
            Ok(automation::call_with(&SafeFetcher::public(), state, principal, name, args).await)
        }
        _ => personal::call(state, principal, name, args)
            .await
            .ok_or_else(not_found),
    }
}

pub fn build_initialize_result(state: &AppState, client_protocol: Option<&str>) -> Value {
    let mut icons = Vec::new();
    if let Some(data_uri) = &state.icon_data_uri {
        icons.push(json!({
            "src": data_uri,
            "mimeType": "image/png",
            "sizes": ["256x256"],
        }));
    }
    icons.push(json!({
        "src": format!("{}/icon.png?v=2", state.env.public_base_url),
        "mimeType": "image/png",
        "sizes": ["256x256"],
    }));

    let protocol_version = client_protocol.unwrap_or("2025-03-26");
    json!({
        "protocolVersion": protocol_version,
        "capabilities": {
            "tools": {}
        },
        "serverInfo": {
            "name": "personal-mcp-hub",
            "version": "1.0.0",
            "icons": icons,
        }
    })
}
