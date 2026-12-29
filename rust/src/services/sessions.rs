//! Bounded MCP sessions and SSE streams, sized for a 512 MB host.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::principal::{AccessLevel, Principal};
use crate::state::McpSession;

pub const MAX_SESSION_ID_LEN: usize = 128;
pub const MAX_MCP_SESSIONS: usize = 500;
pub const SESSION_IDLE_TTL: Duration = Duration::from_secs(3600);
pub const MAX_STREAMS: usize = 100;
pub const MAX_GUEST_STREAMS: usize = 50;
pub const MAX_STREAMS_PER_ACCOUNT: usize = 10;
pub const SSE_QUEUE_CAPACITY: usize = 32;

/// Sessions are only bookkeeping: an evicted or expired one is resumed on next use.
pub struct SessionStore {
    entries: HashMap<String, (McpSession, Instant)>,
    capacity: usize,
    idle_ttl: Duration,
}

impl Default for SessionStore {
    fn default() -> Self {
        Self::new(MAX_MCP_SESSIONS, SESSION_IDLE_TTL)
    }
}

impl SessionStore {
    pub fn new(capacity: usize, idle_ttl: Duration) -> Self {
        Self {
            entries: HashMap::new(),
            capacity,
            idle_ttl,
        }
    }

    /// Create or refresh a session. A full store may refuse a guest; the request
    /// is still served.
    pub fn touch(&mut self, id: &str, session: McpSession, now: Instant) {
        let ttl = self.idle_ttl;
        self.entries
            .retain(|_, (_, seen)| now.saturating_duration_since(*seen) < ttl);

        let signed_in = session.principal.is_authenticated();
        if let Some((stored, seen)) = self.entries.get_mut(id) {
            // Guests cannot keep alive or take over a signed-in session.
            if signed_in && !stored.principal.is_authenticated() {
                stored.principal = session.principal;
            }
            if signed_in || !stored.principal.is_authenticated() {
                *seen = now;
            }
            return;
        }

        if self.entries.len() >= self.capacity {
            let oldest = |guests_only: bool| {
                self.entries
                    .iter()
                    .filter(|(_, (s, _))| !guests_only || !s.principal.is_authenticated())
                    .min_by_key(|(_, (_, seen))| *seen)
                    .map(|(id, _)| id.clone())
            };
            let victim = oldest(true).or_else(|| if signed_in { oldest(false) } else { None });
            let Some(victim) = victim else {
                return;
            };
            self.entries.remove(&victim);
        }
        self.entries.insert(id.to_string(), (session, now));
    }

    pub fn get(&self, id: &str) -> Option<&McpSession> {
        self.entries.get(id).map(|(s, _)| s)
    }

    pub fn contains(&self, id: &str) -> bool {
        self.entries.contains_key(id)
    }

    pub fn remove(&mut self, id: &str) -> bool {
        self.entries.remove(id).is_some()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

#[derive(Default)]
struct StreamCounts {
    total: usize,
    guests: usize,
    accounts: HashMap<String, usize>,
}

/// Caps open SSE streams (`GET /mcp` and `GET /sse` together).
#[derive(Default)]
pub struct StreamLimiter {
    counts: Mutex<StreamCounts>,
}

impl StreamLimiter {
    /// None when the caller's share is used up. The slot is freed on drop.
    pub fn acquire(self: &Arc<Self>, principal: &Principal) -> Option<StreamPermit> {
        let account = (principal.level() > AccessLevel::Guest)
            .then(|| principal.owner_id().map(String::from))
            .flatten();
        let mut c = self.counts.lock().unwrap_or_else(|e| e.into_inner());
        if c.total >= MAX_STREAMS {
            return None;
        }
        match &account {
            None if c.guests >= MAX_GUEST_STREAMS => return None,
            None => c.guests += 1,
            Some(id) => {
                let used = c.accounts.entry(id.clone()).or_default();
                if *used >= MAX_STREAMS_PER_ACCOUNT {
                    return None;
                }
                *used += 1;
            }
        }
        c.total += 1;
        Some(StreamPermit {
            limiter: self.clone(),
            account,
        })
    }
}

pub struct StreamPermit {
    limiter: Arc<StreamLimiter>,
    account: Option<String>,
}

impl Drop for StreamPermit {
    fn drop(&mut self) {
        let mut c = self.limiter.counts.lock().unwrap_or_else(|e| e.into_inner());
        c.total -= 1;
        match &self.account {
            None => c.guests -= 1,
            Some(id) => {
                if let Some(used) = c.accounts.get_mut(id) {
                    *used -= 1;
                    if *used == 0 {
                        c.accounts.remove(id);
                    }
                }
            }
        }
    }
}
