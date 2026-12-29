use serde::{Deserialize, Serialize};

use super::custom::{
    validate_custom_model_id, validate_custom_provider_id, validate_custom_provider_name,
};
use super::{
    CoreError, DEFAULT_MAGPIE_BASE_URL, DEFAULT_OPENROUTER_BASE_URL, DEFAULT_TIMEOUT_SECS,
    DEFAULT_TOKENS_BD_BASE_URL,
};
use crate::validation::validate_upstream_url;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderAccountConfig {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub enabled_models: Vec<String>,
    pub timeout_secs: u64,
}

impl Default for ProviderAccountConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            base_url: String::new(),
            enabled_models: Vec::new(),
            timeout_secs: DEFAULT_TIMEOUT_SECS,
        }
    }
}

impl ProviderAccountConfig {
    pub fn magpie() -> Self {
        Self {
            base_url: DEFAULT_MAGPIE_BASE_URL.to_string(),
            ..Self::default()
        }
    }

    pub fn tokens_bd() -> Self {
        Self {
            base_url: DEFAULT_TOKENS_BD_BASE_URL.to_string(),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenRouterAccountConfig {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub enabled_models: Vec<String>,
    pub timeout_secs: u64,
    pub zdr_only: bool,
}

impl Default for OpenRouterAccountConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            base_url: DEFAULT_OPENROUTER_BASE_URL.to_string(),
            enabled_models: Vec::new(),
            timeout_secs: DEFAULT_TIMEOUT_SECS,
            zdr_only: false,
        }
    }
}

pub(super) fn validate_accounts<T>(
    accounts: &[T],
    get: impl Fn(&T) -> (&str, &str, &str, &[String], u64),
) -> Result<(), CoreError> {
    let mut ids = std::collections::HashSet::with_capacity(accounts.len());
    for account in accounts {
        let (id, name, base_url, models, timeout_secs) = get(account);
        validate_custom_provider_id(id)?;
        validate_custom_provider_name(name)?;
        validate_upstream_url(base_url)?;
        if timeout_secs == 0 {
            return Err(CoreError::InvalidTimeout);
        }
        for model in models {
            validate_custom_model_id(model)?;
        }
        if !ids.insert(id) {
            return Err(CoreError::InvalidModel {
                reason: format!("duplicate provider account id '{id}'"),
            });
        }
    }
    Ok(())
}
