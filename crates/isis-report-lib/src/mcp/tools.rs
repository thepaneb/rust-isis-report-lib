use super::*;

pub(super) fn schema(properties: &[(&str, &str, bool)], required: &[&str]) -> Value {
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

pub(super) fn tool(name: &str, description: &str, properties: &[(&str, &str, bool)], required: &[&str]) -> Value {
    Value::Object(IndexMap::from([
        ("name".to_string(), Value::String(name.to_string())),
        ("description".to_string(), Value::String(description.to_string())),
        ("inputSchema".to_string(), schema(properties, required)),
    ]))
}

pub(super) fn tools() -> Vec<Value> {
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

pub(super) fn call_tool(params: &Value) -> Result<String> {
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

pub(super) fn optional_limit_argument(arguments: &Value, name: &str) -> Result<Option<usize>> {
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
pub(super) fn optional_u32_argument(arguments: &Value, name: &str, default: u32) -> Result<u32> {
    let Some(value) = arguments.get(name).filter(|value| !value.is_null()) else {
        return Ok(default);
    };
    crate::pyops::py_int(value)
        .ok()
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| Error::option_field(name, format!("Invalid {name} (expected a non-negative integer)")))
}
