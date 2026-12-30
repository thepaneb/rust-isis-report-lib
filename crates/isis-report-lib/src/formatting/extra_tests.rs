use super::*;
use chrono::{DateTime, NaiveDate};
use serde_json::json;

fn value(value: serde_json::Value) -> Value {
    Value::from_json(value)
}

#[test]
fn dates_and_datetimes_localize() {
    let date = NaiveDate::from_ymd_opt(2024, 1, 2).unwrap();
    let pt = format_date(date, "pt-BR").unwrap();
    let en = format_date(date, "en-US").unwrap();
    assert!(pt.contains("2024"), "{pt}");
    assert!(en.contains("2024"), "{en}");
    assert!(format_date(date, "xx-YY").is_err());

    let datetime = DateTime::parse_from_rfc3339("2024-01-02T03:04:05+00:00").unwrap();
    let formatted = format_datetime(&datetime, "en-US").unwrap();
    assert!(formatted.contains("2024"), "{formatted}");
    assert!(format_datetime(&datetime, "xx-YY").is_err());
}

#[test]
fn footnote_validation_and_assignment() {
    assert_eq!(
        normalize_footnote(&value(json!("Note")), "f").unwrap(),
        Footnote {
            mark: None,
            text: "Note".into()
        }
    );
    assert_eq!(
        normalize_footnote(&value(json!({"mark": "†", "text": "Note"})), "f").unwrap(),
        Footnote {
            mark: Some("†".into()),
            text: "Note".into()
        }
    );
    assert!(normalize_footnote(&value(json!({"mark": "*"})), "f").is_err());
    assert!(normalize_footnote(&value(json!({"text": ""})), "f").is_err());
    assert!(normalize_footnote(&value(json!({"text": "x", "extra": 1})), "f").is_err());
    assert!(normalize_footnote(&value(json!(123)), "f").is_err());

    let mut fields = vec![
        value(json!({"name": "a", "footnote": {"text": "One"}})),
        value(json!({"name": "b", "footnote": {"text": "One"}})),
        value(json!({"name": "c", "footnote": {"text": "Two"}})),
        value(json!({"name": "d"})),
    ];
    let mut state = FootnoteState::default();
    assign_footnote_marks(&mut fields, &mut state).unwrap();
    let marks: Vec<&str> = fields
        .iter()
        .filter_map(|field| field.get("footnote").and_then(|note| note.get("mark")).and_then(Value::as_str))
        .collect();
    assert_eq!(marks.len(), 3);
    assert_eq!(marks[0], marks[1]);
    assert_ne!(marks[0], marks[2]);
}

#[test]
fn visibility_rules() {
    let rows = [value(json!({"x": 1})), value(json!({}))];
    assert!(field_visible(&value(json!({"label": "A"})), &rows).unwrap());
    assert!(!field_visible(&value(json!({"visible": false})), &rows).unwrap());
    assert!(field_visible(&value(json!({"visible_when": {"field": "x", "equals": 1}})), &rows[..1]).unwrap());
    assert!(!field_visible(
        &value(json!({"visible_when": {"field": "x", "equals": 1}})),
        &[value(json!({"x": 2})), value(json!({}))]
    )
    .unwrap());
    assert!(field_visible(
        &value(json!({"visible_when": {"field": "x", "not_null": true, "scope": "all"}})),
        &rows[..1]
    )
    .unwrap());
    assert!(!field_visible(
        &value(json!({"visible_when": {"field": "x", "not_null": true, "scope": "all"}})),
        &rows
    )
    .unwrap());
    assert!(field_visible(&value(json!({"visible_when": {"equals": 1}})), &rows[..1]).is_err());
    assert!(field_visible(
        &value(json!({"visible_when": {"field": "x", "equals": 1, "scope": "many"}})),
        &rows[..1]
    )
    .is_err());
}

#[test]
fn color_and_style_edges() {
    assert!(normalize_color_scale(&value(json!({"min": "#000000"})), "f").is_err());
    assert!(normalize_color_scale(&value(json!({"min": "#000000", "max": "#ffffff", "extra": 1})), "f").is_err());
    assert!(normalize_color_scale(&value(json!({"min": "#zzzzzz", "max": "#ffffff"})), "f").is_err());
    assert!(normalize_color_scale(&value(json!(5)), "f").is_err());
    assert_eq!(parse_hex_color(&value(json!("#abc")), "f").unwrap(), (170, 187, 204));
    assert!(parse_hex_color(&value(json!("red")), "f").is_err());
    assert!(parse_hex_color(&value(json!("#12")), "f").is_err());

    let field = value(json!({"cell_rules": [{"lt": 0, "color": "#C00000", "background": "#FFFF00", "bold": true, "italic": true}]}));
    let style = cell_style_dict(&Value::Int(-1), &field).unwrap();
    assert_eq!(style.color.as_deref(), Some("#C00000"));
    assert_eq!(style.background.as_deref(), Some("#FFFF00"));
    assert!(style.bold && style.italic);
    assert!(cell_style(&Value::Int(-1), &field).unwrap().contains("color:#C00000"));

    let no_rules = value(json!({"cell_rules": [{"gt": 0}]}));
    assert!(cell_style_dict(&Value::Int(-1), &no_rules).unwrap().color.is_none());
    assert!(cell_style_dict(&Value::Int(-1), &Value::Null).unwrap().color.is_none());
    assert!(
        !cell_style_dict(&Value::Int(-1), &value(json!({"cell_rules": [{"lt": "x"}]})))
            .unwrap()
            .bold
    );
}

#[test]
fn format_edges_and_defaults() {
    assert_eq!(
        format_value(&Value::String("x".into()), "unknown", "pt-BR", None, None).unwrap(),
        "x"
    );
    assert_eq!(
        format_value(&Value::String("no".into()), "bool", "pt-BR", None, None).unwrap(),
        "Não"
    );
    assert_eq!(
        format_value(&Value::String("yes".into()), "bool", "pt-BR", None, None).unwrap(),
        "Sim"
    );
    assert_eq!(
        format_value(&Value::String("01/12/2024".into()), "date", "en-US", None, None).unwrap(),
        "01/12/2024"
    );
    assert_eq!(
        format_value(&Value::String("abc".into()), "float", "en-US", None, None).unwrap(),
        "abc"
    );
    assert_eq!(
        format_value(&Value::Int(3), "sparkline", "en-US", None, None)
            .unwrap()
            .matches("<circle")
            .count(),
        1
    );
    assert_eq!(format_currency(10.0, "JPY", "en-US").unwrap(), "¥10");
    assert!(format_currency(1.0, "USD", "xx-YY").is_err());
    assert_eq!(normalize_locale("pt_BR").unwrap(), "pt-BR");
    assert_eq!(default_currency("pt-BR").unwrap(), "BRL");
    assert_eq!(default_currency("en-US").unwrap(), "USD");
    assert!(default_currency("xx-YY").is_err());
}
#[test]
fn format_field_keeps_spanners() {
    let mut definition = IndexMap::new();
    definition.insert("spanner".to_string(), Value::from_json(json!("  Totals  ")));
    let field = format_field("total", &definition).unwrap();
    assert_eq!(field.get("spanner").and_then(Value::as_str), Some("Totals"));
    definition.insert("spanner".to_string(), Value::from_json(json!("  ")));
    assert!(format_field("total", &definition).is_err());
}
#[test]
fn localized_labels_follow_the_language() {
    assert_eq!(localized_label("en-US", "yes"), "Yes");
    assert_eq!(localized_label("pt-BR", "yes"), "Sim");
    assert_eq!(localized_label("pt-BR", "value"), "Valor");
    assert_eq!(localized_label("es-ES", "no"), "No");
    assert_eq!(localized_label("de-DE", "table"), "Tabelle");
    assert_eq!(localized_label("xx-YY", "note"), "Note");
    assert_eq!(localized_label("pt_BR", "item"), "Item");

    let render = |v: Value, mask: &str, locale: &str| format_value(&v, mask, locale, None, None).unwrap();
    assert_eq!(render(value(json!(true)), "bool", "pt-BR"), "Sim");
    assert_eq!(render(value(json!(false)), "bool", "en-US"), "No");
    assert_eq!(render(value(json!("oui")), "bool", "fr-FR"), "Oui");
}
#[test]
fn row_rules_normalize_and_match() {
    let spec = value(json!([{"field": "total", "gte": 100, "background": "#ABCDEF", "bold": true}]));
    let rules = normalize_row_rules(Some(&spec), "row_rules").unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].get("background").and_then(Value::as_str), Some("#abcdef"));
    assert_eq!(
        row_style(&value(json!({"total": 150})), &rules),
        "background:#abcdef;font-weight:bold"
    );
    assert_eq!(row_style(&value(json!({"total": 5})), &rules), "");
    assert!(normalize_row_rules(None, "row_rules").unwrap().is_empty());
    assert!(normalize_row_rules(Some(&value(json!({"field": "x"}))), "row_rules").is_err());
    assert!(normalize_row_rules(Some(&value(json!([{"field": "x", "gte": 1}]))), "row_rules").is_err());
    assert!(normalize_row_rules(Some(&value(json!([{"field": "x", "gte": 1, "background": "red"}]))), "row_rules").is_err());
}
#[test]
fn format_field_keeps_tooltips() {
    let mut definition = IndexMap::new();
    definition.insert("tooltip".to_string(), Value::from_json(json!(" see note ")));
    definition.insert("tooltip_field".to_string(), Value::from_json(json!("status")));
    let field = format_field("total", &definition).unwrap();
    assert_eq!(field.get("tooltip").and_then(Value::as_str), Some("see note"));
    assert_eq!(field.get("tooltip_field").and_then(Value::as_str), Some("status"));
    definition.insert("tooltip".to_string(), Value::from_json(json!("")));
    assert!(format_field("total", &definition).is_err());
}
