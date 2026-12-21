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
                        Value::Object(IndexMap::from([
                            ("tools".to_string(), Value::Object(IndexMap::new())),
                            ("resources".to_string(), Value::Object(IndexMap::new())),
                            ("prompts".to_string(), Value::Object(IndexMap::new())),
                        ])),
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
        "resources/list" => success(
            &id,
            Value::Object(IndexMap::from([("resources".to_string(), Value::Array(resources()))])),
        ),
        "resources/read" => {
            let uri = params.get("uri").and_then(Value::as_str).unwrap_or_default();
            match resource_content(uri) {
                Some((mime_type, text)) => success(
                    &id,
                    Value::Object(IndexMap::from([(
                        "contents".to_string(),
                        Value::Array(vec![Value::Object(IndexMap::from([
                            ("uri".to_string(), Value::String(uri.to_string())),
                            ("mimeType".to_string(), Value::String(mime_type.to_string())),
                            ("text".to_string(), Value::String(text)),
                        ]))]),
                    )])),
                ),
                None => json_error(&id, -32602, format!("Unknown resource URI: {uri:?}")),
            }
        }
        "prompts/list" => success(
            &id,
            Value::Object(IndexMap::from([("prompts".to_string(), Value::Array(prompts()))])),
        ),
        "prompts/get" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
            match prompt_result(name, params.get("arguments")) {
                Ok(result) => success(&id, result),
                Err(message) => json_error(&id, -32602, message),
            }
        }
        other => json_error(&id, -32601, format!("Method not found: {other:?}")),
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

fn json_error(id: &Value, code: i64, message: String) -> Value {
    Value::Object(IndexMap::from([
        ("jsonrpc".to_string(), Value::String("2.0".to_string())),
        ("id".to_string(), id.clone()),
        (
            "error".to_string(),
            Value::Object(IndexMap::from([
                ("code".to_string(), Value::Int(code)),
                ("message".to_string(), Value::String(message)),
            ])),
        ),
    ]))
}

const SKILL_RESOURCE_URI: &str = "isis-report://skill";
const SCHEMA_RESOURCE_URI: &str = "isis-report://payload-schema";

fn resource_entry(uri: &str, name: &str, description: &str, mime_type: &str) -> Value {
    Value::Object(IndexMap::from([
        ("uri".to_string(), Value::String(uri.to_string())),
        ("name".to_string(), Value::String(name.to_string())),
        ("description".to_string(), Value::String(description.to_string())),
        ("mimeType".to_string(), Value::String(mime_type.to_string())),
    ]))
}

fn resources() -> Vec<Value> {
    vec![
        resource_entry(
            SKILL_RESOURCE_URI,
            "isis-report agent skill",
            "Bundled SKILL.md guide for coding assistants.",
            "text/markdown",
        ),
        resource_entry(
            SCHEMA_RESOURCE_URI,
            "report payload JSON Schema",
            "JSON Schema of the report payload.",
            "application/schema+json",
        ),
    ]
}

fn resource_content(uri: &str) -> Option<(&'static str, String)> {
    match uri {
        SKILL_RESOURCE_URI => Some(("text/markdown", crate::agent_skill().to_string())),
        SCHEMA_RESOURCE_URI => serde_json::to_string_pretty(&crate::inputs::payload_schema())
            .ok()
            .map(|text| ("application/schema+json", text)),
        _ => None,
    }
}

fn prompts() -> Vec<Value> {
    vec![Value::Object(IndexMap::from([
        ("name".to_string(), Value::String("render_report".to_string())),
        (
            "description".to_string(),
            Value::String("Guide an agent to build a valid payload and render it with the isis-report tools.".to_string()),
        ),
        (
            "arguments".to_string(),
            Value::Array(vec![Value::Object(IndexMap::from([
                ("name".to_string(), Value::String("format".to_string())),
                (
                    "description".to_string(),
                    Value::String("Requested output format (html, text, csv, markdown, json, jsonl, xlsx or parquet).".to_string()),
                ),
                ("required".to_string(), Value::Bool(false)),
            ]))]),
        ),
    ]))]
}

fn prompt_result(name: &str, arguments: Option<&Value>) -> std::result::Result<Value, String> {
    if name != "render_report" {
        return Err(format!("Unknown prompt: {name:?}"));
    }
    let format = arguments
        .and_then(|arguments| arguments.get("format"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|format| !format.is_empty())
        .unwrap_or("html");
    let text = format!(
        "You are preparing an isis-report-lib report. Read the {SKILL_RESOURCE_URI} and {SCHEMA_RESOURCE_URI} resources, build a valid JSON payload with matching meta layout and data, validate it, then call the matching MCP tool for the requested {format} output. Keep numbers, locale and currency consistent in meta."
    );
    Ok(Value::Object(IndexMap::from([
        (
            "description".to_string(),
            Value::String("Render a report with isis-report-lib".to_string()),
        ),
        (
            "messages".to_string(),
            Value::Array(vec![Value::Object(IndexMap::from([
                ("role".to_string(), Value::String("user".to_string())),
                (
                    "content".to_string(),
                    Value::Object(IndexMap::from([
                        ("type".to_string(), Value::String("text".to_string())),
                        ("text".to_string(), Value::String(text)),
                    ])),
                ),
            ]))]),
        ),
    ])))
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
        tool(
            "validate_payload",
            "Validate a JSON payload and its template and return one JSON report with the payload summary, effective limits, template variables/unknown variables and errors.",
            &[
                ("payload", "string", true),
                ("template_name", "string", false),
                ("template_dir", "string", false),
                ("max_rows", "integer", false),
                ("max_bytes", "integer", false),
            ],
            &["payload"],
        ),
        tool(
            "diff_payloads",
            "Compare the rendered output of two JSON payloads as a unified diff (html, csv, text, markdown, json or jsonl).",
            &[("left", "string", true), ("right", "string", true), ("format", "string", false)],
            &["left", "right"],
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
    #[cfg(feature = "barcode")]
    items.push(tool(
        "qr_code",
        "Generate a QR code as an SVG string from a value and optional scale, border, colors and error-correction level.",
        &[
            ("value", "string", true),
            ("scale", "integer", false),
            ("border", "integer", false),
            ("dark", "string", false),
            ("light", "string", false),
            ("error", "string", false),
        ],
        &["value"],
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
                    .map_err(|error| Error::option_field("spec", format!("Invalid chart spec JSON: {error}")))?,
            ),
            other => other,
        };
        let object = spec
            .as_object()
            .ok_or_else(|| Error::option_field("spec", "Missing chart spec (a JSON object is required)"))?;
        return crate::charts::build_chart(object);
    }
    #[cfg(feature = "barcode")]
    if name == "qr_code" {
        let value = match arguments.get("value") {
            Some(Value::Null) | None => return Err(Error::option_field("value", "Missing QR value (a value is required)")),
            Some(value) => value.clone(),
        };
        let scale = optional_u32_argument(&arguments, "scale", 4)?;
        let border = optional_u32_argument(&arguments, "border", 2)?;
        let dark = arguments.get("dark").and_then(Value::as_str).unwrap_or("#0A2F46");
        let light = arguments.get("light").and_then(Value::as_str).unwrap_or("#ffffff");
        let error = arguments.get("error").and_then(Value::as_str).unwrap_or("m");
        return crate::codes::qr_code(&value, scale, border, dark, light, error);
    }
    if name == "diff_payloads" {
        let left = parse_payload(arguments.get("left").and_then(Value::as_str).unwrap_or_default())?;
        let right = parse_payload(arguments.get("right").and_then(Value::as_str).unwrap_or_default())?;
        let format = arguments.get("format").and_then(Value::as_str).unwrap_or("html");
        let format = match format {
            "html" | "csv" | "text" | "markdown" | "json" | "jsonl" => format,
            other => {
                return Err(Error::option_field(
                    "format",
                    format!("Unknown diff format: {other} (expected html, csv, text, markdown, json or jsonl)"),
                ))
            }
        };
        let left = crate::api::render_diff_input(&left, format, ',')?;
        let right = crate::api::render_diff_input(&right, format, ',')?;
        if left == right {
            return Ok("identical".to_string());
        }
        return Ok(crate::api::unified_diff(&left, &right, 3, "left", "right"));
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
        "validate_payload" => {
            let template_name = arguments
                .get("template_name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .unwrap_or("tabular.jinja");
            let template_dir = arguments
                .get("template_dir")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|directory| !directory.is_empty());
            let max_rows = optional_limit_argument(&arguments, "max_rows")?;
            let max_bytes = optional_limit_argument(&arguments, "max_bytes")?;
            let limits = if max_rows.is_some() || max_bytes.is_some() {
                let mut limits = crate::payload::Limits::defaults();
                if let Some(rows) = max_rows {
                    limits = limits.with_max_rows(rows);
                }
                if let Some(bytes) = max_bytes {
                    limits = limits.with_max_bytes(bytes);
                }
                Some(limits)
            } else {
                None
            };
            let summary =
                crate::service::validate_project_summary(&payload, limits, template_name, template_dir.map(std::path::Path::new))?;
            serde_json::to_string_pretty(&summary.to_json())
                .map_err(|error| Error::message(format!("Cannot serialize the validation summary: {error}")))
        }
        "export_xlsx" => {
            let bytes = crate::api::generate_xlsx(&payload, None)?;
            Ok(base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &bytes))
        }
        "write_parquet" => {
            let table = arguments.get("table").and_then(Value::as_str).filter(|table| !table.is_empty());
            let bytes = crate::api::generate_parquet(&payload, table, None)?;
            Ok(base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &bytes))
        }
        other => Err(Error::option_field("name", format!("Unknown tool: {other:?}"))),
    }
}

fn optional_limit_argument(arguments: &Value, name: &str) -> Result<Option<usize>> {
    let Some(value) = arguments.get(name).filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let number = crate::pyops::py_int(value)
        .ok()
        .and_then(|value| usize::try_from(value).ok())
        .filter(|value| *value > 0)
        .ok_or_else(|| Error::option_field(name, format!("Invalid {name} (expected a positive integer)")))?;
    Ok(Some(number))
}

#[cfg(feature = "barcode")]
fn optional_u32_argument(arguments: &Value, name: &str, default: u32) -> Result<u32> {
    let Some(value) = arguments.get(name).filter(|value| !value.is_null()) else {
        return Ok(default);
    };
    crate::pyops::py_int(value)
        .ok()
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| Error::option_field(name, format!("Invalid {name} (expected a non-negative integer)")))
}

/// Build a payload value from a JSON string.
pub fn parse_payload(text: &str) -> Result<Value> {
    if text.trim().is_empty() {
        return Err(Error::option_field("payload", "Missing payload (a JSON document is required)"));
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
    fn serve_handles_blank_lines_parse_errors_and_notifications() {
        let input = "\nnot-json\n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n";
        let mut output = Vec::new();
        serve(std::io::Cursor::new(input), &mut output).unwrap();
        let text = String::from_utf8(output).unwrap();
        assert_eq!(text.lines().count(), 2, "{text}");
        assert!(text.contains("\"code\":-32700"), "{text}");
        assert!(text.contains("\"tools\""), "{text}");
    }

    #[test]
    fn schema_chart_and_invalid_tool_errors_are_reported() {
        let response = handle(&value(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {"name": "payload_schema", "arguments": {}}
        })))
        .unwrap();
        let schema = response
            .get("result")
            .and_then(|result| result.get("content"))
            .and_then(Value::as_array)
            .and_then(|items| items[0].get("text"))
            .and_then(Value::as_str)
            .unwrap();
        assert!(schema.contains("ReportPayload"), "{schema}");

        let spec = serde_json::json!({"kind": "bar", "labels": ["A"], "values": [1]}).to_string();
        let response = handle(&value(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {"name": "render_chart", "arguments": {"spec": spec}}
        })))
        .unwrap();
        let result = response.get("result").unwrap();
        assert_eq!(result.get("isError").and_then(Value::as_bool), Some(false));
        let svg = result
            .get("content")
            .and_then(Value::as_array)
            .and_then(|items| items[0].get("text"))
            .and_then(Value::as_str)
            .unwrap();
        assert!(svg.contains("<svg"), "{svg}");

        for arguments in [json!({"spec": "{"}), json!({}), json!({"spec": 5})] {
            let response = handle(&value(json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {"name": "render_chart", "arguments": arguments}
            })))
            .unwrap();
            let result = response.get("result").unwrap();
            assert_eq!(result.get("isError").and_then(Value::as_bool), Some(true), "{result:?}");
        }
        let response = handle(&value(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {"name": "unknown_tool", "arguments": {"payload": "{\"data\": []}"}}
        })))
        .unwrap();
        let text = response
            .get("result")
            .and_then(|result| result.get("content"))
            .and_then(Value::as_array)
            .and_then(|items| items[0].get("text"))
            .and_then(Value::as_str)
            .unwrap();
        assert!(text.contains("Unknown tool"), "{text}");
        assert!(parse_payload("   ").is_err());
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
        let expected_tools =
            10 + usize::from(cfg!(feature = "xlsx")) + usize::from(cfg!(feature = "parquet")) + usize::from(cfg!(feature = "barcode"));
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

    #[test]
    fn diff_payloads_tool_compares_rendered_outputs() {
        let left = json!({"meta": {"title": "A"}, "layout": {"a": {"label": "A"}}, "data": [{"a": 1}]}).to_string();
        let right = json!({"meta": {"title": "B"}, "layout": {"a": {"label": "A"}}, "data": [{"a": 1}]}).to_string();
        let response = handle(&value(json!({
            "jsonrpc": "2.0",
            "id": 22,
            "method": "tools/call",
            "params": {"name": "diff_payloads", "arguments": {"left": left, "right": right, "format": "csv"}}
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
        assert!(text.starts_with("--- left\n+++ right\n"), "{text}");
        assert!(text.contains("-# A") && text.contains("+# B"), "{text}");

        let response = handle(&value(json!({
            "jsonrpc": "2.0",
            "id": 23,
            "method": "tools/call",
            "params": {"name": "diff_payloads", "arguments": {"left": left, "right": left, "format": "json"}}
        })))
        .unwrap();
        let text = response
            .get("result")
            .and_then(|result| result.get("content"))
            .and_then(Value::as_array)
            .and_then(|items| items[0].get("text"))
            .and_then(Value::as_str)
            .unwrap();
        assert_eq!(text, "identical");

        let response = handle(&value(json!({
            "jsonrpc": "2.0",
            "id": 24,
            "method": "tools/call",
            "params": {"name": "diff_payloads", "arguments": {"left": left, "right": left, "format": "nope"}}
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

    #[test]
    fn validate_payload_tool_summarizes_the_payload() {
        let payload = json!({"meta": {"title": "Hi"}, "layout": {"a": {"label": "A"}}, "data": [{"a": 1}, {"a": 2}]}).to_string();
        let response = handle(&value(json!({
            "jsonrpc": "2.0",
            "id": 20,
            "method": "tools/call",
            "params": {"name": "validate_payload", "arguments": {"payload": payload}}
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
        let summary: serde_json::Value = serde_json::from_str(text).unwrap();
        assert_eq!(summary["valid"], true);
        assert_eq!(summary["title"], "Hi");
        assert_eq!(summary["tables"][0]["rows"], 2);
        assert_eq!(summary["template"]["name"], "tabular.jinja");
        assert_eq!(summary["template"]["valid"], true);
        assert!(summary["errors"].as_array().unwrap().is_empty());
        assert_eq!(summary["limits"]["max_rows"], 1_000_000);

        let response = handle(&value(json!({
            "jsonrpc": "2.0",
            "id": 21,
            "method": "tools/call",
            "params": {"name": "validate_payload", "arguments": {"payload": "{\"data\":\"nope\"}"}}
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

    #[test]
    fn validate_payload_tool_checks_template_and_limits() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join("bad.jinja"), "{{ mystery }}{{ dataset.groups }}").unwrap();
        std::fs::write(directory.path().join("good.jinja"), "{{ dataset.groups | length }}").unwrap();
        let template_dir = directory.path().to_str().unwrap().to_string();
        let payload = json!({"meta": {"title": "Hi"}, "layout": {"a": {"label": "A"}}, "data": [{"a": 1}]}).to_string();

        let response = handle(&value(json!({
            "jsonrpc": "2.0",
            "id": 22,
            "method": "tools/call",
            "params": {
                "name": "validate_payload",
                "arguments": {
                    "payload": payload,
                    "template_name": "bad.jinja",
                    "template_dir": template_dir,
                    "max_rows": 10,
                    "max_bytes": 4096
                }
            }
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
        let summary: serde_json::Value = serde_json::from_str(text).unwrap();
        assert_eq!(summary["valid"], false);
        assert_eq!(summary["title"], "Hi");
        assert_eq!(summary["limits"]["max_rows"], 10);
        assert_eq!(summary["limits"]["max_bytes"], 4096);
        assert_eq!(summary["template"]["name"], "bad.jinja");
        assert_eq!(summary["template"]["unknown_variables"][0], "mystery");
        assert_eq!(summary["errors"][0]["kind"], "template");

        let response = handle(&value(json!({
            "jsonrpc": "2.0",
            "id": 23,
            "method": "tools/call",
            "params": {
                "name": "validate_payload",
                "arguments": {
                    "payload": payload,
                    "template_name": "good.jinja",
                    "template_dir": template_dir
                }
            }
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
        let summary: serde_json::Value = serde_json::from_str(text).unwrap();
        assert_eq!(summary["valid"], true);
        assert_eq!(summary["template"]["name"], "good.jinja");

        let two_rows = json!({"meta": {"title": "Hi"}, "layout": {"a": {"label": "A"}}, "data": [{"a": 1}, {"a": 2}]}).to_string();
        let response = handle(&value(json!({
            "jsonrpc": "2.0",
            "id": 24,
            "method": "tools/call",
            "params": {
                "name": "validate_payload",
                "arguments": {"payload": two_rows, "max_rows": 1}
            }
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

    #[cfg(feature = "barcode")]
    #[test]
    fn qr_code_tool_renders_svg_and_validates_options() {
        let response = handle(&value(json!({
            "jsonrpc": "2.0",
            "id": 30,
            "method": "tools/call",
            "params": {
                "name": "qr_code",
                "arguments": {
                    "value": "hello",
                    "scale": 2,
                    "border": 1,
                    "dark": "#123456",
                    "light": "#ffffff",
                    "error": "h"
                }
            }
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
        assert!(text.starts_with("<svg"), "{text}");
        assert!(text.contains("aria-label=\"QR code\""), "{text}");
        assert!(text.contains("fill=\"#123456\""), "{text}");
        assert!(text.contains("width=\"46\" height=\"46\""), "{text}");

        for arguments in [
            json!({"value": "hello", "scale": 0}),
            json!({"value": "hello", "border": -1}),
            json!({"value": "hello", "error": "x"}),
            json!({"value": "hello", "dark": "bad color;"}),
            json!({"scale": 4}),
        ] {
            let response = handle(&value(json!({
                "jsonrpc": "2.0",
                "id": 31,
                "method": "tools/call",
                "params": {"name": "qr_code", "arguments": arguments}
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

    #[test]
    fn resources_and_prompts_are_exposed() {
        let response = handle(&value(json!({"jsonrpc": "2.0", "id": 12, "method": "initialize"}))).unwrap();
        let capabilities = response.get("result").and_then(|result| result.get("capabilities")).unwrap();
        assert!(capabilities.get("tools").is_some());
        assert!(capabilities.get("resources").is_some());
        assert!(capabilities.get("prompts").is_some());

        let response = handle(&value(json!({"jsonrpc": "2.0", "id": 13, "method": "resources/list"}))).unwrap();
        let resources = response
            .get("result")
            .and_then(|result| result.get("resources"))
            .and_then(Value::as_array)
            .unwrap();
        assert_eq!(resources.len(), 2);

        let response = handle(&value(
            json!({"jsonrpc": "2.0", "id": 14, "method": "resources/read", "params": {"uri": "isis-report://skill"}}),
        ))
        .unwrap();
        let text = response
            .get("result")
            .and_then(|result| result.get("contents"))
            .and_then(Value::as_array)
            .and_then(|contents| contents.first())
            .and_then(|content| content.get("text"))
            .and_then(Value::as_str)
            .unwrap();
        assert_eq!(text, crate::agent_skill());
        assert_eq!(
            response
                .get("result")
                .and_then(|result| result.get("contents"))
                .and_then(Value::as_array)
                .and_then(|contents| contents.first())
                .and_then(|content| content.get("mimeType"))
                .and_then(Value::as_str),
            Some("text/markdown")
        );

        let response = handle(&value(
            json!({"jsonrpc": "2.0", "id": 15, "method": "resources/read", "params": {"uri": "isis-report://payload-schema"}}),
        ))
        .unwrap();
        let schema_text = response
            .get("result")
            .and_then(|result| result.get("contents"))
            .and_then(Value::as_array)
            .and_then(|contents| contents.first())
            .and_then(|content| content.get("text"))
            .and_then(Value::as_str)
            .unwrap();
        assert!(schema_text.contains("ReportPayload"), "{schema_text}");

        let response = handle(&value(
            json!({"jsonrpc": "2.0", "id": 16, "method": "resources/read", "params": {"uri": "isis-report://nope"}}),
        ))
        .unwrap();
        assert_eq!(
            response.get("error").and_then(|error| error.get("code")).and_then(Value::as_i64),
            Some(-32602)
        );

        let response = handle(&value(json!({"jsonrpc": "2.0", "id": 17, "method": "prompts/list"}))).unwrap();
        let prompts = response
            .get("result")
            .and_then(|result| result.get("prompts"))
            .and_then(Value::as_array)
            .unwrap();
        assert_eq!(prompts.len(), 1);
        assert_eq!(prompts[0].get("name").and_then(Value::as_str), Some("render_report"));

        let response = handle(&value(
            json!({"jsonrpc": "2.0", "id": 18, "method": "prompts/get", "params": {"name": "render_report", "arguments": {"format": "markdown"}}}),
        ))
        .unwrap();
        let text = response
            .get("result")
            .and_then(|result| result.get("messages"))
            .and_then(Value::as_array)
            .and_then(|messages| messages.first())
            .and_then(|message| message.get("content"))
            .and_then(|content| content.get("text"))
            .and_then(Value::as_str)
            .unwrap();
        assert!(text.contains("isis-report://skill") && text.contains("markdown"), "{text}");

        let response = handle(&value(
            json!({"jsonrpc": "2.0", "id": 19, "method": "prompts/get", "params": {"name": "nope"}}),
        ))
        .unwrap();
        assert_eq!(
            response.get("error").and_then(|error| error.get("code")).and_then(Value::as_i64),
            Some(-32602)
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
