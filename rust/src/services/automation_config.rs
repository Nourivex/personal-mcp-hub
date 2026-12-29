//! Vault fields for the n8n API and the AI provider, and the rules that bind each
//! key to the one place it may be sent.

use reqwest::header::{AUTHORIZATION, HeaderValue};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::services::security::{SafeFetcher, validate_public_http_url_syntax};
use crate::services::vault::{UserIntegrationConfig, mask_secret};

pub const GEMINI_BASE: &str = "https://generativelanguage.googleapis.com/v1beta/openai/";
pub const OPENAI_BASE: &str = "https://api.openai.com/v1/";
pub const OPENROUTER_BASE: &str = "https://openrouter.ai/api/v1/";
const MAX_KEY_LEN: usize = 4096;
const MAX_MODEL_LEN: usize = 200;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AutomationConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub n8n_api_key: Option<String>,
    /// Origin of the instance URL the key was entered for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub n8n_api_origin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ai_provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ai_base_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ai_api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ai_model: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct AutomationView {
    pub n8n_api_key_masked: String,
    /// False when a key exists but the instance URL moved to another origin.
    pub n8n_api_ready: bool,
    pub ai_provider: String,
    pub ai_base_url: String,
    pub ai_model: String,
    pub ai_api_key_masked: String,
}

fn set(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

pub fn view(cfg: Option<&UserIntegrationConfig>) -> AutomationView {
    let Some(cfg) = cfg else {
        return AutomationView::default();
    };
    let a = &cfg.automation;
    let text = |v: &Option<String>| v.clone().unwrap_or_default();
    AutomationView {
        n8n_api_key_masked: mask_secret(a.n8n_api_key.as_deref()),
        n8n_api_ready: n8n_target(cfg).is_some(),
        ai_provider: text(&a.ai_provider),
        ai_base_url: text(&a.ai_base_url),
        ai_model: text(&a.ai_model),
        ai_api_key_masked: mask_secret(a.ai_api_key.as_deref()),
    }
}

/// The instance root (path prefix kept), without a trailing slash or `/api/v1`.
fn instance_root(raw: &str) -> Option<Url> {
    let trimmed = raw.trim().trim_end_matches('/');
    let trimmed = trimmed.strip_suffix("/api/v1").unwrap_or(trimmed);
    let url = Url::parse(trimmed).ok()?;
    let plain = url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.host().is_some();
    plain.then_some(url)
}

/// Where the n8n API key may go: the saved URL, only while its origin is the one
/// the key was entered for.
pub fn n8n_target(cfg: &UserIntegrationConfig) -> Option<(Url, &str)> {
    let key = set(&cfg.automation.n8n_api_key)?;
    let url = instance_root(set(&cfg.n8n_webhook_base_url)?)?;
    let bound = set(&cfg.automation.n8n_api_origin)?;
    (url.origin().ascii_serialization() == bound).then_some((url, key))
}

pub struct AiTarget<'a> {
    pub provider: &'a str,
    pub base: Url,
    pub key: &'a str,
    pub model: &'a str,
}

pub fn ai_target(cfg: &UserIntegrationConfig) -> Option<AiTarget<'_>> {
    let a = &cfg.automation;
    let provider = set(&a.ai_provider)?;
    let base = match provider {
        "gemini" => GEMINI_BASE,
        "openai" => OPENAI_BASE,
        "custom" => set(&a.ai_base_url)?,
        _ => return None,
    };
    Some(AiTarget {
        provider,
        base: Url::parse(base).ok()?,
        key: set(&a.ai_api_key)?,
        model: set(&a.ai_model)?,
    })
}

/// A public HTTPS URL without credentials, query or fragment.
fn https_url(raw: &str) -> Result<Url, String> {
    let url = validate_public_http_url_syntax(raw)?;
    if url.scheme() != "https" {
        return Err("URL wajib memakai https.".to_string());
    }
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("URL tidak boleh berisi user, password, query, atau fragment.".to_string());
    }
    Ok(url)
}

fn check_key(key: &str) -> Result<(), String> {
    if key.len() > MAX_KEY_LEN || HeaderValue::from_str(key).is_err() {
        return Err("API key mengandung karakter yang tidak valid.".to_string());
    }
    Ok(())
}

#[derive(Debug, Default)]
pub struct N8nForm {
    pub url: String,
    /// Empty keeps the saved key.
    pub api_key: String,
}

/// Leaves `cfg` untouched on error.
pub fn apply_n8n(cfg: &mut UserIntegrationConfig, form: &N8nForm) -> Result<(), String> {
    let url = instance_root(https_url(form.url.trim())?.as_str())
        .ok_or("URL instance n8n tidak valid.")?;
    let origin = url.origin().ascii_serialization();
    let new_key = form.api_key.trim();
    check_key(new_key)?;
    if new_key.is_empty() {
        if set(&cfg.automation.n8n_api_key).is_none() {
            return Err("API key n8n wajib diisi.".to_string());
        }
        if set(&cfg.automation.n8n_api_origin) != Some(origin.as_str()) {
            return Err("Alamat instance berubah, masukkan ulang API key n8n.".to_string());
        }
    } else {
        cfg.automation.n8n_api_key = Some(new_key.to_string());
    }
    cfg.automation.n8n_api_origin = Some(origin);
    cfg.n8n_webhook_base_url = Some(url.as_str().trim_end_matches('/').to_string());
    Ok(())
}

#[derive(Debug, Default)]
pub struct AiForm {
    pub provider: String,
    /// Only read for the custom provider.
    pub base_url: String,
    /// Empty keeps the saved key.
    pub api_key: String,
    pub model: String,
}

/// Leaves `cfg` untouched on error.
pub fn apply_ai(cfg: &mut UserIntegrationConfig, form: &AiForm) -> Result<(), String> {
    let provider = form.provider.trim();
    let base = match provider {
        "gemini" => GEMINI_BASE.to_string(),
        "openai" => OPENAI_BASE.to_string(),
        "custom" => {
            let raw = form.base_url.trim().trim_end_matches('/');
            let raw = raw.strip_suffix("/chat/completions").unwrap_or(raw);
            let url = https_url(raw)?;
            format!("{}/", url.as_str().trim_end_matches('/'))
        }
        _ => return Err("Pilih penyedia AI: gemini, openai, atau custom.".to_string()),
    };
    let model = form.model.trim();
    if model.is_empty() || model.len() > MAX_MODEL_LEN || model.chars().any(char::is_control) {
        return Err("Nama model wajib diisi.".to_string());
    }
    let new_key = form.api_key.trim();
    check_key(new_key)?;
    let a = &mut cfg.automation;
    if new_key.is_empty() {
        if set(&a.ai_api_key).is_none() {
            return Err("API key penyedia AI wajib diisi.".to_string());
        }
        if set(&a.ai_provider) != Some(provider) || set(&a.ai_base_url) != Some(base.as_str()) {
            return Err("Penyedia atau base URL berubah, masukkan ulang API key.".to_string());
        }
    } else {
        a.ai_api_key = Some(new_key.to_string());
    }
    a.ai_provider = Some(provider.to_string());
    a.ai_base_url = Some(base);
    a.ai_model = Some(model.to_string());
    Ok(())
}

pub fn disconnect_n8n(cfg: &mut UserIntegrationConfig) {
    cfg.automation.n8n_api_key = None;
    cfg.automation.n8n_api_origin = None;
}

pub fn disconnect_ai(cfg: &mut UserIntegrationConfig) {
    let a = &mut cfg.automation;
    (a.ai_provider, a.ai_base_url, a.ai_api_key, a.ai_model) = (None, None, None, None);
}

/// A header value that never shows up in debug output.
pub(crate) fn secret_header(value: &str) -> Result<HeaderValue, String> {
    let mut header = HeaderValue::from_str(value)
        .map_err(|_| "API key tersimpan tidak valid, masukkan ulang di /dashboard.".to_string())?;
    header.set_sensitive(true);
    Ok(header)
}

pub(crate) fn bearer(key: &str) -> Result<(reqwest::header::HeaderName, HeaderValue), String> {
    Ok((AUTHORIZATION, secret_header(&format!("Bearer {key}"))?))
}

pub async fn test_n8n(fetcher: &SafeFetcher, cfg: &UserIntegrationConfig) -> Result<(), String> {
    crate::tools::n8n::ping(fetcher, cfg).await
}

pub async fn test_ai(fetcher: &SafeFetcher, cfg: &UserIntegrationConfig) -> Result<(), String> {
    crate::tools::ai::ping(fetcher, cfg).await
}
