//! Who is calling: access level, vault key, and the owner of stored data.

use serde::{Deserialize, Serialize};

use crate::config::EnvConfig;

pub const ADMIN_EMAIL: &str = "admin@mcp.nour.web.id";
const OWNER_DATA_ID: &str = "owner";
/// Vault shared by every Owner login. No other principal may resolve to it.
pub const OWNER_VAULT_ID: &str = "owner:shared";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AccessLevel {
    Guest,
    User,
    Owner,
}

/// Signed claim carried by every token derived from an owner login.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OwnerMarker {
    /// Proven with MCP_SECRET_TOKEN.
    Secret,
    /// Direct Google login with a verified address in OWNER_EMAILS.
    Email,
}

/// Fields are private: the only ways in are `guest` and `resolve`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    level: AccessLevel,
    vault_id: Option<String>,
    fallback_vault_id: Option<String>,
    owner_id: Option<String>,
}

impl Principal {
    pub fn guest() -> Self {
        Self {
            level: AccessLevel::Guest,
            vault_id: None,
            fallback_vault_id: None,
            owner_id: None,
        }
    }

    /// Only call with values taken from a verified credential.
    pub fn resolve(vault_id: &str, marker: Option<OwnerMarker>, env: &EnvConfig) -> Self {
        let is_owner = match marker {
            Some(OwnerMarker::Secret) => true,
            Some(OwnerMarker::Email) => env.is_owner_email(vault_id),
            None => false,
        };
        if is_owner {
            return Self {
                level: AccessLevel::Owner,
                vault_id: Some(OWNER_VAULT_ID.to_string()),
                fallback_vault_id: Some(vault_id.to_string()),
                owner_id: Some(OWNER_DATA_ID.to_string()),
            };
        }
        // Owner addresses without owner proof get no vault: their rows are the Owner's.
        let reserved =
            env.is_reserved_email(vault_id) || vault_id.trim().eq_ignore_ascii_case(OWNER_VAULT_ID);
        Self {
            level: AccessLevel::User,
            vault_id: (!reserved).then(|| vault_id.to_string()),
            fallback_vault_id: None,
            owner_id: Some(format!("user:{}", vault_id.to_lowercase())),
        }
    }

    pub fn level(&self) -> AccessLevel {
        self.level
    }

    /// Key of the encrypted integration vault.
    pub fn vault_id(&self) -> Option<&str> {
        self.vault_id.as_deref()
    }

    /// The Owner's pre-sharing row, read only while the shared vault is missing.
    pub fn fallback_vault_id(&self) -> Option<&str> {
        self.fallback_vault_id.as_deref()
    }

    /// Owner of blueprints and news history. None for guests.
    pub fn owner_id(&self) -> Option<&str> {
        self.owner_id.as_deref()
    }

    pub fn is_authenticated(&self) -> bool {
        self.level > AccessLevel::Guest
    }
}
