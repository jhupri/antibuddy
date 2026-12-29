use std::fmt;

use crate::opencode_go::{
    opencode_go_upstream_model, split_opencode_go_effort_suffix, validate_opencode_go_model,
};

use super::{
    MAX_GEMINI_MODEL_LEN, OpenRouterReasoningEffort, is_codex_model, is_ollama_model,
    is_supported_gemini_model, validate_codex_model_syntax, validate_ollama_local_model_id,
    validate_ollama_model_syntax, validate_openrouter_config_model_id,
};

pub const MAX_ROUTING_SLUG_LEN: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProviderId {
    Gemini,
    OpenAiCodex,
    Ollama,
    OllamaLocal,
    OpenRouter,
    Magpie,
    TokensBd,
    OpenCodeGo,
    Custom,
}

impl ProviderId {
    pub const fn wire_prefix(self) -> &'static str {
        match self {
            Self::Gemini => "gemini",
            Self::OpenAiCodex => "codex",
            Self::Ollama => "ollama",
            Self::OllamaLocal => "olocal",
            Self::OpenRouter => "or",
            Self::Magpie => "magpie",
            Self::TokensBd => "tokensbd",
            Self::OpenCodeGo => "ocgo",
            Self::Custom => "custom",
        }
    }

    pub fn from_wire_prefix(prefix: &str) -> Option<Self> {
        match prefix {
            "gemini" => Some(Self::Gemini),
            "codex" => Some(Self::OpenAiCodex),
            "ollama" => Some(Self::Ollama),
            "olocal" => Some(Self::OllamaLocal),
            "or" => Some(Self::OpenRouter),
            "magpie" => Some(Self::Magpie),
            "tokensbd" => Some(Self::TokensBd),
            "ocgo" => Some(Self::OpenCodeGo),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }

    pub const fn db_provider(self) -> &'static str {
        match self {
            Self::Gemini => "gemini",
            Self::OpenAiCodex => "openai-codex",
            Self::Ollama => "ollama",
            Self::OllamaLocal => "ollama-local",
            Self::OpenRouter => "openrouter",
            Self::Magpie => "magpie",
            Self::TokensBd => "tokens-bd",
            Self::OpenCodeGo => "opencode-go",
            Self::Custom => "custom",
        }
    }

    pub fn from_db_provider(provider: &str) -> Option<Self> {
        match provider {
            "gemini" => Some(Self::Gemini),
            "openai-codex" | "codex" => Some(Self::OpenAiCodex),
            "ollama" => Some(Self::Ollama),
            "ollama-local" => Some(Self::OllamaLocal),
            "openrouter" => Some(Self::OpenRouter),
            "magpie" => Some(Self::Magpie),
            "tokens-bd" => Some(Self::TokensBd),
            "opencode-go" => Some(Self::OpenCodeGo),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CanonicalModelRef {
    pub provider: ProviderId,
    pub upstream_model: String,
    pub account_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RoutingEffort {
    Off,
    On,
    Minimal,
    Low,
    Medium,
    High,
    XHigh,
    Max,
}

impl RoutingEffort {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::On => "on",
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
            Self::Max => "max",
        }
    }

    pub fn parse_wire(raw: &str) -> Option<Self> {
        match raw {
            "off" => Some(Self::Off),
            "on" => Some(Self::On),
            "minimal" => Some(Self::Minimal),
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "xhigh" => Some(Self::XHigh),
            "max" => Some(Self::Max),
            _ => None,
        }
    }

    pub fn parse_ci(raw: &str) -> Option<Self> {
        if raw.eq_ignore_ascii_case("off") {
            Some(Self::Off)
        } else if raw.eq_ignore_ascii_case("on") {
            Some(Self::On)
        } else if raw.eq_ignore_ascii_case("minimal") {
            Some(Self::Minimal)
        } else if raw.eq_ignore_ascii_case("low") {
            Some(Self::Low)
        } else if raw.eq_ignore_ascii_case("medium") {
            Some(Self::Medium)
        } else if raw.eq_ignore_ascii_case("high") {
            Some(Self::High)
        } else if raw.eq_ignore_ascii_case("xhigh") {
            Some(Self::XHigh)
        } else if raw.eq_ignore_ascii_case("max") {
            Some(Self::Max)
        } else {
            None
        }
    }
}

impl From<OpenRouterReasoningEffort> for RoutingEffort {
    fn from(value: OpenRouterReasoningEffort) -> Self {
        match value {
            OpenRouterReasoningEffort::Minimal => Self::Minimal,
            OpenRouterReasoningEffort::Low => Self::Low,
            OpenRouterReasoningEffort::Medium => Self::Medium,
            OpenRouterReasoningEffort::High => Self::High,
            OpenRouterReasoningEffort::XHigh => Self::XHigh,
        }
    }
}

impl TryFrom<RoutingEffort> for OpenRouterReasoningEffort {
    type Error = ();

    fn try_from(value: RoutingEffort) -> Result<Self, Self::Error> {
        match value {
            RoutingEffort::Minimal => Ok(Self::Minimal),
            RoutingEffort::Low => Ok(Self::Low),
            RoutingEffort::Medium => Ok(Self::Medium),
            RoutingEffort::High => Ok(Self::High),
            RoutingEffort::XHigh => Ok(Self::XHigh),
            RoutingEffort::Off | RoutingEffort::On | RoutingEffort::Max => Err(()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutedModel {
    pub target: CanonicalModelRef,
    pub effort: Option<RoutingEffort>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoutingSlugError {
    Empty,
    TooLong { len: usize, max: usize },
    InvalidChar,
    PathTraversal,
    UnknownProvider(String),
    InvalidEscape(String),
    DuplicateEffort,
    InvalidEffort(String),
    EmptyUpstreamModel,
    InvalidUpstreamModel(String),
}

impl fmt::Display for RoutingSlugError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("routing slug must not be empty"),
            Self::TooLong { len, max } => {
                write!(f, "routing slug length {len} exceeds maximum of {max}")
            }
            Self::InvalidChar => f.write_str("routing slug contains invalid characters"),
            Self::PathTraversal => f.write_str("routing slug must not contain path traversal"),
            Self::UnknownProvider(slug) => {
                write!(f, "unknown model provider for routing slug '{slug}'")
            }
            Self::InvalidEscape(esc) => {
                write!(f, "invalid escape sequence '{esc}' in routing slug")
            }
            Self::DuplicateEffort => f.write_str("routing slug contains duplicate effort suffix"),
            Self::InvalidEffort(eff) => write!(f, "invalid effort suffix '{eff}' in routing slug"),
            Self::EmptyUpstreamModel => f.write_str("routing slug has an empty upstream model"),
            Self::InvalidUpstreamModel(reason) => {
                write!(f, "invalid upstream model in routing slug: {reason}")
            }
        }
    }
}

impl std::error::Error for RoutingSlugError {}

fn validate_raw_slug(slug: &str) -> Result<(), RoutingSlugError> {
    if slug.is_empty() {
        return Err(RoutingSlugError::Empty);
    }
    if slug.len() > MAX_ROUTING_SLUG_LEN {
        return Err(RoutingSlugError::TooLong {
            len: slug.len(),
            max: MAX_ROUTING_SLUG_LEN,
        });
    }
    if !slug.bytes().all(|b| (0x21..=0x7E).contains(&b)) {
        return Err(RoutingSlugError::InvalidChar);
    }
    if slug == "." || slug.contains("..") {
        return Err(RoutingSlugError::PathTraversal);
    }
    if slug.contains(['?', '#', '\\', '%', ';', '/']) {
        return Err(RoutingSlugError::InvalidChar);
    }
    Ok(())
}

fn validate_routing_upstream(provider: ProviderId, upstream: &str) -> Result<(), RoutingSlugError> {
    if upstream.is_empty() {
        return Err(RoutingSlugError::EmptyUpstreamModel);
    }
    if upstream == "." || upstream.contains("..") {
        return Err(RoutingSlugError::PathTraversal);
    }
    if !upstream.bytes().all(|b| (0x21..=0x7E).contains(&b))
        || upstream.contains(['?', '#', '\\', '%', ';'])
    {
        return Err(RoutingSlugError::InvalidChar);
    }

    match provider {
        ProviderId::OpenRouter => validate_openrouter_config_model_id(upstream)
            .map_err(|e| RoutingSlugError::InvalidUpstreamModel(e.to_string())),
        ProviderId::Magpie | ProviderId::TokensBd => {
            crate::config::validate_custom_model_id(upstream)
                .map_err(|e| RoutingSlugError::InvalidUpstreamModel(e.to_string()))
        }
        ProviderId::OpenCodeGo => validate_opencode_go_model(upstream)
            .map_err(|e| RoutingSlugError::InvalidUpstreamModel(e.to_string())),
        ProviderId::OpenAiCodex => {
            if upstream.contains('/') {
                return Err(RoutingSlugError::InvalidUpstreamModel(
                    "codex model ID must not contain '/'".to_string(),
                ));
            }
            validate_codex_model_syntax(upstream)
                .map_err(|e| RoutingSlugError::InvalidUpstreamModel(e.to_string()))
        }
        ProviderId::Ollama => {
            if upstream.contains('/') {
                return Err(RoutingSlugError::InvalidUpstreamModel(
                    "ollama model ID must not contain '/'".to_string(),
                ));
            }
            validate_ollama_model_syntax(upstream)
                .map_err(|e| RoutingSlugError::InvalidUpstreamModel(e.to_string()))
        }
        ProviderId::OllamaLocal => validate_ollama_local_model_id(upstream)
            .map_err(|e| RoutingSlugError::InvalidUpstreamModel(e.to_string())),
        ProviderId::Gemini => {
            if upstream.contains('/') {
                return Err(RoutingSlugError::InvalidUpstreamModel(
                    "gemini model ID must not contain '/'".to_string(),
                ));
            }
            if upstream.len() > MAX_GEMINI_MODEL_LEN {
                return Err(RoutingSlugError::InvalidUpstreamModel(format!(
                    "gemini model ID exceeds maximum length of {MAX_GEMINI_MODEL_LEN} characters"
                )));
            }
            Ok(())
        }
        ProviderId::Custom => {
            let Some((provider_id, model_id)) = upstream.split_once('/') else {
                return Err(RoutingSlugError::InvalidUpstreamModel(
                    "custom model upstream must have '<provider_id>/<model_id>' format".to_string(),
                ));
            };
            crate::config::validate_custom_provider_id(provider_id)
                .map_err(|e| RoutingSlugError::InvalidUpstreamModel(e.to_string()))?;
            crate::config::validate_custom_model_id(model_id)
                .map_err(|e| RoutingSlugError::InvalidUpstreamModel(e.to_string()))
        }
    }
}

fn encode_routing_component(value: &str, out: &mut String) {
    for ch in value.chars() {
        match ch {
            '~' => out.push_str("~0"),
            '/' => out.push_str("~s"),
            ':' => out.push_str("~c"),
            other => out.push(other),
        }
    }
}

pub fn encode_routing_slug(target: &CanonicalModelRef, effort: Option<RoutingEffort>) -> String {
    let prefix = target.provider.wire_prefix();
    let account_len = target.account_id.as_ref().map_or(0, |id| id.len() + 2);
    let effort_len = effort.map_or(0, |e| 2 + e.as_str().len());
    let mut slug = String::with_capacity(
        prefix.len() + 2 + target.upstream_model.len() + account_len + 4 + effort_len,
    );
    slug.push_str(prefix);
    slug.push_str("--");
    encode_routing_component(&target.upstream_model, &mut slug);
    if let Some(account_id) = &target.account_id {
        slug.push_str("~a");
        encode_routing_component(account_id, &mut slug);
    }
    if let Some(eff) = effort {
        slug.push_str("~e");
        slug.push_str(eff.as_str());
    }
    slug
}

pub fn try_encode_routing_slug(
    target: &CanonicalModelRef,
    effort: Option<RoutingEffort>,
) -> Result<String, RoutingSlugError> {
    validate_routing_upstream(target.provider, &target.upstream_model)?;
    if let Some(account_id) = &target.account_id
        && (account_id.is_empty()
            || account_id == "."
            || account_id.contains("..")
            || !account_id.bytes().all(|b| (0x21..=0x7E).contains(&b))
            || account_id.contains(['?', '#', '\\', '%', ';']))
    {
        return Err(RoutingSlugError::InvalidChar);
    }
    let encoded = encode_routing_slug(target, effort);
    if encoded.len() > MAX_ROUTING_SLUG_LEN {
        return Err(RoutingSlugError::TooLong {
            len: encoded.len(),
            max: MAX_ROUTING_SLUG_LEN,
        });
    }
    Ok(encoded)
}

fn decode_routing_component(raw: &str) -> Result<String, RoutingSlugError> {
    let bytes = raw.as_bytes();
    let mut decoded = String::with_capacity(raw.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'~' {
            decoded.push(bytes[i] as char);
            i += 1;
            continue;
        }
        let Some(&next) = bytes.get(i + 1) else {
            return Err(RoutingSlugError::InvalidEscape("~".to_string()));
        };
        match next {
            b'0' => decoded.push('~'),
            b's' => decoded.push('/'),
            b'c' => decoded.push(':'),
            other => {
                return Err(RoutingSlugError::InvalidEscape(format!(
                    "~{}",
                    other as char
                )));
            }
        }
        i += 2;
    }
    Ok(decoded)
}

fn decode_canonical_body(
    rest: &str,
) -> Result<(String, Option<String>, Option<RoutingEffort>), RoutingSlugError> {
    if rest.is_empty() {
        return Err(RoutingSlugError::EmptyUpstreamModel);
    }
    if rest.contains(':') {
        return Err(RoutingSlugError::InvalidChar);
    }
    let (without_effort, effort) = match rest.split_once("~e") {
        Some((body, raw_effort)) => {
            if raw_effort.contains("~e") {
                return Err(RoutingSlugError::DuplicateEffort);
            }
            if let Some(tilde_pos) = raw_effort.find('~') {
                let escape: String = raw_effort[tilde_pos..].chars().take(2).collect();
                return Err(RoutingSlugError::InvalidEscape(escape));
            }
            let parsed = RoutingEffort::parse_wire(raw_effort)
                .ok_or_else(|| RoutingSlugError::InvalidEffort(raw_effort.to_string()))?;
            (body, Some(parsed))
        }
        None => (rest, None),
    };
    let (model, account_id) = match without_effort.split_once("~a") {
        Some((model, account)) => {
            if account.is_empty() || account.contains("~a") {
                return Err(RoutingSlugError::InvalidChar);
            }
            (model, Some(decode_routing_component(account)?))
        }
        None => (without_effort, None),
    };
    if model.is_empty() {
        return Err(RoutingSlugError::EmptyUpstreamModel);
    }
    if model.contains("~a") {
        return Err(RoutingSlugError::InvalidEscape("~a".to_string()));
    }
    Ok((decode_routing_component(model)?, account_id, effort))
}

pub fn parse_routing_slug(slug: &str) -> Result<RoutedModel, RoutingSlugError> {
    validate_raw_slug(slug)?;

    if let Some((prefix, rest)) = slug.split_once("--")
        && let Some(provider) = ProviderId::from_wire_prefix(prefix)
    {
        let (upstream_model, account_id, effort) = decode_canonical_body(rest)?;
        validate_routing_upstream(provider, &upstream_model)?;
        return Ok(RoutedModel {
            target: CanonicalModelRef {
                provider,
                upstream_model,
                account_id,
            },
            effort,
        });
    }

    parse_legacy_slug(slug)
}

pub fn parse_legacy_slug(slug: &str) -> Result<RoutedModel, RoutingSlugError> {
    validate_raw_slug(slug)?;

    if is_supported_gemini_model(slug) {
        return Ok(RoutedModel {
            target: CanonicalModelRef {
                provider: ProviderId::Gemini,
                upstream_model: slug.to_string(),
                account_id: None,
            },
            effort: None,
        });
    }

    if let Some(requested) = opencode_go_upstream_model(slug) {
        let (upstream, suffix) = split_opencode_go_effort_suffix(requested);
        return Ok(RoutedModel {
            target: CanonicalModelRef {
                provider: ProviderId::OpenCodeGo,
                upstream_model: upstream.to_string(),
                account_id: None,
            },
            effort: suffix.and_then(RoutingEffort::parse_wire),
        });
    }

    if is_ollama_model(slug) {
        return Ok(RoutedModel {
            target: CanonicalModelRef {
                provider: ProviderId::Ollama,
                upstream_model: slug.to_string(),
                account_id: None,
            },
            effort: None,
        });
    }

    if is_codex_model(slug) {
        return Ok(RoutedModel {
            target: CanonicalModelRef {
                provider: ProviderId::OpenAiCodex,
                upstream_model: slug.to_string(),
                account_id: None,
            },
            effort: None,
        });
    }

    Err(RoutingSlugError::UnknownProvider(slug.to_string()))
}

#[cfg(test)]
mod tests;
