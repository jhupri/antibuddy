use std::io::{BufRead, Write};

use companion_ui::EMBEDDED_UI_HTML;
use serde_json::{Value, json};

use crate::CliError;

pub const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
pub const MCP_DASHBOARD_URI: &str = "ui://antibuddy/dashboard.html";
pub const MCP_DASHBOARD_MIME_TYPE: &str = "text/html;profile=mcp-app";
pub const MCP_OPEN_DASHBOARD_TOOL: &str = "open_dashboard";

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

    if method == "notifications/initialized" || id.is_none() || id.as_ref() == Some(&Value::Null)
    {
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
                                        "type": "aux_pane",
                                        "title": "AntiBuddy",
                                        "hideFloatingComposer": true
                                    },
                                    {
                                        "type": "global",
                                        "title": "AntiBuddy"
                                    }
                                ]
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
    for line in reader.lines() {
        let line = line?;
        if let Some(response) = handle_mcp_message(&line) {
            let serialized = serde_json::to_string(&response)
                .map_err(|err| CliError::Serialization(err.to_string()))?;
            writeln!(writer, "{serialized}")?;
            writer.flush()?;
        }
    }
    Ok(())
}

pub fn run_mcp() -> Result<(), CliError> {
    let stdin = std::io::stdin().lock();
    let mut stdout = std::io::stdout().lock();
    run_mcp_stdio(stdin, &mut stdout)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use serde_json::Value;

    use super::{
        MCP_DASHBOARD_MIME_TYPE, MCP_DASHBOARD_URI, MCP_OPEN_DASHBOARD_TOOL, MCP_PROTOCOL_VERSION,
        handle_mcp_message, run_mcp_stdio,
    };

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
    fn tools_list_includes_aux_pane_and_global_entrypoints() {
        let resp = handle_mcp_message(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
            .expect("tools/list response");
        let tools = resp["result"]["tools"].as_array().expect("tools array");
        assert_eq!(tools.len(), 1);
        let tool = &tools[0];
        assert_eq!(tool["name"], MCP_OPEN_DASHBOARD_TOOL);
        assert_eq!(tool["title"], "AntiBuddy");
        assert_eq!(tool["_meta"]["ui"]["resourceUri"], MCP_DASHBOARD_URI);

        let entrypoints = tool["_meta"]["com.google.antigravity/ui"]["entrypoints"]
            .as_array()
            .expect("entrypoints array");
        assert_eq!(entrypoints.len(), 2);
        assert_eq!(entrypoints[0]["type"], "aux_pane");
        assert_eq!(entrypoints[0]["title"], "AntiBuddy");
        assert_eq!(entrypoints[0]["hideFloatingComposer"], true);
        assert_eq!(entrypoints[1]["type"], "global");
        assert_eq!(entrypoints[1]["title"], "AntiBuddy");
    }

    #[test]
    fn tools_call_open_dashboard_returns_ready_text() {
        let resp = handle_mcp_message(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"open_dashboard","arguments":{}}}"#,
        )
        .expect("tools/call response");
        assert_eq!(resp["id"], 3);
        assert_eq!(resp["result"]["isError"], false);
        let content = resp["result"]["content"]
            .as_array()
            .expect("content array");
        assert_eq!(content.len(), 1);
        assert_eq!(content[0]["type"], "text");
        assert_eq!(content[0]["text"], "AntiBuddy dashboard ready.");
    }

    #[test]
    fn resources_list_and_read_return_embedded_dashboard_html() {
        let list_resp =
            handle_mcp_message(r#"{"jsonrpc":"2.0","id":4,"method":"resources/list"}"#)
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
