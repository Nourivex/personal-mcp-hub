use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct EnvConfig {
    pub port: u16,
    pub node_env: String,

    // Security & OAuth 2.1
    pub public_base_url: String,
    pub mcp_secret_token: String,
    pub config_encryption_key: String,
    pub mcp_oauth_client_id: String,
    pub mcp_oauth_client_secret: String,
    pub google_oauth_client_id: String,
    pub google_oauth_client_secret: String,
    pub google_oauth_redirect_uri: String,

    // Telegram Bot
    pub telegram_bot_token: String,
    pub telegram_allowed_chat_id: String,
    pub telegram_webhook_secret: String,

    // Supabase (PostgreSQL)
    pub supabase_url: String,
    pub supabase_anon_key: String,
    pub supabase_service_role_key: String,

    // Public Rate Limiting
    pub mcp_rate_limit_max: u32,
    pub mcp_rate_limit_window_ms: u64,

    // Infrastructure & Monitoring
    pub n8n_base_url: String,
    pub monitored_urls: Vec<String>,

    // Akses owner lewat direct Google login (lowercase)
    pub owner_emails: Vec<String>,

    // Tombol hubungkan di dashboard (opsional)
    pub github_oauth_client_id: String,
    pub github_oauth_client_secret: String,
    pub trello_api_key: String,

    // Research tools (opsional)
    pub openalex_api_key: String,
    pub crossref_mailto: String,
}

impl EnvConfig {
    pub fn from_map(map: &HashMap<String, String>) -> Result<Self, String> {
        let mut errors = Vec::new();

        let port = match map.get("PORT").map(|s| s.trim()).filter(|s| !s.is_empty()) {
            Some(v) => match v.parse::<u16>() {
                Ok(p) if p > 0 => p,
                _ => {
                    errors.push("  - PORT: must be a positive integer".to_string());
                    3000
                }
            },
            None => 3000,
        };

        let node_env = map
            .get("NODE_ENV")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("production")
            .to_string();

        let public_base_url = map
            .get("PUBLIC_BASE_URL")
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "http://localhost:3000".to_string());

        let mcp_secret_token = map
            .get("MCP_SECRET_TOKEN")
            .cloned()
            .unwrap_or_default();
        if mcp_secret_token.len() < 16 {
            errors.push("  - MCP_SECRET_TOKEN: MCP_SECRET_TOKEN must be at least 16 characters".to_string());
        }

        let config_encryption_key = map
            .get("CONFIG_ENCRYPTION_KEY")
            .cloned()
            .unwrap_or_default();

        let mcp_oauth_client_id = map
            .get("MCP_OAUTH_CLIENT_ID")
            .cloned()
            .unwrap_or_default();

        let mcp_oauth_client_secret = map
            .get("MCP_OAUTH_CLIENT_SECRET")
            .cloned()
            .unwrap_or_default();

        let google_oauth_client_id = map
            .get("GOOGLE_OAUTH_CLIENT_ID")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();

        let google_oauth_client_secret = map
            .get("GOOGLE_OAUTH_CLIENT_SECRET")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();

        let google_oauth_redirect_uri = map
            .get("GOOGLE_OAUTH_REDIRECT_URI")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("{public_base_url}/dashboard/auth/google/callback"));

        let telegram_bot_token = map
            .get("TELEGRAM_BOT_TOKEN")
            .cloned()
            .unwrap_or_default();
        if telegram_bot_token.is_empty() {
            errors.push("  - TELEGRAM_BOT_TOKEN: TELEGRAM_BOT_TOKEN is required".to_string());
        }

        let telegram_allowed_chat_id = map
            .get("TELEGRAM_ALLOWED_CHAT_ID")
            .cloned()
            .unwrap_or_default();
        if telegram_allowed_chat_id.is_empty() {
            errors.push("  - TELEGRAM_ALLOWED_CHAT_ID: TELEGRAM_ALLOWED_CHAT_ID is required".to_string());
        }

        let telegram_webhook_secret = map
            .get("TELEGRAM_WEBHOOK_SECRET")
            .cloned()
            .unwrap_or_default();
        if telegram_webhook_secret.len() < 8 {
            errors.push("  - TELEGRAM_WEBHOOK_SECRET: TELEGRAM_WEBHOOK_SECRET must be at least 8 characters".to_string());
        }

        let supabase_url = map.get("SUPABASE_URL").cloned().unwrap_or_default();
        if url::Url::parse(&supabase_url).is_err() {
            errors.push("  - SUPABASE_URL: SUPABASE_URL must be a valid URL".to_string());
        }

        let supabase_anon_key = map
            .get("SUPABASE_ANON_KEY")
            .cloned()
            .unwrap_or_default();

        let supabase_service_role_key = map
            .get("SUPABASE_SERVICE_ROLE_KEY")
            .cloned()
            .unwrap_or_default();
        if supabase_service_role_key.is_empty() {
            errors.push("  - SUPABASE_SERVICE_ROLE_KEY: SUPABASE_SERVICE_ROLE_KEY is required".to_string());
        }

        let mcp_rate_limit_max = match map
            .get("MCP_RATE_LIMIT_MAX")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            Some(v) => v.parse::<u32>().unwrap_or(60).max(1),
            None => 60,
        };

        let mcp_rate_limit_window_ms = match map
            .get("MCP_RATE_LIMIT_WINDOW_MS")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            Some(v) => v.parse::<u64>().unwrap_or(60_000).max(1),
            None => 60_000,
        };

        let n8n_base_url = map
            .get("N8N_BASE_URL")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "http://n8n:5678".to_string());

        let monitored_urls = map
            .get("MONITORED_URLS")
            .map(|s| {
                s.split(',')
                    .map(|u| u.trim().to_string())
                    .filter(|u| !u.is_empty())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let owner_emails = map
            .get("OWNER_EMAILS")
            .map(|s| {
                s.split(',')
                    .map(|e| e.trim().to_lowercase())
                    .filter(|e| !e.is_empty())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let optional = |key: &str| map.get(key).map(|s| s.trim().to_string()).unwrap_or_default();
        let openalex_api_key = optional("OPENALEX_API_KEY");
        let crossref_mailto = optional("CROSSREF_MAILTO");
        let github_oauth_client_id = optional("GITHUB_OAUTH_CLIENT_ID");
        let github_oauth_client_secret = optional("GITHUB_OAUTH_CLIENT_SECRET");
        let trello_api_key = optional("TRELLO_API_KEY");

        if !errors.is_empty() {
            return Err(format!("Invalid environment configuration:\n{}", errors.join("\n")));
        }

        Ok(Self {
            port,
            node_env,
            public_base_url,
            mcp_secret_token,
            config_encryption_key,
            mcp_oauth_client_id,
            mcp_oauth_client_secret,
            google_oauth_client_id,
            google_oauth_client_secret,
            google_oauth_redirect_uri,
            telegram_bot_token,
            telegram_allowed_chat_id,
            telegram_webhook_secret,
            supabase_url,
            supabase_anon_key,
            supabase_service_role_key,
            mcp_rate_limit_max,
            mcp_rate_limit_window_ms,
            n8n_base_url,
            monitored_urls,
            owner_emails,
            github_oauth_client_id,
            github_oauth_client_secret,
            trello_api_key,
            openalex_api_key,
            crossref_mailto,
        })
    }

    pub fn is_owner_email(&self, email: &str) -> bool {
        let email = email.trim().to_lowercase();
        self.owner_emails.contains(&email)
    }

    /// Addresses that must never be claimed with an (unverified) email/password account.
    pub fn is_reserved_email(&self, email: &str) -> bool {
        email.trim().eq_ignore_ascii_case(crate::principal::ADMIN_EMAIL) || self.is_owner_email(email)
    }
}

pub fn load_env() -> Result<EnvConfig, String> {
    let _ = dotenvy::dotenv();
    let map: HashMap<String, String> = std::env::vars().collect();
    EnvConfig::from_map(&map)
}
