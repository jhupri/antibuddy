use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::{CoreError, DEFAULT_TIMEOUT_SECS, default_timeout_secs};
use crate::validation::{validate_trimmed_ascii_field, validate_upstream_url};

pub const MAX_CUSTOM_PROVIDERS: usize = 32;
pub const MAX_CUSTOM_PROVIDER_ID_LEN: usize = 32;
pub const MAX_CUSTOM_PROVIDER_NAME_LEN: usize = 64;
pub const MAX_CUSTOM_ENABLED_MODELS: usize = 64;
pub const MAX_CUSTOM_MODEL_LEN: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomProviderDialect {
    #[default]
    #[serde(rename = "openai", alias = "open_ai")]
    OpenAi,
    Anthropic,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomProviderConfig {
    pub id: String,
    pub name: String,
    pub dialect: CustomProviderDialect,
    pub base_url: String,
    pub enabled_models: Vec<String>,
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
}

impl Default for CustomProviderConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            dialect: CustomProviderDialect::OpenAi,
            base_url: String::new(),
            enabled_models: Vec::new(),
            timeout_secs: DEFAULT_TIMEOUT_SECS,
        }
    }
}

/// Validates a custom provider ID: 1..=32 ASCII `[a-z0-9-]`.
pub fn validate_custom_provider_id(id: &str) -> Result<(), CoreError> {
    if id.is_empty() || id.len() > MAX_CUSTOM_PROVIDER_ID_LEN {
        return Err(CoreError::InvalidModel {
            reason: format!(
                "custom provider id must be 1..={MAX_CUSTOM_PROVIDER_ID_LEN} characters"
            ),
        });
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(CoreError::InvalidModel {
            reason: "custom provider id must contain only lowercase ASCII [a-z0-9-]".to_string(),
        });
    }
    Ok(())
}

/// Validates a custom provider display name (non-empty, <= 64 chars, no control characters).
pub fn validate_custom_provider_name(name: &str) -> Result<(), CoreError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_CUSTOM_PROVIDER_NAME_LEN {
        return Err(CoreError::InvalidModel {
            reason: format!(
                "custom provider name must be 1..={MAX_CUSTOM_PROVIDER_NAME_LEN} bytes"
            ),
        });
    }
    if trimmed.chars().any(char::is_control) {
        return Err(CoreError::InvalidModel {
            reason: "custom provider name must not contain control characters".to_string(),
        });
    }
    Ok(())
}

/// Validates a custom provider base URL (https remotely or http loopback, no creds/traversal).
pub fn validate_base_url(raw: &str) -> Result<(), CoreError> {
    validate_upstream_url(raw)
}

/// Syntactic validator for custom provider model IDs (allows `/` and `:`).
pub fn validate_custom_model_id(model: &str) -> Result<(), CoreError> {
    if model.is_empty() || model.len() > MAX_CUSTOM_MODEL_LEN {
        return Err(CoreError::InvalidModel {
            reason: format!("custom model ID must be 1..={MAX_CUSTOM_MODEL_LEN} characters"),
        });
    }
    if model == "."
        || model.contains("..")
        || !model.bytes().all(|b| (0x21..=0x7E).contains(&b))
        || model.contains(['?', '#', '\\', '%', ';'])
        || model.starts_with('/')
        || model.ends_with('/')
        || model.contains("//")
        || model.starts_with(':')
        || model.ends_with(':')
        || model.contains("::")
    {
        return Err(CoreError::InvalidModel {
            reason: "custom model ID must be non-empty printable ASCII free of whitespace, '..', query/control characters, and empty path/tag segments"
                .to_string(),
        });
    }
    Ok(())
}

pub fn validate_custom_provider_config(cfg: &CustomProviderConfig) -> Result<(), CoreError> {
    validate_custom_provider_id(&cfg.id)?;
    validate_custom_provider_name(&cfg.name)?;
    validate_base_url(&cfg.base_url)?;
    if cfg.timeout_secs == 0 {
        return Err(CoreError::InvalidTimeout);
    }
    if cfg.enabled_models.len() > MAX_CUSTOM_ENABLED_MODELS {
        return Err(CoreError::InvalidModel {
            reason: format!(
                "custom provider '{}' enabled_models exceeds maximum of {MAX_CUSTOM_ENABLED_MODELS} models",
                cfg.id
            ),
        });
    }
    for model in &cfg.enabled_models {
        validate_custom_model_id(model)?;
    }
    Ok(())
}

pub fn normalize_custom_provider_config(
    mut cfg: CustomProviderConfig,
) -> Result<CustomProviderConfig, CoreError> {
    cfg.id = validate_trimmed_ascii_field(&cfg.id, "custom.id")?;
    validate_custom_provider_id(&cfg.id)?;
    cfg.name = cfg.name.trim().to_string();
    validate_custom_provider_name(&cfg.name)?;
    cfg.base_url = validate_trimmed_ascii_field(&cfg.base_url, "custom.base_url")?;
    validate_base_url(&cfg.base_url)?;
    if cfg.timeout_secs == 0 {
        return Err(CoreError::InvalidTimeout);
    }
    if cfg.enabled_models.len() > MAX_CUSTOM_ENABLED_MODELS {
        return Err(CoreError::InvalidModel {
            reason: format!(
                "custom provider '{}' enabled_models exceeds maximum of {MAX_CUSTOM_ENABLED_MODELS} models",
                cfg.id
            ),
        });
    }
    let mut seen = HashSet::with_capacity(cfg.enabled_models.len());
    let mut normalized = Vec::with_capacity(cfg.enabled_models.len());
    for raw_model in cfg.enabled_models {
        let trimmed = validate_trimmed_ascii_field(&raw_model, "custom.enabled_models")?;
        validate_custom_model_id(&trimmed)?;
        if seen.insert(trimmed.clone()) {
            normalized.push(trimmed);
        }
    }
    cfg.enabled_models = normalized;
    Ok(cfg)
}

pub fn normalize_custom_providers(
    providers: Vec<CustomProviderConfig>,
) -> Result<Vec<CustomProviderConfig>, CoreError> {
    if providers.len() > MAX_CUSTOM_PROVIDERS {
        return Err(CoreError::InvalidModel {
            reason: format!("custom providers exceeds maximum of {MAX_CUSTOM_PROVIDERS} entries"),
        });
    }
    let mut seen_ids = HashSet::with_capacity(providers.len());
    let mut normalized = Vec::with_capacity(providers.len());
    for item in providers {
        let clean = normalize_custom_provider_config(item)?;
        if !seen_ids.insert(clean.id.clone()) {
            return Err(CoreError::InvalidModel {
                reason: format!("duplicate custom provider id '{}'", clean.id),
            });
        }
        normalized.push(clean);
    }
    Ok(normalized)
}
