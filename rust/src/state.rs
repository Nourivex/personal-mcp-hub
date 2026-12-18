use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::{RwLock, mpsc};

use crate::config::EnvConfig;
use crate::services::cache::TtlCache;
use crate::services::db::DatabaseBackend;
use crate::services::public_catalog::UsageTracker;
use crate::services::rate_limit::IpRateLimiter;

#[derive(Debug, Clone)]
pub struct McpSession {
    pub is_authenticated: bool,
    pub user_id: Option<String>,
    pub client_label: String,
}

pub struct SseSession {
    pub is_authenticated: bool,
    pub user_id: Option<String>,
    pub client_label: String,
    pub tx: mpsc::UnboundedSender<String>,
}

pub struct AppState {
    pub env: EnvConfig,
    pub db: Arc<dyn DatabaseBackend>,
    pub http: reqwest::Client,
    pub rate_limiter: IpRateLimiter,
    pub usage: UsageTracker,
    pub cache: TtlCache,
    pub mcp_sessions: RwLock<HashMap<String, McpSession>>,
    pub sse_sessions: RwLock<HashMap<String, SseSession>>,
    pub public_dir: PathBuf,
    pub icon_data_uri: Option<String>,
}

impl AppState {
    pub fn new(env: EnvConfig, db: Arc<dyn DatabaseBackend>, public_dir: PathBuf) -> Arc<Self> {
        let http = reqwest::Client::builder()
            .user_agent("PersonalMcpHub/1.0")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let icon_data_uri = std::fs::read(public_dir.join("icon.png"))
            .ok()
            .map(|bytes| {
                use base64::{Engine as _, engine::general_purpose::STANDARD};
                format!("data:image/png;base64,{}", STANDARD.encode(bytes))
            });

        Arc::new(Self {
            env,
            db,
            http,
            rate_limiter: IpRateLimiter::new(),
            usage: UsageTracker::new(),
            cache: TtlCache::new(128),
            mcp_sessions: RwLock::new(HashMap::new()),
            sse_sessions: RwLock::new(HashMap::new()),
            public_dir,
            icon_data_uri,
        })
    }
}
