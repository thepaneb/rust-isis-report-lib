//! Security regressions: escaping, redaction, formula guards and fail-closed parsing.

use isis_report_lib::{build_report, generate_csv, prepare_report, render_html, Value};
use serde_json::json;

const SENTINEL: &str = "REDACT-ME-4f6b2c9d";
const PNG_1X1: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

fn render(payload: serde_json::Value) -> String {
    render_html(&Value::from_json(payload), None, "tabular.jinja", false, None).unwrap()
}

#[test]
fn html_escapes_untrusted_data() {
    let html = render(json!({
        "meta": {"title": "T"},
        "data": [{"a": "<script>alert(1)</script><img src=x onerror=alert(2)>"}]
    }));
    assert!(!html.contains("<script>alert(1)</script>"), "{html}");
    assert!(!html.contains("<img src=x"), "{html}");
    assert!(html.contains("&lt;script&gt;"), "{html}");
    assert!(html.contains("&lt;img"), "{html}");
}

#[test]
fn html_escapes_meta_labels_and_accents() {
    let html = render(json!({
        "meta": {"title": "<b>T</b>", "accent_color": "red\" onmouseover=\"alert(1)"},
        "layout": {"a": {"label": "A<script>", "format_mask": "str"}},
        "data": [{"a": "x"}]
    }));
    assert!(!html.contains("<script>"), "{html}");
    assert!(!html.contains("onmouseover=\"alert(1)"), "{html}");
    assert!(html.contains("&lt;script&gt;"), "{html}");
}

#[test]
fn charts_and_sparklines_stay_raw_svg() {
    let html = render(json!({
        "meta": {"title": "T"},
        "sections": [
            {"type": "chart", "title": "C", "chart": {"kind": "bar", "labels": ["A"], "values": [1]}}
        ]
    }));
    assert!(html.contains("<svg"), "{html}");
    assert!(!html.contains("&lt;svg"), "{html}");

    let sparkline = render(json!({
        "meta": {"title": "T"},
        "layout": {"t": {"label": "T", "format_mask": "sparkline"}},
        "data": [{"t": [3, 1, 2]}]
    }));
    assert!(sparkline.contains("<polyline"), "{sparkline}");
}

#[test]
fn csv_neutralizes_formulas_but_not_numbers() {
    let payload = Value::from_json(json!({
        "meta": {"title": "T"},
        "layout": {
            "a": {"label": "A"},
            "n": {"label": "N", "format_mask": "float"}
        },
        "data": [{"a": "=1+1", "n": -5}, {"a": "@SUM(A1)", "n": 3}]
    }));
    let text = generate_csv(&payload, ',', false, None).unwrap();
    assert!(text.contains("'=1+1"), "{text}");
    assert!(text.contains("'@SUM(A1)"), "{text}");
    assert!(!text.contains("'-5"), "{text}");
}

#[cfg(feature = "xlsx")]
#[test]
fn xlsx_stores_formulas_as_text() {
    use std::io::{Cursor, Read};

    let payload = Value::from_json(json!({
        "meta": {"title": "T"},
        "layout": {"a": {"label": "A"}, "n": {"label": "N", "format_mask": "float"}},
        "data": [{"a": "=1+1", "n": -5}]
    }));
    let bytes = isis_report_lib::generate_xlsx(&payload, None).unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut shared = String::new();
    archive
        .by_name("xl/sharedStrings.xml")
        .unwrap()
        .read_to_string(&mut shared)
        .unwrap();
    let mut sheet = String::new();
    archive
        .by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut sheet)
        .unwrap();
    assert!(shared.contains("'=1+1"), "{shared}");
    assert!(!sheet.contains("<f>"), "formula element found: {sheet}");
    assert!(sheet.contains("<v>-5</v>"), "{sheet}");
}

#[test]
fn errors_do_not_echo_payload_values() {
    let cases = vec![
        (
            "source-note",
            json!({"meta": {"title": "T", "source_note": {"secret": SENTINEL}}, "data": []}),
        ),
        (
            "table-data",
            json!({"meta": {"title": "T"}, "sections": [{"type": "table", "data": SENTINEL, "layout": {"a": {"label": "A"}}}]}),
        ),
        (
            "kpi-item",
            json!({"meta": {"title": "T"}, "sections": [{"type": "kpi", "items": [{"secret": SENTINEL}]}]}),
        ),
        (
            "image-alt",
            json!({"meta": {"title": "T"}, "sections": [{"type": "image", "src": PNG_1X1, "alt": {"secret": SENTINEL}}]}),
        ),
        (
            "watermark",
            json!({"meta": {"title": "T", "watermark": {"text": {"secret": SENTINEL}}}, "data": []}),
        ),
        (
            "logo-base64",
            json!({"meta": {"title": "T", "logo": format!("data:image/png;base64,{SENTINEL}")}, "data": []}),
        ),
        (
            "chart-values",
            json!({"meta": {"title": "T"}, "sections": [{"type": "chart", "chart": {"kind": "bar", "labels": ["A"], "values": [SENTINEL]}}]}),
        ),
        (
            "crosstab-empty",
            json!({
                "meta": {"title": "T"},
                "sections": [{
                    "type": "crosstab",
                    "rows": "r", "columns": "c", "measure": "v", "function": "sum",
                    "empty_text": {"secret": SENTINEL},
                    "data": [{"r": "x", "c": "y", "v": 1}]
                }]
            }),
        ),
        (
            "footnote",
            json!({
                "meta": {"title": "T"},
                "layout": {"a": {"label": "A", "format_mask": "str", "footnote": {"text": {"secret": SENTINEL}}}},
                "data": [{"a": "x"}]
            }),
        ),
        (
            "group-value",
            json!({
                "meta": {"title": "T"},
                "layout": {"group": {"field": {"label": "F", "format_mask": "str"}, "details": {"sub": {"label": "S", "format_mask": "str"}}}},
                "data": [{"group": {"secret": SENTINEL}}]
            }),
        ),
    ];

    for (label, payload) in cases {
        let error = prepare_report(&Value::from_json(payload), None).unwrap_err();
        let message = error.to_string();
        assert!(!message.contains(SENTINEL), "{label}: {message}");
        assert!(!format!("{error:?}").contains(SENTINEL), "{label}: {error:?}");
    }
}

#[test]
fn layout_record_error_does_not_include_value() {
    let layout = Value::from_json(json!({"a": {"label": "A", "format_mask": "str"}}));
    let error = build_report(&[Value::String(SENTINEL.into())], layout.as_object().unwrap()).unwrap_err();
    assert!(!error.to_string().contains(SENTINEL), "{error}");
}
