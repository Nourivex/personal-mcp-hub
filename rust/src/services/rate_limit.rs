use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::HeaderMap;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone)]
pub struct RateLimitResult {
    pub allowed: bool,
    pub limit: u32,
    pub remaining: u32,
    pub reset_at_ms: u64,
    pub retry_after_seconds: u64,
}

#[derive(Debug, Clone)]
struct Bucket {
    count: u32,
    reset_at_ms: u64,
}

pub struct IpRateLimiter {
    buckets: Mutex<HashMap<String, Bucket>>,
}

impl Default for IpRateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl IpRateLimiter {
    pub fn new() -> Self {
        Self {
            buckets: Mutex::new(HashMap::new()),
        }
    }

    pub fn check(&self, ip: &str, max_requests: u32, window_ms: u64) -> RateLimitResult {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        self.check_at(ip, max_requests, window_ms, now)
    }

    pub fn check_at(&self, ip: &str, max_requests: u32, window_ms: u64, now_ms: u64) -> RateLimitResult {
        let mut guard = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        if guard.len() >= 500 {
            guard.retain(|_, b| b.reset_at_ms > now_ms);
        }

        let key = if ip.is_empty() { "unknown" } else { ip };

        if let Some(existing) = guard.get_mut(key) {
            if existing.reset_at_ms <= now_ms {
                let reset_at_ms = now_ms + window_ms;
                existing.count = 1;
                existing.reset_at_ms = reset_at_ms;
                return RateLimitResult {
                    allowed: true,
                    limit: max_requests,
                    remaining: max_requests.saturating_sub(1),
                    reset_at_ms,
                    retry_after_seconds: 0,
                };
            }

            existing.count += 1;
            let allowed = existing.count <= max_requests;
            let remaining = max_requests.saturating_sub(existing.count);
            let retry_after_seconds = if allowed {
                0
            } else {
                let diff_ms = existing.reset_at_ms.saturating_sub(now_ms);
                diff_ms.div_ceil(1000).max(1)
            };

            return RateLimitResult {
                allowed,
                limit: max_requests,
                remaining,
                reset_at_ms: existing.reset_at_ms,
                retry_after_seconds,
            };
        }

        let reset_at_ms = now_ms + window_ms;
        guard.insert(
            key.to_string(),
            Bucket {
                count: 1,
                reset_at_ms,
            },
        );
        RateLimitResult {
            allowed: true,
            limit: max_requests,
            remaining: max_requests.saturating_sub(1),
            reset_at_ms,
            retry_after_seconds: 0,
        }
    }

    /// Give back a hit that turned out not to count. `reset_at_ms` names the window.
    pub fn refund(&self, key: &str, reset_at_ms: u64) {
        let mut guard = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(b) = guard.get_mut(key).filter(|b| b.reset_at_ms == reset_at_ms) {
            b.count = b.count.saturating_sub(1);
        }
    }

    pub fn reset(&self) {
        let mut guard = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        guard.clear();
    }
}

pub fn extract_client_ip(headers: &HeaderMap) -> String {
    if let Some(cf) = headers.get("cf-connecting-ip").and_then(|v| v.to_str().ok()) {
        let trimmed = cf.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }

    if let Some(fwd) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
        if let Some(first) = fwd.split(',').next().map(|s| s.trim()).filter(|s| !s.is_empty()) {
            return first.to_string();
        }
    }

    if let Some(real_ip) = headers.get("x-real-ip").and_then(|v| v.to_str().ok()) {
        let trimmed = real_ip.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }

    "127.0.0.1".to_string()
}

pub fn hash_ip(ip: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(ip.as_bytes());
    let hex_str = hex::encode(hasher.finalize());
    hex_str.chars().take(12).collect()
}
