//! Expressiveness regressions: aggregates, color scales, sparklines and summaries.

use isis_report_lib::formatting::{color_scale_fill, scale_fill};
use isis_report_lib::{
    aggregate_values, bar_chart, build_chart, format_value, normalize_color_scale, render_html, sparkline, ColorScale, Value,
};
use serde_json::json;

fn value(value: serde_json::Value) -> Value {
    Value::from_json(value)
}

fn render(payload: serde_json::Value) -> String {
    render_html(&Value::from_json(payload), None, "tabular.jinja", false, None).unwrap()
}

#[test]
fn median_and_distinct_edge_cases() {
    let rows = vec![
        value(json!({"v": 3})),
        value(json!({"v": 1})),
        value(json!({"v": 2})),
        value(json!({"v": null})),
        value(json!({"x": 1})),
    ];
    assert_eq!(aggregate_values(&rows, "v", "median").unwrap().as_f64(), Some(2.0));
    assert_eq!(aggregate_values(&[], "v", "median").unwrap(), Value::String(String::new()));
    let values = vec![
        value(json!({"v": "a"})),
        value(json!({"v": "a"})),
        value(json!({"v": "b"})),
        value(json!({"v": null})),
    ];
    assert_eq!(aggregate_values(&values, "v", "distinct").unwrap(), Value::UInt(2));
    assert_eq!(aggregate_values(&[], "v", "distinct").unwrap(), Value::UInt(0));
}

#[test]
fn color_scale_helpers() {
    let scale = normalize_color_scale(&value(json!({"min": "#000000", "max": "#ffffff"})), "f").unwrap();
    assert_eq!(
        scale,
        ColorScale {
            min: "#000000".into(),
            max: "#ffffff".into()
        }
    );
    assert_eq!(color_scale_fill(0.0, 0.0, 10.0, "#000000", "#FFFFFF"), "#000000");
    assert_eq!(color_scale_fill(10.0, 0.0, 10.0, "#000000", "#FFFFFF"), "#FFFFFF");
    assert_eq!(color_scale_fill(5.0, 0.0, 10.0, "#000000", "#FFFFFF"), "#808080");
    assert_eq!(color_scale_fill(99.0, 0.0, 10.0, "#000000", "#FFFFFF"), "#FFFFFF");
    assert_eq!(color_scale_fill(5.0, 5.0, 5.0, "#000000", "#FFFFFF"), "#808080");

    let domain = isis_report_lib::layout::color_domain(&[
        Value::Int(3),
        Value::Int(1),
        Value::Int(2),
        Value::Null,
        Value::Bool(true),
        Value::String("x".into()),
    ]);
    assert_eq!(domain, Some((1.0, 3.0)));
    assert_eq!(isis_report_lib::layout::color_domain(&[]), None);

    assert!(normalize_color_scale(&value(json!({"min": "#000"})), "f").is_err());
    assert!(normalize_color_scale(&value(json!({"min": "#000000", "max": "red"})), "f").is_err());
}

#[test]
fn scale_fill_and_cell_style_integration() {
    let field = value(json!({
        "color_scale": {"min": "#000000", "max": "#FFFFFF"},
        "color_domain": [0.0, 10.0]
    }));
    assert_eq!(scale_fill(&Value::Int(0), &field).as_deref(), Some("#000000"));
    assert_eq!(scale_fill(&Value::Int(10), &field).as_deref(), Some("#FFFFFF"));
    assert_eq!(scale_fill(&Value::Null, &field), None);
    assert_eq!(scale_fill(&Value::Bool(true), &field), None);

    let html = render(json!({
        "meta": {"title": "T"},
        "layout": {
            "v": {
                "label": "V",
                "format_mask": "float",
                "color_scale": {"min": "#000000", "max": "#FFFFFF"},
                "cell_rules": [{"lt": 5, "background": "#FF0000"}]
            }
        },
        "data": [{"v": 0}, {"v": 10}]
    }));
    assert!(html.contains("background:#FF0000"), "{html}");
    assert!(html.contains("background:#FFFFFF"), "{html}");
}

#[test]
fn color_scale_and_summary_validation() {
    let error = render_html(
        &Value::from_json(json!({
            "meta": {"title": "T"},
            "layout": {"v": {"label": "V", "color_scale": {"min": "#000"}}},
            "data": [{"v": 1}]
        })),
        None,
        "tabular.jinja",
        false,
        None,
    )
    .unwrap_err();
    assert!(error.to_string().contains("Invalid color_scale"), "{error}");

    let error = render_html(
        &Value::from_json(json!({
            "meta": {"title": "T", "summary_side": "sideways"},
            "data": [{"v": 1}]
        })),
        None,
        "tabular.jinja",
        false,
        None,
    )
    .unwrap_err();
    assert!(error.to_string().contains("Invalid meta.summary_side"), "{error}");
}

#[test]
fn summary_side_controls_placement() {
    let payload = json!({
        "meta": {"title": "T", "summary_side": "top"},
        "layout": {"v": {"label": "V", "format_mask": "int", "aggregate": "sum"}},
        "data": [{"v": 1}]
    });
    let top = render(payload.clone());
    assert!(
        top.find("<section class=\"summary\">").unwrap() < top.find("section class=\"group-header-0\"").unwrap(),
        "{top}"
    );
    let bottom = render(json!({
        "meta": {"title": "T"},
        "layout": {"v": {"label": "V", "format_mask": "int", "aggregate": "sum"}},
        "data": [{"v": 1}]
    }));
    assert!(
        bottom.find("<section class=\"summary\">").unwrap() > bottom.find("section class=\"group-header-0\"").unwrap(),
        "{bottom}"
    );
}

#[test]
fn keep_together_css() {
    let html = render(json!({"meta": {"title": "T"}, "data": [{"a": 1}]}));
    assert!(html.contains("break-inside: avoid"), "{html}");
    assert!(html.contains("break-after: avoid"), "{html}");
}

#[test]
fn sparkline_and_block_art() {
    let line = sparkline(&value(json!([1, 2, 3, 2, 1])), "line", 120, 24, "#0A2F46").unwrap();
    assert!(
        line.starts_with("<svg") && line.contains("<polyline") && line.contains("<circle"),
        "{line}"
    );
    let bars = sparkline(&value(json!([1, 2, 3])), "bar", 120, 24, "#0A2F46").unwrap();
    assert_eq!(bars.matches("<rect").count(), 3, "{bars}");
    assert_eq!(sparkline(&Value::Null, "line", 120, 24, "#0A2F46").unwrap(), "");
    assert!(sparkline(&value(json!([1, 2])), "area", 120, 24, "#0A2F46").is_err());

    let svg = format_value(&value(json!([1, 2, 3, 4, 5, 6, 7, 8])), "sparkline", "pt-BR", None, None).unwrap();
    assert!(svg.starts_with("<svg") && svg.contains("<polyline"), "{svg}");
    let by_field = format_value(
        &value(json!([1, 2, 3])),
        "sparkline",
        "pt-BR",
        None,
        Some(&value(json!({"spark_kind": "bar"}))),
    )
    .unwrap();
    assert_eq!(by_field.matches("<rect").count(), 3, "{by_field}");

    let html = render(json!({
        "meta": {"title": "T"},
        "layout": {"trend": {"label": "Trend", "format_mask": "sparkline", "alignment": "left"}},
        "data": [{"trend": [3, 1, 2]}]
    }));
    assert!(html.contains("<polyline"), "{html}");
}

#[test]
fn sparkline_csv_uses_block_art() {
    let payload = Value::from_json(json!({
        "meta": {"title": "T"},
        "layout": {"trend": {"label": "Trend", "format_mask": "sparkline", "alignment": "left"}},
        "data": [{"trend": [1, 2, 3, 4, 5, 6, 7, 8]}]
    }));
    let text = isis_report_lib::generate_csv(&payload, ',', false, None).unwrap();
    assert!(text.contains("▁▂▃▄▅▆▇█"), "{text}");
    assert!(!text.contains("<svg"), "{text}");
}

#[cfg(feature = "xlsx")]
#[test]
fn sparkline_xlsx_uses_block_art() {
    let payload = Value::from_json(json!({
        "meta": {"title": "T"},
        "layout": {"trend": {"label": "Trend", "format_mask": "sparkline", "alignment": "left"}},
        "data": [{"trend": [1, 2, 3, 4, 5, 6, 7, 8]}]
    }));
    let bytes = isis_report_lib::generate_xlsx(&payload, None).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut shared = String::new();
    use std::io::Read;
    archive
        .by_name("xl/sharedStrings.xml")
        .unwrap()
        .read_to_string(&mut shared)
        .unwrap();
    assert!(shared.contains("▁▂▃▄▅▆▇█"), "{shared}");
}

#[test]
fn horizontal_bar_and_chart_dispatch() {
    let svg = bar_chart(
        &[Value::String("A".into()), Value::String("B".into())],
        &[Value::Int(10), Value::Int(20)],
        400,
        200,
        "#0A2F46",
        "horizontal",
    )
    .unwrap();
    assert!(svg.starts_with("<svg"), "{svg}");
    assert!(svg.contains("A") && svg.contains("B"), "{svg}");

    let mut spec = indexmap::IndexMap::new();
    spec.insert("kind".to_string(), Value::String("donut".into()));
    spec.insert(
        "labels".to_string(),
        Value::Array(vec![Value::String("A".into()), Value::String("B".into())]),
    );
    spec.insert("values".to_string(), Value::Array(vec![Value::Int(1), Value::Int(2)]));
    let svg = build_chart(&spec).unwrap();
    assert!(svg.contains("<path"), "{svg}");
    assert!(svg.contains("<circle"), "{svg}");
}
