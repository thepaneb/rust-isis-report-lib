//! Minimal Model Context Protocol server over stdio (feature `mcp`).
//!
//! Implements the JSON-RPC subset an MCP client needs: `initialize`, `ping`,
//! `tools/list` and `tools/call`. The tools wrap the library entry points, so
//! an agent can render reports without spawning the CLI.
//!
//! The transport is newline-delimited JSON: one message per line on stdin and
//! one response per line on stdout.

use std::io::{BufRead, Write};

use indexmap::IndexMap;

use crate::error::{Error, Result};
use crate::value::Value;

/// The MCP revision spoken when the client does not ask for another one.
pub const PROTOCOL_VERSION: &str = "2025-06-18";

/// Handle one JSON-RPC message.
///
/// Returns the response, or `None` for notifications (messages without an
/// `id`, such as `notifications/initialized`).
pub fn handle(message: &Value) -> Option<Value> {
    let id = message.get("id").cloned();
    let method = message.get("method").and_then(Value::as_str).unwrap_or_default();
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let id = id?;
    let response = match method {
        "initialize" => {
            let requested = params.get("protocolVersion").and_then(Value::as_str);
            let version = requested.unwrap_or(PROTOCOL_VERSION);
            success(
                &id,
                Value::Object(IndexMap::from([
                    ("protocolVersion".to_string(), Value::String(version.to_string())),
                    (
                        "capabilities".to_string(),
                        Value::Object(IndexMap::from([("tools".to_string(), Value::Object(IndexMap::new()))])),
                    ),
                    (
                        "serverInfo".to_string(),
                        Value::Object(IndexMap::from([
                            ("name".to_string(), Value::String("isis-report".to_string())),
                            ("version".to_string(), Value::String(env!("CARGO_PKG_VERSION").to_string())),
                        ])),
                    ),
                ])),
            )
        }
        "ping" => success(&id, Value::Object(IndexMap::new())),
        "tools/list" => success(&id, Value::Object(IndexMap::from([("tools".to_string(), Value::Array(tools()))]))),
        "tools/call" => match call_tool(&params) {
            Ok(text) => success(
                &id,
                Value::Object(IndexMap::from([
                    (
                        "content".to_string(),
                        Value::Array(vec![Value::Object(IndexMap::from([
                            ("type".to_string(), Value::String("text".to_string())),
                            ("text".to_string(), Value::String(text)),
                        ]))]),
                    ),
                    ("isError".to_string(), Value::Bool(false)),
                ])),
            ),
            Err(error) => success(
                &id,
                Value::Object(IndexMap::from([
                    (
                        "content".to_string(),
                        Value::Array(vec![Value::Object(IndexMap::from([
                            ("type".to_string(), Value::String("text".to_string())),
                            ("text".to_string(), Value::String(error.to_string())),
                        ]))]),
                    ),
                    ("isError".to_string(), Value::Bool(true)),
                ])),
            ),
        },
        other => Value::Object(IndexMap::from([
            ("jsonrpc".to_string(), Value::String("2.0".to_string())),
            ("id".to_string(), id.clone()),
            (
                "error".to_string(),
                Value::Object(IndexMap::from([
                    ("code".to_string(), Value::Int(-32601)),
                    ("message".to_string(), Value::String(format!("Method not found: {other:?}"))),
                ])),
            ),
        ])),
    };
    Some(response)
}

fn success(id: &Value, result: Value) -> Value {
    Value::Object(IndexMap::from([
        ("jsonrpc".to_string(), Value::String("2.0".to_string())),
        ("id".to_string(), id.clone()),
        ("result".to_string(), result),
    ]))
}

fn schema(properties: &[(&str, &str, bool)], required: &[&str]) -> Value {
    let mut fields = IndexMap::new();
    for (name, kind, _) in properties {
        fields.insert(
            (*name).to_string(),
            Value::Object(IndexMap::from([("type".to_string(), Value::String((*kind).to_string()))])),
        );
    }
    Value::Object(IndexMap::from([
        ("type".to_string(), Value::String("object".to_string())),
        ("properties".to_string(), Value::Object(fields)),
        (
            "required".to_string(),
            Value::Array(required.iter().map(|name| Value::String((*name).to_string())).collect()),
        ),
    ]))
}

fn tool(name: &str, description: &str, properties: &[(&str, &str, bool)], required: &[&str]) -> Value {
    Value::Object(IndexMap::from([
        ("name".to_string(), Value::String(name.to_string())),
        ("description".to_string(), Value::String(description.to_string())),
        ("inputSchema".to_string(), schema(properties, required)),
    ]))
}

fn tools() -> Vec<Value> {
    let payload = [("payload", "string", true)];
    let mut items = vec![
        tool(
            "render_html",
            "Render the report HTML for a JSON payload (no browser needed).",
            &payload,
            &["payload"],
        ),
        tool("render_text", "Render the visible-only plain-text export.", &payload, &["payload"]),
        tool("generate_csv", "Generate CSV text for a JSON payload.", &payload, &["payload"]),
        tool(
            "generate_markdown",
            "Generate GitHub-flavored Markdown for a JSON payload.",
            &payload,
            &["payload"],
        ),
        tool(
            "generate_json",
            "Generate a JSON dataset export for a JSON payload.",
            &payload,
            &["payload"],
        ),
        tool(
            "generate_jsonl",
            "Generate JSON Lines rows for a JSON payload.",
            &payload,
            &["payload"],
        ),
        tool(
            "render_chart",
            "Render an SVG chart from a chart spec object (kind, labels, values, ...).",
            &[("spec", "object", true)],
            &["spec"],
        ),
    ];
    #[cfg(feature = "xlsx")]
    items.push(tool(
        "export_xlsx",
        "Generate a base64-encoded .xlsx workbook for a JSON payload.",
        &payload,
        &["payload"],
    ));
    #[cfg(feature = "parquet")]
    items.push(tool(
        "write_parquet",
        "Generate a base64-encoded Parquet file for one table of a JSON payload.",
        &[("payload", "string", true), ("table", "string", false)],
        &["payload"],
    ));
    items.push(tool("payload_schema", "Return the JSON Schema of the report payload.", &[], &[]));
    items
}

fn call_tool(params: &Value) -> Result<String> {
    let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
    let arguments = params.get("arguments").cloned().unwrap_or(Value::Null);
    if name == "payload_schema" {
        return serde_json::to_string_pretty(&crate::inputs::payload_schema())
            .map_err(|error| Error::message(format!("Cannot serialize the schema: {error}")));
    }
    if name == "render_chart" {
        let spec = match arguments.get("spec").cloned().unwrap_or(Value::Null) {
            Value::String(text) => Value::from_json(
                serde_json::from_str::<serde_json::Value>(&text)
                    .map_err(|error| Error::option(format!("Invalid chart spec JSON: {error}")))?,
            ),
            other => other,
        };
        let object = spec
            .as_object()
            .ok_or_else(|| Error::option("Missing chart spec (a JSON object is required)"))?;
        return crate::charts::build_chart(object);
    }
    let payload_text = arguments.get("payload").and_then(Value::as_str).unwrap_or_default();
    let payload = parse_payload(payload_text)?;
    match name {
        "render_html" => crate::api::render_html(&payload, None, "tabular.jinja", false, None),
        "render_text" => crate::api::render_text(&payload, true, None),
        "generate_csv" => crate::api::generate_csv(&payload, ',', false, None),
        "generate_markdown" => crate::api::generate_markdown(&payload, None),
        "generate_json" => crate::api::generate_json(&payload, None),
        "generate_jsonl" => crate::api::generate_jsonl(&payload, None),
        "export_xlsx" => {
            let bytes = crate::api::generate_xlsx(&payload, None)?;
            Ok(base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &bytes))
        }
        "write_parquet" => {
            let table = arguments.get("table").and_then(Value::as_str).filter(|table| !table.is_empty());
            let bytes = crate::api::generate_parquet(&payload, table, None)?;
            Ok(base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &bytes))
        }
        other => Err(Error::option(format!("Unknown tool: {other:?}"))),
    }
}

/// Build a payload value from a JSON string.
pub fn parse_payload(text: &str) -> Result<Value> {
    if text.trim().is_empty() {
        return Err(Error::option("Missing payload (a JSON document is required)"));
    }
    crate::inputs::from_json_str(text, None, None)
}

/// Serve MCP over a reader/writer pair (normally stdin/stdout).
pub fn serve(reader: impl BufRead, mut writer: impl Write) -> Result<()> {
    for line in reader.lines() {
        let line = line.map_err(Error::from)?;
        if line.trim().is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(&line) {
            Ok(message) => message,
            Err(error) => {
                writeln!(
                    writer,
                    "{}",
                    serde_json::json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("Parse error: {error}")}})
                )
                .map_err(Error::from)?;
                writer.flush().map_err(Error::from)?;
                continue;
            }
        };
        if let Some(response) = handle(&message) {
            writeln!(writer, "{}", response.to_json()).map_err(Error::from)?;
            writer.flush().map_err(Error::from)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn value(value: serde_json::Value) -> Value {
        Value::from_json(value)
    }

    #[test]
    fn initialize_reports_the_protocol_and_tools() {
        let response = handle(&value(
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}),
        ))
        .unwrap();
        assert_eq!(
            response
                .get("result")
                .and_then(|result| result.get("protocolVersion"))
                .and_then(Value::as_str),
            Some("2025-06-18")
        );
        assert_eq!(
            response
                .get("result")
                .and_then(|result| result.get("serverInfo"))
                .and_then(|info| info.get("name"))
                .and_then(Value::as_str),
            Some("isis-report")
        );

        let response = handle(&value(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}))).unwrap();
        let tools = response
            .get("result")
            .and_then(|result| result.get("tools"))
            .and_then(Value::as_array)
            .unwrap();
        let expected_tools = 8 + usize::from(cfg!(feature = "xlsx")) + usize::from(cfg!(feature = "parquet"));
        assert_eq!(tools.len(), expected_tools);

        let notification = value(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        assert!(handle(&notification).is_none());

        let response = handle(&value(json!({"jsonrpc": "2.0", "id": 3, "method": "nope"}))).unwrap();
        assert_eq!(
            response.get("error").and_then(|error| error.get("code")).and_then(Value::as_i64),
            Some(-32601)
        );
    }

    #[test]
    fn tools_call_the_library() {
        let payload = json!({"meta": {"title": "Hi"}, "layout": {"a": {"label": "A"}}, "data": [{"a": 1}]}).to_string();
        let response = handle(&value(json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "render_html", "arguments": {"payload": payload}}}))).unwrap();
        let result = response.get("result").unwrap();
        assert_eq!(result.get("isError").and_then(Value::as_bool), Some(false));
        let text = result
            .get("content")
            .and_then(Value::as_array)
            .and_then(|items| items[0].get("text"))
            .and_then(Value::as_str)
            .unwrap();
        assert!(text.contains("Hi"), "{text}");

        let response = handle(&value(
            json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "render_html", "arguments": {"payload": "{"}}}),
        ))
        .unwrap();
        assert_eq!(
            response
                .get("result")
                .and_then(|result| result.get("isError"))
                .and_then(Value::as_bool),
            Some(true)
        );

        for (name, check) in [
            ("generate_markdown", "# Hi".to_string()),
            ("generate_json", "\"title\": \"Hi\"".to_string()),
            ("generate_jsonl", "\"meta\"".to_string()),
        ] {
            let call = json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "tools/call",
                "params": {"name": name, "arguments": {"payload": payload}}
            });
            let response = handle(&value(call)).unwrap();
            let result = response.get("result").unwrap();
            assert_eq!(result.get("isError").and_then(Value::as_bool), Some(false), "{name}");
            let text = result
                .get("content")
                .and_then(Value::as_array)
                .and_then(|items| items[0].get("text"))
                .and_then(Value::as_str)
                .unwrap();
            assert!(text.contains(&check), "{name}: {text}");
        }

        let response = handle(&value(json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {"name": "render_chart", "arguments": {"spec": {"kind": "funnel", "labels": ["A", "B"], "values": [2, 1]}}}
        })))
        .unwrap();
        let result = response.get("result").unwrap();
        assert_eq!(result.get("isError").and_then(Value::as_bool), Some(false));
        let text = result
            .get("content")
            .and_then(Value::as_array)
            .and_then(|items| items[0].get("text"))
            .and_then(Value::as_str)
            .unwrap();
        assert!(
            text.starts_with("<svg") && text.contains("<polygon") && text.contains("Funnel chart: A, B"),
            "{text}"
        );

        let response = handle(&value(json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": {"name": "render_chart", "arguments": {"spec": {"kind": "nope"}}}
        })))
        .unwrap();
        assert_eq!(
            response
                .get("result")
                .and_then(|result| result.get("isError"))
                .and_then(Value::as_bool),
            Some(true)
        );
    }

    #[cfg(feature = "xlsx")]
    #[test]
    fn export_xlsx_tool_returns_base64_workbook() {
        use base64::Engine as _;

        let payload = json!({"meta": {"title": "Hi"}, "data": [{"a": 1}]}).to_string();
        let response = handle(&value(json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "tools/call",
            "params": {"name": "export_xlsx", "arguments": {"payload": payload}}
        })))
        .unwrap();
        let result = response.get("result").unwrap();
        assert_eq!(result.get("isError").and_then(Value::as_bool), Some(false));
        let text = result
            .get("content")
            .and_then(Value::as_array)
            .and_then(|items| items[0].get("text"))
            .and_then(Value::as_str)
            .unwrap();
        let bytes = base64::engine::general_purpose::STANDARD.decode(text).unwrap();
        assert!(bytes.starts_with(b"PK"), "{text}");
    }

    #[cfg(feature = "parquet")]
    #[test]
    fn write_parquet_tool_returns_base64_table() {
        use base64::Engine as _;

        let payload = json!({"meta": {"title": "Hi"}, "data": [{"a": 1}, {"a": 2}]}).to_string();
        let response = handle(&value(json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {"name": "write_parquet", "arguments": {"payload": payload}}
        })))
        .unwrap();
        let result = response.get("result").unwrap();
        assert_eq!(result.get("isError").and_then(Value::as_bool), Some(false));
        let text = result
            .get("content")
            .and_then(Value::as_array)
            .and_then(|items| items[0].get("text"))
            .and_then(Value::as_str)
            .unwrap();
        let bytes = base64::engine::general_purpose::STANDARD.decode(text).unwrap();
        assert!(bytes.starts_with(b"PAR1"), "{text}");

        let response = handle(&value(json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {"name": "write_parquet", "arguments": {"payload": payload, "table": "nope"}}
        })))
        .unwrap();
        assert_eq!(
            response
                .get("result")
                .and_then(|result| result.get("isError"))
                .and_then(Value::as_bool),
            Some(true)
        );
    }
}
