//! What the dashboard does with developer credentials.

use std::collections::HashMap;

use super::api::{self, ApiBases};
use super::{github, trello, vercel};
use crate::services::vault::UserIntegrationConfig;

/// A blank field keeps the stored secret; the team id is visible, so blank clears it.
pub fn apply(
    cfg: &mut UserIntegrationConfig,
    service: &str,
    input: &HashMap<String, String>,
) -> Result<(), String> {
    // Credentials go into headers, so only token characters are accepted.
    let get = |name: &str| -> Result<Option<String>, String> {
        let value = input.get(name).map(|v| v.trim()).unwrap_or("");
        let valid = value.len() <= 512
            && value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        if !valid {
            return Err(format!("Save failed: {name} has invalid characters."));
        }
        Ok((!value.is_empty()).then(|| value.to_string()))
    };
    let dev = &mut cfg.developer;
    match service {
        "vercel" => {
            let token = get("vercel_token")?;
            if input.contains_key("vercel_team_id") {
                dev.vercel_team_id = get("vercel_team_id")?;
            }
            dev.vercel_token = token.or(dev.vercel_token.take());
        }
        "trello" => {
            let (key, token) = (get("trello_api_key")?, get("trello_token")?);
            dev.trello_api_key = key.or(dev.trello_api_key.take());
            dev.trello_token = token.or(dev.trello_token.take());
        }
        _ => {}
    }
    Ok(())
}

pub fn disconnect(cfg: &mut UserIntegrationConfig, service: &str) {
    match service {
        "github" => cfg.github_token = None,
        "vercel" => {
            cfg.developer.vercel_token = None;
            cfg.developer.vercel_team_id = None;
        }
        "trello" => {
            cfg.developer.trello_api_key = None;
            cfg.developer.trello_token = None;
        }
        _ => {}
    }
}

/// A read-only "who am I" call. The message never includes a credential.
pub async fn test(
    bases: &ApiBases,
    http: &reqwest::Client,
    cfg: &UserIntegrationConfig,
    service: &str,
) -> String {
    let set = |v: &Option<String>| v.clone().filter(|s| !s.is_empty());
    let dev = &cfg.developer;
    let (name, request) = match service {
        "github" => (
            "GitHub",
            set(&cfg.github_token)
                .map(|t| github::auth(http.get(format!("{}/user", bases.github)), &t)),
        ),
        "vercel" => (
            "Vercel",
            set(&dev.vercel_token)
                .map(|t| vercel::auth(http.get(format!("{}/v2/user", bases.vercel)), &t)),
        ),
        _ => (
            "Trello",
            set(&dev.trello_api_key)
                .zip(set(&dev.trello_token))
                .map(|(k, t)| {
                    let url = format!("{}/1/members/me?fields=username", bases.trello);
                    trello::auth(http.get(url), &k, &t)
                }),
        ),
    };
    let Some(request) = request else {
        return format!("{name} test failed: not configured.");
    };
    match api::send(name, request).await {
        Ok(res) if res.status.is_success() => format!("{name} connection succeeded."),
        Ok(res) => format!("{name} test failed (HTTP {}).", res.status.as_u16()),
        Err(_) => format!("{name} test failed: could not reach the service."),
    }
}
