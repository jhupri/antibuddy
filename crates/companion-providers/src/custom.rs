use std::sync::Arc;
use std::time::Duration;

use companion_core::{
    CustomProviderConfig, CustomProviderDialect, ProviderId, RoutingEffort, SecretString,
    WakeDetector, parse_routing_slug, validate_base_url, validate_custom_model_id,
};
use http::header::{HeaderName, HeaderValue};

use crate::anthropic_messages::{
    AnthropicMessagesAdapter, AnthropicMessagesDialect, AnthropicModelCapabilities,
    ResolvedMessagesModel,
};
use crate::chat_completions::{ChatCompletionAdapter, ChatCompletionDialect, ResolvedChatModel};
use crate::responses::PreparedRequestAuth;
use crate::{
    BoxFuture, ForwardRequest, ForwardResponse, GeminiModelList, ProviderAdapter, ProviderError,
};

fn resolve_custom_model_for_id(
    provider_id: &str,
    url_model: &str,
) -> Result<(String, String, Option<RoutingEffort>), ProviderError> {
    if let Ok(routed) = parse_routing_slug(url_model) {
        if routed.target.provider != ProviderId::Custom {
            return Err(ProviderError::InvalidRequest(format!(
                "model '{url_model}' does not route to custom provider '{provider_id}'"
            )));
        }
        let Some((target_id, model_id)) = routed.target.upstream_model.split_once('/') else {
            return Err(ProviderError::InvalidRequest(format!(
                "custom model '{}' is missing '<provider_id>/<model_id>' separator",
                routed.target.upstream_model
            )));
        };
        if target_id != provider_id {
            return Err(ProviderError::InvalidRequest(format!(
                "custom model '{}' targets provider '{target_id}', expected '{provider_id}'",
                routed.target.upstream_model
            )));
        }
        return Ok((
            model_id.to_string(),
            routed.target.upstream_model,
            routed.effort,
        ));
    }

    let trimmed = url_model
        .trim()
        .strip_prefix("models/")
        .unwrap_or(url_model.trim());
    let model_id = trimmed
        .strip_prefix(&format!("{provider_id}/"))
        .unwrap_or(trimmed);
    validate_custom_model_id(model_id)
        .map_err(|err| ProviderError::InvalidRequest(err.to_string()))?;
    Ok((
        model_id.to_string(),
        format!("{provider_id}/{model_id}"),
        None,
    ))
}

#[derive(Clone)]
struct CustomOpenAiDialect {
    id: String,
    api_key: Option<SecretString>,
}

impl ChatCompletionDialect for CustomOpenAiDialect {
    fn provider_name(&self) -> &'static str {
        "custom"
    }

    fn provider_display_name(&self) -> &'static str {
        "Custom"
    }

    fn synthetic_response_id_prefix(&self) -> &'static str {
        "agyc-custom-"
    }

    fn resolve_model(&self, url_model: &str) -> Result<ResolvedChatModel, ProviderError> {
        let (upstream_model, canonical_model, effort_override) =
            resolve_custom_model_for_id(&self.id, url_model)?;
        Ok(ResolvedChatModel {
            upstream_model,
            canonical_model,
            effort_override,
        })
    }

    fn bearer_token(&self) -> Result<Option<SecretString>, ProviderError> {
        Ok(self.api_key.clone())
    }
}

pub struct CustomOpenAiProvider {
    id: String,
    name: String,
    adapter: ChatCompletionAdapter<CustomOpenAiDialect>,
}

impl CustomOpenAiProvider {
    pub fn from_config(
        config: &CustomProviderConfig,
        api_key: Option<SecretString>,
        wake_detector: Arc<WakeDetector>,
    ) -> Result<Self, ProviderError> {
        let dialect = CustomOpenAiDialect {
            id: config.id.clone(),
            api_key,
        };
        let adapter = ChatCompletionAdapter::new(
            &config.base_url,
            dialect,
            Duration::from_secs(config.timeout_secs),
            wake_detector,
        )?;
        Ok(Self {
            id: config.id.clone(),
            name: config.name.clone(),
            adapter,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn display_name(&self) -> &str {
        &self.name
    }
}

impl ProviderAdapter for CustomOpenAiProvider {
    fn name(&self) -> &'static str {
        "custom"
    }

    fn health_check(&self) -> BoxFuture<'_, Result<(), ProviderError>> {
        Box::pin(async { Ok(()) })
    }

    fn list_models(
        &self,
        _api_key_override: Option<String>,
    ) -> BoxFuture<'_, Result<GeminiModelList, ProviderError>> {
        Box::pin(async { Ok(GeminiModelList { models: Vec::new() }) })
    }

    fn forward_gemini(
        &self,
        req: ForwardRequest,
    ) -> BoxFuture<'_, Result<ForwardResponse, ProviderError>> {
        self.adapter.forward_gemini(req)
    }
}

#[derive(Clone)]
struct CustomAnthropicDialect {
    id: String,
    api_key: Option<SecretString>,
}

impl AnthropicMessagesDialect for CustomAnthropicDialect {
    type AuthContext = ();

    fn provider_name(&self) -> &'static str {
        "custom"
    }

    fn provider_display_name(&self) -> &'static str {
        "Custom"
    }

    fn synthetic_response_id_prefix(&self) -> &'static str {
        "agyc-custom-"
    }

    fn resolve_model(&self, url_model: &str) -> Result<ResolvedMessagesModel, ProviderError> {
        let (upstream_model, canonical_model, effort_override) =
            resolve_custom_model_for_id(&self.id, url_model)?;
        Ok(ResolvedMessagesModel {
            upstream_model,
            canonical_model,
            effort_override,
            caps: AnthropicModelCapabilities::default(),
        })
    }

    fn prepare_auth<'a>(
        &'a self,
        _session_id: Option<&'a str>,
        _force_refresh: bool,
    ) -> BoxFuture<'a, Result<PreparedRequestAuth<Self::AuthContext>, ProviderError>> {
        let headers = match self.api_key.as_ref() {
            Some(secret) => match HeaderValue::from_str(secret.expose()) {
                Ok(mut val) => {
                    val.set_sensitive(true);
                    vec![(HeaderName::from_static("x-api-key"), val)]
                }
                Err(_) => {
                    return Box::pin(async {
                        Err(ProviderError::InvalidConfig(
                            "custom provider api_key contains invalid HTTP header bytes"
                                .to_string(),
                        ))
                    });
                }
            },
            None => Vec::new(),
        };
        Box::pin(async move {
            Ok(PreparedRequestAuth {
                headers,
                context: (),
            })
        })
    }
}

pub struct CustomAnthropicProvider {
    id: String,
    name: String,
    adapter: AnthropicMessagesAdapter<CustomAnthropicDialect>,
}

impl CustomAnthropicProvider {
    pub fn from_config(
        config: &CustomProviderConfig,
        api_key: Option<SecretString>,
        wake_detector: Arc<WakeDetector>,
    ) -> Result<Self, ProviderError> {
        let dialect = CustomAnthropicDialect {
            id: config.id.clone(),
            api_key,
        };
        let adapter = AnthropicMessagesAdapter::new(
            &config.base_url,
            dialect,
            Duration::from_secs(config.timeout_secs),
            wake_detector,
        )?;
        Ok(Self {
            id: config.id.clone(),
            name: config.name.clone(),
            adapter,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn display_name(&self) -> &str {
        &self.name
    }
}

impl ProviderAdapter for CustomAnthropicProvider {
    fn name(&self) -> &'static str {
        "custom"
    }

    fn health_check(&self) -> BoxFuture<'_, Result<(), ProviderError>> {
        Box::pin(async { Ok(()) })
    }

    fn list_models(
        &self,
        _api_key_override: Option<String>,
    ) -> BoxFuture<'_, Result<GeminiModelList, ProviderError>> {
        Box::pin(async { Ok(GeminiModelList { models: Vec::new() }) })
    }

    fn forward_gemini(
        &self,
        req: ForwardRequest,
    ) -> BoxFuture<'_, Result<ForwardResponse, ProviderError>> {
        self.adapter.forward_gemini(req)
    }
}

pub async fn probe_custom_provider_connection(
    dialect: CustomProviderDialect,
    base_url: &str,
    api_key: Option<&SecretString>,
    timeout: Duration,
) -> Result<String, ProviderError> {
    let trimmed_base = base_url.trim().trim_end_matches('/');
    validate_base_url(trimmed_base).map_err(|err| ProviderError::InvalidConfig(err.to_string()))?;

    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout)
        .user_agent(crate::http_client::OUTBOUND_USER_AGENT)
        .build()
        .map_err(|err| ProviderError::Upstream(format!("failed to build HTTP client: {err}")))?;

    let (probe_url, dialect_label) = match dialect {
        CustomProviderDialect::OpenAi => (format!("{trimmed_base}/models"), "OpenAI-compatible"),
        CustomProviderDialect::Anthropic => {
            let root = trimmed_base.strip_suffix("/v1").unwrap_or(trimmed_base);
            (format!("{root}/v1/models"), "Anthropic-compatible")
        }
    };

    let mut req = client.get(&probe_url);
    match dialect {
        CustomProviderDialect::OpenAi => {
            if let Some(secret) = api_key {
                req = req.bearer_auth(secret.expose());
            }
        }
        CustomProviderDialect::Anthropic => {
            req = req.header("anthropic-version", crate::DEFAULT_ANTHROPIC_VERSION);
            if let Some(secret) = api_key {
                req = req.header("x-api-key", secret.expose());
            }
        }
    }

    let resp = req.send().await.map_err(|err| {
        ProviderError::Upstream(crate::http_client::format_sanitized_reqwest_error(&err))
    })?;
    let status = resp.status();
    if status.is_success() {
        Ok(format!("Connected \u{00b7} {dialect_label}"))
    } else if status.as_u16() == 401 || status.as_u16() == 403 {
        Err(ProviderError::NotAuthenticated(format!(
            "{dialect_label} authentication failed (HTTP {})",
            status.as_u16()
        )))
    } else {
        Err(ProviderError::Upstream(format!(
            "{dialect_label} returned HTTP {}",
            status.as_u16()
        )))
    }
}
