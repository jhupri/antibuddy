use std::time::Duration;

use companion_core::{CustomProviderDialect, validate_base_url, validate_custom_model_id};
use serde::Deserialize;
use url::Url;

pub const CUSTOM_MODEL_DISCOVERY_TIMEOUT: Duration = Duration::from_secs(10);
pub const MAX_CUSTOM_MODELS_BODY_BYTES: usize = 256 * 1024;
const MAX_MODELS: usize = 2_000;
const MAX_ANTHROPIC_PAGES: usize = 10;
const ANTHROPIC_VERSION: &str = "2023-06-01";

#[derive(Debug, Clone)]
pub struct CustomModelDiscoveryRequest {
    pub dialect: CustomProviderDialect,
    pub base_url: String,
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CustomModelDiscoveryResult {
    pub models: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ModelsPage {
    data: Vec<ModelRow>,
    #[serde(default)]
    has_more: bool,
    #[serde(alias = "before_id")]
    last_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ModelRow {
    id: String,
}

pub async fn discover_custom_models(
    request: CustomModelDiscoveryRequest,
) -> Result<CustomModelDiscoveryResult, String> {
    validate_base_url(request.base_url.trim())
        .map_err(|_| "Invalid custom provider URL".to_string())?;
    let base = Url::parse(request.base_url.trim())
        .map_err(|_| "Invalid custom provider URL".to_string())?;
    let mut client_builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(CUSTOM_MODEL_DISCOVERY_TIMEOUT);
    if crate::gemini::url::is_loopback_url(&base) {
        client_builder = client_builder.no_proxy();
    }
    let client = client_builder
        .build()
        .map_err(|_| "Could not create model discovery client".to_string())?;
    let mut models = Vec::new();
    let mut cursor: Option<String> = None;
    let page_limit = if request.dialect == CustomProviderDialect::Anthropic {
        MAX_ANTHROPIC_PAGES
    } else {
        1
    };
    let api_key = request
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty());
    for _ in 0..page_limit {
        let url = build_models_url(&base, request.dialect, cursor.as_deref())?;
        let mut builder = client.get(url);
        match request.dialect {
            CustomProviderDialect::OpenAi => {
                if let Some(key) = api_key {
                    builder = builder.bearer_auth(key);
                }
            }
            CustomProviderDialect::Anthropic => {
                builder = builder.header("anthropic-version", ANTHROPIC_VERSION);
                if let Some(key) = api_key {
                    builder = builder.header("x-api-key", key);
                }
            }
        }
        let response = builder
            .send()
            .await
            .map_err(|err| format!("Custom provider model discovery request failed: {err}"))?;
        if !response.status().is_success() {
            return Err(format!(
                "Custom provider model discovery failed (HTTP {})",
                response.status().as_u16()
            ));
        }
        let body = read_bounded(response).await?;
        let page = parse_page(&body)?;
        for row in page.data {
            if validate_custom_model_id(&row.id).is_ok() && !models.contains(&row.id) {
                models.push(row.id);
                if models.len() >= MAX_MODELS {
                    return Ok(CustomModelDiscoveryResult { models });
                }
            }
        }
        if request.dialect != CustomProviderDialect::Anthropic || !page.has_more {
            break;
        }
        let Some(next) = page
            .last_id
            .filter(|id| validate_custom_model_id(id).is_ok())
        else {
            break;
        };
        if cursor.as_deref() == Some(next.as_str()) {
            break;
        }
        cursor = Some(next);
    }
    Ok(CustomModelDiscoveryResult { models })
}

fn build_models_url(
    base: &Url,
    dialect: CustomProviderDialect,
    cursor: Option<&str>,
) -> Result<Url, String> {
    let mut url = base.clone();
    url.set_query(None);
    url.set_fragment(None);
    let trimmed_path = url.path().trim_end_matches('/').to_owned();
    let models_path = if trimmed_path.ends_with("/models") {
        trimmed_path
    } else if trimmed_path.is_empty() || trimmed_path.ends_with("/v1") {
        if trimmed_path.is_empty() {
            "/v1/models".to_string()
        } else {
            format!("{trimmed_path}/models")
        }
    } else {
        match dialect {
            CustomProviderDialect::OpenAi => format!("{trimmed_path}/models"),
            CustomProviderDialect::Anthropic => format!("{trimmed_path}/v1/models"),
        }
    };
    url.set_path(&models_path);
    if url.cannot_be_a_base() {
        return Err("Invalid custom provider URL".to_string());
    }
    if let Some(before_id) = cursor {
        url.query_pairs_mut().append_pair("before_id", before_id);
    }
    Ok(url)
}

async fn read_bounded(mut response: reqwest::Response) -> Result<Vec<u8>, String> {
    if response
        .content_length()
        .is_some_and(|n| n > MAX_CUSTOM_MODELS_BODY_BYTES as u64)
    {
        return Err("Custom provider model response exceeds size limit".into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Could not read custom provider model response".to_string())?
    {
        if body.len().saturating_add(chunk.len()) > MAX_CUSTOM_MODELS_BODY_BYTES {
            return Err("Custom provider model response exceeds size limit".into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn parse_page(body: &[u8]) -> Result<ModelsPage, String> {
    serde_json::from_slice(body)
        .map_err(|_| "Custom provider returned an invalid model list".into())
}

#[cfg(test)]
fn parse_models(dialect: CustomProviderDialect, body: &[u8]) -> Result<Vec<String>, String> {
    let page = parse_page(body)?;
    let _ = dialect;
    let mut models = Vec::new();
    for row in page.data {
        if validate_custom_model_id(&row.id).is_ok() && !models.contains(&row.id) {
            models.push(row.id);
        }
    }
    Ok(models)
}

#[cfg(test)]
fn parse_anthropic_page(body: &[u8]) -> Result<ParsedAnthropicPage, String> {
    let page = parse_page(body)?;
    Ok(ParsedAnthropicPage {
        models: page
            .data
            .into_iter()
            .map(|row| row.id)
            .filter(|id| validate_custom_model_id(id).is_ok())
            .collect(),
        has_more: page.has_more,
        next_page_id: page
            .last_id
            .filter(|id| validate_custom_model_id(id).is_ok()),
    })
}

#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
struct ParsedAnthropicPage {
    models: Vec<String>,
    has_more: bool,
    next_page_id: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::{CustomModelDiscoveryRequest, discover_custom_models};
    use companion_core::CustomProviderDialect;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_one_shot_server(
        status_line: &'static str,
        body: &'static str,
    ) -> (String, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let n = socket.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let resp = format!(
                "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(resp.as_bytes()).await.unwrap();
            req
        });
        (format!("http://{addr}"), handle)
    }

    #[test]
    fn parses_and_deduplicates_safe_model_ids() {
        let models = super::parse_models(CustomProviderDialect::OpenAi, br#"{"data":[{"id":"gpt-4.1"},{"id":"org/model:latest"},{"id":"gpt-4.1"},{"id":"../bad"},{"id":""}]}"#).unwrap();
        assert_eq!(models, ["gpt-4.1", "org/model:latest"]);
    }

    #[test]
    fn anthropic_pagination_uses_only_opaque_cursor() {
        let result = super::parse_anthropic_page(br#"{"data":[{"id":"claude-3-7-sonnet"}],"has_more":true,"last_id":"model-9","next_page":"https://attacker.invalid/steal"}"#).unwrap();
        assert_eq!(result.models, ["claude-3-7-sonnet"]);
        assert!(result.has_more);
        assert_eq!(result.next_page_id.as_deref(), Some("model-9"));
    }

    #[tokio::test]
    async fn request_type_accepts_transient_credentials() {
        let _ = CustomModelDiscoveryRequest {
            dialect: CustomProviderDialect::OpenAi,
            base_url: "https://example.test/v1".into(),
            api_key: Some("transient-secret".into()),
        };
        let _ = discover_custom_models;
    }

    #[tokio::test]
    async fn rejects_non_loopback_http_urls() {
        let err = discover_custom_models(CustomModelDiscoveryRequest {
            dialect: CustomProviderDialect::OpenAi,
            base_url: "http://api.tokens.bd/v1".into(),
            api_key: Some("tok-secret".into()),
        })
        .await
        .unwrap_err();
        assert!(
            err.contains("Invalid custom provider URL"),
            "unexpected: {err}"
        );
    }

    #[tokio::test]
    async fn bare_root_and_subpath_urls_resolve_cleanly_and_respect_optional_auth() {
        // Bare root URL (no path / trailing slash) -> /v1/models, empty key omits Authorization
        let (base_bare, h_bare) =
            spawn_one_shot_server("200 OK", r#"{"data":[{"id":"magpie-pro"}]}"#).await;
        let res = discover_custom_models(CustomModelDiscoveryRequest {
            dialect: CustomProviderDialect::OpenAi,
            base_url: format!("{base_bare}/"),
            api_key: Some("   ".into()),
        })
        .await
        .unwrap();
        assert_eq!(res.models, ["magpie-pro"]);
        let req_bare = h_bare.await.unwrap();
        assert!(
            req_bare.starts_with("GET /v1/models HTTP/1.1\r\n"),
            "bare root should resolve to /v1/models, got:\n{req_bare}"
        );
        assert!(
            !req_bare.to_ascii_lowercase().contains("authorization:"),
            "empty/whitespace key must not emit Authorization header:\n{req_bare}"
        );

        // Explicit /v1/models -> /v1/models (no double /models), Bearer auth attached
        let (base_models, h_models) =
            spawn_one_shot_server("200 OK", r#"{"data":[{"id":"tok-model"}]}"#).await;
        let res = discover_custom_models(CustomModelDiscoveryRequest {
            dialect: CustomProviderDialect::OpenAi,
            base_url: format!("{base_models}/v1/models/"),
            api_key: Some("sk-tok-123".into()),
        })
        .await
        .unwrap();
        assert_eq!(res.models, ["tok-model"]);
        let req_models = h_models.await.unwrap();
        assert!(
            req_models.starts_with("GET /v1/models HTTP/1.1\r\n"),
            "explicit /v1/models/ should resolve to /v1/models, got:\n{req_models}"
        );
        assert!(
            req_models
                .to_ascii_lowercase()
                .contains("authorization: bearer sk-tok-123\r\n"),
            "Bearer header missing:\n{req_models}"
        );

        // Custom subpath -> /custom/models
        let (base_sub, h_sub) =
            spawn_one_shot_server("200 OK", r#"{"data":[{"id":"sub-model"}]}"#).await;
        let res = discover_custom_models(CustomModelDiscoveryRequest {
            dialect: CustomProviderDialect::OpenAi,
            base_url: format!("{base_sub}/custom/"),
            api_key: None,
        })
        .await
        .unwrap();
        assert_eq!(res.models, ["sub-model"]);
        let req_sub = h_sub.await.unwrap();
        assert!(
            req_sub.starts_with("GET /custom/models HTTP/1.1\r\n"),
            "custom subpath should resolve to /custom/models, got:\n{req_sub}"
        );
    }

    #[tokio::test]
    async fn discovery_blocks_http_redirects() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = socket.read(&mut buf).await;
            let resp = "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/steal\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            socket.write_all(resp.as_bytes()).await.unwrap();
        });
        let err = discover_custom_models(CustomModelDiscoveryRequest {
            dialect: CustomProviderDialect::OpenAi,
            base_url: format!("http://{addr}/v1"),
            api_key: Some("sk-secret".into()),
        })
        .await
        .unwrap_err();
        handle.await.unwrap();
        assert!(
            err.contains("HTTP 302"),
            "expected HTTP 302 failure, got: {err}"
        );
    }
}
