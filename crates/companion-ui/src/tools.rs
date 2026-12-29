use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(feature = "sqlite")]
use companion_core::OllamaBalanceSnapshot;
#[cfg(feature = "sqlite")]
use companion_core::codex_quota::CodexQuotaStore;
#[cfg(feature = "sqlite")]
use companion_core::ollama_quota::OllamaQuotaStore;
#[cfg(feature = "sqlite")]
use companion_core::openrouter_quota::OpenRouterQuotaStore;
use companion_core::{
    ApiKey, AuthStore, CanonicalModelRef, Config, CoreError, CustomAuthStore, CustomCredentials,
    CustomProviderDialect, DEFAULT_OPENROUTER_BASE_URL, DEFAULT_TIMEOUT_SECS, GeminiCredentials,
    OllamaCredentials, OpenRouterCredentials, ProviderId, SecretString, SessionUsage, UsageRange,
    UsageSummary, WakeDetector, encode_routing_slug,
    redaction::{RedactedOpenRouterAccountConfig, RedactedProviderAccountConfig},
    validate_base_url, validate_custom_api_key, validate_custom_model_id,
    validate_custom_provider_id, validate_openrouter_api_key, validate_trimmed_ascii_field,
    validate_upstream_url,
};
use companion_providers::{
    CodexAuth, CodexProvider, CustomAnthropicProvider, CustomModelDiscoveryRequest,
    CustomOpenAiProvider, DEFAULT_LOCAL_OLLAMA_CATALOG_TTL, DEFAULT_LOCAL_OLLAMA_DISCOVERY_TIMEOUT,
    ForwardRequest, GeminiProvider, LocalOllamaCatalogCache, OllamaProvider, OpenRouterProvider,
    ProviderAdapter, discover_custom_models, probe_custom_provider_connection,
};
#[cfg(feature = "sqlite")]
use companion_providers::{CodexQuotaPublisher, OllamaQuotaError};

use crate::openrouter::resolve_default_openrouter_auth;
use crate::server::{CompanionUiServer, LoadedCodexAuth, LoadedConfigAndAuth};
use crate::types::{
    ApiKeyPatch, DiscoverCustomProviderModelsArgs, DiscoverCustomProviderModelsResult,
    GetOllamaLocalModelsArgs, GetOllamaLocalModelsResult, ModelInferenceTestArgs,
    ModelInferenceTestPayload, SaveSettingsArgs, SettingsSnapshot, SplitSettingsPatch,
    StartCodexLoginPayload, TestConnectionArgs, TestConnectionPayload, TestConnectionProvider,
};

enum ValidatedCustomKeyOp {
    Clear,
    Set(CustomCredentials),
}

type ValidatedCustomKeyOps = Vec<(String, Option<ValidatedCustomKeyOp>)>;
type AccountCredentialState<C> = (HashMap<String, C>, HashMap<String, Option<C>>);

fn validate_custom_account_ops(
    items: Option<Vec<(String, Option<ApiKeyPatch>)>>,
) -> Result<Option<ValidatedCustomKeyOps>, String> {
    items
        .map(|items| {
            items
                .into_iter()
                .map(|(id, patch)| {
                    let op = match patch {
                        Some(ApiKeyPatch::Clear) => Some(ValidatedCustomKeyOp::Clear),
                        Some(ApiKeyPatch::Set(raw)) => Some(ValidatedCustomKeyOp::Set(
                            CustomCredentials::parse(&raw).map_err(|e| e.to_string())?,
                        )),
                        None => None,
                    };
                    Ok((id, op))
                })
                .collect::<Result<Vec<_>, String>>()
        })
        .transpose()
}

pub(crate) const MAX_TEST_CONNECTION_TIMEOUT_SECS: u64 = 15;
#[cfg(feature = "sqlite")]
pub const DEFAULT_OLLAMA_BALANCE_TTL_MS: u64 = 120_000;
#[cfg(feature = "sqlite")]
const MAX_OLLAMA_RETRY_AFTER_MS: u64 = 86_400_000;

fn inference_account_missing() -> ModelInferenceTestPayload {
    ModelInferenceTestPayload {
        ok: false,
        latency_ms: None,
        message: "Provider account was not found".to_string(),
    }
}

fn attach_account_redaction(
    cfg: &Config,
    auth_store: &dyn AuthStore,
    snapshot: &mut SettingsSnapshot,
) {
    snapshot.config.providers.magpie_accounts = cfg
        .providers
        .magpie_accounts
        .iter()
        .map(|account| {
            let hint = auth_store
                .load_magpie_account(&account.id)
                .ok()
                .flatten()
                .and_then(|creds| creds.api_key_hint());
            RedactedProviderAccountConfig {
                id: account.id.clone(),
                name: account.name.clone(),
                base_url: account.base_url.clone(),
                enabled_models: account.enabled_models.clone(),
                timeout_secs: account.timeout_secs,
                api_key_configured: hint.is_some(),
                api_key_hint: hint,
            }
        })
        .collect();
    snapshot.config.providers.openrouter_accounts = cfg
        .providers
        .openrouter_accounts
        .iter()
        .map(|account| {
            let hint = auth_store
                .load_openrouter_account(&account.id)
                .ok()
                .flatten()
                .and_then(|creds| creds.api_key_hint());
            RedactedOpenRouterAccountConfig {
                id: account.id.clone(),
                name: account.name.clone(),
                base_url: account.base_url.clone(),
                enabled_models: account.enabled_models.clone(),
                timeout_secs: account.timeout_secs,
                zdr_only: account.zdr_only,
                api_key_configured: hint.is_some(),
                api_key_hint: hint,
            }
        })
        .collect();
    snapshot.config.providers.tokens_bd_accounts = cfg
        .providers
        .tokens_bd_accounts
        .iter()
        .map(|account| {
            let hint = auth_store
                .load_tokens_bd_account(&account.id)
                .ok()
                .flatten()
                .and_then(|creds| creds.api_key_hint());
            RedactedProviderAccountConfig {
                id: account.id.clone(),
                name: account.name.clone(),
                base_url: account.base_url.clone(),
                enabled_models: account.enabled_models.clone(),
                timeout_secs: account.timeout_secs,
                api_key_configured: hint.is_some(),
                api_key_hint: hint,
            }
        })
        .collect();
}

pub(crate) fn current_epoch_ms() -> u64 {
    u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(u64::MAX)
}

fn restore_gemini_creds(auth_store: &dyn AuthStore, prev: Option<Option<GeminiCredentials>>) {
    if let Some(prev_creds) = prev {
        match prev_creds {
            Some(creds) => {
                let _ = auth_store.save_gemini(&creds);
            }
            None => {
                let _ = auth_store.clear_gemini();
            }
        }
    }
}

fn restore_ollama_creds(auth_store: &dyn AuthStore, prev: Option<Option<OllamaCredentials>>) {
    if let Some(prev_creds) = prev {
        match prev_creds {
            Some(creds) => {
                let _ = auth_store.save_ollama(&creds);
            }
            None => {
                let _ = auth_store.clear_ollama();
            }
        }
    }
}

fn restore_openrouter_creds(
    auth_store: &dyn AuthStore,
    prev: Option<Option<OpenRouterCredentials>>,
) {
    if let Some(prev_creds) = prev {
        match prev_creds {
            Some(creds) => {
                let _ = auth_store.save_openrouter(&creds);
            }
            None => {
                let _ = auth_store.clear_openrouter();
            }
        }
    }
}

enum AccountKeyOperation<C> {
    Clear,
    Set(C),
}

fn restore_account_credentials<C: Clone>(
    ids: &[String],
    previous: &HashMap<String, Option<C>>,
    mut save: impl FnMut(&str, &C) -> Result<(), CoreError>,
    mut clear: impl FnMut(&str) -> Result<(), CoreError>,
) {
    for id in ids {
        match previous.get(id).and_then(Option::as_ref) {
            Some(creds) => {
                let _ = save(id, creds);
            }
            None => {
                let _ = clear(id);
            }
        }
    }
}

fn apply_account_key_operations<C: Clone>(
    old_ids: &[String],
    active_ids: &[String],
    operations: &[(String, Option<AccountKeyOperation<C>>)],
    mut load: impl FnMut(&str) -> Result<Option<C>, CoreError>,
    mut save: impl FnMut(&str, &C) -> Result<(), CoreError>,
    mut clear: impl FnMut(&str) -> Result<(), CoreError>,
) -> Result<AccountCredentialState<C>, CoreError> {
    let mut all_ids = HashSet::new();
    all_ids.extend(old_ids.iter().cloned());
    all_ids.extend(active_ids.iter().cloned());
    let mut previous = HashMap::with_capacity(all_ids.len());
    for id in &all_ids {
        previous.insert(id.clone(), load(id)?);
    }
    let mut completed = Vec::new();
    for id in &all_ids {
        let result = if !active_ids.contains(id) {
            clear(id)
        } else {
            match operations
                .iter()
                .find(|(op_id, _)| op_id == id)
                .and_then(|(_, op)| op.as_ref())
            {
                Some(AccountKeyOperation::Clear) => clear(id),
                Some(AccountKeyOperation::Set(creds)) => save(id, creds),
                None => Ok(()),
            }
        };
        if let Err(err) = result {
            restore_account_credentials(&completed, &previous, &mut save, &mut clear);
            return Err(err);
        }
        if !active_ids.contains(id)
            || operations
                .iter()
                .any(|(op_id, op)| op_id == id && op.is_some())
        {
            completed.push(id.clone());
        }
    }
    let current = active_ids
        .iter()
        .filter_map(|id| load(id).ok().flatten().map(|creds| (id.clone(), creds)))
        .collect();
    Ok((current, previous))
}

#[cfg(feature = "sqlite")]
fn persist_ollama_balance_outcome(
    config_path: &std::path::Path,
    auth_store: &dyn AuthStore,
    tested_key: &str,
    tested_base_url: &str,
    observed_at_ms: u64,
    result: &Result<OllamaBalanceSnapshot, OllamaQuotaError>,
) -> Result<(), CoreError> {
    let current_cfg = Config::load_or_default(config_path)?;
    let Some(current_creds) = auth_store.load_ollama()? else {
        return Ok(());
    };
    if current_creds.api_key.expose() != tested_key
        || current_cfg.providers.ollama.base_url != tested_base_url
        || current_creds.validate().is_err()
    {
        return Ok(());
    }
    let usage_dir = current_cfg.effective_usage_dir()?;
    let store = OllamaQuotaStore::new(usage_dir)?;
    match result {
        Ok(snapshot) => {
            let next_allowed = observed_at_ms.saturating_add(DEFAULT_OLLAMA_BALANCE_TTL_MS);
            store.record_success(snapshot, observed_at_ms, next_allowed)
        }
        Err(OllamaQuotaError::RateLimited {
            retry_after_ms,
            message,
        }) => {
            let cooldown_ms = retry_after_ms
                .unwrap_or(DEFAULT_OLLAMA_BALANCE_TTL_MS)
                .clamp(DEFAULT_OLLAMA_BALANCE_TTL_MS, MAX_OLLAMA_RETRY_AFTER_MS);
            let next_allowed = observed_at_ms.saturating_add(cooldown_ms);
            store.record_error_cooldown(observed_at_ms, next_allowed, message)
        }
        Err(err) => {
            let next_allowed = observed_at_ms.saturating_add(DEFAULT_OLLAMA_BALANCE_TTL_MS);
            store.record_error_cooldown(observed_at_ms, next_allowed, &err.to_string())
        }
    }
}

impl CompanionUiServer {
    pub async fn get_settings_snapshot(
        &self,
        conversation_id: Option<&str>,
    ) -> Result<SettingsSnapshot, String> {
        let loaded = self.load_config_and_auth_blocking().await?;
        let mut snapshot = self
            .build_snapshot_with_all_auth_and_session(
                &loaded.cfg,
                loaded.gemini_creds.as_ref(),
                Some(&loaded.codex_auth),
                loaded.ollama_creds.as_ref(),
                loaded.openrouter_creds.as_ref(),
                &loaded.custom_creds,
                None,
                conversation_id,
            )
            .await;
        attach_account_redaction(&loaded.cfg, self.auth_store.as_ref(), &mut snapshot);
        Ok(snapshot)
    }

    pub async fn save_settings_snapshot(
        &self,
        args: SaveSettingsArgs,
        conversation_id: Option<&str>,
    ) -> Result<SettingsSnapshot, String> {
        enum ValidatedGeminiKeyOp {
            Clear,
            Set(GeminiCredentials),
        }
        enum ValidatedOllamaKeyOp {
            Clear,
            Set(OllamaCredentials),
        }
        enum ValidatedOpenRouterKeyOp {
            Clear,
            Set(OpenRouterCredentials),
        }
        enum ValidatedOpenRouterAccountKeyOp {
            Clear,
            Set(OpenRouterCredentials),
        }

        let SplitSettingsPatch {
            config_patch,
            gemini_api_key,
            ollama_api_key,
            openrouter_api_key,
            custom_api_keys,
            magpie_api_keys,
            openrouter_account_api_keys,
            tokens_bd_api_keys,
            has_config_changes,
        } = args.into_config_and_auth_patches()?;

        let gemini_key_op = match gemini_api_key {
            Some(ApiKeyPatch::Clear) => Some(ValidatedGeminiKeyOp::Clear),
            Some(ApiKeyPatch::Set(raw)) => Some(ValidatedGeminiKeyOp::Set(GeminiCredentials::new(
                ApiKey::parse_strict(&raw).map_err(|err| err.to_string())?,
            ))),
            None => None,
        };
        let ollama_key_op = match ollama_api_key {
            Some(ApiKeyPatch::Clear) => Some(ValidatedOllamaKeyOp::Clear),
            Some(ApiKeyPatch::Set(raw)) => Some(ValidatedOllamaKeyOp::Set(
                OllamaCredentials::parse(&raw).map_err(|err| err.to_string())?,
            )),
            None => None,
        };
        let openrouter_key_op = match openrouter_api_key {
            Some(ApiKeyPatch::Clear) => Some(ValidatedOpenRouterKeyOp::Clear),
            Some(ApiKeyPatch::Set(raw)) => {
                let clean = validate_openrouter_api_key(&raw).map_err(|err| err.to_string())?;
                Some(ValidatedOpenRouterKeyOp::Set(OpenRouterCredentials::new(
                    SecretString::new(clean),
                )))
            }
            None => None,
        };

        let magpie_key_ops = validate_custom_account_ops(magpie_api_keys)?;
        let tokens_bd_key_ops = validate_custom_account_ops(tokens_bd_api_keys)?;
        let openrouter_account_key_ops = openrouter_account_api_keys
            .map(|items| {
                items
                    .into_iter()
                    .map(|(id, patch)| {
                        let op = match patch {
                            Some(ApiKeyPatch::Clear) => {
                                Some(ValidatedOpenRouterAccountKeyOp::Clear)
                            }
                            Some(ApiKeyPatch::Set(raw)) => {
                                Some(ValidatedOpenRouterAccountKeyOp::Set(
                                    OpenRouterCredentials::parse(&raw)
                                        .map_err(|e| e.to_string())?,
                                ))
                            }
                            None => None,
                        };
                        Ok((id, op))
                    })
                    .collect::<Result<Vec<_>, String>>()
            })
            .transpose()?;

        let custom_key_ops: Option<Vec<(String, Option<ValidatedCustomKeyOp>)>> =
            match custom_api_keys {
                Some(items) => {
                    let mut ops = Vec::with_capacity(items.len());
                    for (id, patch) in items {
                        let op = match patch {
                            Some(ApiKeyPatch::Clear) => Some(ValidatedCustomKeyOp::Clear),
                            Some(ApiKeyPatch::Set(raw)) => Some(ValidatedCustomKeyOp::Set(
                                CustomCredentials::parse(&raw).map_err(|err| err.to_string())?,
                            )),
                            None => None,
                        };
                        ops.push((id, op));
                    }
                    Some(ops)
                }
                None => None,
            };

        let write_guard = self.config_write_lock.lock().await;
        let config_path = self.config_path.clone();
        let auth_store = Arc::clone(&self.auth_store);
        let save_outcome =
            tokio::task::spawn_blocking(move || -> Result<(LoadedConfigAndAuth, bool), String> {
                let (mut cfg, migrated) = Config::load_or_default_with_migrated(&config_path)
                    .map_err(|err| err.to_string())?;
                let prev_ollama_base_url = cfg.providers.ollama.base_url.clone();
                let prev_openrouter_default_base_url = cfg
                    .providers
                    .openrouter_accounts
                    .iter()
                    .find(|account| account.id == "openrouter")
                    .map(|account| account.base_url.clone())
                    .unwrap_or_else(|| cfg.providers.openrouter.base_url.clone());
                let old_magpie_ids: Vec<String> = cfg
                    .providers
                    .magpie_accounts
                    .iter()
                    .map(|a| a.id.clone())
                    .collect();
                let old_openrouter_account_ids: Vec<String> = cfg
                    .providers
                    .openrouter_accounts
                    .iter()
                    .map(|a| a.id.clone())
                    .collect();
                let old_tokens_bd_ids: Vec<String> = cfg
                    .providers
                    .tokens_bd_accounts
                    .iter()
                    .map(|a| a.id.clone())
                    .collect();
                cfg.apply_patch(config_patch)
                    .map_err(|err| err.to_string())?;
                let ollama_base_url_changed = cfg.providers.ollama.base_url != prev_ollama_base_url;
                let has_default_openrouter_account = cfg
                    .providers
                    .openrouter_accounts
                    .iter()
                    .any(|account| account.id == "openrouter");
                let new_openrouter_default_base_url = cfg
                    .providers
                    .openrouter_accounts
                    .iter()
                    .find(|account| account.id == "openrouter")
                    .map(|account| account.base_url.clone())
                    .unwrap_or_else(|| cfg.providers.openrouter.base_url.clone());
                let openrouter_base_url_changed =
                    new_openrouter_default_base_url != prev_openrouter_default_base_url;

                // Validate untouched auth files upfront before mutating disk so corrupt/symlinked
                // auth files fail closed atomically without partial mutations across providers.
                let codex_auth =
                    LoadedCodexAuth::load(auth_store.as_ref()).map_err(|err| err.to_string())?;
                let existing_gemini = if gemini_key_op.is_none() {
                    Some(auth_store.load_gemini().map_err(|err| err.to_string())?)
                } else {
                    None
                };
                let existing_ollama = if ollama_key_op.is_none() {
                    Some(auth_store.load_ollama().map_err(|err| err.to_string())?)
                } else {
                    None
                };
                let existing_openrouter = if openrouter_key_op.is_none() {
                    Some(
                        resolve_default_openrouter_auth(&cfg, auth_store.as_ref())
                            .map_err(|err| err.to_string())?
                            .0,
                    )
                } else {
                    None
                };

                let prev_gemini_for_rollback: Option<Option<GeminiCredentials>> = if gemini_key_op
                    .is_some()
                    && (ollama_key_op.is_some()
                        || openrouter_key_op.is_some()
                        || has_config_changes
                        || migrated)
                {
                    auth_store.load_gemini().ok()
                } else {
                    None
                };
                let prev_ollama_loaded: Option<Option<OllamaCredentials>> =
                    if ollama_key_op.is_some() {
                        auth_store.load_ollama().ok()
                    } else {
                        None
                    };
                let prev_openrouter_loaded: Option<Option<OpenRouterCredentials>> =
                    if openrouter_key_op.is_some() {
                        auth_store.load_openrouter().ok()
                    } else {
                        None
                    };
                let prev_default_openrouter_creds =
                    resolve_default_openrouter_auth(&cfg, auth_store.as_ref())
                        .ok()
                        .and_then(|(creds, _)| creds);
                let ollama_key_changed = match (&ollama_key_op, &prev_ollama_loaded) {
                    (Some(ValidatedOllamaKeyOp::Clear), _) => true,
                    (Some(ValidatedOllamaKeyOp::Set(new_creds)), Some(Some(old_creds))) => {
                        old_creds.api_key.expose() != new_creds.api_key.expose()
                    }
                    (Some(ValidatedOllamaKeyOp::Set(_)), _) => true,
                    (None, _) => false,
                };
                let default_openrouter_account_op_changed = openrouter_account_key_ops
                    .as_ref()
                    .and_then(|ops| ops.iter().find(|(id, _)| id == "openrouter"))
                    .is_some_and(|(_, op)| match (op, &prev_default_openrouter_creds) {
                        (Some(ValidatedOpenRouterAccountKeyOp::Clear), _) => true,
                        (
                            Some(ValidatedOpenRouterAccountKeyOp::Set(new_creds)),
                            Some(old_creds),
                        ) => old_creds.api_key.expose() != new_creds.api_key.expose(),
                        (Some(ValidatedOpenRouterAccountKeyOp::Set(_)), None) => true,
                        (None, _) => false,
                    });
                let openrouter_key_changed =
                    match (&openrouter_key_op, &prev_default_openrouter_creds) {
                        (Some(ValidatedOpenRouterKeyOp::Clear), _) => true,
                        (Some(ValidatedOpenRouterKeyOp::Set(new_creds)), Some(old_creds)) => {
                            old_creds.api_key.expose() != new_creds.api_key.expose()
                        }
                        (Some(ValidatedOpenRouterKeyOp::Set(_)), None) => true,
                        (None, _) => default_openrouter_account_op_changed,
                    };

                let gemini_creds = match gemini_key_op {
                    Some(ValidatedGeminiKeyOp::Set(creds)) => {
                        auth_store
                            .save_gemini(&creds)
                            .map_err(|err| err.to_string())?;
                        Some(creds)
                    }
                    Some(ValidatedGeminiKeyOp::Clear) => {
                        auth_store.clear_gemini().map_err(|err| err.to_string())?;
                        None
                    }
                    None => existing_gemini.flatten(),
                };

                let ollama_creds = match ollama_key_op {
                    Some(ValidatedOllamaKeyOp::Set(creds)) => {
                        if let Err(err) = auth_store.save_ollama(&creds) {
                            restore_gemini_creds(auth_store.as_ref(), prev_gemini_for_rollback);
                            return Err(err.to_string());
                        }
                        Some(creds)
                    }
                    Some(ValidatedOllamaKeyOp::Clear) => {
                        if let Err(err) = auth_store.clear_ollama() {
                            restore_gemini_creds(auth_store.as_ref(), prev_gemini_for_rollback);
                            return Err(err.to_string());
                        }
                        None
                    }
                    None => existing_ollama.flatten(),
                };

                let default_openrouter_cleared_by_account_op = openrouter_account_key_ops
                    .as_ref()
                    .and_then(|ops| ops.iter().find(|(id, _)| id == "openrouter"))
                    .is_some_and(|(_, op)| {
                        matches!(op, Some(ValidatedOpenRouterAccountKeyOp::Clear))
                    });
                let legacy_openrouter_mirror_op = match &openrouter_key_op {
                    Some(ValidatedOpenRouterKeyOp::Clear) => Some(AccountKeyOperation::Clear),
                    Some(ValidatedOpenRouterKeyOp::Set(creds)) => {
                        Some(AccountKeyOperation::Set(creds.clone()))
                    }
                    None => None,
                };

                let openrouter_creds = match openrouter_key_op {
                    Some(ValidatedOpenRouterKeyOp::Set(creds)) => {
                        if let Err(err) = auth_store.save_openrouter(&creds) {
                            restore_gemini_creds(auth_store.as_ref(), prev_gemini_for_rollback);
                            restore_ollama_creds(auth_store.as_ref(), prev_ollama_loaded);
                            return Err(err.to_string());
                        }
                        Some(creds)
                    }
                    Some(ValidatedOpenRouterKeyOp::Clear) => {
                        if let Err(err) = auth_store.clear_openrouter() {
                            restore_gemini_creds(auth_store.as_ref(), prev_gemini_for_rollback);
                            restore_ollama_creds(auth_store.as_ref(), prev_ollama_loaded);
                            return Err(err.to_string());
                        }
                        None
                    }
                    None => existing_openrouter.flatten(),
                };

                let magpie_ops: Vec<_> = magpie_key_ops
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(id, op)| {
                        (
                            id,
                            op.map(|op| match op {
                                ValidatedCustomKeyOp::Clear => AccountKeyOperation::Clear,
                                ValidatedCustomKeyOp::Set(creds) => AccountKeyOperation::Set(creds),
                            }),
                        )
                    })
                    .collect();
                let mut openrouter_account_ops: Vec<_> = openrouter_account_key_ops
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(id, op)| {
                        (
                            id,
                            op.map(|op| match op {
                                ValidatedOpenRouterAccountKeyOp::Clear => {
                                    AccountKeyOperation::Clear
                                }
                                ValidatedOpenRouterAccountKeyOp::Set(creds) => {
                                    AccountKeyOperation::Set(creds)
                                }
                            }),
                        )
                    })
                    .collect();
                if has_default_openrouter_account
                    && let Some(mirror_op) = legacy_openrouter_mirror_op
                    && !openrouter_account_ops
                        .iter()
                        .any(|(id, op)| id == "openrouter" && op.is_some())
                {
                    if let Some((_, existing_slot)) = openrouter_account_ops
                        .iter_mut()
                        .find(|(id, _)| id == "openrouter")
                    {
                        *existing_slot = Some(mirror_op);
                    } else {
                        openrouter_account_ops.push(("openrouter".to_string(), Some(mirror_op)));
                    }
                }
                let tokens_bd_ops: Vec<_> = tokens_bd_key_ops
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(id, op)| {
                        (
                            id,
                            op.map(|op| match op {
                                ValidatedCustomKeyOp::Clear => AccountKeyOperation::Clear,
                                ValidatedCustomKeyOp::Set(creds) => AccountKeyOperation::Set(creds),
                            }),
                        )
                    })
                    .collect();
                let magpie_ids: Vec<String> = cfg
                    .providers
                    .magpie_accounts
                    .iter()
                    .map(|a| a.id.clone())
                    .collect();
                let openrouter_account_ids: Vec<String> = cfg
                    .providers
                    .openrouter_accounts
                    .iter()
                    .map(|a| a.id.clone())
                    .collect();
                let tokens_bd_ids: Vec<String> = cfg
                    .providers
                    .tokens_bd_accounts
                    .iter()
                    .map(|a| a.id.clone())
                    .collect();

                let (_magpie_creds, magpie_previous) = apply_account_key_operations(
                    &old_magpie_ids,
                    &magpie_ids,
                    &magpie_ops,
                    |id| auth_store.load_magpie_account(id),
                    |id, creds| auth_store.save_magpie_account(id, creds),
                    |id| auth_store.clear_magpie_account(id),
                )
                .map_err(|err| err.to_string())?;
                let (_openrouter_account_creds, openrouter_account_previous) =
                    match apply_account_key_operations(
                        &old_openrouter_account_ids,
                        &openrouter_account_ids,
                        &openrouter_account_ops,
                        |id| auth_store.load_openrouter_account(id),
                        |id, creds| auth_store.save_openrouter_account(id, creds),
                        |id| auth_store.clear_openrouter_account(id),
                    ) {
                        Ok(result) => result,
                        Err(err) => {
                            restore_account_credentials(
                                &magpie_previous.keys().cloned().collect::<Vec<_>>(),
                                &magpie_previous,
                                |id, creds| auth_store.save_magpie_account(id, creds),
                                |id| auth_store.clear_magpie_account(id),
                            );
                            return Err(err.to_string());
                        }
                    };
                let (_tokens_bd_creds, tokens_bd_previous) = match apply_account_key_operations(
                    &old_tokens_bd_ids,
                    &tokens_bd_ids,
                    &tokens_bd_ops,
                    |id| auth_store.load_tokens_bd_account(id),
                    |id, creds| auth_store.save_tokens_bd_account(id, creds),
                    |id| auth_store.clear_tokens_bd_account(id),
                ) {
                    Ok(result) => result,
                    Err(err) => {
                        restore_account_credentials(
                            &magpie_previous.keys().cloned().collect::<Vec<_>>(),
                            &magpie_previous,
                            |id, creds| auth_store.save_magpie_account(id, creds),
                            |id| auth_store.clear_magpie_account(id),
                        );
                        restore_account_credentials(
                            &openrouter_account_previous
                                .keys()
                                .cloned()
                                .collect::<Vec<_>>(),
                            &openrouter_account_previous,
                            |id, creds| auth_store.save_openrouter_account(id, creds),
                            |id| auth_store.clear_openrouter_account(id),
                        );
                        return Err(err.to_string());
                    }
                };

                if (has_config_changes || migrated)
                    && let Err(err) = cfg.save_secure(&config_path)
                {
                    restore_gemini_creds(auth_store.as_ref(), prev_gemini_for_rollback);
                    restore_ollama_creds(auth_store.as_ref(), prev_ollama_loaded);
                    restore_openrouter_creds(auth_store.as_ref(), prev_openrouter_loaded);
                    restore_account_credentials(
                        &magpie_previous.keys().cloned().collect::<Vec<_>>(),
                        &magpie_previous,
                        |id, creds| auth_store.save_magpie_account(id, creds),
                        |id| auth_store.clear_magpie_account(id),
                    );
                    restore_account_credentials(
                        &openrouter_account_previous
                            .keys()
                            .cloned()
                            .collect::<Vec<_>>(),
                        &openrouter_account_previous,
                        |id, creds| auth_store.save_openrouter_account(id, creds),
                        |id| auth_store.clear_openrouter_account(id),
                    );
                    restore_account_credentials(
                        &tokens_bd_previous.keys().cloned().collect::<Vec<_>>(),
                        &tokens_bd_previous,
                        |id, creds| auth_store.save_tokens_bd_account(id, creds),
                        |id| auth_store.clear_tokens_bd_account(id),
                    );
                    return Err(err.to_string());
                }

                if default_openrouter_cleared_by_account_op {
                    auth_store
                        .clear_openrouter()
                        .map_err(|err| err.to_string())?;
                }
                if has_default_openrouter_account {
                    auth_store
                        .migrate_legacy_openrouter_account()
                        .map_err(|err| err.to_string())?;
                }
                let openrouter_creds = if has_default_openrouter_account {
                    resolve_default_openrouter_auth(&cfg, auth_store.as_ref())
                        .map_err(|err| err.to_string())?
                        .0
                } else {
                    openrouter_creds
                };

                let custom_creds = if let Some(auth_dir) = auth_store.auth_dir() {
                    let custom_store = CustomAuthStore::new(auth_dir.to_path_buf())
                        .map_err(|err| err.to_string())?;
                    if let Some(ref ops) = custom_key_ops {
                        let active_ids: HashSet<String> =
                            cfg.providers.custom.iter().map(|c| c.id.clone()).collect();
                        for (id, op) in ops {
                            match op {
                                Some(ValidatedCustomKeyOp::Set(creds)) => {
                                    custom_store
                                        .save(id, creds)
                                        .map_err(|err| err.to_string())?;
                                }
                                Some(ValidatedCustomKeyOp::Clear) => {
                                    custom_store.clear(id).map_err(|err| err.to_string())?;
                                }
                                None => {}
                            }
                        }
                        for existing_id in custom_store.list_ids().map_err(|err| err.to_string())? {
                            if !active_ids.contains(&existing_id) {
                                custom_store
                                    .clear(&existing_id)
                                    .map_err(|err| err.to_string())?;
                            }
                        }
                    }
                    let ids: Vec<&str> =
                        cfg.providers.custom.iter().map(|c| c.id.as_str()).collect();
                    custom_store.load_all(&ids).map_err(|err| err.to_string())?
                } else {
                    HashMap::new()
                };

                #[cfg(feature = "sqlite")]
                if (ollama_key_changed || ollama_base_url_changed)
                    && let Ok(usage_dir) = cfg.effective_usage_dir()
                    && let Ok(store) = OllamaQuotaStore::new(usage_dir)
                    && let Err(err) = store.clear()
                {
                    tracing::debug!(
                        error = %err,
                        "failed to clear ollama-quota.db after settings change"
                    );
                }
                #[cfg(not(feature = "sqlite"))]
                let _ = (ollama_key_changed, ollama_base_url_changed);

                let openrouter_endpoint_changed =
                    openrouter_key_changed || openrouter_base_url_changed;
                #[cfg(feature = "sqlite")]
                if openrouter_endpoint_changed
                    && let Ok(usage_dir) = cfg.effective_usage_dir()
                    && let Ok(store) = OpenRouterQuotaStore::new(usage_dir)
                    && let Err(err) = store.clear_key_status()
                {
                    tracing::debug!(
                        error = %err,
                        "failed to clear openrouter-quota.db key status after settings change"
                    );
                }

                Ok((
                    LoadedConfigAndAuth {
                        cfg,
                        gemini_creds,
                        codex_auth,
                        ollama_creds,
                        openrouter_creds,
                        custom_creds,
                    },
                    openrouter_endpoint_changed,
                ))
            })
            .await
            .map_err(|err| format!("save_settings task failed: {err}"))?;
        drop(write_guard);

        let (loaded, openrouter_endpoint_changed) = save_outcome?;
        if openrouter_endpoint_changed {
            self.openrouter_key_error_streak.store(0, Ordering::Relaxed);
            *self
                .openrouter_catalog
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = None;
        }
        let mut snapshot = self
            .build_snapshot_with_all_auth_and_session(
                &loaded.cfg,
                loaded.gemini_creds.as_ref(),
                Some(&loaded.codex_auth),
                loaded.ollama_creds.as_ref(),
                loaded.openrouter_creds.as_ref(),
                &loaded.custom_creds,
                None,
                conversation_id,
            )
            .await;
        attach_account_redaction(&loaded.cfg, self.auth_store.as_ref(), &mut snapshot);
        Ok(snapshot)
    }

    /// Sends one minimal request to a configured model. Prompt and response stay in flight only.
    pub async fn test_model_inference(
        &self,
        args: ModelInferenceTestArgs,
    ) -> Result<ModelInferenceTestPayload, String> {
        let loaded = self.load_config_and_auth_blocking().await?;
        validate_custom_provider_id(&args.account_id)
            .map_err(|_| "Invalid provider account".to_string())?;
        validate_custom_model_id(&args.model).map_err(|_| "Invalid model ID".to_string())?;
        let draft_base_url = match args.base_url.as_deref().map(str::trim) {
            Some("") | None => None,
            Some(url) => {
                validate_base_url(url).map_err(|err| err.to_string())?;
                Some(url.to_string())
            }
        };
        let draft_key = match args.api_key.as_deref().map(str::trim) {
            Some("") | None => None,
            Some(raw) => {
                let clean = validate_custom_api_key(raw).map_err(|err| err.to_string())?;
                Some(SecretString::new(clean))
            }
        };
        let (config, key, dialect) = match args.provider {
            TestConnectionProvider::Custom => {
                let stored = loaded
                    .cfg
                    .providers
                    .custom
                    .iter()
                    .find(|item| item.id == args.account_id);
                let mut config = match stored {
                    Some(config) => config.clone(),
                    None => {
                        let Some(base_url) = draft_base_url.clone() else {
                            return Ok(inference_account_missing());
                        };
                        companion_core::CustomProviderConfig {
                            id: args.account_id.clone(),
                            name: args.account_id.clone(),
                            dialect: args.dialect.unwrap_or(CustomProviderDialect::OpenAi),
                            base_url,
                            enabled_models: vec![args.model.clone()],
                            timeout_secs: DEFAULT_TIMEOUT_SECS,
                        }
                    }
                };
                if let Some(base_url) = draft_base_url {
                    config.base_url = base_url;
                }
                if let Some(dialect) = args.dialect {
                    config.dialect = dialect;
                }
                let key = draft_key.or_else(|| {
                    loaded
                        .custom_creds
                        .get(&args.account_id)
                        .map(|creds| creds.api_key.clone())
                });
                let dialect = config.dialect;
                (config, key, dialect)
            }
            TestConnectionProvider::Magpie => {
                let account = loaded
                    .cfg
                    .providers
                    .magpie_accounts
                    .iter()
                    .find(|item| item.id == args.account_id);
                if account.is_none() && draft_base_url.is_none() && draft_key.is_none() {
                    return Ok(inference_account_missing());
                }
                let stored_key = if draft_key.is_none() {
                    self.auth_store
                        .load_magpie_account(&args.account_id)
                        .map_err(|_| "Provider credentials could not be loaded".to_string())?
                        .map(|creds| creds.api_key)
                } else {
                    None
                };
                let base_url = draft_base_url
                    .or_else(|| account.map(|a| a.base_url.clone()))
                    .unwrap_or_else(|| companion_core::config::DEFAULT_MAGPIE_BASE_URL.to_string());
                (
                    companion_core::CustomProviderConfig {
                        id: args.account_id.clone(),
                        name: account
                            .map(|a| a.name.clone())
                            .unwrap_or_else(|| args.account_id.clone()),
                        dialect: CustomProviderDialect::OpenAi,
                        base_url,
                        enabled_models: account
                            .map(|a| a.enabled_models.clone())
                            .unwrap_or_else(|| vec![args.model.clone()]),
                        timeout_secs: account
                            .map(|a| a.timeout_secs)
                            .unwrap_or(DEFAULT_TIMEOUT_SECS),
                    },
                    draft_key.or(stored_key),
                    CustomProviderDialect::OpenAi,
                )
            }
            TestConnectionProvider::TokensBd => {
                let account = loaded
                    .cfg
                    .providers
                    .tokens_bd_accounts
                    .iter()
                    .find(|item| item.id == args.account_id);
                if account.is_none() && draft_base_url.is_none() && draft_key.is_none() {
                    return Ok(inference_account_missing());
                }
                let stored_key = if draft_key.is_none() {
                    self.auth_store
                        .load_tokens_bd_account(&args.account_id)
                        .map_err(|_| "Provider credentials could not be loaded".to_string())?
                        .map(|creds| creds.api_key)
                } else {
                    None
                };
                let base_url = draft_base_url
                    .or_else(|| account.map(|a| a.base_url.clone()))
                    .unwrap_or_else(|| {
                        companion_core::config::DEFAULT_TOKENS_BD_BASE_URL.to_string()
                    });
                (
                    companion_core::CustomProviderConfig {
                        id: args.account_id.clone(),
                        name: account
                            .map(|a| a.name.clone())
                            .unwrap_or_else(|| args.account_id.clone()),
                        dialect: CustomProviderDialect::OpenAi,
                        base_url,
                        enabled_models: account
                            .map(|a| a.enabled_models.clone())
                            .unwrap_or_else(|| vec![args.model.clone()]),
                        timeout_secs: account
                            .map(|a| a.timeout_secs)
                            .unwrap_or(DEFAULT_TIMEOUT_SECS),
                    },
                    draft_key.or(stored_key),
                    CustomProviderDialect::OpenAi,
                )
            }
            TestConnectionProvider::OpenRouter => {
                let account = loaded
                    .cfg
                    .providers
                    .openrouter_accounts
                    .iter()
                    .find(|item| item.id == args.account_id);
                let legacy_fallback = account.is_none() && args.account_id == "openrouter";
                if account.is_none()
                    && !legacy_fallback
                    && draft_base_url.is_none()
                    && draft_key.is_none()
                {
                    return Ok(inference_account_missing());
                }
                let stored_key = if draft_key.is_none() {
                    let per_account = self
                        .auth_store
                        .load_openrouter_account(&args.account_id)
                        .map_err(|_| "Provider credentials could not be loaded".to_string())?
                        .map(|creds| creds.api_key);
                    per_account.or_else(|| {
                        if legacy_fallback {
                            loaded.openrouter_creds.map(|creds| creds.api_key)
                        } else {
                            None
                        }
                    })
                } else {
                    None
                };
                let base_url = draft_base_url
                    .or_else(|| account.map(|a| a.base_url.clone()))
                    .unwrap_or_else(|| {
                        if legacy_fallback {
                            loaded.cfg.providers.openrouter.base_url.clone()
                        } else {
                            DEFAULT_OPENROUTER_BASE_URL.to_string()
                        }
                    });
                (
                    companion_core::CustomProviderConfig {
                        id: args.account_id.clone(),
                        name: account
                            .map(|a| a.name.clone())
                            .unwrap_or_else(|| args.account_id.clone()),
                        dialect: CustomProviderDialect::OpenAi,
                        base_url,
                        enabled_models: account
                            .map(|a| a.enabled_models.clone())
                            .unwrap_or_else(|| vec![args.model.clone()]),
                        timeout_secs: account
                            .map(|a| a.timeout_secs)
                            .unwrap_or(loaded.cfg.providers.openrouter.timeout_secs),
                    },
                    draft_key.or(stored_key),
                    CustomProviderDialect::OpenAi,
                )
            }
            _ => {
                return Ok(ModelInferenceTestPayload {
                    ok: false,
                    latency_ms: None,
                    message: "Model inference check is not available for this provider yet"
                        .to_string(),
                });
            }
        };
        let mut bounded_config = config.clone();
        bounded_config.timeout_secs = bounded_config
            .timeout_secs
            .clamp(1, MAX_TEST_CONNECTION_TIMEOUT_SECS);
        let provider: Box<dyn ProviderAdapter> = match dialect {
            CustomProviderDialect::OpenAi => Box::new(
                CustomOpenAiProvider::from_config(
                    &bounded_config,
                    key,
                    Arc::new(WakeDetector::default()),
                )
                .map_err(|_| "Provider request could not be prepared".to_string())?,
            ),
            CustomProviderDialect::Anthropic => Box::new(
                CustomAnthropicProvider::from_config(
                    &bounded_config,
                    key,
                    Arc::new(WakeDetector::default()),
                )
                .map_err(|_| "Provider request could not be prepared".to_string())?,
            ),
        };
        let model = encode_routing_slug(
            &CanonicalModelRef {
                provider: ProviderId::Custom,
                upstream_model: format!("{}/{}", config.id, args.model),
                account_id: Some(config.id.clone()),
            },
            None,
        );
        let body = serde_json::to_vec(&serde_json::json!({
            "contents": [{ "role": "user", "parts": [{ "text": "Reply with OK." }] }],
            "generationConfig": { "maxOutputTokens": 1 }
        }))
        .map_err(|_| "Provider request could not be prepared".to_string())?;
        let started = std::time::Instant::now();
        let response = provider
            .forward_gemini(ForwardRequest {
                path_and_query: format!("/v1beta/models/{model}:generateContent"),
                body: body.into(),
                content_type: Some("application/json".to_string()),
                api_key_override: None,
                conversation_id: None,
            })
            .await;
        let response =
            match response {
                Ok(response) if (200..300).contains(&response.status) => response,
                _ => return Ok(ModelInferenceTestPayload {
                    ok: false,
                    latency_ms: None,
                    message:
                        "Model inference request failed; check the provider settings and model ID"
                            .to_string(),
                }),
            };
        use futures_util::StreamExt;
        let mut stream = response.stream;
        while let Some(chunk) = stream.next().await {
            if chunk.is_err() {
                return Ok(ModelInferenceTestPayload {
                    ok: false,
                    latency_ms: None,
                    message: "Model inference response failed".to_string(),
                });
            }
        }
        Ok(ModelInferenceTestPayload {
            ok: true,
            latency_ms: Some(u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)),
            message: "Model responded successfully".to_string(),
        })
    }

    /// Discovers custom provider model IDs from the current unsaved form values.
    /// The API key is used only for this request and is never persisted or returned.
    pub async fn discover_custom_provider_models(
        &self,
        args: DiscoverCustomProviderModelsArgs,
    ) -> Result<DiscoverCustomProviderModelsResult, String> {
        let result = discover_custom_models(CustomModelDiscoveryRequest {
            dialect: args.dialect,
            base_url: args.base_url,
            api_key: args.api_key,
        })
        .await?;
        Ok(DiscoverCustomProviderModelsResult {
            models: result.models,
        })
    }

    pub async fn test_connection_payload(
        &self,
        provider: TestConnectionProvider,
    ) -> Result<TestConnectionPayload, String> {
        self.test_connection_with_args(TestConnectionArgs {
            provider,
            ..Default::default()
        })
        .await
    }

    pub async fn test_connection_with_args(
        &self,
        args: TestConnectionArgs,
    ) -> Result<TestConnectionPayload, String> {
        let LoadedConfigAndAuth {
            cfg,
            gemini_creds,
            codex_auth: _codex_creds,
            ollama_creds,
            openrouter_creds,
            custom_creds,
        } = self.load_config_and_auth_blocking().await?;
        let provider = args.provider;

        match provider {
            TestConnectionProvider::Gemini => {
                let timeout = self
                    .options
                    .test_connection_timeout_override
                    .unwrap_or_else(|| {
                        Duration::from_secs(
                            cfg.providers
                                .gemini
                                .timeout_secs
                                .clamp(1, MAX_TEST_CONNECTION_TIMEOUT_SECS),
                        )
                    });

                let provider = match GeminiProvider::from_config_with_timeout(
                    &cfg.providers.gemini,
                    gemini_creds.as_ref().map(|c| &c.api_key),
                    timeout,
                ) {
                    Ok(provider) => provider.with_env_fallback(self.options.env_api_key_fallback),
                    Err(err) => {
                        return Ok(TestConnectionPayload {
                            ok: false,
                            message: err.to_string(),
                        });
                    }
                };

                let payload = match provider.health_check().await {
                    Ok(()) => TestConnectionPayload {
                        ok: true,
                        message: "Connected \u{00b7} Google AI Studio".to_string(),
                    },
                    Err(err) => TestConnectionPayload {
                        ok: false,
                        message: err.to_string(),
                    },
                };
                Ok(payload)
            }
            TestConnectionProvider::Codex => {
                let timeout = self
                    .options
                    .test_connection_timeout_override
                    .unwrap_or_else(|| {
                        Duration::from_secs(
                            cfg.providers
                                .codex
                                .timeout_secs
                                .clamp(1, MAX_TEST_CONNECTION_TIMEOUT_SECS),
                        )
                    });

                let codex_auth: Arc<dyn CodexAuth> =
                    Arc::clone(&self.codex_auth) as Arc<dyn CodexAuth>;
                let provider = match CodexProvider::from_config_with_timeout(
                    &cfg.providers.codex,
                    codex_auth,
                    timeout,
                ) {
                    Ok(provider) => provider,
                    Err(err) => {
                        return Ok(TestConnectionPayload {
                            ok: false,
                            message: err.to_string(),
                        });
                    }
                };

                #[cfg(feature = "sqlite")]
                let (provider, mut quota_rx) = {
                    let (quota_tx, quota_rx) = tokio::sync::mpsc::channel(4);
                    #[allow(unused_mut)]
                    let mut provider =
                        provider.with_quota_publisher(CodexQuotaPublisher::new(quota_tx));
                    #[cfg(all(test, debug_assertions))]
                    if self.options.trust_loopback_codex_quota_fixture {
                        provider = provider.with_quota_loopback_fixture(true);
                    }
                    (provider, quota_rx)
                };

                let health_result = provider.health_check().await;
                drop(provider);

                #[cfg(feature = "sqlite")]
                {
                    let mut latest_observation = None;
                    while let Ok(observation) = quota_rx.try_recv() {
                        latest_observation = Some(observation);
                    }
                    if let Some(observation) = latest_observation
                        && !self.codex_auth.is_login_pending().await
                    {
                        let auth_store = Arc::clone(&self.auth_store);
                        let cfg_for_quota = cfg.clone();
                        match tokio::task::spawn_blocking(move || -> Result<(), CoreError> {
                            let Some(current) = auth_store.load_codex()? else {
                                return Ok(());
                            };
                            if current.quota_binding != Some(observation.binding)
                                || current.validate().is_err()
                            {
                                return Ok(());
                            }
                            let usage_dir = cfg_for_quota.effective_usage_dir()?;
                            CodexQuotaStore::new(usage_dir)?
                                .record_probe(observation.binding, &observation.limits)
                        })
                        .await
                        {
                            Ok(Ok(())) => {}
                            Ok(Err(err)) => {
                                tracing::debug!(
                                    error = %err,
                                    "Codex quota observation from health check not cached"
                                );
                            }
                            Err(err) => {
                                tracing::warn!(
                                    error = %err,
                                    "Codex quota persistence task failed"
                                );
                            }
                        }
                    }
                }

                let payload = match health_result {
                    Ok(()) => TestConnectionPayload {
                        ok: true,
                        message: "Connected \u{00b7} OpenAI Codex".to_string(),
                    },
                    Err(err) => TestConnectionPayload {
                        ok: false,
                        message: err.to_string(),
                    },
                };
                Ok(payload)
            }
            TestConnectionProvider::Ollama => {
                let timeout = self
                    .options
                    .test_connection_timeout_override
                    .unwrap_or_else(|| {
                        Duration::from_secs(
                            cfg.providers
                                .ollama
                                .timeout_secs
                                .clamp(1, MAX_TEST_CONNECTION_TIMEOUT_SECS),
                        )
                    });

                let provider = match OllamaProvider::from_config_with_timeout(
                    &cfg.providers.ollama,
                    ollama_creds.as_ref(),
                    timeout,
                ) {
                    Ok(provider) => provider,
                    Err(err) => {
                        return Ok(TestConnectionPayload {
                            ok: false,
                            message: err.to_string(),
                        });
                    }
                };

                let now_ms = current_epoch_ms();
                let balance_result = provider.quota_client().fetch_balance_at(now_ms).await;
                let payload = match &balance_result {
                    Ok(_) => TestConnectionPayload {
                        ok: true,
                        message: "Connected \u{00b7} Ollama Cloud".to_string(),
                    },
                    Err(err) => TestConnectionPayload {
                        ok: false,
                        message: err.to_string(),
                    },
                };

                #[cfg(feature = "sqlite")]
                if let Some(ref creds) = ollama_creds {
                    let finish_ms = current_epoch_ms().max(now_ms);
                    let tested_key = creds.api_key.expose().to_string();
                    let tested_base_url = cfg.providers.ollama.base_url.clone();

                    let write_guard = self.config_write_lock.lock().await;
                    let config_path = self.config_path.clone();
                    let auth_store = Arc::clone(&self.auth_store);
                    let persist_res = tokio::task::spawn_blocking(move || {
                        persist_ollama_balance_outcome(
                            &config_path,
                            auth_store.as_ref(),
                            &tested_key,
                            &tested_base_url,
                            finish_ms,
                            &balance_result,
                        )
                    })
                    .await;
                    drop(write_guard);
                    match persist_res {
                        Ok(Ok(())) => {}
                        Ok(Err(err)) => {
                            tracing::debug!(
                                error = %err,
                                "Ollama balance observation from test_connection not cached"
                            );
                        }
                        Err(err) => {
                            tracing::warn!(
                                error = %err,
                                "Ollama balance persistence task failed"
                            );
                        }
                    }
                }

                Ok(payload)
            }
            TestConnectionProvider::OllamaLocal => {
                let timeout = self
                    .options
                    .test_connection_timeout_override
                    .unwrap_or(DEFAULT_LOCAL_OLLAMA_DISCOVERY_TIMEOUT);
                let provider = match OllamaProvider::from_local_config_with_catalog(
                    &cfg.providers.ollama_local,
                    Arc::new(WakeDetector::new()),
                    Arc::clone(&self.local_ollama_catalog),
                ) {
                    Ok(provider) => provider,
                    Err(err) => {
                        return Ok(TestConnectionPayload {
                            ok: false,
                            message: err.to_string(),
                        });
                    }
                };
                match provider.discover_local_models(timeout).await {
                    Ok(models) => {
                        let count = models.len();
                        let noun = if count == 1 { "model" } else { "models" };
                        Ok(TestConnectionPayload {
                            ok: true,
                            message: format!("Connected \u{00b7} Ollama Local ({count} {noun})"),
                        })
                    }
                    Err(err) => Ok(TestConnectionPayload {
                        ok: false,
                        message: err.to_string(),
                    }),
                }
            }
            TestConnectionProvider::OpenRouter => {
                let draft_base_url = match args.base_url.as_deref().map(str::trim) {
                    Some("") | None => None,
                    Some(url) => {
                        validate_base_url(url).map_err(|err| err.to_string())?;
                        Some(url.to_string())
                    }
                };
                let draft_credentials = match args.api_key.as_deref().map(str::trim) {
                    Some("") | None => None,
                    Some(raw) => {
                        Some(OpenRouterCredentials::parse(raw).map_err(|err| err.to_string())?)
                    }
                };
                let is_draft_probe = draft_base_url.is_some() || draft_credentials.is_some();
                let account_id = args.account_id.as_deref().or_else(|| {
                    cfg.providers
                        .openrouter_accounts
                        .iter()
                        .find(|account| account.id == "openrouter")
                        .map(|account| account.id.as_str())
                });
                if let Some(account_id) = account_id {
                    if validate_custom_provider_id(account_id).is_err() {
                        return Ok(TestConnectionPayload {
                            ok: false,
                            message: "Invalid provider account".to_string(),
                        });
                    }
                    let account = cfg
                        .providers
                        .openrouter_accounts
                        .iter()
                        .find(|account| account.id == account_id);
                    if account.is_none() && !is_draft_probe {
                        return Ok(TestConnectionPayload {
                            ok: false,
                            message: "OpenRouter account was not found".to_string(),
                        });
                    }
                    let credentials = if draft_credentials.is_some() {
                        draft_credentials
                    } else {
                        let mut saved = self
                            .auth_store
                            .load_openrouter_account(account_id)
                            .map_err(|_| "Provider credentials could not be loaded".to_string())?;
                        if saved.is_none() && account_id == "openrouter" {
                            saved = openrouter_creds.clone();
                        }
                        saved
                    };
                    let timeout_secs = account
                        .map(|a| a.timeout_secs)
                        .unwrap_or(cfg.providers.openrouter.timeout_secs);
                    let timeout = self
                        .options
                        .test_connection_timeout_override
                        .unwrap_or_else(|| {
                            Duration::from_secs(
                                timeout_secs.clamp(1, MAX_TEST_CONNECTION_TIMEOUT_SECS),
                            )
                        });
                    let base_url = draft_base_url
                        .or_else(|| account.map(|a| a.base_url.clone()))
                        .unwrap_or_else(|| DEFAULT_OPENROUTER_BASE_URL.to_string());
                    let config = companion_core::OpenRouterConfig {
                        base_url: base_url.clone(),
                        enabled_models: account
                            .map(|a| a.enabled_models.clone())
                            .unwrap_or_default(),
                        timeout_secs,
                        zdr_only: account.map(|a| a.zdr_only).unwrap_or(false),
                    };
                    let provider = match OpenRouterProvider::from_config_with_timeout(
                        &config,
                        credentials.as_ref(),
                        timeout,
                    ) {
                        Ok(provider) => provider,
                        Err(err) => {
                            return Ok(TestConnectionPayload {
                                ok: false,
                                message: err.to_string(),
                            });
                        }
                    };
                    let is_default_account = account_id == "openrouter";
                    let now_ms = current_epoch_ms();
                    let key_result = provider.fetch_key_info().await;
                    let payload = match &key_result {
                        Ok(_) => {
                            if is_default_account && !is_draft_probe {
                                self.openrouter_key_error_streak.store(0, Ordering::Relaxed);
                            }
                            TestConnectionPayload {
                                ok: true,
                                message: "Connected · OpenRouter".to_string(),
                            }
                        }
                        Err(err) => TestConnectionPayload {
                            ok: false,
                            message: err.to_string(),
                        },
                    };
                    #[cfg(feature = "sqlite")]
                    if !is_draft_probe
                        && is_default_account
                        && let Some(ref creds) = credentials
                    {
                        let finish_ms = current_epoch_ms().max(now_ms);
                        let next_allowed = self.next_openrouter_poll_at_ms(finish_ms, &key_result);
                        self.persist_openrouter_key_result(
                            creds,
                            &base_url,
                            next_allowed,
                            key_result.map_err(|e| e.to_string()),
                            "test_connection",
                        )
                        .await;
                    }
                    #[cfg(not(feature = "sqlite"))]
                    let _ = now_ms;
                    return Ok(payload);
                }
                let effective_creds = draft_credentials.or(openrouter_creds);
                let mut probe_cfg = cfg.providers.openrouter.clone();
                if let Some(url) = draft_base_url {
                    probe_cfg.base_url = url;
                }
                let timeout = self.openrouter_probe_timeout(&cfg);
                let provider = match OpenRouterProvider::from_config_with_timeout(
                    &probe_cfg,
                    effective_creds.as_ref(),
                    timeout,
                ) {
                    Ok(provider) => provider,
                    Err(err) => {
                        return Ok(TestConnectionPayload {
                            ok: false,
                            message: err.to_string(),
                        });
                    }
                };

                let now_ms = current_epoch_ms();
                let key_result = provider.fetch_key_info().await;
                let payload = match &key_result {
                    Ok(_) => {
                        if !is_draft_probe {
                            self.openrouter_key_error_streak.store(0, Ordering::Relaxed);
                        }
                        TestConnectionPayload {
                            ok: true,
                            message: "Connected \u{00b7} OpenRouter".to_string(),
                        }
                    }
                    Err(err) => TestConnectionPayload {
                        ok: false,
                        message: err.to_string(),
                    },
                };

                #[cfg(feature = "sqlite")]
                if !is_draft_probe && let Some(ref creds) = effective_creds {
                    let finish_ms = current_epoch_ms().max(now_ms);
                    let next_allowed = self.next_openrouter_poll_at_ms(finish_ms, &key_result);
                    self.persist_openrouter_key_result(
                        creds,
                        &probe_cfg.base_url,
                        next_allowed,
                        key_result.map_err(|e| e.to_string()),
                        "test_connection",
                    )
                    .await;
                }
                #[cfg(not(feature = "sqlite"))]
                let _ = now_ms;

                Ok(payload)
            }
            TestConnectionProvider::Magpie | TestConnectionProvider::TokensBd => {
                let draft_base_url = match args.base_url.as_deref().map(str::trim) {
                    Some("") | None => None,
                    Some(url) => {
                        validate_base_url(url).map_err(|err| err.to_string())?;
                        Some(url.to_string())
                    }
                };
                let draft_key = match args.api_key.as_deref().map(str::trim) {
                    Some("") | None => None,
                    Some(raw) => {
                        let clean = validate_custom_api_key(raw).map_err(|err| err.to_string())?;
                        Some(SecretString::new(clean))
                    }
                };
                let is_draft_probe = draft_base_url.is_some() || draft_key.is_some();
                let account_id = args
                    .account_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if account_id.is_none() && !is_draft_probe {
                    return Ok(TestConnectionPayload {
                        ok: false,
                        message: "Account ID is required".to_string(),
                    });
                }
                if let Some(id) = account_id
                    && validate_custom_provider_id(id).is_err()
                {
                    return Ok(TestConnectionPayload {
                        ok: false,
                        message: "Invalid provider account".to_string(),
                    });
                }
                let (account, stored_creds, label, default_base_url) = match provider {
                    TestConnectionProvider::Magpie => {
                        let account = account_id.and_then(|id| {
                            cfg.providers
                                .magpie_accounts
                                .iter()
                                .find(|account| account.id == id)
                        });
                        if account_id.is_some() && account.is_none() && !is_draft_probe {
                            return Ok(TestConnectionPayload {
                                ok: false,
                                message: "Magpie account was not found".to_string(),
                            });
                        }
                        let credentials = if draft_key.is_none() {
                            match account_id {
                                Some(id) => {
                                    self.auth_store.load_magpie_account(id).map_err(|_| {
                                        "Provider credentials could not be loaded".to_string()
                                    })?
                                }
                                None => None,
                            }
                        } else {
                            None
                        };
                        (
                            account,
                            credentials,
                            "Magpie",
                            companion_core::config::DEFAULT_MAGPIE_BASE_URL,
                        )
                    }
                    TestConnectionProvider::TokensBd => {
                        let account = account_id.and_then(|id| {
                            cfg.providers
                                .tokens_bd_accounts
                                .iter()
                                .find(|account| account.id == id)
                        });
                        if account_id.is_some() && account.is_none() && !is_draft_probe {
                            return Ok(TestConnectionPayload {
                                ok: false,
                                message: "Tokens.bd account was not found".to_string(),
                            });
                        }
                        let credentials = if draft_key.is_none() {
                            match account_id {
                                Some(id) => {
                                    self.auth_store.load_tokens_bd_account(id).map_err(|_| {
                                        "Provider credentials could not be loaded".to_string()
                                    })?
                                }
                                None => None,
                            }
                        } else {
                            None
                        };
                        (
                            account,
                            credentials,
                            "Tokens.bd",
                            companion_core::config::DEFAULT_TOKENS_BD_BASE_URL,
                        )
                    }
                    _ => unreachable!(),
                };
                let effective_base_url = draft_base_url
                    .or_else(|| account.map(|a| a.base_url.clone()))
                    .unwrap_or_else(|| default_base_url.to_string());
                let effective_key = draft_key.or_else(|| stored_creds.map(|creds| creds.api_key));
                let timeout_secs = account
                    .map(|a| a.timeout_secs)
                    .unwrap_or(DEFAULT_TIMEOUT_SECS);
                let timeout = self
                    .options
                    .test_connection_timeout_override
                    .unwrap_or_else(|| {
                        Duration::from_secs(timeout_secs.clamp(1, MAX_TEST_CONNECTION_TIMEOUT_SECS))
                    });
                match probe_custom_provider_connection(
                    CustomProviderDialect::OpenAi,
                    &effective_base_url,
                    effective_key.as_ref(),
                    timeout,
                )
                .await
                {
                    Ok(_) => Ok(TestConnectionPayload {
                        ok: true,
                        message: format!("Connected · {label}"),
                    }),
                    Err(err) => Ok(TestConnectionPayload {
                        ok: false,
                        message: err.to_string(),
                    }),
                }
            }
            TestConnectionProvider::Custom => {
                let stored_cfg = if let Some(ref raw_id) = args.custom_id {
                    let trimmed = raw_id.trim();
                    validate_custom_provider_id(trimmed).map_err(|err| err.to_string())?;
                    cfg.providers.custom.iter().find(|c| c.id == trimmed)
                } else {
                    None
                };
                let dialect = args
                    .dialect
                    .or_else(|| stored_cfg.map(|c| c.dialect))
                    .unwrap_or(CustomProviderDialect::OpenAi);
                let base_url = match args.base_url {
                    Some(raw) => raw,
                    None => stored_cfg
                        .map(|c| c.base_url.clone())
                        .ok_or_else(|| "custom provider base_url is required".to_string())?,
                };
                let trimmed_base = base_url.trim().to_string();
                validate_base_url(&trimmed_base).map_err(|err| err.to_string())?;

                let api_key_override: Option<SecretString> = match args.api_key {
                    Some(raw) if !raw.trim().is_empty() => {
                        let clean = validate_custom_api_key(&raw).map_err(|err| err.to_string())?;
                        Some(SecretString::new(clean))
                    }
                    _ => stored_cfg
                        .and_then(|c| custom_creds.get(&c.id))
                        .map(|c| c.api_key.clone()),
                };

                let timeout = self
                    .options
                    .test_connection_timeout_override
                    .unwrap_or_else(|| {
                        Duration::from_secs(
                            stored_cfg
                                .map(|c| c.timeout_secs)
                                .unwrap_or(DEFAULT_TIMEOUT_SECS)
                                .min(MAX_TEST_CONNECTION_TIMEOUT_SECS),
                        )
                    });

                match probe_custom_provider_connection(
                    dialect,
                    &trimmed_base,
                    api_key_override.as_ref(),
                    timeout,
                )
                .await
                {
                    Ok(message) => Ok(TestConnectionPayload { ok: true, message }),
                    Err(err) => Ok(TestConnectionPayload {
                        ok: false,
                        message: err.to_string(),
                    }),
                }
            }
        }
    }

    #[cfg(feature = "sqlite")]
    pub async fn poll_ollama_balance_if_due(&self) {
        let Ok(LoadedConfigAndAuth {
            cfg, ollama_creds, ..
        }) = self.load_config_and_auth_blocking().await
        else {
            return;
        };
        let Some(creds) = ollama_creds else {
            return;
        };
        if creds.validate().is_err() {
            return;
        }

        let now_ms = current_epoch_ms();
        let cfg_for_due = cfg.clone();
        let due = tokio::task::spawn_blocking(move || -> Result<bool, CoreError> {
            let usage_dir = cfg_for_due.effective_usage_dir()?;
            let store = OllamaQuotaStore::new(usage_dir)?;
            let Some(existing) = store.read()? else {
                return Ok(true);
            };
            Ok(now_ms >= existing.next_allowed_poll_at_ms)
        })
        .await;
        match due {
            Ok(Ok(true)) => {}
            _ => return,
        }

        let timeout = self
            .options
            .test_connection_timeout_override
            .unwrap_or_else(|| {
                Duration::from_secs(
                    cfg.providers
                        .ollama
                        .timeout_secs
                        .clamp(1, MAX_TEST_CONNECTION_TIMEOUT_SECS),
                )
            });

        let Ok(provider) =
            OllamaProvider::from_config_with_timeout(&cfg.providers.ollama, Some(&creds), timeout)
        else {
            return;
        };

        let fetch_start_ms = current_epoch_ms();
        let balance_result = provider
            .quota_client()
            .fetch_balance_at(fetch_start_ms)
            .await;
        let finish_ms = current_epoch_ms().max(fetch_start_ms);

        let tested_key = creds.api_key.expose().to_string();
        let tested_base_url = cfg.providers.ollama.base_url.clone();

        let write_guard = self.config_write_lock.lock().await;
        let config_path = self.config_path.clone();
        let auth_store = Arc::clone(&self.auth_store);
        let persist_res = tokio::task::spawn_blocking(move || {
            persist_ollama_balance_outcome(
                &config_path,
                auth_store.as_ref(),
                &tested_key,
                &tested_base_url,
                finish_ms,
                &balance_result,
            )
        })
        .await;
        drop(write_guard);
        if let Ok(Err(err)) = persist_res {
            tracing::debug!(error = %err, "background Ollama balance poll not cached");
        }
    }

    pub async fn start_codex_login(&self) -> Result<StartCodexLoginPayload, String> {
        let started = self
            .codex_auth
            .start_login()
            .await
            .map_err(|err| err.to_string())?;
        Ok(StartCodexLoginPayload {
            authorize_url: started.authorize_url,
            callback_listening: started.callback_listening,
            manual_fallback: started.manual_fallback,
        })
    }

    pub async fn cancel_codex_login_snapshot(
        &self,
        conversation_id: Option<&str>,
    ) -> Result<SettingsSnapshot, String> {
        self.codex_auth.cancel_login().await;
        self.get_settings_snapshot(conversation_id).await
    }

    pub async fn complete_codex_login_snapshot(
        &self,
        callback_input: &str,
        conversation_id: Option<&str>,
    ) -> Result<SettingsSnapshot, String> {
        self.codex_auth
            .complete_login_manual(callback_input)
            .await
            .map_err(|err| err.to_string())?;
        self.get_settings_snapshot(conversation_id).await
    }

    pub async fn disconnect_codex_snapshot(
        &self,
        conversation_id: Option<&str>,
    ) -> Result<SettingsSnapshot, String> {
        self.codex_auth
            .disconnect()
            .await
            .map_err(|err| err.to_string())?;
        self.get_settings_snapshot(conversation_id).await
    }

    pub async fn set_launcher_integration_snapshot(
        &self,
        enabled: bool,
        conversation_id: Option<&str>,
    ) -> Result<SettingsSnapshot, String> {
        // Strict lock order: integration_write_lock -> config_write_lock (dropped before HTTP probes).
        let integration_guard = self.integration_write_lock.lock().await;
        let config_guard = self.config_write_lock.lock().await;
        let config_path = self.config_path.clone();
        let auth_store = Arc::clone(&self.auth_store);
        let mut opts = self.integration_options();
        // Hard invariant: Sidecar UI NEVER follows RC symlinks.
        opts.follow_rc_symlink = false;
        let hybrid_override = self.options.hybrid_active_override;
        struct LauncherIntegrationOutcome {
            cfg: Config,
            gemini_creds: Option<GeminiCredentials>,
            codex_auth: LoadedCodexAuth,
            ollama_creds: Option<OllamaCredentials>,
            openrouter_creds: Option<OpenRouterCredentials>,
            status: companion_core::integration::IntegrationStatus,
        }
        let outcome = tokio::task::spawn_blocking(
            move || -> Result<LauncherIntegrationOutcome, CoreError> {
                // Fail closed on corrupt/symlinked config on ALL platforms (including Windows where
                // enable_and_persist / disable_and_persist return Unsupported before reading config).
                let _ = Config::load_or_default(&config_path)?;
                let gemini_creds = auth_store.load_gemini()?;
                let codex_auth = LoadedCodexAuth::load(auth_store.as_ref())?;
                let ollama_creds = auth_store.load_ollama()?;
                let status = if enabled {
                    companion_core::integration::enable_and_persist_with_hybrid_active(
                        &config_path,
                        &opts,
                        hybrid_override,
                    )?
                } else {
                    companion_core::integration::disable_and_persist_with_hybrid_active(
                        &config_path,
                        &opts,
                        hybrid_override,
                    )?
                };
                let updated_cfg = Config::load_or_default(&config_path)?;
                let (openrouter_creds, _) =
                    resolve_default_openrouter_auth(&updated_cfg, auth_store.as_ref())?;
                Ok(LauncherIntegrationOutcome {
                    cfg: updated_cfg,
                    gemini_creds,
                    codex_auth,
                    ollama_creds,
                    openrouter_creds,
                    status,
                })
            },
        )
        .await
        .map_err(|err| format!("set_launcher_integration task failed: {err}"))?;
        drop(config_guard);
        drop(integration_guard);

        let LauncherIntegrationOutcome {
            cfg,
            gemini_creds,
            codex_auth,
            ollama_creds,
            openrouter_creds,
            status,
        } = outcome.map_err(|err| err.to_string())?;
        Ok(self
            .build_snapshot_with_session(
                &cfg,
                gemini_creds.as_ref(),
                Some(&codex_auth),
                ollama_creds.as_ref(),
                openrouter_creds.as_ref(),
                Some(status),
                conversation_id,
            )
            .await)
    }

    pub async fn get_ollama_local_models(
        &self,
        args: GetOllamaLocalModelsArgs,
    ) -> Result<GetOllamaLocalModelsResult, String> {
        let mut cfg = self.load_config_blocking().await?;
        let mut base_url_overridden = false;
        if let Some(raw_url) = args.base_url {
            let trimmed = validate_trimmed_ascii_field(&raw_url, "ollama_local.base_url")
                .map_err(|err| err.to_string())?;
            if !trimmed.is_empty() {
                validate_upstream_url(&trimmed).map_err(|err| err.to_string())?;
                if trimmed != cfg.providers.ollama_local.base_url {
                    base_url_overridden = true;
                    cfg.providers.ollama_local.base_url = trimmed;
                }
            }
        }
        let catalog = if base_url_overridden {
            Arc::new(LocalOllamaCatalogCache::new(
                cfg.providers.ollama_local.base_url.clone(),
            ))
        } else {
            Arc::clone(&self.local_ollama_catalog)
        };
        let provider = OllamaProvider::from_local_config_with_catalog(
            &cfg.providers.ollama_local,
            Arc::new(WakeDetector::new()),
            Arc::clone(&catalog),
        )
        .map_err(|err| err.to_string())?;

        let force_refresh = args.force_refresh.unwrap_or(false);
        let normalized_url = provider.normalized_base_url().to_string();
        if !force_refresh && catalog.is_fresh(&normalized_url, DEFAULT_LOCAL_OLLAMA_CATALOG_TTL) {
            let snap = catalog.snapshot();
            return Ok(GetOllamaLocalModelsResult {
                reachable: true,
                models: snap.models,
                cached: true,
                error: None,
            });
        }

        let timeout = self
            .options
            .test_connection_timeout_override
            .unwrap_or(DEFAULT_LOCAL_OLLAMA_DISCOVERY_TIMEOUT);
        match provider.discover_local_models(timeout).await {
            Ok(models) => Ok(GetOllamaLocalModelsResult {
                reachable: true,
                models,
                cached: false,
                error: None,
            }),
            Err(err) => Ok(GetOllamaLocalModelsResult {
                reachable: false,
                models: Vec::new(),
                cached: false,
                error: Some(err.to_string()),
            }),
        }
    }

    pub async fn get_usage_summary(&self, range: UsageRange) -> Result<UsageSummary, String> {
        let cfg = self.load_config_blocking().await?;
        let agy_projects_dir = self.options.agy_projects_dir.clone();
        let outcome = tokio::task::spawn_blocking(move || -> Result<UsageSummary, CoreError> {
            let usage_dir = cfg.effective_usage_dir()?;
            #[cfg(feature = "sqlite")]
            {
                companion_core::usage::query_usage_summary_now_with_projects_dir(
                    &usage_dir,
                    range,
                    agy_projects_dir.as_deref(),
                )
            }
            #[cfg(not(feature = "sqlite"))]
            {
                let _ = (usage_dir, agy_projects_dir);
                Ok(UsageSummary::empty(range))
            }
        })
        .await
        .map_err(|err| format!("get_usage task failed: {err}"))?;

        outcome.map_err(|err| err.to_string())
    }

    /// Exact lifetime totals for `conversation_id` and every conversation beneath it.
    ///
    /// `Ok(None)` means the log is missing or unreadable, which the caller renders as
    /// "usage log unavailable" — never as a zero session. `Ok(Some(_))` is a real answer and
    /// may legitimately carry zero requests ("no calls yet"). A read failure (`Err`) is
    /// reported so the caller can log it; it is not a number either.
    pub async fn get_session_usage(
        &self,
        conversation_id: &str,
    ) -> Result<Option<SessionUsage>, String> {
        let cfg = self.load_config_blocking().await?;
        let conversation_id = conversation_id.to_string();
        #[allow(unused_variables)]
        let outcome =
            tokio::task::spawn_blocking(move || -> Result<Option<SessionUsage>, CoreError> {
                let usage_dir = cfg.effective_usage_dir()?;
                #[cfg(feature = "sqlite")]
                {
                    Ok(
                        companion_core::usage::query_session_usage(&usage_dir, &conversation_id)?
                            .into_available(),
                    )
                }
                #[cfg(not(feature = "sqlite"))]
                {
                    let _ = (usage_dir, conversation_id);
                    Ok(None)
                }
            })
            .await
            .map_err(|err| format!("get_session_usage task failed: {err}"))?;

        outcome.map_err(|err| err.to_string())
    }
}
