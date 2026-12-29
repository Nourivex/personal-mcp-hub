pub mod ai;
pub mod automation;
pub mod infra;
pub mod n8n;
pub mod news;
pub mod personal;
pub mod storage;
pub mod telegram;
pub mod utility;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolContent {
    #[serde(rename = "type")]
    pub content_type: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallResult {
    pub content: Vec<ToolContent>,
    #[serde(rename = "isError", skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
}

impl ToolCallResult {
    pub fn text(s: impl Into<String>) -> Self {
        Self {
            content: vec![ToolContent {
                content_type: "text".to_string(),
                text: s.into(),
            }],
            is_error: None,
        }
    }

    pub fn json_pretty(val: &Value) -> Self {
        Self::text(serde_json::to_string_pretty(val).unwrap_or_else(|_| "{}".to_string()))
    }

    pub fn error(s: impl Into<String>) -> Self {
        Self {
            content: vec![ToolContent {
                content_type: "text".to_string(),
                text: s.into(),
            }],
            is_error: Some(true),
        }
    }
}
