//! Input adapter edge cases ported from the Python input tests.

use isis_report_lib::{from_csv, from_csv_reader, from_json_str, from_json_value, from_jsonl_str, from_rows, payload_schema, Value};
use serde_json::json;
use std::io::Cursor;

#[test]
fn csv_files_and_readers_coerce_light_types() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("in.csv");
    std::fs::write(&path, "product,total,active\nPen,10.5,true\nPencil,2,\n").unwrap();
    let payload = from_csv(&path, None, None, ',').unwrap();
    assert_eq!(
        payload.get("data"),
        Some(&Value::Array(vec![
            Value::from_json(json!({"product": "Pen", "total": 10.5, "active": true})),
            Value::from_json(json!({"product": "Pencil", "total": 2, "active": ""})),
        ]))
    );

    let payload = from_csv_reader(Cursor::new(b"a;b\n1;2\n".to_vec()), None, None, ';').unwrap();
    assert_eq!(
        payload.get("data"),
        Some(&Value::Array(vec![Value::from_json(json!({"a": 1, "b": 2}))]))
    );
    assert!(from_csv_reader(Cursor::new(b"a\n1\n".to_vec()), None, None, 'é').is_err());
}

#[test]
fn json_lists_objects_and_overrides() {
    assert_eq!(
        from_json_str("[{\"a\": 1}]", None, None).unwrap().get("data"),
        Some(&Value::Array(vec![Value::from_json(json!({"a": 1}))]))
    );
    let meta = Value::from_json(json!({"title": "T"}));
    let payload = from_json_str("[{\"a\": 1}]", Some(&meta), None).unwrap();
    assert_eq!(payload.get("meta"), Some(&meta));

    let full = Value::from_json(json!({"meta": {"title": "A"}, "data": [{"a": 1}]}));
    let payload = from_json_value(full, None, None).unwrap();
    assert_eq!(
        payload.get("meta").and_then(|meta| meta.get("title")).and_then(Value::as_str),
        Some("A")
    );
    let payload = from_json_value(
        Value::from_json(json!({"meta": {"title": "A"}, "data": []})),
        Some(&Value::from_json(json!({"title": "B"}))),
        None,
    )
    .unwrap();
    assert_eq!(
        payload.get("meta").and_then(|meta| meta.get("title")).and_then(Value::as_str),
        Some("B")
    );

    let layout = Value::from_json(json!({"x": {}}));
    let payload = from_json_value(Value::from_json(json!({"data": []})), None, Some(&layout)).unwrap();
    assert_eq!(payload.get("layout"), Some(&layout));
    assert!(from_json_str("42", None, None).is_err());
}

#[test]
fn jsonl_skips_blanks_merges_metadata_and_reports_line_numbers() {
    let meta = Value::from_json(json!({"title": "T"}));
    let layout = Value::from_json(json!({"a": {"label": "A"}}));
    let payload = from_jsonl_str("{\"a\": 1}\n\n{\"a\": 2}\n", Some(&meta), Some(&layout)).unwrap();
    assert_eq!(payload.get("meta"), Some(&meta));
    assert_eq!(payload.get("layout"), Some(&layout));
    assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(2));

    let error = from_jsonl_str("{\"a\": 1}\nnot json\n", None, None).unwrap_err();
    assert!(error.to_string().contains("line 2"), "{error}");
    let error = from_jsonl_str("{\"a\": 1}\n[1]\n", None, None).unwrap_err();
    assert!(error.to_string().contains("line 2"), "{error}");
}

#[test]
fn rows_validate_width_and_clean_values() {
    let columns = vec!["a".to_string(), "b".to_string()];
    let rows = vec![vec![Value::Int(1), Value::String("x".into())]];
    let payload = from_rows(&columns, &rows, None, None).unwrap();
    assert_eq!(
        payload.get("data"),
        Some(&Value::Array(vec![Value::from_json(json!({"a": 1, "b": "x"}))]))
    );
    let error = from_rows(&columns, &[vec![Value::Int(1)]], None, None).unwrap_err();
    assert!(error.to_string().contains("row width"), "{error}");
}

#[test]
fn payload_schema_has_the_expected_shape() {
    let schema = payload_schema();
    assert_eq!(schema.get("title").and_then(serde_json::Value::as_str), Some("ReportPayload"));
    let definitions = schema.get("$defs").and_then(serde_json::Value::as_object).unwrap();
    assert!(definitions.contains_key("MetaInfo"), "{definitions:?}");
    assert!(schema
        .get("properties")
        .and_then(serde_json::Value::as_object)
        .unwrap()
        .contains_key("meta"));
    assert!(schema
        .get("properties")
        .and_then(serde_json::Value::as_object)
        .unwrap()
        .contains_key("data"));
}
