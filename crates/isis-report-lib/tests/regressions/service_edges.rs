//! Service-level regressions around layout inference and template-format data.

use isis_report_lib::{prepare_report, render_html, Value};
use serde_json::json;

fn render(payload: serde_json::Value) -> String {
    render_html(&Value::from_json(payload), None, "tabular.jinja", false, None).unwrap()
}

#[test]
fn layout_is_inferred_without_a_layout_key() {
    let html = render(json!({
        "meta": {"title": "T"},
        "data": [{"name": "John", "age": 30}]
    }));
    assert!(html.contains("John"), "{html}");
    assert!(html.contains("30"), "{html}");
}

#[test]
fn template_format_data_without_layout_renders() {
    let html = render(json!({
        "meta": {"title": "T"},
        "data": [{"fields": {"name": "John"}}]
    }));
    assert!(html.contains("John"), "{html}");
}

#[test]
fn prepared_report_exposes_dataset_layout_and_meta() {
    let payload = Value::from_json(json!({
        "meta": {"title": "T", "locale": "en-US", "printed_at": "2024-01-01 10:00"},
        "layout": {"v": {"label": "V", "format_mask": "int"}},
        "data": [{"v": 1}]
    }));
    let prepared = prepare_report(&payload, None).unwrap();
    assert_eq!(prepared.meta.title(), Some("T"));
    assert_eq!(prepared.meta.locale(), "en-US");
    assert_eq!(prepared.meta.printed_at_text().as_deref(), Some("2024-01-01 10:00"));
    assert!(prepared.dataset.get("groups").is_some());
    assert!(prepared.layout.get("groups").is_some());
}

#[test]
fn custom_templates_layer_over_the_bundled_ones() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("custom.jinja"),
        "<html><body>CUSTOM:{{ meta.title }}</body></html>",
    )
    .unwrap();
    let payload = Value::from_json(json!({"meta": {"title": "Hi"}, "data": []}));
    let html = render_html(&payload, Some(directory.path()), "custom.jinja", false, None).unwrap();
    assert!(html.contains("CUSTOM:Hi"), "{html}");

    let html = render_html(&payload, Some(directory.path()), "tabular.jinja", false, None).unwrap();
    assert!(html.contains("Hi"), "{html}");
    assert!(!html.contains("CUSTOM:"), "{html}");
}
