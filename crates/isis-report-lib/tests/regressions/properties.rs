//! Property-based invariants for formatting, layout, parsing and safety paths.

use chrono::NaiveDate;
use isis_report_lib::{build_report, format_value, parse_toon, render_html, verify_pdf, KeyMaterial, SignatureAlg, Value};
use proptest::prelude::*;
use serde_json::json;

const MASKS: &[&str] = &["str", "int", "float", "date", "percent", "currency", "bool"];
const LOCALES: &[&str] = &["pt-BR", "en-US", "ar-EG", "he-IL"];

fn value_strategy() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        (-1_000_000_000i64..1_000_000_000).prop_map(Value::Int),
        (-1e9..1e9f64).prop_map(Value::Float),
        ".{0,30}".prop_map(Value::String),
        (1970i32..2100, 1u32..=12, 1u32..=28)
            .prop_map(|(year, month, day)| Value::Date(NaiveDate::from_ymd_opt(year, month, day).unwrap())),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(60))]

    #[test]
    fn format_value_always_returns_text(
        value in value_strategy(),
        mask in prop::sample::select(MASKS),
        locale in prop::sample::select(LOCALES),
    ) {
        let result = format_value(&value, mask, locale, None, None);
        prop_assert!(result.is_ok(), "{value:?} {mask} {locale}: {:?}", result);
    }

    #[test]
    fn build_report_preserves_rows_and_totals(values in prop::collection::vec(-1000i64..1000, 1..30)) {
        let orders: Vec<serde_json::Value> = values
            .iter()
            .map(|value| json!({"value": value, "total": value}))
            .collect();
        let data = vec![Value::from_json(json!({"company": "ACME", "orders": orders}))];
        let layout = Value::from_json(json!({
            "company": {"label": "Company", "format_mask": "str"},
            "orders": {
                "value": {"label": "Value", "format_mask": "int"},
                "total": {"label": "Total", "format_mask": "int", "aggregate": "sum"}
            }
        }));
        let (dataset, _) = build_report(&data, layout.as_object().unwrap()).unwrap();
        let rows = dataset
            .get("groups").and_then(Value::as_array).unwrap()[0]
            .get("details").and_then(|details| details.get("orders"))
            .and_then(|table| table.get("rows"))
            .and_then(Value::as_array).unwrap();
        let actual: Vec<i64> = rows
            .iter()
            .filter_map(|row| row.get("value").and_then(Value::as_i64))
            .collect();
        prop_assert_eq!(actual, values.clone());

        let expected: i64 = values.iter().sum();
        let footer = dataset
            .get("groups").and_then(Value::as_array).unwrap()[0]
            .get("details").and_then(|details| details.get("orders"))
            .and_then(|table| table.get("footer"))
            .and_then(|footer| footer.get("total"))
            .and_then(Value::as_f64);
        prop_assert_eq!(footer, Some(expected as f64));
        let summary = dataset
            .get("summary")
            .and_then(|summary| summary.get("total"))
            .and_then(Value::as_f64);
        prop_assert_eq!(summary, Some(expected as f64));
    }

    #[test]
    fn verify_pdf_never_raises_on_untrusted_bytes(data in prop::collection::vec(any::<u8>(), 0..4096)) {
        let info = verify_pdf(&data, KeyMaterial::Single(&[0u8; 32]), SignatureAlg::HmacSha256);
        prop_assert!(!info.valid);
    }

    #[test]
    fn parse_toon_never_panics(text in ".{0,300}") {
        let _ = parse_toon(&text);
    }

    #[test]
    fn render_html_escapes_payload_text(title in ".{0,80}") {
        let html = render_html(
            &Value::from_json(json!({"meta": {"title": title}, "data": []})),
            None,
            "tabular.jinja",
            false,
            None,
        ).unwrap();
        prop_assert!(!html.contains("<script>"));
    }
}
