//! Layout edge cases ported from the Python layout regression tests.

use indexmap::IndexMap;
use isis_report_lib::{build_report, convert_data, convert_layout, infer_layout, is_template_format, template_header_layout, Value};
use serde_json::json;

fn object(value: serde_json::Value) -> Value {
    Value::from_json(value)
}

fn layout_def(value: serde_json::Value) -> IndexMap<String, Value> {
    object(value).as_object().unwrap().clone()
}

#[test]
fn top_level_records_must_be_objects() {
    let layout = layout_def(json!({"a": {"label": "A", "format_mask": "int"}}));
    for bad in [json!(5), json!("x"), json!(null), json!(true)] {
        let error = build_report(&[object(bad)], &layout).unwrap_err();
        assert!(error.to_string().contains("Invalid data record at index 0"), "{error}");
    }
}

#[test]
fn nested_group_scalars_fail_closed() {
    let layout = layout_def(json!({
        "company": {"label": "Company", "format_mask": "str"},
        "orders": {"order": {"label": "Order", "format_mask": "int"}}
    }));
    for bad in [json!(5), json!("x"), json!({"order": 1}), json!(true)] {
        let error = build_report(&[object(json!({"company": "ACME", "orders": bad}))], &layout).unwrap_err();
        assert!(error.to_string().contains("must be a list of records"), "{error}");
    }
}

#[test]
fn absent_none_and_empty_details_are_accepted() {
    let layout = layout_def(json!({
        "company": {"label": "Company", "format_mask": "str"},
        "orders": {"order": {"label": "Order", "format_mask": "int"}}
    }));
    for missing in [json!({}), json!({"orders": null}), json!({"orders": []})] {
        let mut record = json!({"company": "ACME"});
        if let (Some(record), Some(missing)) = (record.as_object_mut(), missing.as_object()) {
            for (key, value) in missing {
                record.insert(key.clone(), value.clone());
            }
        }
        let (dataset, _) = build_report(&[object(record)], &layout).unwrap();
        let group = &dataset.get("groups").and_then(Value::as_array).unwrap()[0];
        assert_eq!(
            group.get("fields").and_then(|fields| fields.get("company")),
            Some(&Value::String("ACME".into()))
        );
        assert!(group.get("details").is_none(), "{group:?}");
    }
}

#[test]
fn non_dict_detail_rows_are_skipped() {
    let layout = layout_def(json!({
        "company": {"label": "Company", "format_mask": "str"},
        "orders": {"order": {"label": "Order", "format_mask": "int"}}
    }));
    let data = vec![object(json!({"company": "ACME", "orders": [{"order": 1}, "junk", 2, null]}))];
    let (dataset, _) = build_report(&data, &layout).unwrap();
    let rows = dataset.get("groups").and_then(Value::as_array).unwrap()[0]
        .get("details")
        .and_then(|details| details.get("orders"))
        .and_then(|table| table.get("rows"))
        .and_then(Value::as_array)
        .unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].get("order"), Some(&Value::Int(1)));
}

#[test]
fn infer_layout_types_and_template_detection() {
    let inferred = infer_layout(&[object(
        json!({"name": "John", "age": 30, "price": 9.9, "active": true, "items": [1]}),
    )]);
    let header = inferred
        .get("groups")
        .and_then(|groups| groups.get("header"))
        .and_then(Value::as_array)
        .unwrap();
    let by_name: std::collections::HashMap<&str, &Value> = header
        .iter()
        .filter_map(|field| Some((field.get("name")?.as_str()?, field)))
        .collect();
    assert_eq!(by_name.len(), 4, "{header:?}");
    assert_eq!(by_name["age"].get("format_mask").and_then(Value::as_str), Some("int"));
    assert_eq!(by_name["price"].get("format_mask").and_then(Value::as_str), Some("float"));
    assert_eq!(by_name["active"].get("format_mask").and_then(Value::as_str), Some("str"));

    assert!(!is_template_format(&[]));
    assert!(is_template_format(&[object(json!({"fields": {}}))]));
    assert!(!is_template_format(&[object(json!({"name": 1}))]));
}

#[test]
fn convert_layout_and_data_template_paths() {
    let converted = convert_layout(&layout_def(json!({
        "company": {"label": "Company", "format_mask": "str", "alignment": "left"},
        "orders": {
            "order": {"label": "Order", "format_mask": "int", "alignment": "right"},
            "total": {"label": "Total", "format_mask": "float", "alignment": "right"}
        }
    })))
    .unwrap();
    assert_eq!(
        converted
            .get("groups")
            .and_then(|groups| groups.get("header"))
            .and_then(Value::as_array)
            .unwrap()[0]
            .get("name"),
        Some(&Value::String("company".into()))
    );

    let data = vec![object(json!({"fields": {"name": "John"}, "groups": []}))];
    let converted = convert_data(&data, &layout_def(json!({}))).unwrap();
    assert_eq!(converted.get("groups"), Some(&Value::Array(data.clone())));

    let data = vec![object(json!({
        "title": "A",
        "group": [{"field": "x", "details": [{"sub": 1}, {"sub": 2}]}]
    }))];
    let converted = convert_data(
        &data,
        &layout_def(json!({
            "title": {"label": "Title", "format_mask": "str", "alignment": "left"},
            "group": {
                "field": {"label": "Field", "format_mask": "str", "alignment": "left"},
                "details": {"sub": {"label": "Sub", "format_mask": "int", "alignment": "right"}}
            }
        })),
    )
    .unwrap();
    let subgroup = &converted.get("groups").and_then(Value::as_array).unwrap()[0]
        .get("groups")
        .and_then(Value::as_array)
        .unwrap()[0];
    assert_eq!(subgroup.get("fields"), Some(&object(json!({"field": "x"}))));
    assert_eq!(
        subgroup.get("detail"),
        Some(&Value::Array(vec![object(json!({"sub": 1})), object(json!({"sub": 2}))]))
    );
}

#[test]
fn empty_detail_needs_empty_text_to_render() {
    let layout = layout_def(json!({
        "company": {"label": "Company", "format_mask": "str", "alignment": "left"},
        "orders": {"order": {"label": "Code", "format_mask": "int", "alignment": "right"}}
    }));
    let (dataset, _) = build_report(&[object(json!({"company": "ACME", "orders": []}))], &layout).unwrap();
    assert!(dataset.get("groups").and_then(Value::as_array).unwrap()[0].get("details").is_none());

    let layout = layout_def(json!({
        "company": {"label": "Company", "format_mask": "str", "alignment": "left"},
        "orders": {
            "order": {"label": "Code", "format_mask": "int", "alignment": "right"},
            "empty_text": "No orders in the period"
        }
    }));
    let (dataset, _) = build_report(&[object(json!({"company": "ACME", "orders": []}))], &layout).unwrap();
    let table = dataset.get("groups").and_then(Value::as_array).unwrap()[0]
        .get("details")
        .and_then(|details| details.get("orders"))
        .unwrap();
    assert_eq!(table.get("rows"), Some(&Value::Array(vec![])));
    assert_eq!(table.get("empty_text"), Some(&Value::String("No orders in the period".into())));
}

#[test]
fn visible_false_drops_the_column_but_keeps_the_value() {
    let layout = layout_def(json!({
        "company": {"label": "Company", "format_mask": "str", "alignment": "left"},
        "secret": {"label": "Secret", "format_mask": "str", "alignment": "left", "visible": false}
    }));
    let (dataset, result) = build_report(&[object(json!({"company": "ACME", "secret": "shh"}))], &layout).unwrap();
    let header = result
        .get("groups")
        .and_then(|groups| groups.get("header"))
        .and_then(Value::as_array)
        .unwrap();
    assert_eq!(header.len(), 1, "{header:?}");
    assert_eq!(header[0].get("name"), Some(&Value::String("company".into())));
    assert_eq!(
        dataset.get("groups").and_then(Value::as_array).unwrap()[0]
            .get("fields")
            .and_then(|fields| fields.get("secret")),
        Some(&Value::String("shh".into()))
    );
}

#[test]
fn multiple_detail_tables_keep_their_own_footers() {
    let layout = layout_def(json!({
        "company": {"label": "Company", "format_mask": "str", "alignment": "left"},
        "orders": {
            "order": {"label": "Code", "format_mask": "int", "alignment": "right"},
            "total": {"label": "Total", "format_mask": "float", "alignment": "right", "aggregate": "sum"},
            "items": {"qty": {"label": "Qty", "format_mask": "int", "alignment": "right", "aggregate": "sum"}},
            "fees": {"kind": {"label": "Fee", "format_mask": "str", "alignment": "left"}, "amount": {"label": "Amount", "format_mask": "float", "alignment": "right", "aggregate": "sum"}}
        }
    }));
    let data = vec![object(json!({
        "company": "ACME",
        "orders": [{
            "order": 1,
            "total": 4000,
            "items": [{"qty": 1}, {"qty": 2}],
            "fees": [{"kind": "Service", "amount": 5.0}, {"kind": "Tax", "amount": 4.01}]
        }]
    }))];
    let (dataset, result) = build_report(&data, &layout).unwrap();
    let order = &dataset.get("groups").and_then(Value::as_array).unwrap()[0]
        .get("groups")
        .and_then(Value::as_array)
        .unwrap()[0];
    let details = order.get("details").and_then(Value::as_object).unwrap();
    assert_eq!(details.len(), 2, "{details:?}");
    assert_eq!(
        details["items"]
            .get("footer")
            .and_then(|footer| footer.get("qty"))
            .and_then(Value::as_f64),
        Some(3.0)
    );
    assert_eq!(
        details["fees"]
            .get("footer")
            .and_then(|footer| footer.get("amount"))
            .and_then(Value::as_f64),
        Some(9.01)
    );
    assert!(order.get("footer").is_none(), "{order:?}");
    assert_eq!(
        dataset
            .get("summary")
            .and_then(|summary| summary.get("total"))
            .and_then(Value::as_f64),
        Some(4000.0)
    );
    let fees = result
        .get("groups")
        .and_then(|groups| groups.get("groups"))
        .and_then(|groups| groups.get("details"))
        .and_then(|details| details.get("fees"))
        .and_then(Value::as_array)
        .unwrap();
    assert_eq!(
        fees.iter()
            .filter_map(|field| field.get("name").and_then(Value::as_str))
            .collect::<Vec<_>>(),
        ["kind", "amount"]
    );
}

#[test]
fn template_header_ignores_non_dict_fields() {
    assert_eq!(
        template_header_layout(&[object(json!({"fields": [1, 2]}))]).unwrap(),
        object(json!({"groups": {"header": []}}))
    );
    assert_eq!(template_header_layout(&[]).unwrap(), object(json!({"groups": {"header": []}})));
}
