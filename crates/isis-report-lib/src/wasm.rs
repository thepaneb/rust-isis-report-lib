//! `wasm-bindgen` entry points for the browser-free exports.
//!
//! Built for `wasm32-unknown-unknown` with the `wasm` feature; the PDF backend
//! is native-only. Payloads are JSON strings and errors are thrown as JS
//! exceptions carrying the error message.

use wasm_bindgen::prelude::*;

use crate::api;
use crate::error::Error;
use crate::inputs::from_json_str;
use crate::value::Value;

fn payload(json: &str) -> Result<Value, JsValue> {
    from_json_str(json, None, None).map_err(js_error)
}

fn js_error(error: Error) -> JsValue {
    JsValue::from_str(&error.to_string())
}

/// Render the intermediate HTML for a JSON payload.
#[wasm_bindgen(js_name = renderHtml)]
pub fn render_html(payload_json: &str) -> Result<String, JsValue> {
    api::render_html(&payload(payload_json)?, None, "tabular.jinja", false, None).map_err(js_error)
}

/// Render the visible-only, sanitized plain-text export for a JSON payload.
#[wasm_bindgen(js_name = renderText)]
pub fn render_text(payload_json: &str) -> Result<String, JsValue> {
    api::render_text(&payload(payload_json)?, true, None).map_err(js_error)
}

/// Generate CSV text for a JSON payload.
///
/// `delimiter` takes the first character of the string (default `,`).
#[wasm_bindgen(js_name = generateCsv)]
pub fn generate_csv(payload_json: &str, delimiter: Option<String>, bom: Option<bool>) -> Result<String, JsValue> {
    let delimiter = delimiter.and_then(|value| value.chars().next()).unwrap_or(',');
    api::generate_csv(&payload(payload_json)?, delimiter, bom.unwrap_or(false), None).map_err(js_error)
}

/// Generate GitHub-flavored Markdown text for a JSON payload.
#[wasm_bindgen(js_name = generateMarkdown)]
pub fn generate_markdown(payload_json: &str) -> Result<String, JsValue> {
    api::generate_markdown(&payload(payload_json)?, None).map_err(js_error)
}

/// Generate a JSON dataset document for a JSON payload.
#[wasm_bindgen(js_name = generateJson)]
pub fn generate_json(payload_json: &str) -> Result<String, JsValue> {
    api::generate_json(&payload(payload_json)?, None).map_err(js_error)
}

/// Generate JSON Lines rows for a JSON payload.
#[wasm_bindgen(js_name = generateJsonl)]
pub fn generate_jsonl(payload_json: &str) -> Result<String, JsValue> {
    api::generate_jsonl(&payload(payload_json)?, None).map_err(js_error)
}

/// Generate an XLSX workbook for a JSON payload.
#[cfg(feature = "xlsx")]
#[wasm_bindgen(js_name = generateXlsx)]
pub fn generate_xlsx(payload_json: &str) -> Result<Vec<u8>, JsValue> {
    api::generate_xlsx(&payload(payload_json)?, None).map_err(js_error)
}

/// JSON Schema of the payload, as a JSON string.
#[wasm_bindgen(js_name = payloadSchema)]
pub fn payload_schema() -> Result<String, JsValue> {
    serde_json::to_string_pretty(&crate::inputs::payload_schema()).map_err(|error| JsValue::from_str(&error.to_string()))
}

#[cfg(test)]
mod tests {
    use wasm_bindgen_test::wasm_bindgen_test;

    use super::*;

    const PAYLOAD: &str = r#"{"meta":{"title":"Hi"},"layout":{"a":{"label":"A"}},"data":[{"a":1}]}"#;

    #[wasm_bindgen_test]
    fn renders_html_from_json() {
        let html = render_html(PAYLOAD).unwrap();
        assert!(html.contains("Hi"), "{html}");
    }

    #[wasm_bindgen_test]
    fn renders_text_and_csv() {
        assert!(render_text(PAYLOAD).unwrap().contains('1'));
        let csv = generate_csv(PAYLOAD, Some(";".to_string()), Some(true)).unwrap();
        assert!(csv.contains('A'), "{csv}");
        assert!(csv.starts_with('\u{feff}'), "expected the BOM");
    }

    #[wasm_bindgen_test]
    fn exports_markdown_json_and_jsonl() {
        let markdown = generate_markdown(PAYLOAD).unwrap();
        assert!(markdown.starts_with("# Hi\n"), "{markdown}");
        let json = generate_json(PAYLOAD).unwrap();
        assert!(json.contains("\"title\": \"Hi\""), "{json}");
        let jsonl = generate_jsonl(PAYLOAD).unwrap();
        assert!(jsonl.contains("\"meta\""), "{jsonl}");
    }

    #[wasm_bindgen_test]
    fn exports_the_schema() {
        assert!(payload_schema().unwrap().contains("ReportPayload"));
    }

    #[wasm_bindgen_test]
    fn invalid_payloads_throw() {
        assert!(render_html("{").is_err());
    }
}
