use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, KeyInit},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::EnvConfig;
use crate::principal::Principal;
use crate::services::automation_config::{self, AutomationConfig, AutomationView};
use crate::research::dashboard::ZoteroView;
use crate::research::zotero::ZoteroLink;
use crate::services::db::DatabaseBackend;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UserIntegrationConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub telegram_bot_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub telegram_chat_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub n8n_webhook_base_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub n8n_webhook_secret: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monitored_urls: Option<Vec<String>>,
    /// n8n API and AI provider.
    #[serde(flatten)]
    pub automation: AutomationConfig,
    /// Vercel and Trello, stored flat beside the fields above.
    #[serde(flatten)]
    pub developer: DeveloperIntegrations,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zotero: Option<ZoteroLink>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeveloperIntegrations {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vercel_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vercel_team_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trello_api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trello_token: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MaskedUserIntegrationView {
    pub has_telegram_bot_token: bool,
    pub telegram_bot_token_masked: String,
    pub telegram_chat_id: String,
    pub n8n_webhook_base_url: String,
    pub has_n8n_webhook_secret: bool,
    pub n8n_webhook_secret_masked: String,
    pub has_github_token: bool,
    pub github_token_masked: String,
    pub monitored_urls_csv: String,
    pub automation: AutomationView,
    pub zotero: ZoteroView,
}

fn derive_aes_key(master_secret: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(master_secret.as_bytes());
    hasher.finalize().into()
}

pub fn resolve_vault_master_key(env: &EnvConfig) -> String {
    let dedicated = env.config_encryption_key.trim();
    if !dedicated.is_empty() {
        dedicated.to_string()
    } else {
        format!("vault:{}", env.mcp_secret_token)
    }
}

pub fn encrypt_secret(plaintext: &str, master_secret: &str) -> Result<String, String> {
    let key = derive_aes_key(master_secret);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| format!("Cipher init failed: {e}"))?;

    let mut iv_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut iv_bytes);
    let nonce = Nonce::from_slice(&iv_bytes);

    let mut ciphertext_and_tag = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|e| format!("Encryption failed: {e}"))?;

    // aes-gcm appends the 16-byte tag at the end of ciphertext
    if ciphertext_and_tag.len() < 16 {
        return Err("Ciphertext too short".to_string());
    }
    let split_idx = ciphertext_and_tag.len() - 16;
    let tag = ciphertext_and_tag.split_off(split_idx);
    let ciphertext = ciphertext_and_tag;

    Ok(format!(
        "v1:{}:{}:{}",
        URL_SAFE_NO_PAD.encode(iv_bytes),
        URL_SAFE_NO_PAD.encode(tag),
        URL_SAFE_NO_PAD.encode(ciphertext)
    ))
}

pub fn decrypt_secret(payload: &str, master_secret: &str) -> Result<String, String> {
    let parts: Vec<&str> = payload.split(':').collect();
    if parts.len() != 4 || parts[0] != "v1" {
        return Err("Invalid encrypted vault payload format".to_string());
    }

    let iv = URL_SAFE_NO_PAD
        .decode(parts[1])
        .map_err(|_| "Invalid base64url IV".to_string())?;
    let tag = URL_SAFE_NO_PAD
        .decode(parts[2])
        .map_err(|_| "Invalid base64url authTag".to_string())?;
    let mut ciphertext = URL_SAFE_NO_PAD
        .decode(parts[3])
        .map_err(|_| "Invalid base64url ciphertext".to_string())?;

    if iv.len() != 12 || tag.len() != 16 {
        return Err("Invalid IV or authTag length".to_string());
    }

    ciphertext.extend_from_slice(&tag);
    let key = derive_aes_key(master_secret);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| format!("Cipher init failed: {e}"))?;
    let nonce = Nonce::from_slice(&iv);

    let plaintext = cipher
        .decrypt(nonce, ciphertext.as_slice())
        .map_err(|_| "Decryption failed (invalid key or tampered data)".to_string())?;

    String::from_utf8(plaintext).map_err(|_| "Decrypted payload is not valid UTF-8".to_string())
}

pub fn mask_secret(plaintext: Option<&str>) -> String {
    let trimmed = plaintext.unwrap_or("").trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 4 {
        return "••••••••".to_string();
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("••••••••{tail}")
}

pub fn to_masked_vault_view(cfg: Option<&UserIntegrationConfig>) -> MaskedUserIntegrationView {
    let has_tg = cfg
        .and_then(|c| c.telegram_bot_token.as_deref())
        .is_some_and(|s| !s.is_empty());
    let has_n8n = cfg
        .and_then(|c| c.n8n_webhook_secret.as_deref())
        .is_some_and(|s| !s.is_empty());
    let has_gh = cfg
        .and_then(|c| c.github_token.as_deref())
        .is_some_and(|s| !s.is_empty());

    MaskedUserIntegrationView {
        automation: automation_config::view(cfg),
        has_telegram_bot_token: has_tg,
        telegram_bot_token_masked: mask_secret(cfg.and_then(|c| c.telegram_bot_token.as_deref())),
        telegram_chat_id: cfg
            .and_then(|c| c.telegram_chat_id.as_deref())
            .unwrap_or("")
            .to_string(),
        n8n_webhook_base_url: cfg
            .and_then(|c| c.n8n_webhook_base_url.as_deref())
            .unwrap_or("")
            .to_string(),
        has_n8n_webhook_secret: has_n8n,
        n8n_webhook_secret_masked: mask_secret(cfg.and_then(|c| c.n8n_webhook_secret.as_deref())),
        has_github_token: has_gh,
        github_token_masked: mask_secret(cfg.and_then(|c| c.github_token.as_deref())),
        monitored_urls_csv: cfg
            .and_then(|c| c.monitored_urls.as_ref())
            .map(|urls| urls.join(", "))
            .unwrap_or_default(),
        zotero: ZoteroView::new(cfg.and_then(|c| c.zotero.as_ref())),
    }
}

pub async fn get_user_vault_config(
    db: &dyn DatabaseBackend,
    user_id: Option<&str>,
    env: &EnvConfig,
) -> Result<Option<UserIntegrationConfig>, String> {
    let Some(uid) = user_id else {
        return Ok(None);
    };
    let Some(encrypted) = db.get_user_config_encrypted(uid).await? else {
        return Ok(None);
    };
    let json_str = decrypt_secret(&encrypted, &resolve_vault_master_key(env))?;
    let parsed: UserIntegrationConfig =
        serde_json::from_str(&json_str).map_err(|e| format!("Invalid vault JSON: {e}"))?;
    Ok(Some(parsed))
}

pub async fn save_user_vault_config(
    db: &dyn DatabaseBackend,
    user_id: &str,
    config: &UserIntegrationConfig,
    env: &EnvConfig,
) -> Result<(), String> {
    let json_str = serde_json::to_string(config).map_err(|e| format!("Serialize error: {e}"))?;
    let encrypted = encrypt_secret(&json_str, &resolve_vault_master_key(env))?;
    db.upsert_user_config(user_id, &encrypted).await
}

pub async fn delete_user_vault_config(
    db: &dyn DatabaseBackend,
    user_id: &str,
) -> Result<bool, String> {
    db.delete_user_config(user_id).await
}

/// The account's vault, for tools and dashboard alike. An error is never "missing".
pub async fn load_vault(
    db: &dyn DatabaseBackend,
    principal: &Principal,
    env: &EnvConfig,
) -> Result<Option<UserIntegrationConfig>, String> {
    let current = get_user_vault_config(db, principal.vault_id(), env).await?;
    if current.is_some() {
        return Ok(current);
    }
    get_user_vault_config(db, principal.fallback_vault_id(), env).await
}

pub async fn save_vault(
    db: &dyn DatabaseBackend,
    principal: &Principal,
    config: &UserIntegrationConfig,
    env: &EnvConfig,
) -> Result<(), String> {
    let key = principal.vault_id().ok_or("This account has no vault.")?;
    save_user_vault_config(db, key, config, env).await
}

pub async fn delete_vault(
    db: &dyn DatabaseBackend,
    principal: &Principal,
    env: &EnvConfig,
) -> Result<(), String> {
    let key = principal.vault_id().ok_or("This account has no vault.")?;
    let Some(legacy) = principal.fallback_vault_id() else {
        return delete_user_vault_config(db, key).await.map(drop);
    };
    // An empty shared vault stays behind so no old per-email row is read again.
    save_user_vault_config(db, key, &UserIntegrationConfig::default(), env).await?;
    delete_user_vault_config(db, legacy).await.map(drop)
}
