#[cfg(feature = "sqlite")]
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

#[cfg(feature = "sqlite")]
use companion_core::OpenRouterKeyStatusRecord;
#[cfg(feature = "sqlite")]
use companion_core::openrouter_quota::OpenRouterQuotaStore;
use companion_core::{
    AuthStore, Config, CoreError, OpenRouterCredentials, OpenRouterModelPriceRecord, SecretString,
    curated_openrouter_model_presets,
};
use companion_providers::{
    DEFAULT_OPENROUTER_CATALOG_TTL, DEFAULT_OPENROUTER_METADATA_TIMEOUT, OpenRouterCatalogSnapshot,
    OpenRouterProvider, filter_openrouter_models,
};
#[cfg(feature = "sqlite")]
use companion_providers::{OpenRouterKeyInfo, ProviderError};

use crate::server::{CompanionUiServer, OpenRouterCatalogSlot};
use crate::tools::{MAX_TEST_CONNECTION_TIMEOUT_SECS, current_epoch_ms};
use crate::types::{
    GetOpenRouterKeyArgs, GetOpenRouterKeyResult, GetOpenRouterModelsArgs,
    GetOpenRouterModelsResult, OpenRouterCatalogScope, OpenRouterKeyStatusSnapshot,
};

pub const DEFAULT_OPENROUTER_KEY_POLL_MIN_INTERVAL_MS: u64 = 60_000;
#[cfg(feature = "sqlite")]
const MAX_OPENROUTER_KEY_BACKOFF_MS: u64 = 960_000;
#[cfg(feature = "sqlite")]
const OPENROUTER_HARD_BACKOFF_MIN_STREAK: u32 = 2;

pub(crate) fn resolve_default_openrouter_auth<'a>(
    cfg: &'a Config,
    auth_store: &dyn AuthStore,
) -> Result<(Option<OpenRouterCredentials>, &'a str), CoreError> {
    let legacy = auth_store.load_openrouter()?;
    if let Some(account) = cfg
        .providers
        .openrouter_accounts
        .iter()
        .find(|account| account.id == "openrouter")
    {
        let creds = match auth_store.load_openrouter_account("openrouter")? {
            Some(creds) => Some(creds),
            None => legacy,
        };
        Ok((creds, account.base_url.as_str()))
    } else {
        Ok((legacy, cfg.providers.openrouter.base_url.as_str()))
    }
}

async fn load_openrouter_account_config_and_auth_blocking(
    server: &CompanionUiServer,
    account_id: Option<String>,
) -> Result<(Config, Option<OpenRouterCredentials>), String> {
    let config_path = server.config_path.clone();
    let auth_store = std::sync::Arc::clone(&server.auth_store);
    tokio::task::spawn_blocking(move || {
        let mut cfg = Config::load_or_default(&config_path).map_err(|err| err.to_string())?;
        let credentials = if let Some(id) = account_id {
            let account = cfg
                .providers
                .openrouter_accounts
                .iter()
                .find(|account| account.id == id)
                .ok_or_else(|| "OpenRouter account not found".to_string())?
                .clone();
            cfg.providers.openrouter.base_url = account.base_url;
            cfg.providers.openrouter.enabled_models = account.enabled_models;
            cfg.providers.openrouter.timeout_secs = account.timeout_secs;
            cfg.providers.openrouter.zdr_only = account.zdr_only;
            let loaded = auth_store
                .load_openrouter_account(&id)
                .map_err(|err| err.to_string())?;
            if loaded.is_some() || id != "openrouter" {
                loaded
            } else {
                auth_store
                    .load_openrouter()
                    .map_err(|err| err.to_string())?
            }
        } else {
            let (creds, _) = resolve_default_openrouter_auth(&cfg, auth_store.as_ref())
                .map_err(|err| err.to_string())?;
            if let Some(account) = cfg
                .providers
                .openrouter_accounts
                .iter()
                .find(|account| account.id == "openrouter")
                .cloned()
            {
                cfg.providers.openrouter.base_url = account.base_url;
                cfg.providers.openrouter.enabled_models = account.enabled_models;
                cfg.providers.openrouter.timeout_secs = account.timeout_secs;
                cfg.providers.openrouter.zdr_only = account.zdr_only;
            }
            creds
        };
        Ok::<_, String>((cfg, credentials))
    })
    .await
    .map_err(|err| format!("OpenRouter account load task failed: {err}"))?
}

fn same_optional_secret(a: Option<&SecretString>, b: Option<&SecretString>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => x.expose() == y.expose(),
        (None, None) => true,
        _ => false,
    }
}

fn build_openrouter_models_result(
    snapshot: &OpenRouterCatalogSnapshot,
    args: &GetOpenRouterModelsArgs,
    cached: bool,
    fetched_at_ms: Option<u64>,
) -> GetOpenRouterModelsResult {
    let total_count = snapshot.models.len();
    let coding_ready_count = snapshot.models.iter().filter(|m| m.coding_ready).count();
    let scope = args.scope.unwrap_or_default();
    let free_only = args.free_only.unwrap_or(false);

    let mut filtered = filter_openrouter_models(&snapshot.models, args.query.as_deref());
    if scope == OpenRouterCatalogScope::Coding {
        filtered.retain(|m| m.coding_ready);
    }
    if free_only {
        filtered.retain(|m| m.pricing.prompt == Some(0.0) && m.pricing.completion == Some(0.0));
    }

    GetOpenRouterModelsResult {
        models: filtered,
        total_count,
        coding_ready_count,
        zdr_fetched: snapshot.zdr_fetched,
        zdr_error: snapshot.zdr_error.clone(),
        cached,
        fetched_at_ms,
        curated_models: curated_openrouter_model_presets(),
    }
}

#[cfg(feature = "sqlite")]
fn is_rate_limit_error_message(message: &str) -> bool {
    message.to_ascii_lowercase().contains("rate limit")
}

#[cfg(feature = "sqlite")]
fn compute_openrouter_key_backoff_ms(error_streak: u32, err: &ProviderError) -> u64 {
    let shift = error_streak.saturating_sub(1).min(4);
    let mut backoff_ms = DEFAULT_OPENROUTER_KEY_POLL_MIN_INTERVAL_MS
        .saturating_mul(1u64 << shift)
        .min(MAX_OPENROUTER_KEY_BACKOFF_MS);
    if is_rate_limit_error_message(&err.to_string()) {
        backoff_ms = backoff_ms.max(DEFAULT_OPENROUTER_KEY_POLL_MIN_INTERVAL_MS.saturating_mul(2));
    }
    backoff_ms
}

#[cfg(feature = "sqlite")]
fn persist_openrouter_key_outcome(
    config_path: &std::path::Path,
    auth_store: &dyn AuthStore,
    tested_key: &str,
    tested_base_url: &str,
    next_allowed_poll_at_ms: u64,
    outcome: Result<&OpenRouterKeyInfo, &str>,
) -> Result<(), CoreError> {
    let current_cfg = Config::load_or_default(config_path)?;
    let (Some(current_creds), current_base_url) =
        resolve_default_openrouter_auth(&current_cfg, auth_store)?
    else {
        return Ok(());
    };
    if current_creds.api_key.expose() != tested_key
        || current_base_url != tested_base_url
        || current_creds.validate().is_err()
    {
        return Ok(());
    }
    let usage_dir = current_cfg.effective_usage_dir()?;
    let store = OpenRouterQuotaStore::new(usage_dir)?;
    match outcome {
        Ok(info) => store.upsert_key_status(&info.to_status_record(next_allowed_poll_at_ms)),
        Err(err_msg) => store.record_poll_error(next_allowed_poll_at_ms, err_msg),
    }
}

#[cfg(feature = "sqlite")]
fn persist_openrouter_model_prices(
    config_path: &std::path::Path,
    auth_store: &dyn AuthStore,
    account_id: Option<&str>,
    expected_key: &str,
    expected_base_url: &str,
    records: &[OpenRouterModelPriceRecord],
) -> Result<(), CoreError> {
    if records.is_empty() {
        return Ok(());
    }
    let current_cfg = Config::load_or_default(config_path)?;
    let account = account_id.and_then(|id| {
        current_cfg
            .providers
            .openrouter_accounts
            .iter()
            .find(|account| account.id == id)
    });
    let creds = match account_id {
        Some(id) if account.is_some() => auth_store.load_openrouter_account(id)?,
        Some(_) => return Ok(()),
        None => match auth_store.load_openrouter()? {
            Some(credentials) => Some(credentials),
            None if current_cfg
                .providers
                .openrouter_accounts
                .iter()
                .any(|account| account.id == "openrouter") =>
            {
                auth_store.load_openrouter_account("openrouter")?
            }
            None => None,
        },
    };
    let Some(current_creds) = creds else {
        return Ok(());
    };
    let current_base_url = account.map_or(
        current_cfg.providers.openrouter.base_url.as_str(),
        |account| account.base_url.as_str(),
    );
    if current_creds.api_key.expose() != expected_key
        || current_base_url != expected_base_url
        || current_creds.validate().is_err()
    {
        return Ok(());
    }
    let usage_dir = current_cfg.effective_usage_dir()?;
    let store = OpenRouterQuotaStore::new(usage_dir)?;
    store.upsert_model_prices(records)
}

impl CompanionUiServer {
    pub(crate) fn openrouter_probe_timeout(&self, cfg: &Config) -> Duration {
        self.options
            .test_connection_timeout_override
            .unwrap_or_else(|| {
                Duration::from_secs(
                    cfg.providers
                        .openrouter
                        .timeout_secs
                        .clamp(1, MAX_TEST_CONNECTION_TIMEOUT_SECS),
                )
            })
    }

    #[cfg(feature = "sqlite")]
    pub(crate) fn next_openrouter_poll_at_ms(
        &self,
        finish_ms: u64,
        result: &Result<OpenRouterKeyInfo, ProviderError>,
    ) -> u64 {
        match result {
            Ok(_) => finish_ms.saturating_add(DEFAULT_OPENROUTER_KEY_POLL_MIN_INTERVAL_MS),
            Err(err) => {
                let streak = self
                    .openrouter_key_error_streak
                    .fetch_add(1, Ordering::Relaxed)
                    .saturating_add(1)
                    .min(5);
                finish_ms.saturating_add(compute_openrouter_key_backoff_ms(streak, err))
            }
        }
    }

    #[cfg(feature = "sqlite")]
    pub(crate) async fn persist_openrouter_key_result(
        &self,
        creds: &OpenRouterCredentials,
        base_url: &str,
        next_allowed: u64,
        outcome: Result<OpenRouterKeyInfo, String>,
        context: &'static str,
    ) {
        let tested_key = creds.api_key.expose().to_string();
        let tested_base_url = base_url.to_string();
        let write_guard = self.config_write_lock.lock().await;
        let config_path = self.config_path.clone();
        let auth_store = Arc::clone(&self.auth_store);
        let persist_res = tokio::task::spawn_blocking(move || {
            let outcome_ref = match &outcome {
                Ok(info) => Ok(info),
                Err(msg) => Err(msg.as_str()),
            };
            persist_openrouter_key_outcome(
                &config_path,
                auth_store.as_ref(),
                &tested_key,
                &tested_base_url,
                next_allowed,
                outcome_ref,
            )
        })
        .await;
        drop(write_guard);
        match persist_res {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                tracing::debug!(error = %err, context, "OpenRouter key status not cached");
            }
            Err(err) => {
                tracing::warn!(error = %err, context, "OpenRouter key status persistence task failed");
            }
        }
    }

    pub async fn get_openrouter_models(
        &self,
        args: GetOpenRouterModelsArgs,
    ) -> Result<GetOpenRouterModelsResult, String> {
        let (cfg, openrouter_creds) =
            load_openrouter_account_config_and_auth_blocking(self, args.account_id.clone()).await?;
        let force_refresh = args.force_refresh.unwrap_or(false);
        let timeout = self
            .options
            .test_connection_timeout_override
            .unwrap_or(DEFAULT_OPENROUTER_METADATA_TIMEOUT)
            .min(DEFAULT_OPENROUTER_METADATA_TIMEOUT);
        let base_url = cfg.providers.openrouter.base_url.clone();
        let api_key_opt = openrouter_creds.as_ref().map(|c| c.api_key.clone());
        let check_ms = current_epoch_ms();

        let existing_slot = {
            let guard = self
                .openrouter_catalog
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            guard
                .as_ref()
                .filter(|slot| {
                    slot.base_url == base_url
                        && same_optional_secret(slot.api_key.as_ref(), api_key_opt.as_ref())
                })
                .map(|slot| {
                    let fresh = slot.is_fresh_at(check_ms, DEFAULT_OPENROUTER_CATALOG_TTL);
                    (slot.cache.clone(), slot.fetched_at_ms, fresh)
                })
        };

        let (cache, prev_fetched_at_ms, is_fresh) = match existing_slot {
            Some(found) => found,
            None => {
                // Build HTTP client & TLS roots outside the mutex.
                let provider = OpenRouterProvider::from_config_with_timeout(
                    &cfg.providers.openrouter,
                    openrouter_creds.as_ref(),
                    timeout,
                )
                .map_err(|err| err.to_string())?;
                let new_cache = provider.catalog_cache().clone();
                let mut guard = self
                    .openrouter_catalog
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let matches = guard.as_ref().is_some_and(|slot| {
                    slot.base_url == base_url
                        && same_optional_secret(slot.api_key.as_ref(), api_key_opt.as_ref())
                });
                if !matches {
                    *guard = Some(OpenRouterCatalogSlot {
                        base_url: base_url.clone(),
                        api_key: api_key_opt.clone(),
                        cache: new_cache,
                        fetched_at_ms: None,
                    });
                }
                let slot = guard
                    .as_ref()
                    .expect("openrouter_catalog slot initialized above");
                let fresh = slot.is_fresh_at(check_ms, DEFAULT_OPENROUTER_CATALOG_TTL);
                (slot.cache.clone(), slot.fetched_at_ms, fresh)
            }
        };

        if !force_refresh
            && is_fresh
            && let Some(cached_snapshot) = cache.cached_snapshot()
        {
            return Ok(build_openrouter_models_result(
                &cached_snapshot,
                &args,
                true,
                prev_fetched_at_ms,
            ));
        }

        match cache.force_refresh_snapshot().await {
            Ok(snapshot) => {
                let now_ms = current_epoch_ms();
                {
                    let mut guard = self
                        .openrouter_catalog
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    if let Some(ref mut slot) = *guard
                        && slot.base_url == base_url
                        && same_optional_secret(slot.api_key.as_ref(), api_key_opt.as_ref())
                    {
                        slot.fetched_at_ms = Some(now_ms);
                    }
                }

                let records: Vec<OpenRouterModelPriceRecord> = snapshot
                    .models
                    .iter()
                    .map(|m| m.to_price_record(now_ms))
                    .collect();

                if let Some(ref metadata_cache) = self.options.openrouter_metadata_cache
                    && !records.is_empty()
                {
                    let mut guard = metadata_cache.write().unwrap_or_else(|e| e.into_inner());
                    for record in &records {
                        guard.insert(record.model_id.clone(), record.clone());
                    }
                }

                #[cfg(feature = "sqlite")]
                if let Some(ref creds) = openrouter_creds {
                    let expected_key = creds.api_key.expose().to_string();
                    let expected_base_url = base_url.clone();
                    let config_path = self.config_path.clone();
                    let auth_store = Arc::clone(&self.auth_store);
                    let account_id = args.account_id.clone();
                    let persist_res = tokio::task::spawn_blocking(move || {
                        persist_openrouter_model_prices(
                            &config_path,
                            auth_store.as_ref(),
                            account_id.as_deref(),
                            &expected_key,
                            &expected_base_url,
                            &records,
                        )
                    })
                    .await;
                    if let Ok(Err(err)) = persist_res {
                        tracing::debug!(
                            error = %err,
                            "OpenRouter catalog prices not persisted to openrouter-quota.db"
                        );
                    }
                }

                Ok(build_openrouter_models_result(
                    &snapshot,
                    &args,
                    false,
                    Some(now_ms),
                ))
            }
            Err(err) => {
                if !force_refresh && let Some(stale_snapshot) = cache.cached_snapshot() {
                    tracing::warn!(
                        error = %err,
                        stale_count = stale_snapshot.models.len(),
                        "OpenRouter /models refresh failed; returning stale cached catalog"
                    );
                    return Ok(build_openrouter_models_result(
                        &stale_snapshot,
                        &args,
                        true,
                        prev_fetched_at_ms,
                    ));
                }
                Err(err.to_string())
            }
        }
    }

    pub async fn get_openrouter_key(
        &self,
        args: GetOpenRouterKeyArgs,
    ) -> Result<GetOpenRouterKeyResult, String> {
        let use_quota_store = args
            .account_id
            .as_deref()
            .is_none_or(|id| id == "openrouter");
        let (cfg, openrouter_creds) =
            load_openrouter_account_config_and_auth_blocking(self, args.account_id.clone()).await?;
        let Some(creds) = openrouter_creds else {
            return Ok(GetOpenRouterKeyResult {
                configured: false,
                key_status: None,
                stale: false,
                last_error: None,
            });
        };
        if creds.validate().is_err() {
            return Ok(GetOpenRouterKeyResult {
                configured: false,
                key_status: None,
                stale: false,
                last_error: Some("stored OpenRouter credentials are invalid".to_string()),
            });
        }

        let force_refresh = args.force_refresh.unwrap_or(false);
        let now_ms = current_epoch_ms();

        #[cfg(feature = "sqlite")]
        let existing: Option<OpenRouterKeyStatusRecord> = if use_quota_store {
            let cfg_for_read = cfg.clone();
            tokio::task::spawn_blocking(
                move || -> Result<Option<OpenRouterKeyStatusRecord>, CoreError> {
                    let usage_dir = cfg_for_read.effective_usage_dir()?;
                    OpenRouterQuotaStore::new(usage_dir)?.load_key_status()
                },
            )
            .await
            .ok()
            .and_then(Result::ok)
            .flatten()
        } else {
            None
        };
        #[cfg(not(feature = "sqlite"))]
        let existing: Option<OpenRouterKeyStatusSnapshot> = None;

        #[cfg(feature = "sqlite")]
        if use_quota_store && let Some(ref record) = existing {
            let cooldown_active = now_ms < record.next_allowed_poll_at_ms;
            let in_hard_backoff = cooldown_active
                && record.last_error.is_some()
                && (self.openrouter_key_error_streak.load(Ordering::Relaxed)
                    >= OPENROUTER_HARD_BACKOFF_MIN_STREAK
                    || record.next_allowed_poll_at_ms.saturating_sub(now_ms)
                        > DEFAULT_OPENROUTER_KEY_POLL_MIN_INTERVAL_MS
                    || record
                        .last_error
                        .as_deref()
                        .is_some_and(is_rate_limit_error_message));
            if cooldown_active && (!force_refresh || in_hard_backoff) {
                let has_snapshot = record.fetched_at_ms > 0;
                return Ok(GetOpenRouterKeyResult {
                    configured: true,
                    key_status: has_snapshot
                        .then(|| OpenRouterKeyStatusSnapshot::from(record.clone())),
                    stale: !has_snapshot || record.last_error.is_some(),
                    last_error: record.last_error.clone(),
                });
            }
        }
        #[cfg(not(feature = "sqlite"))]
        let _ = (force_refresh, use_quota_store);

        let timeout = self.openrouter_probe_timeout(&cfg);
        let provider = OpenRouterProvider::from_config_with_timeout(
            &cfg.providers.openrouter,
            Some(&creds),
            timeout,
        )
        .map_err(|err| err.to_string())?;

        let key_result = provider.fetch_key_info().await;
        let finish_ms = current_epoch_ms().max(now_ms);

        match key_result {
            Ok(info) => {
                if use_quota_store {
                    self.openrouter_key_error_streak.store(0, Ordering::Relaxed);
                }
                let next_allowed = if use_quota_store {
                    finish_ms.saturating_add(DEFAULT_OPENROUTER_KEY_POLL_MIN_INTERVAL_MS)
                } else {
                    0
                };
                let snapshot = OpenRouterKeyStatusSnapshot::from_key_info(&info, next_allowed);

                #[cfg(feature = "sqlite")]
                if use_quota_store {
                    self.persist_openrouter_key_result(
                        &creds,
                        &cfg.providers.openrouter.base_url,
                        next_allowed,
                        Ok(info),
                        "get_openrouter_key",
                    )
                    .await;
                }

                Ok(GetOpenRouterKeyResult {
                    configured: true,
                    key_status: Some(snapshot),
                    stale: false,
                    last_error: None,
                })
            }
            Err(err) => {
                let err_msg = err.to_string();
                if use_quota_store {
                    let streak = self
                        .openrouter_key_error_streak
                        .fetch_add(1, Ordering::Relaxed)
                        .saturating_add(1)
                        .min(5);

                    #[cfg(feature = "sqlite")]
                    let next_allowed =
                        finish_ms.saturating_add(compute_openrouter_key_backoff_ms(streak, &err));
                    #[cfg(not(feature = "sqlite"))]
                    let _ = streak;

                    #[cfg(feature = "sqlite")]
                    self.persist_openrouter_key_result(
                        &creds,
                        &cfg.providers.openrouter.base_url,
                        next_allowed,
                        Err(err_msg.clone()),
                        "get_openrouter_key",
                    )
                    .await;

                    #[cfg(feature = "sqlite")]
                    let stale_snapshot = existing.filter(|r| r.fetched_at_ms > 0).map(|mut r| {
                        r.next_allowed_poll_at_ms = r.next_allowed_poll_at_ms.max(next_allowed);
                        r.last_error = Some(err_msg.clone());
                        OpenRouterKeyStatusSnapshot::from(r)
                    });
                    #[cfg(not(feature = "sqlite"))]
                    let stale_snapshot = existing;

                    Ok(GetOpenRouterKeyResult {
                        configured: true,
                        key_status: stale_snapshot,
                        stale: true,
                        last_error: Some(err_msg),
                    })
                } else {
                    Ok(GetOpenRouterKeyResult {
                        configured: true,
                        key_status: None,
                        stale: true,
                        last_error: Some(err_msg),
                    })
                }
            }
        }
    }
}
