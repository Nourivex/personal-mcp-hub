//! Fixed-host REST calls. Errors never carry URLs or credentials.

use std::time::Duration;

use reqwest::{RequestBuilder, StatusCode};
use serde_json::Value;

use crate::services::security::read_text_limited;

const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone)]
pub struct ApiBases {
    pub github: String,
    pub vercel: String,
    pub trello: String,
    pub telegram: String,
}

impl ApiBases {
    pub fn production() -> Self {
        Self {
            github: "https://api.github.com".to_string(),
            vercel: "https://api.vercel.com".to_string(),
            trello: "https://api.trello.com".to_string(),
            telegram: "https://api.telegram.org".to_string(),
        }
    }

    /// Test seam: every API becomes one loopback server. No config or env reaches this.
    #[doc(hidden)]
    pub fn for_local_tests(addr: std::net::SocketAddr) -> Self {
        assert!(addr.ip().is_loopback(), "only loopback is allowed");
        let base = format!("http://{addr}");
        Self {
            github: base.clone(),
            vercel: base.clone(),
            trello: base.clone(),
            telegram: base,
        }
    }
}

pub(crate) struct ApiResponse {
    pub status: StatusCode,
    pub body: String,
}

impl ApiResponse {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_default()
    }

    /// The service's own message, or a hint per status.
    pub fn failure(&self, service: &str) -> String {
        let json = self.json();
        let detail = json["message"]
            .as_str()
            .or_else(|| json["error"]["message"].as_str())
            .or_else(|| (!self.body.starts_with('<')).then_some(self.body.as_str()))
            .unwrap_or("");
        let hint = match self.status.as_u16() {
            401 => "token tidak valid atau kedaluwarsa",
            403 => "akses ditolak, periksa izin token atau batas request",
            404 => "tidak ditemukan, atau token tidak punya akses",
            429 => "terlalu banyak request, coba lagi nanti",
            _ => "permintaan gagal",
        };
        let mut out = format!("{service}: {hint} (HTTP {}).", self.status.as_u16());
        if !detail.is_empty() {
            out.push_str(&format!(" {}", super::clip(detail, 200)));
        }
        out
    }
}

/// One attempt, never retried here.
pub(crate) async fn send(service: &str, req: RequestBuilder) -> Result<ApiResponse, String> {
    let res = req
        .header("User-Agent", "personal-mcp-hub/1.0")
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                format!("{service}: waktu permintaan habis.")
            } else {
                format!("{service}: gagal terhubung.")
            }
        })?;
    let status = res.status();
    let body = read_text_limited(res, MAX_RESPONSE_BYTES)
        .await
        .map_err(|e| format!("{service}: {e}"))?;
    Ok(ApiResponse { status, body })
}

/// Success JSON or a readable error.
pub(crate) async fn get_json(service: &str, req: RequestBuilder) -> Result<Value, String> {
    let res = send(service, req).await?;
    if !res.status.is_success() {
        return Err(res.failure(service));
    }
    serde_json::from_str(&res.body).map_err(|_| format!("{service}: respons tidak dikenali."))
}
