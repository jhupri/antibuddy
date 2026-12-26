use std::io::{BufRead, Write};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use companion_ui::{CompanionUiServer, EMBEDDED_UI_HTML};
use http::{Method, Request, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::CliError;
use crate::sidecar_ui::build_sidecar_ui_router;

pub const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
pub const MCP_DASHBOARD_URI: &str = "ui://antibuddy/dashboard.html";
pub const MCP_DASHBOARD_MIME_TYPE: &str = "text/html;profile=mcp-app";
pub const MCP_OPEN_DASHBOARD_TOOL: &str = "open_dashboard";
pub const MCP_ANTIBUDDY_RPC_TOOL: &str = "antibuddy_rpc";

const ALLOWED_RPC_TOOLS: &[&str] = &[
    "get_settings",
    "get_usage",
    "save_settings",
    "test_connection",
    "get_ollama_local_models",
    "get_openrouter_models",
    "get_openrouter_key",
    "set_launcher_integration",
    "get_opencode_go",
    "save_opencode_go",
    "test_opencode_go",
    "start_codex_login",
    "cancel_codex_login",
    "complete_codex_login",
    "disconnect_codex",
    "get_update_status",
    "check_update",
    "start_upgrade",
    "reopen_with_companion",
    "cancel_reopen_with_companion",
];

fn jsonrpc_result(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
}

fn jsonrpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message,
        },
    })
}

pub fn handle_mcp_message(raw_line: &str) -> Option<Value> {
    handle_mcp_message_with_router(raw_line, None)
}

fn dispatch_rpc_call(
    id: Value,
    arguments: Option<&Value>,
    router_ctx: Option<(&tokio::runtime::Handle, &Router)>,
) -> Value {
    let Some(tool) = arguments
        .and_then(|a| a.get("tool"))
        .and_then(Value::as_str)
    else {
        return jsonrpc_error(id, -32602, "Missing required string parameter: tool");
    };

    if !ALLOWED_RPC_TOOLS.contains(&tool) {
        return jsonrpc_error(id, -32602, &format!("Unknown RPC tool: {tool}"));
    }

    let Some((handle, router)) = router_ctx else {
        return jsonrpc_error(id, -32603, "MCP RPC router is not initialized");
    };

    let rpc_args = arguments
        .and_then(|a| a.get("args"))
        .filter(|v| !v.is_null())
        .cloned()
        .unwrap_or_else(|| json!({}));

    let body_bytes = match serde_json::to_vec(&rpc_args) {
        Ok(bytes) => bytes,
        Err(err) => {
            return jsonrpc_error(id, -32602, &format!("Invalid RPC args: {err}"));
        }
    };

    let req = match Request::builder()
        .method(Method::POST)
        .uri(format!("/_api/{tool}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body_bytes))
    {
        Ok(req) => req,
        Err(err) => {
            return jsonrpc_error(id, -32603, &format!("Failed to build RPC request: {err}"));
        }
    };

    let router = router.clone();
    let result = handle.block_on(async move {
        let resp = match router.oneshot(req).await {
            Ok(resp) => resp,
            Err(err) => match err {},
        };
        let status = resp.status();
        let bytes = resp
            .into_body()
            .collect()
            .await
            .map_err(|err| format!("Failed to read RPC response body: {err}"))?
            .to_bytes();
        let resp_json: Value = if bytes.is_empty() {
            json!({})
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(
                |_| json!({ "error": String::from_utf8_lossy(&bytes).into_owned() }),
            )
        };
        Ok::<_, String>((status, resp_json))
    });

    match result {
        Ok((status, resp_json)) => jsonrpc_result(
            id,
            json!({
                "content": [
                    {
                        "type": "text",
                        "text": "ok"
                    }
                ],
                "structuredContent": resp_json,
                "isError": !status.is_success()
            }),
        ),
        Err(err) => jsonrpc_error(id, -32603, &err),
    }
}

pub(crate) fn handle_mcp_message_with_router(
    raw_line: &str,
    router_ctx: Option<(&tokio::runtime::Handle, &Router)>,
) -> Option<Value> {
    let trimmed = raw_line.trim();
    if trimmed.is_empty() {
        return None;
    }

    let req: Value = match serde_json::from_str(trimmed) {
        Ok(val) => val,
        Err(_) => return Some(jsonrpc_error(Value::Null, -32700, "Parse error")),
    };

    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let id = req.get("id").cloned();

    if method == "notifications/initialized" || id.is_none() || id.as_ref() == Some(&Value::Null) {
        return None;
    }
    let id = id.expect("checked is_some");

    let params = req.get("params");

    let response = match method {
        "initialize" => jsonrpc_result(
            id,
            json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {
                    "tools": {},
                    "resources": {}
                },
                "serverInfo": {
                    "name": "antibuddy",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }),
        ),
        "tools/list" => jsonrpc_result(
            id,
            json!({
                "tools": [
                    {
                        "name": MCP_OPEN_DASHBOARD_TOOL,
                        "title": "AntiBuddy",
                        "description": "Open the AntiBuddy dashboard in full-screen sidebar or sidecar pane",
                        "inputSchema": {
                            "type": "object",
                            "properties": {}
                        },
                        "_meta": {
                            "ui": {
                                "resourceUri": MCP_DASHBOARD_URI
                            },
                            "com.google.antigravity/ui": {
                                "entrypoints": [
                                    {
                                        "type": "global",
                                        "title": "AntiBuddy Dashboard"
                                    }
                                ]
                            }
                        }
                    },
                    {
                        "name": MCP_ANTIBUDDY_RPC_TOOL,
                        "title": "AntiBuddy RPC",
                        "description": "Internal UI bridge for AntiBuddy dashboard actions",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "tool": { "type": "string" },
                                "args": { "type": "object" }
                            },
                            "required": ["tool"]
                        },
                        "_meta": {
                            "ui": {
                                "visibility": ["app"]
                            }
                        }
                    }
                ]
            }),
        ),
        "tools/call" => {
            let name = params
                .and_then(|p| p.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if name == MCP_OPEN_DASHBOARD_TOOL {
                jsonrpc_result(
                    id,
                    json!({
                        "content": [
                            {
                                "type": "text",
                                "text": "AntiBuddy dashboard ready."
                            }
                        ],
                        "isError": false
                    }),
                )
            } else if name == MCP_ANTIBUDDY_RPC_TOOL {
                let arguments = params.and_then(|p| p.get("arguments"));
                dispatch_rpc_call(id, arguments, router_ctx)
            } else {
                jsonrpc_error(id, -32602, &format!("Unknown tool: {name}"))
            }
        }
        "resources/list" => jsonrpc_result(
            id,
            json!({
                "resources": [
                    {
                        "uri": MCP_DASHBOARD_URI,
                        "name": "AntiBuddy Dashboard",
                        "mimeType": MCP_DASHBOARD_MIME_TYPE,
                        "_meta": {
                            "ui": {
                                "prefersBorder": false
                            }
                        }
                    }
                ]
            }),
        ),
        "resources/read" => {
            let uri = params
                .and_then(|p| p.get("uri"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if uri == MCP_DASHBOARD_URI {
                jsonrpc_result(
                    id,
                    json!({
                        "contents": [
                            {
                                "uri": MCP_DASHBOARD_URI,
                                "mimeType": MCP_DASHBOARD_MIME_TYPE,
                                "text": EMBEDDED_UI_HTML
                            }
                        ]
                    }),
                )
            } else {
                jsonrpc_error(id, -32602, &format!("Unknown resource URI: {uri}"))
            }
        }
        _ => jsonrpc_error(id, -32601, &format!("Method not found: {method}")),
    };

    Some(response)
}

pub fn run_mcp_stdio<R: BufRead, W: Write>(reader: R, writer: &mut W) -> Result<(), CliError> {
    run_mcp_stdio_with_router(reader, writer, None)
}

pub(crate) fn run_mcp_stdio_with_router<R: BufRead, W: Write>(
    reader: R,
    writer: &mut W,
    router_ctx: Option<(&tokio::runtime::Handle, &Router)>,
) -> Result<(), CliError> {
    for line in reader.lines() {
        let line = line?;
        if let Some(response) = handle_mcp_message_with_router(&line, router_ctx) {
            let serialized = serde_json::to_string(&response)
                .map_err(|err| CliError::Serialization(err.to_string()))?;
            writeln!(writer, "{serialized}")?;
            writer.flush()?;
        }
    }
    Ok(())
}

pub fn run_mcp() -> Result<(), CliError> {
    let rt = tokio::runtime::Runtime::new()?;
    let config_path = crate::resolve_cli_config_path(None)?;
    let ui = Arc::new(CompanionUiServer::new(config_path)?);
    let router = build_sidecar_ui_router(ui, None);

    let stdin = std::io::stdin().lock();
    let mut stdout = std::io::stdout().lock();
    run_mcp_stdio_with_router(stdin, &mut stdout, Some((rt.handle(), &router)))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::sync::Arc;

    use companion_ui::CompanionUiServer;
    use serde_json::Value;

    use super::{
        MCP_ANTIBUDDY_RPC_TOOL, MCP_DASHBOARD_MIME_TYPE, MCP_DASHBOARD_URI,
        MCP_OPEN_DASHBOARD_TOOL, MCP_PROTOCOL_VERSION, handle_mcp_message,
        handle_mcp_message_with_router, run_mcp_stdio,
    };
    use crate::sidecar_ui::build_sidecar_ui_router;

    #[test]
    fn initialize_returns_protocol_capabilities_and_server_info() {
        let resp = handle_mcp_message(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
        )
        .expect("initialize response");
        assert_eq!(resp["jsonrpc"], "2.0");
        assert_eq!(resp["id"], 1);
        assert_eq!(resp["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);
        assert!(resp["result"]["capabilities"]["tools"].is_object());
        assert!(resp["result"]["capabilities"]["resources"].is_object());
        assert_eq!(resp["result"]["serverInfo"]["name"], "antibuddy");
        assert_eq!(
            resp["result"]["serverInfo"]["version"],
            env!("CARGO_PKG_VERSION")
        );
    }

    #[test]
    fn notifications_initialized_returns_no_response() {
        assert!(
            handle_mcp_message(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
                .is_none()
        );
    }

    #[test]
    fn tools_list_includes_global_dashboard_and_app_only_rpc_tool() {
        let resp = handle_mcp_message(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
            .expect("tools/list response");
        let tools = resp["result"]["tools"].as_array().expect("tools array");
        assert_eq!(tools.len(), 2);

        let dashboard = &tools[0];
        assert_eq!(dashboard["name"], MCP_OPEN_DASHBOARD_TOOL);
        assert_eq!(dashboard["title"], "AntiBuddy");
        assert_eq!(dashboard["_meta"]["ui"]["resourceUri"], MCP_DASHBOARD_URI);

        let entrypoints = dashboard["_meta"]["com.google.antigravity/ui"]["entrypoints"]
            .as_array()
            .expect("entrypoints array");
        assert_eq!(entrypoints.len(), 1);
        assert_eq!(entrypoints[0]["type"], "global");
        assert_eq!(entrypoints[0]["title"], "AntiBuddy Dashboard");

        let rpc = &tools[1];
        assert_eq!(rpc["name"], MCP_ANTIBUDDY_RPC_TOOL);
        assert_eq!(rpc["title"], "AntiBuddy RPC");
        assert_eq!(
            rpc["description"],
            "Internal UI bridge for AntiBuddy dashboard actions"
        );
        assert_eq!(rpc["inputSchema"]["type"], "object");
        assert_eq!(rpc["inputSchema"]["required"], serde_json::json!(["tool"]));
        assert_eq!(rpc["_meta"]["ui"]["visibility"], serde_json::json!(["app"]));
    }

    #[test]
    fn tools_call_antibuddy_rpc_rejects_unknown_tool() {
        let resp = handle_mcp_message(
            r#"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"antibuddy_rpc","arguments":{"tool":"delete_everything"}}}"#,
        )
        .expect("tools/call response");
        assert_eq!(resp["id"], 10);
        assert_eq!(resp["error"]["code"], -32602);
        assert!(
            resp["error"]["message"]
                .as_str()
                .expect("error message")
                .contains("delete_everything")
        );
    }

    #[test]
    fn tools_call_antibuddy_rpc_dispatches_get_settings_in_process() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        let ui =
            Arc::new(CompanionUiServer::new(dir.path().join("config.json")).expect("ui server"));
        let router = build_sidecar_ui_router(ui, None);

        let resp = handle_mcp_message_with_router(
            r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"antibuddy_rpc","arguments":{"tool":"get_settings"}}}"#,
            Some((rt.handle(), &router)),
        )
        .expect("tools/call response");

        assert_eq!(resp["id"], 11);
        assert_eq!(resp["result"]["isError"], false);
        assert_eq!(resp["result"]["content"][0]["type"], "text");
        assert_eq!(resp["result"]["content"][0]["text"], "ok");
        assert!(resp["result"]["structuredContent"].is_object());
        assert!(resp["result"]["structuredContent"].get("config").is_some());
        assert_eq!(
            resp["result"]["structuredContent"]["binary_version"],
            env!("CARGO_PKG_VERSION")
        );
    }

    #[test]
    fn tools_call_open_dashboard_returns_ready_text() {
        let resp = handle_mcp_message(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"open_dashboard","arguments":{}}}"#,
        )
        .expect("tools/call response");
        assert_eq!(resp["id"], 3);
        assert_eq!(resp["result"]["isError"], false);
        let content = resp["result"]["content"].as_array().expect("content array");
        assert_eq!(content.len(), 1);
        assert_eq!(content[0]["type"], "text");
        assert_eq!(content[0]["text"], "AntiBuddy dashboard ready.");
    }

    #[test]
    fn resources_list_and_read_return_embedded_dashboard_html() {
        let list_resp = handle_mcp_message(r#"{"jsonrpc":"2.0","id":4,"method":"resources/list"}"#)
            .expect("resources/list response");
        let resources = list_resp["result"]["resources"]
            .as_array()
            .expect("resources array");
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0]["uri"], MCP_DASHBOARD_URI);
        assert_eq!(resources[0]["name"], "AntiBuddy Dashboard");
        assert_eq!(resources[0]["mimeType"], MCP_DASHBOARD_MIME_TYPE);
        assert_eq!(resources[0]["_meta"]["ui"]["prefersBorder"], false);

        let read_resp = handle_mcp_message(
            r#"{"jsonrpc":"2.0","id":5,"method":"resources/read","params":{"uri":"ui://antibuddy/dashboard.html"}}"#,
        )
        .expect("resources/read response");
        let contents = read_resp["result"]["contents"]
            .as_array()
            .expect("contents array");
        assert_eq!(contents.len(), 1);
        assert_eq!(contents[0]["uri"], MCP_DASHBOARD_URI);
        assert_eq!(contents[0]["mimeType"], MCP_DASHBOARD_MIME_TYPE);
        let html = contents[0]["text"].as_str().expect("html text");
        assert!(!html.trim().is_empty());
        assert!(html.contains("<html") || html.contains("<!doctype") || html.contains("<!DOCTYPE"));
    }

    #[test]
    fn run_mcp_stdio_streams_newline_delimited_json_and_skips_notifications() {
        let input = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "\n",
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            "\n",
        );
        let mut out = Vec::new();
        run_mcp_stdio(Cursor::new(input.as_bytes()), &mut out).expect("run_mcp_stdio");
        let text = String::from_utf8(out).expect("utf8 output");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        let first: Value = serde_json::from_str(lines[0]).expect("parse line 0");
        let second: Value = serde_json::from_str(lines[1]).expect("parse line 1");
        assert_eq!(first["id"], 1);
        assert_eq!(second["id"], 2);
    }
}
