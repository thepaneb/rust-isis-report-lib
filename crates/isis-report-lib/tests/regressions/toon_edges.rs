//! TOON parser edge cases and the full example fixture.

use isis_report_lib::{parse_toon, render_html, Value};

fn parse(text: &str) -> Value {
    parse_toon(text).unwrap()
}

#[test]
fn compact_layout_and_arrays() {
    let parsed = parse("layout:\n  product{Product,str,left}\n  total{Total,float,right,sum}");
    assert_eq!(
        parsed.get("layout").and_then(|layout| layout.get("total")),
        Some(&Value::from_json(serde_json::json!({
            "label": "Total",
            "format_mask": "float",
            "alignment": "right",
            "aggregate": "sum"
        })))
    );

    let parsed = parse("items[2]{qty,price}:\n  1,1500\n  2,1000");
    assert_eq!(
        parsed.get("items"),
        Some(&Value::from_json(serde_json::json!([
            {"qty": 1, "price": 1500},
            {"qty": 2, "price": 1000}
        ])))
    );

    let parsed = parse("nums[2]:\n  - 42\n  - 7");
    assert_eq!(parsed.get("nums"), Some(&Value::from_json(serde_json::json!([42, 7]))));
}

#[test]
fn legacy_data_alias_and_nested_arrays() {
    let parsed = parse("dados[1]:\n  - produto: Caneta");
    assert_eq!(
        parsed.get("data"),
        Some(&Value::from_json(serde_json::json!([{"produto": "Caneta"}])))
    );

    let parsed = parse("items[1]:\n  - address:\n    city: Rome");
    assert_eq!(
        parsed.get("items"),
        Some(&Value::from_json(serde_json::json!([{"address": {"city": "Rome"}}])))
    );

    let parsed = parse("a[2]:\n  - x: 1\n  - y: 2\nb: 3");
    assert_eq!(parsed, Value::from_json(serde_json::json!({"a": [{"x": 1}, {"y": 2}], "b": 3})));
}

#[test]
fn tolerant_lines_are_ignored() {
    assert_eq!(
        parse("a: 1\n    stray deep\nb: 2"),
        Value::from_json(serde_json::json!({"a": 1, "b": 2}))
    );
    assert_eq!(parse("a: 1\n- orphan\nb: 2"), Value::from_json(serde_json::json!({"a": 1, "b": 2})));
    assert_eq!(parse("a: 1\n???\nb: 2"), Value::from_json(serde_json::json!({"a": 1, "b": 2})));
    assert_eq!(
        parse("a[1]:\n  - x: 1\n  trailing: x"),
        Value::from_json(serde_json::json!({"a": [{"x": 1}]}))
    );
}

#[test]
fn full_example_parses_and_passes_the_envelope() {
    let text = include_str!("../../../../examples/sales_order.toon");
    let parsed = parse(text);
    assert_eq!(
        parsed.get("meta").and_then(|meta| meta.get("title")).and_then(Value::as_str),
        Some("Sales Order")
    );
    assert_eq!(
        parsed
            .get("layout")
            .and_then(|layout| layout.get("company"))
            .and_then(|field| field.get("label"))
            .and_then(Value::as_str),
        Some("Company")
    );
    let data = parsed.get("data").and_then(Value::as_array).unwrap();
    assert_eq!(data.len(), 1);
    assert_eq!(data[0].get("orders").and_then(Value::as_array).map(Vec::len), Some(2));

    let html = render_html(&parsed, None, "tabular.jinja", false, None).unwrap();
    assert!(html.contains("Sales Order"), "{html}");
    assert!(html.contains("ACME CONSULTING"), "{html}");
}
