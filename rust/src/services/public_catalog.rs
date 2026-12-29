use std::collections::VecDeque;
use std::sync::Mutex;

use serde::Serialize;

use crate::tools::automation as auto;
use crate::tools::personal::catalog as personal;

#[derive(Debug, Clone, Serialize)]
pub struct ToolParamDoc {
    pub name: &'static str,
    pub param_type: &'static str,
    pub required: bool,
    pub default_value: Option<&'static str>,
    pub description: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolAccess {
    Public,
    Authenticated,
    Owner,
}

#[derive(Debug, Clone, Serialize)]
pub struct PublicToolDoc {
    pub name: &'static str,
    pub category: &'static str,
    pub access: ToolAccess,
    pub description: &'static str,
    pub params: &'static [ToolParamDoc],
}

pub const MCP_TOOL_CATALOG: &[PublicToolDoc] = &[
    PublicToolDoc {
        name: "query_curated_tech_feed",
        category: "Research",
        access: ToolAccess::Public,
        description: "Mengambil rilis dan artikel terbaru dari sumber primer terkurasi (Hacker News, GitHub, ArXiv AI).",
        params: &[
            ToolParamDoc {
                name: "topic",
                param_type: "enum(\"ai-llm\" | \"comfyui-genai\" | \"golang-laravel\" | \"cybersec\" | \"linux-infra\" | \"all\")",
                required: false,
                default_value: Some("\"all\""),
                description: "Topik riset teknologi",
            },
            ToolParamDoc {
                name: "limit",
                param_type: "number (1..25)",
                required: false,
                default_value: Some("10"),
                description: "Jumlah maksimum item feed",
            },
        ],
    },
    PublicToolDoc {
        name: "fetch_clean_web",
        category: "Web Extractor",
        access: ToolAccess::Public,
        description: "Mengekstrak konten artikel/dokumentasi web menjadi Markdown bersih via Readability + Markdown (fallback Jina Reader).",
        params: &[
            ToolParamDoc {
                name: "url",
                param_type: "string (URL)",
                required: true,
                default_value: None,
                description: "URL halaman web target",
            },
            ToolParamDoc {
                name: "max_chars",
                param_type: "number",
                required: false,
                default_value: Some("15000"),
                description: "Batas maksimum karakter Markdown",
            },
        ],
    },
    PublicToolDoc {
        name: "check_services_health",
        category: "Infrastructure",
        access: ToolAccess::Public,
        description: "Memeriksa status HTTP, latensi (ms), dan validitas sertifikat SSL dari daftar endpoint web/API.",
        params: &[ToolParamDoc {
            name: "targets",
            param_type: "string[] (URL[])",
            required: false,
            default_value: None,
            description: "Daftar URL target yang ingin dicek",
        }],
    },
    PublicToolDoc {
        name: "fetch_rss_feed",
        category: "Research",
        access: ToolAccess::Public,
        description: "Membaca dan mem-parsing artikel terbaru dari RSS 2.0 atau Atom feed.",
        params: &[
            ToolParamDoc {
                name: "url",
                param_type: "string (URL)",
                required: true,
                default_value: None,
                description: "URL RSS/Atom feed",
            },
            ToolParamDoc {
                name: "limit",
                param_type: "number (1..30)",
                required: false,
                default_value: Some("10"),
                description: "Jumlah maksimum item",
            },
        ],
    },
    PublicToolDoc {
        name: "inspect_web_headers",
        category: "Infrastructure",
        access: ToolAccess::Public,
        description: "Memeriksa HTTP status, redirect final URL, dan security headers dari sebuah URL.",
        params: &[ToolParamDoc {
            name: "url",
            param_type: "string (URL)",
            required: true,
            default_value: None,
            description: "URL target",
        }],
    },
    PublicToolDoc {
        name: "fetch_github_repo_info",
        category: "Research",
        access: ToolAccess::Public,
        description: "Mengambil info repo GitHub, release terbaru, dan README (mendukung repo private jika login & mengisi GitHub Token di /dashboard).",
        params: &[
            ToolParamDoc {
                name: "repo",
                param_type: "string (owner/repo | URL)",
                required: true,
                default_value: None,
                description: "Nama repo atau URL GitHub",
            },
            ToolParamDoc {
                name: "include_readme",
                param_type: "boolean",
                required: false,
                default_value: Some("true"),
                description: "Sertakan README.md",
            },
        ],
    },
    PublicToolDoc {
        name: "check_package_registry",
        category: "Research",
        access: ToolAccess::Public,
        description: "Mengecek versi terbaru paket di npm, crates.io, atau PyPI.",
        params: &[
            ToolParamDoc {
                name: "ecosystem",
                param_type: "enum(\"npm\" | \"crates\" | \"pypi\")",
                required: true,
                default_value: None,
                description: "Registry paket",
            },
            ToolParamDoc {
                name: "package",
                param_type: "string",
                required: true,
                default_value: None,
                description: "Nama paket",
            },
        ],
    },
    PublicToolDoc {
        name: "fetch_wikipedia_summary",
        category: "Knowledge",
        access: ToolAccess::Public,
        description: "Mengambil ringkasan artikel Wikipedia (bahasa Inggris atau Indonesia).",
        params: &[
            ToolParamDoc {
                name: "title",
                param_type: "string",
                required: true,
                default_value: None,
                description: "Judul artikel",
            },
            ToolParamDoc {
                name: "lang",
                param_type: "enum(\"en\" | \"id\")",
                required: false,
                default_value: Some("\"en\""),
                description: "Bahasa Wikipedia",
            },
        ],
    },
    PublicToolDoc {
        name: "dns_lookup",
        category: "Infrastructure",
        access: ToolAccess::Public,
        description: "Mengecek DNS record (A, AAAA, CNAME, MX, TXT, NS) via Cloudflare DoH.",
        params: &[
            ToolParamDoc {
                name: "domain",
                param_type: "string",
                required: true,
                default_value: None,
                description: "Nama domain",
            },
            ToolParamDoc {
                name: "record_type",
                param_type: "enum(\"A\" | \"AAAA\" | \"CNAME\" | \"MX\" | \"TXT\" | \"NS\")",
                required: false,
                default_value: Some("\"A\""),
                description: "Tipe DNS record",
            },
        ],
    },
    PublicToolDoc {
        name: "convert_currency",
        category: "Utility",
        access: ToolAccess::Public,
        description: "Konversi mata uang real-time (USD, IDR, EUR, JPY, dll.) via kurs publik.",
        params: &[
            ToolParamDoc { name: "amount", param_type: "number", required: false, default_value: Some("1.0"), description: "Jumlah nominal" },
            ToolParamDoc { name: "from", param_type: "string (ISO 3-letter)", required: false, default_value: Some("\"USD\""), description: "Mata uang asal" },
            ToolParamDoc { name: "to", param_type: "string (ISO 3-letter)", required: false, default_value: Some("\"IDR\""), description: "Mata uang tujuan" },
        ],
    },
    PublicToolDoc {
        name: "get_weather_forecast",
        category: "Utility",
        access: ToolAccess::Public,
        description: "Cuaca terkini dan prakiraan 3 hari untuk kota mana saja via Open-Meteo.",
        params: &[
            ToolParamDoc { name: "city", param_type: "string", required: true, default_value: None, description: "Nama kota" },
        ],
    },
    PublicToolDoc {
        name: "fetch_youtube_info",
        category: "Research",
        access: ToolAccess::Public,
        description: "Mengambil metadata video YouTube (judul, channel, thumbnail) dari URL atau ID.",
        params: &[
            ToolParamDoc { name: "url", param_type: "string", required: true, default_value: None, description: "URL YouTube atau Video ID" },
        ],
    },
    PublicToolDoc {
        name: "get_world_time",
        category: "Utility",
        access: ToolAccess::Public,
        description: "Waktu saat ini pada zona waktu IANA tertentu beserta Unix timestamp.",
        params: &[
            ToolParamDoc { name: "timezone", param_type: "string (IANA)", required: false, default_value: Some("\"Asia/Jakarta\""), description: "Zona waktu IANA" },
        ],
    },
    PublicToolDoc {
        name: "generate_qr_code",
        category: "Utility",
        access: ToolAccess::Public,
        description: "Membuat URL gambar QR Code dan embed Markdown untuk teks atau URL.",
        params: &[
            ToolParamDoc { name: "data", param_type: "string", required: true, default_value: None, description: "Isi teks/URL QR" },
            ToolParamDoc { name: "size", param_type: "number (64..1000)", required: false, default_value: Some("256"), description: "Ukuran piksel" },
        ],
    },
    PublicToolDoc {
        name: "lookup_ip_info",
        category: "Infrastructure",
        access: ToolAccess::Public,
        description: "Mengecek geolokasi, ISP, ASN, dan zona waktu dari alamat IP publik.",
        params: &[
            ToolParamDoc { name: "ip", param_type: "string", required: true, default_value: None, description: "Alamat IPv4/IPv6" },
        ],
    },
    PublicToolDoc {
        name: "expand_short_url",
        category: "Infrastructure",
        access: ToolAccess::Public,
        description: "Menelusuri rantai redirect URL singkat (bit.ly, t.co, s.id) ke tujuan akhir.",
        params: &[
            ToolParamDoc { name: "url", param_type: "string (URL)", required: true, default_value: None, description: "URL singkat target" },
        ],
    },
    PublicToolDoc {
        name: "check_package_vulnerabilities",
        category: "Security",
        access: ToolAccess::Public,
        description: "Mengecek kerentanan keamanan (CVE/GHSA) pada paket atau CVE ID via OSV.dev.",
        params: &[
            ToolParamDoc { name: "cve_id", param_type: "string", required: false, default_value: None, description: "ID CVE/GHSA opsional" },
            ToolParamDoc { name: "ecosystem", param_type: "string", required: false, default_value: None, description: "npm, PyPI, crates.io, Go" },
            ToolParamDoc { name: "package", param_type: "string", required: false, default_value: None, description: "Nama paket" },
            ToolParamDoc { name: "version", param_type: "string", required: false, default_value: None, description: "Versi paket opsional" },
        ],
    },
    PublicToolDoc {
        name: "send_telegram_digest",
        category: "Telegram (Private)",
        access: ToolAccess::Authenticated,
        description: "Mengirim ringkasan berita atau notifikasi HTML ke Telegram milik akun Anda dengan auto-chunking dan deduplikasi.",
        params: &[
            ToolParamDoc {
                name: "title",
                param_type: "string",
                required: true,
                default_value: None,
                description: "Judul pesan",
            },
            ToolParamDoc {
                name: "body_html",
                param_type: "string",
                required: true,
                default_value: None,
                description: "Isi pesan HTML Telegram",
            },
            ToolParamDoc {
                name: "category",
                param_type: "enum",
                required: false,
                default_value: Some("\"chat\""),
                description: "Kategori pesan",
            },
        ],
    },
    PublicToolDoc {
        name: "get_telegram_inbox",
        category: "Telegram (Private)",
        access: ToolAccess::Owner,
        description: "Membaca pesan masuk dari bot Telegram pribadi.",
        params: &[
            ToolParamDoc {
                name: "unread_only",
                param_type: "boolean",
                required: false,
                default_value: Some("true"),
                description: "Hanya belum dibaca",
            },
            ToolParamDoc {
                name: "limit",
                param_type: "number (1..50)",
                required: false,
                default_value: Some("10"),
                description: "Maksimum pesan",
            },
        ],
    },
    PublicToolDoc {
        name: "send_telegram_photo",
        category: "Telegram (Private)",
        access: ToolAccess::Authenticated,
        description: "Mengirim gambar (URL atau base64) ke Telegram milik akun Anda.",
        params: &[
            ToolParamDoc { name: "photo_url", param_type: "string (URL)", required: false, default_value: None, description: "URL gambar (atau base64_data)" },
            ToolParamDoc { name: "base64_data", param_type: "string", required: false, default_value: None, description: "Data gambar base64" },
            ToolParamDoc { name: "caption", param_type: "string", required: false, default_value: None, description: "Keterangan" },
        ],
    },
    PublicToolDoc {
        name: "send_telegram_document",
        category: "Telegram (Private)",
        access: ToolAccess::Authenticated,
        description: "Mengirim file teks atau dokumen ke Telegram milik akun Anda.",
        params: &[
            ToolParamDoc { name: "filename", param_type: "string", required: true, default_value: None, description: "Nama file" },
            ToolParamDoc { name: "content", param_type: "string", required: false, default_value: None, description: "Isi teks (atau base64_data)" },
            ToolParamDoc { name: "base64_data", param_type: "string", required: false, default_value: None, description: "Isi file base64" },
            ToolParamDoc { name: "caption", param_type: "string", required: false, default_value: None, description: "Keterangan" },
        ],
    },
    PublicToolDoc {
        name: "check_news_history",
        category: "Research (Private)",
        access: ToolAccess::Authenticated,
        description: "Mengecek riwayat berita terkirim dalam N hari terakhir untuk mencegah duplikasi.",
        params: &[
            ToolParamDoc {
                name: "days",
                param_type: "number (1..30)",
                required: false,
                default_value: Some("7"),
                description: "Rentang hari",
            },
            ToolParamDoc {
                name: "keyword",
                param_type: "string",
                required: false,
                default_value: None,
                description: "Kata kunci filter",
            },
        ],
    },
    PublicToolDoc {
        name: "trigger_n8n_webhook",
        category: "Automation (Private)",
        access: ToolAccess::Authenticated,
        description: "Memicu workflow n8n via webhook JSON.",
        params: &[
            ToolParamDoc {
                name: "webhook_path",
                param_type: "string",
                required: true,
                default_value: None,
                description: "Path/ID webhook",
            },
            ToolParamDoc {
                name: "payload",
                param_type: "object",
                required: true,
                default_value: None,
                description: "Payload JSON",
            },
        ],
    },
    PublicToolDoc {
        name: "save_project_blueprint",
        category: "Storage (Private)",
        access: ToolAccess::Authenticated,
        description: "Menyimpan dokumen blueprint Markdown ke Supabase dengan auto-versioning.",
        params: &[
            ToolParamDoc {
                name: "slug",
                param_type: "string",
                required: true,
                default_value: None,
                description: "Slug proyek",
            },
            ToolParamDoc {
                name: "title",
                param_type: "string",
                required: true,
                default_value: None,
                description: "Judul blueprint",
            },
            ToolParamDoc {
                name: "markdown_content",
                param_type: "string",
                required: true,
                default_value: None,
                description: "Konten Markdown",
            },
        ],
    },
    PublicToolDoc {
        name: "list_project_blueprints",
        category: "Storage (Private)",
        access: ToolAccess::Authenticated,
        description: "Menampilkan daftar blueprint/catatan proyek yang tersimpan di Supabase.",
        params: &[
            ToolParamDoc {
                name: "slug",
                param_type: "string",
                required: false,
                default_value: None,
                description: "Filter opsional slug proyek",
            },
            ToolParamDoc {
                name: "limit",
                param_type: "number (1..50)",
                required: false,
                default_value: Some("20"),
                description: "Jumlah maksimum item",
            },
        ],
    },
    PublicToolDoc {
        name: "read_project_blueprint",
        category: "Storage (Private)",
        access: ToolAccess::Authenticated,
        description: "Membaca isi Markdown lengkap dari blueprint/catatan proyek di Supabase.",
        params: &[
            ToolParamDoc {
                name: "slug",
                param_type: "string",
                required: true,
                default_value: None,
                description: "Slug proyek",
            },
            ToolParamDoc {
                name: "version",
                param_type: "number",
                required: false,
                default_value: None,
                description: "Versi opsional (default terbaru)",
            },
        ],
    },
    // n8n API and AI provider
    auto::LIST_N8N_WORKFLOWS,
    auto::GET_N8N_WORKFLOW,
    auto::CREATE_N8N_WORKFLOW,
    auto::UPDATE_N8N_WORKFLOW,
    auto::SET_N8N_WORKFLOW_STATUS,
    auto::LIST_N8N_EXECUTIONS,
    auto::RETRY_N8N_EXECUTION,
    auto::ASK_AI_MODEL,
    auto::SUMMARIZE_URL,
    auto::ANALYZE_IMAGE_URL,
    // Personal tools
    personal::SAVE_MEMORY,
    personal::SEARCH_MEMORY,
    personal::DELETE_MEMORY,
    personal::SEARCH_BLUEPRINTS,
    personal::CREATE_REMINDER,
    personal::LIST_REMINDERS,
    personal::CANCEL_REMINDER,
    personal::GITHUB_LIST_ACTIVITY,
    personal::GITHUB_READ_FILE,
    personal::GITHUB_CREATE_ISSUE,
    personal::GET_DEPLOY_STATUS,
    personal::LIST_TRELLO_CARDS,
    personal::CREATE_TRELLO_CARD,
    // Research tools (src/research/catalog.rs)
    crate::research::catalog::SEARCH_PAPERS,
    crate::research::catalog::VERIFY_DOI,
    crate::research::catalog::AUDIT_SEO_PAGE,
    crate::research::catalog::SEARCH_ZOTERO,
    crate::research::catalog::LIST_ZOTERO_COLLECTIONS,
    crate::research::catalog::GET_ZOTERO_ITEM,
    crate::research::catalog::EXPORT_ZOTERO_BIBLIOGRAPHY,
    crate::research::catalog::ADD_ZOTERO_BY_DOI,
    crate::research::catalog::ADD_ZOTERO_NOTE,
];

#[derive(Debug, Clone, Serialize)]
pub struct UsageLogEntry {
    pub timestamp: String,
    pub method: String,
    pub client: String,
    pub auth_mode: String,
    pub ip_hash: String,
    pub status_code: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u128>,
}

pub fn detect_client_label(user_agent: Option<&str>) -> String {
    let ua = user_agent.unwrap_or("").to_lowercase();
    if ua.contains("gemini") || ua.contains("google") {
        "Gemini".to_string()
    } else if ua.contains("claude") || ua.contains("anthropic") {
        "Claude".to_string()
    } else if ua.contains("chatgpt") || ua.contains("openai") {
        "ChatGPT".to_string()
    } else if ua.contains("cursor") {
        "Cursor".to_string()
    } else if ua.contains("antigravity") {
        "Antigravity".to_string()
    } else if ua.contains("node") || ua.contains("reqwest") || ua.contains("curl") {
        "CLI/HTTP".to_string()
    } else {
        "Client".to_string()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct UsageSummary {
    pub total_requests: u64,
    pub public_requests: u64,
    pub bearer_requests: u64,
    pub rate_limited: u64,
    pub recent_logs: Vec<UsageLogEntry>,
}

const MAX_RECENT_LOGS: usize = 50;

struct UsageState {
    total_requests: u64,
    public_requests: u64,
    bearer_requests: u64,
    rate_limited: u64,
    recent_logs: VecDeque<UsageLogEntry>,
}

pub struct UsageTracker {
    inner: Mutex<UsageState>,
}

impl Default for UsageTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl UsageTracker {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(UsageState {
                total_requests: 0,
                public_requests: 0,
                bearer_requests: 0,
                rate_limited: 0,
                recent_logs: VecDeque::with_capacity(MAX_RECENT_LOGS),
            }),
        }
    }

    pub fn record(&self, entry: UsageLogEntry) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.total_requests += 1;
        if entry.status_code == 429 {
            guard.rate_limited += 1;
        } else if entry.auth_mode == "bearer" {
            guard.bearer_requests += 1;
        } else {
            guard.public_requests += 1;
        }

        if guard.recent_logs.len() >= MAX_RECENT_LOGS {
            guard.recent_logs.pop_back();
        }
        guard.recent_logs.push_front(entry);
    }

    pub fn summary(&self) -> UsageSummary {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        UsageSummary {
            total_requests: guard.total_requests,
            public_requests: guard.public_requests,
            bearer_requests: guard.bearer_requests,
            rate_limited: guard.rate_limited,
            recent_logs: guard.recent_logs.iter().cloned().collect(),
        }
    }
}
