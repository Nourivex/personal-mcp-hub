use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::{RwLock, mpsc};

use crate::config::EnvConfig;
use crate::principal::Principal;
use crate::research::ResearchClients;
use crate::services::cache::TtlCache;
use crate::services::db::DatabaseBackend;
use crate::services::public_catalog::UsageTracker;
use crate::services::rate_limit::IpRateLimiter;
use crate::services::sessions::{SessionStore, StreamLimiter};

#[derive(Debug, Clone)]
pub struct McpSession {
    pub principal: Principal,
    pub client_label: String,
}

pub struct SseSession {
    pub principal: Principal,
    pub client_label: String,
    pub tx: mpsc::Sender<String>,
}

pub struct AppState {
    pub env: EnvConfig,
    pub db: Arc<dyn DatabaseBackend>,
    pub http: reqwest::Client,
    pub rate_limiter: IpRateLimiter,
    pub usage: UsageTracker,
    pub cache: TtlCache,
    pub mcp_sessions: RwLock<SessionStore>,
    pub sse_sessions: RwLock<HashMap<String, SseSession>>,
    pub streams: Arc<StreamLimiter>,
    pub public_dir: PathBuf,
    pub icon_data_uri: Option<String>,
    pub research: ResearchClients,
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

        let research = ResearchClients::new(&env);

        Arc::new(Self {
            research,
            env,
            db,
            http,
            rate_limiter: IpRateLimiter::new(),
            usage: UsageTracker::new(),
            cache: TtlCache::new(128),
            mcp_sessions: RwLock::new(SessionStore::default()),
            sse_sessions: RwLock::new(HashMap::new()),
            streams: Arc::default(),
            public_dir,
            icon_data_uri,
        })
    }
}
