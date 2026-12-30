use super::*;
use serde_json::json;

fn value(value: serde_json::Value) -> Value {
    Value::from_json(value)
}

#[test]
fn part_style_builds_inline_css() {
    let styles = value(json!({"header": {"color": "#123", "bold": true}, "title": {"italic": true}}));
    assert_eq!(part_style(Some(&styles), "header"), "color:#123;font-weight:bold");
    assert_eq!(part_style(Some(&styles), "title"), "font-style:italic");
    assert_eq!(part_style(Some(&styles), "summary"), "");
    assert_eq!(part_style(None, "header"), "");
}

#[test]
fn normalize_part_styles_validates_and_normalizes() {
    let normalized = normalize_part_styles(Some(&value(json!({
        "header": {"color": "#ABC", "background": "#123456", "bold": true, "italic": false},
        "title": null,
        "summary": {"background": "#fff"}
    }))))
    .unwrap();
    assert_eq!(
        normalized,
        value(json!({
            "header": {"color": "#aabbcc", "background": "#123456", "bold": true, "italic": false},
            "summary": {"background": "#ffffff"}
        }))
    );
    assert_eq!(normalize_part_styles(None).unwrap(), value(json!({})));
    assert_eq!(
        normalize_part_styles(Some(&value(json!({"header": null})))).unwrap(),
        value(json!({}))
    );
    assert!(normalize_part_styles(Some(&value(json!("bad")))).is_err());
    assert!(normalize_part_styles(Some(&value(json!({"body": {}})))).is_err());
    assert!(normalize_part_styles(Some(&value(json!({"header": {"shadow": true}})))).is_err());
    assert!(normalize_part_styles(Some(&value(json!({"header": {"color": "red"}})))).is_err());
    assert!(normalize_part_styles(Some(&value(json!({"title": {"bold": "yes"}})))).is_err());
}

#[test]
fn column_widths_normalize_numbers_and_css_lengths() {
    assert_eq!(normalize_column_width(&value(json!(25)), "width").unwrap(), "25%");
    assert_eq!(normalize_column_width(&value(json!(12.5)), "width").unwrap(), "12.5%");
    assert_eq!(normalize_column_width(&value(json!(33.3333333)), "width").unwrap(), "33.3333%");
    assert_eq!(normalize_column_width(&value(json!("12ch")), "width").unwrap(), "12ch");
    assert_eq!(normalize_column_width(&value(json!(" 2.5in ")), "width").unwrap(), "2.5in");
    assert!(normalize_column_width(&value(json!(0)), "width").is_err());
    assert!(normalize_column_width(&value(json!(101)), "width").is_err());
    assert!(normalize_column_width(&value(json!(true)), "width").is_err());
    assert!(normalize_column_width(&value(json!("0ch")), "width").is_err());
    assert!(normalize_column_width(&value(json!("12")), "width").is_err());
    assert!(normalize_column_width(&value(json!("wide")), "width").is_err());
}

#[test]
fn rounding_modes_match_the_reference() {
    let render = |value: f64, mask: &str, mode: &str| {
        let field = Value::from_json(json!({"rounding": mode}));
        format_value(&Value::Float(value), mask, "pt-BR", None, Some(&field)).unwrap()
    };
    assert_eq!(render(2.665, "float", "half_up"), "2,67");
    assert_eq!(render(2.665, "float", "half_even"), "2,66");
    assert_eq!(render(2.665, "float", "half_down"), "2,66");
    assert_eq!(render(2.665, "float", "up"), "2,67");
    assert_eq!(render(2.665, "float", "down"), "2,66");
    assert_eq!(render(2.665, "float", "ceiling"), "2,67");
    assert_eq!(render(2.665, "float", "floor"), "2,66");
    assert_eq!(render(-2.665, "float", "ceiling"), "-2,67");
    assert_eq!(render(-2.665, "float", "floor"), "-2,66");
    assert_eq!(render(2.675, "float", "half_up"), "2,68");
    assert_eq!(render(2.675, "float", "half_down"), "2,67");
    assert_eq!(render(0.02665, "percent", "half_up"), "2,67%");
    assert_eq!(render(0.02665, "percent", "down"), "2,66%");
    assert_eq!(render(2.665, "#,##0.00", "half_up"), "2,67");
    assert_eq!(render(2.665, "#,##0.00", "half_even"), "2,66");
    assert_eq!(render(2.665, "currency", "half_up"), "R$\u{a0}2,67");
    assert_eq!(render(2.665, "int", "half_up"), "2");
    let invalid = Value::from_json(json!({"rounding": "nearest"}));
    assert!(format_value(&Value::Float(1.0), "float", "pt-BR", None, Some(&invalid))
        .unwrap_err()
        .to_string()
        .contains("rounding"));
}

#[test]
fn custom_masks_format_values_and_validate() {
    register_mask("stars-test-mask", |value, _field| format!("***{}***", pyops::py_str(value))).unwrap();
    assert!(available_masks().contains(&"stars-test-mask".to_string()));
    assert_eq!(
        format_value(&Value::Int(7), "stars-test-mask", "en-US", None, None).unwrap(),
        "***7***"
    );
    register_mask("field-mask-test", |value, field| {
        let label = field.and_then(|field| field.get("label")).and_then(Value::as_str).unwrap_or("");
        format!("{}:{label}", pyops::py_str(value))
    })
    .unwrap();
    let field = Value::from_json(json!({"label": "V"}));
    assert_eq!(
        format_value(&Value::String("x".into()), "field-mask-test", "en-US", None, Some(&field)).unwrap(),
        "x:V"
    );
    register_mask("stars-test-mask", |_value, _field| "overwritten".to_string()).unwrap();
    assert_eq!(
        format_value(&Value::Int(7), "stars-test-mask", "en-US", None, None).unwrap(),
        "overwritten"
    );
    assert!(register_mask("", |_value, _field| String::new()).is_err());
    assert!(register_mask("   ", |_value, _field| String::new()).is_err());
    assert!(register_mask("int", |_value, _field| String::new())
        .unwrap_err()
        .to_string()
        .contains("built-in"));
    assert!(!available_masks().contains(&"int".to_string()));
}

#[test]
fn formatter_for_binds_locale_currency_and_markdown() {
    let meta = Value::Object(IndexMap::from([
        ("locale".to_string(), Value::String("en-US".to_string())),
        ("currency".to_string(), Value::String("EUR".to_string())),
    ]));
    let formatter = formatter_for(&meta);
    assert_eq!(formatter.locale(), "en-US");
    assert_eq!(formatter.currency(), Some("EUR"));
    assert_eq!(formatter.format(&Value::Float(1234.5), "float", None).unwrap(), "1,234.50");
    assert_eq!(
        formatter.format(&Value::Float(1234.5), "currency", None).unwrap(),
        format_value(&Value::Float(1234.5), "currency", "en-US", Some("EUR"), None).unwrap()
    );

    let field = Value::Object(IndexMap::from([("markdown".to_string(), Value::Bool(true))]));
    assert_eq!(
        formatter
            .format(&Value::String("**bold** *it* `code`".to_string()), "str", Some(&field))
            .unwrap(),
        "<strong>bold</strong> <em>it</em> <code>code</code>"
    );
    assert_eq!(
        formatter
            .format(&Value::String("<script>**x**</script>".to_string()), "str", Some(&field))
            .unwrap(),
        "&lt;script&gt;<strong>x</strong>&lt;/script&gt;"
    );
    assert_eq!(
        formatter.format(&Value::String("**bold**".to_string()), "str", None).unwrap(),
        "**bold**"
    );
    let default = formatter_for(&Value::Object(IndexMap::new()));
    assert_eq!(default.locale(), "pt-BR");
    assert_eq!(default.currency(), None);
}

#[test]
fn root_formatting_helpers_are_re_exported() {
    let rule = IndexMap::from([("gt".to_string(), Value::Int(3))]);
    assert!(crate::match_rule(&Value::Int(5), &rule).unwrap());
    assert_eq!(
        crate::sparkline_text(&Value::from_json(json!([1, 2, 3, 4, 5, 6, 7, 8]))),
        SPARK_BLOCKS[1..].concat()
    );
    let meta = Value::from_json(json!({"locale": "pt-BR"}));
    assert_eq!(crate::formatter_for(&meta), crate::Formatter::new("pt-BR"));
}

#[test]
fn markdown_html_escapes_before_tag_substitutions() {
    assert_eq!(
        markdown_html("**bold** *it* `code`"),
        "<strong>bold</strong> <em>it</em> <code>code</code>"
    );
    assert_eq!(
        markdown_html("<script>**x**</script>"),
        "&lt;script&gt;<strong>x</strong>&lt;/script&gt;"
    );
    assert_eq!(markdown_html("a & b \"quoted\" `x`"), "a &amp; b &#34;quoted&#34; <code>x</code>");
    assert_eq!(markdown_html("line **one\ntwo**"), "line <strong>one\ntwo</strong>");
}

#[test]
fn format_field_keeps_markdown_and_hide_if_missing() {
    let mut definition = IndexMap::new();
    definition.insert("markdown".to_string(), Value::Bool(true));
    definition.insert("hide_if_missing".to_string(), Value::Bool(false));
    let field = format_field("v", &definition).unwrap();
    assert_eq!(field.get("markdown").and_then(Value::as_bool), Some(true));
    assert_eq!(field.get("hide_if_missing").and_then(Value::as_bool), Some(false));
    definition.insert("markdown".to_string(), Value::from_json(json!("yes")));
    assert!(format_field("v", &definition).unwrap_err().to_string().contains("markdown"));
    definition.insert("markdown".to_string(), Value::Bool(true));
    definition.insert("hide_if_missing".to_string(), Value::from_json(json!(1)));
    assert!(format_field("v", &definition).unwrap_err().to_string().contains("hide_if_missing"));
    definition.insert("hide_if_missing".to_string(), Value::Bool(false));
    definition.insert("rounding".to_string(), Value::String("half_up".to_string()));
    definition.insert("decimal".to_string(), Value::Bool(true));
    let field = format_field("v", &definition).unwrap();
    assert_eq!(field.get("rounding").and_then(Value::as_str), Some("half_up"));
    assert_eq!(field.get("decimal").and_then(Value::as_bool), Some(true));
    definition.insert("rounding".to_string(), Value::String("nearest".to_string()));
    assert!(format_field("v", &definition).unwrap_err().to_string().contains("rounding"));
    definition.insert("rounding".to_string(), Value::String("half_up".to_string()));
    definition.insert("decimal".to_string(), Value::String("yes".to_string()));
    assert!(format_field("v", &definition).unwrap_err().to_string().contains("decimal"));
}

#[test]
fn format_field_keeps_column_width() {
    let mut definition = IndexMap::new();
    definition.insert("width".to_string(), Value::from_json(json!(30)));
    let field = format_field("total", &definition).unwrap();
    assert_eq!(field.get("width").and_then(Value::as_str), Some("30%"));
    definition.insert("width".to_string(), Value::from_json(json!("bad")));
    assert!(format_field("total", &definition).is_err());
}

#[test]
fn validation_specs_are_normalized() {
    let spec = value(json!({"type": "list", "values": ["a", 1]}));
    assert_eq!(
        normalize_validation(&spec, "v").unwrap().to_json(),
        json!({"type": "list", "values": ["a", "1"]})
    );
    let spec = value(json!({"type": "number", "min": 1, "max": 10}));
    assert_eq!(
        normalize_validation(&spec, "v").unwrap().to_json(),
        json!({"type": "number", "min": 1, "max": 10})
    );
    assert!(normalize_validation(&value(json!({"type": "list", "values": []})), "v").is_err());
    assert!(normalize_validation(&value(json!({"type": "list", "values": ["a,b"]})), "v").is_err());
    assert!(normalize_validation(&value(json!({"type": "list", "values": [null]})), "v").is_err());
    assert!(normalize_validation(&value(json!({"type": "number", "min": 5, "max": 1})), "v").is_err());
    assert!(normalize_validation(&value(json!({"type": "number", "min": true})), "v").is_err());
    assert!(normalize_validation(&value(json!({"type": "other"})), "v").is_err());
    assert!(normalize_validation(&value(json!({"type": "list", "values": ["a"], "extra": 1})), "v").is_err());
}

#[test]
fn literal_number_and_date_patterns() {
    let render = |v: Value, mask: &str| format_value(&v, mask, "en-US", None, None).unwrap();
    assert_eq!(render(value(json!(1234.5)), "#,##0.00"), "1,234.50");
    assert_eq!(render(value(json!(0.125)), "0.0%"), "12.5%");
    assert_eq!(render(Value::Decimal(rust_decimal::Decimal::new(2345, 3)), "0.00"), "2.34");
    assert_eq!(render(Value::Decimal(rust_decimal::Decimal::new(2355, 3)), "0.00"), "2.36");
    assert_eq!(render(value(json!(-12.5)), "#,##0.00;(#,##0.00)"), "(12.50)");
    assert_eq!(render(value(json!(2.5)), "###0.##"), "2.5");
    let date = Value::Date(chrono::NaiveDate::from_ymd_opt(2026, 12, 17).unwrap());
    assert_eq!(render(date.clone(), "MM/yy"), "12/26");
    assert_eq!(render(date, "dd/MM/yyyy"), "17/12/2026");
}

#[test]
fn footnote_constructors_set_fields() {
    let footnote = Footnote::new("Source").with_mark("*");
    assert_eq!(footnote.mark.as_deref(), Some("*"));
    assert_eq!(footnote.text, "Source");
    assert_eq!(footnote.to_value().get("mark"), Some(&Value::String("*".to_string())));
}

#[test]
fn huge_numbers_and_non_finite() {
    let en = format_number(1e300, 2, "en-US").unwrap();
    assert!(en.contains(','));
    assert!(en.contains('.'));
    let pt = format_number(-1e300, 0, "pt-BR").unwrap();
    assert!(pt.starts_with('-'));
    assert!(pt.contains('.'));
    let ptpt = format_number(1e300, 0, "pt-PT").unwrap();
    assert!(ptpt.contains('\u{a0}'));
    assert_eq!(format_number(f64::NAN, 2, "en-US").unwrap(), "nan");
    assert_eq!(format_number(f64::INFINITY, 2, "en-US").unwrap(), "inf");
    assert_eq!(format_number(f64::NEG_INFINITY, 2, "en-US").unwrap(), "-inf");
}

#[test]
fn rare_currency_codes_have_symbols() {
    let codes = [
        "USD", "EUR", "GBP", "JPY", "CNY", "INR", "RUB", "EGP", "ILS", "CAD", "AUD", "CHF", "MXN", "ARS", "CLP", "COP", "KRW", "SAR",
        "AED", "TRY", "ZAR", "SEK", "NOK", "DKK", "PLN", "CZK", "HUF", "RON", "NZD", "SGD", "HKD", "TWD", "THB", "IDR", "MYR", "PHP",
        "VND", "NGN", "KES", "BRL", "XYZ",
    ];
    for code in codes {
        for locale in ["en-US", "pt-BR", "de-DE", "ja-JP", "ar-EG", "he-IL", "en-GB"] {
            let rendered = format_currency(1234.5, code, locale).unwrap();
            assert!(!rendered.is_empty(), "{code} {locale}");
        }
    }
    assert_eq!(default_currency("en").unwrap(), "USD");
    assert!(format_currency(1.0, "", "en").unwrap().contains('1'));
    #[cfg(feature = "xlsx")]
    {
        assert_eq!(xlsx_currency_symbol("", "xx-YY"), "$");
        assert_eq!(xlsx_currency_symbol("XYZ", "en-US"), "XYZ");
    }
}

#[test]
fn footnote_conflicts_and_numeric_marks() {
    let mut fields = vec![
        value(json!({"name": "a", "footnote": {"mark": "*", "text": "One"}})),
        value(json!({"name": "b", "footnote": {"mark": "*", "text": "Two"}})),
    ];
    let mut state = FootnoteState::default();
    assert!(assign_footnote_marks(&mut fields, &mut state).is_err());

    let mut fields = vec![
        value(json!({"name": "a", "footnote": {"mark": "*", "text": "One"}})),
        value(json!({"name": "b", "footnote": {"mark": "†", "text": "One"}})),
    ];
    let mut state = FootnoteState::default();
    assert!(assign_footnote_marks(&mut fields, &mut state).is_err());

    let mut fields: Vec<Value> = (0..8)
        .map(|index| value(json!({"name": index.to_string(), "footnote": {"text": format!("Note {index}")}})))
        .collect();
    let mut state = FootnoteState::default();
    assign_footnote_marks(&mut fields, &mut state).unwrap();
    let marks: Vec<&str> = fields
        .iter()
        .filter_map(|field| field.get("footnote").and_then(|note| note.get("mark")).and_then(Value::as_str))
        .collect();
    assert_eq!(marks[6], "1");
    assert_eq!(marks[7], "2");
    assert_eq!(
        normalize_footnote(&value(json!({"mark": null, "text": "Note"})), "f").unwrap().mark,
        None
    );
}

#[test]
fn cell_rule_errors_and_datetime() {
    let bad_rules = [
        json!({"cell_rules": ["x"]}),
        json!({"cell_rules": [{"between": [1]}]}),
        json!({"cell_rules": [{"contains": 1}]}),
        json!({"cell_rules": [{"unknown": 1}]}),
        json!({"cell_rules": [{"lt": 0, "bogus": 1}]}),
    ];
    for rule in bad_rules {
        assert!(cell_style_dict(&Value::Int(0), &value(rule)).is_err());
    }

    let datetime = chrono::DateTime::parse_from_rfc3339("2024-01-02T03:04:05+00:00").unwrap();
    let rendered = format_value(&Value::DateTime(datetime), "date", "en-US", None, None).unwrap();
    assert!(rendered.contains("2024"));

    let field = format_field(
        "amount",
        &value(json!({"footnote_mark": "*", "data_bar": true})).as_object().unwrap().clone(),
    )
    .unwrap();
    assert_eq!(field.get("footnote_mark"), Some(&Value::String("*".to_string())));
}

#[test]
fn none_and_int_and_float() {
    assert_eq!(format_value(&Value::Null, "str", "pt-BR", None, None).unwrap(), "");
    assert_eq!(format_value(&Value::Int(1234), "int", "pt-BR", None, None).unwrap(), "1.234");
    assert_eq!(
        format_value(&Value::Float(1234.5), "float", "pt-BR", None, None).unwrap(),
        "1.234,50"
    );
    assert_eq!(
        format_value(&Value::Float(1234.5), "float", "en-US", None, None).unwrap(),
        "1,234.50"
    );
}

#[test]
fn percent_and_currency() {
    assert_eq!(format_value(&Value::Float(0.091), "percent", "pt-BR", None, None).unwrap(), "9,10%");
    assert_eq!(
        format_value(&Value::Float(1234.5), "currency", "pt-BR", None, None).unwrap(),
        "R$\u{a0}1.234,50"
    );
    assert_eq!(
        format_value(&Value::Float(1234.5), "currency", "en-US", None, None).unwrap(),
        "$1,234.50"
    );
    assert_eq!(
        format_value(&Value::Float(1234.5), "currency", "pt-BR", Some("EUR"), None).unwrap(),
        "€\u{a0}1.234,50"
    );
}

#[test]
fn currency_symbols_follow_babel_for_en_us_and_pt_br() {
    let cases = [
        ("EGP", "en-US", "EGP1,234.50"),
        ("EGP", "pt-BR", "EGP\u{a0}1.234,50"),
        ("CNY", "en-US", "CN¥1,234.50"),
        ("AUD", "pt-BR", "AU$\u{a0}1.234,50"),
        ("JPY", "en-US", "¥1,234"),
        ("JPY", "pt-BR", "JP¥\u{a0}1.234"),
        ("RUB", "en-US", "RUB1,234.50"),
        ("PHP", "pt-BR", "PHP\u{a0}1.234,50"),
    ];
    for (code, locale, expected) in cases {
        assert_eq!(
            format_value(&Value::Float(1234.5), "currency", locale, Some(code), None).unwrap(),
            expected,
            "{code} {locale}"
        );
    }
}

#[cfg(feature = "xlsx")]
#[test]
fn xlsx_currency_symbol_matches_babel() {
    assert_eq!(xlsx_currency_symbol("EGP", "ar-EG"), "ج.م.\u{200f}");
    assert_eq!(xlsx_currency_symbol("SAR", "ar-EG"), "ر.س.\u{200f}");
    assert_eq!(xlsx_currency_symbol("ILS", "ar-EG"), "₪");
    assert_eq!(xlsx_currency_symbol("EGP", "en-US"), "EGP");
    assert_eq!(xlsx_currency_symbol("USD", "pt-BR"), "US$");
}

#[test]
fn extended_locale_matrix_matches_babel() {
    let cases = [
        ("it-IT", "1.234,50", "1.234,50\u{a0}\u{20ac}", "9,10%"),
        ("nl-NL", "1.234,50", "\u{20ac}\u{a0}1.234,50", "9,10%"),
        ("pl-PL", "1\u{a0}234,50", "1\u{a0}234,50\u{a0}z\u{142}", "9,10%"),
        ("tr-TR", "1.234,50", "\u{20ba}1.234,50", "9,10%"),
        ("ko-KR", "1,234.50", "\u{20a9}1,234", "9.10%"),
        ("zh-TW", "1,234.50", "$1,234.50", "9.10%"),
        ("fr-CA", "1\u{a0}234,50", "1\u{a0}234,50\u{a0}$", "9,10%"),
        ("es-MX", "1,234.50", "$1,234.50", "9.10%"),
        ("de-AT", "1.234,50", "\u{20ac}\u{a0}1.234,50", "9,10%"),
        ("sv-SE", "1\u{a0}234,50", "1\u{a0}234,50\u{a0}kr", "9,10%"),
        ("cs-CZ", "1\u{a0}234,50", "1\u{a0}234,50\u{a0}K\u{10d}", "9,10%"),
        ("uk-UA", "1\u{a0}234,50", "1\u{a0}234,50\u{a0}\u{20b4}", "9,10%"),
        ("th-TH", "1,234.50", "\u{e3f}1,234.50", "9.10%"),
        ("vi-VN", "1.234,50", "1.234\u{a0}\u{20ab}", "9,10%"),
        ("id-ID", "1.234,50", "Rp1.234,50", "9,10%"),
        ("en-IN", "1,234.50", "\u{20b9}1,234.50", "9.10%"),
        ("ar-SA", "1,234.50", "\u{200f}1,234.50\u{a0}\u{631}.\u{633}.\u{200f}", "9.10%"),
        ("fa-IR", "1,234.50", "\u{200e}\u{631}\u{6cc}\u{627}\u{644}\u{a0}1,234", "9.10%"),
        ("ja-JP", "1,234.50", "\u{ffe5}1,234", "9.10%"),
        ("pt-PT", "1\u{a0}234,50", "1\u{a0}234,50\u{a0}\u{20ac}", "9,10%"),
    ];
    for (locale, number, currency, percent) in cases {
        assert_eq!(
            format_value(&Value::Float(1234.5), "float", locale, None, None).unwrap(),
            number,
            "float {locale}"
        );
        assert_eq!(
            format_value(&Value::Float(1234.5), "currency", locale, None, None).unwrap(),
            currency,
            "currency {locale}"
        );
        assert_eq!(
            format_value(&Value::Float(0.091), "percent", locale, None, None).unwrap(),
            percent,
            "percent {locale}"
        );
    }
}

#[test]
fn extended_date_matrix_matches_babel() {
    use chrono::NaiveDate;

    let date = NaiveDate::from_ymd_opt(2024, 12, 1).unwrap();
    let cases = [
        ("it-IT", "1 dic 2024"),
        ("nl-NL", "1 dec 2024"),
        ("pl-PL", "1 gru 2024"),
        ("tr-TR", "1 Ara 2024"),
        ("ko-KR", "2024. 12. 1."),
        ("zh-TW", "2024\u{5e74}12\u{6708}1\u{65e5}"),
        ("fr-CA", "1 d\u{e9}c. 2024"),
        ("es-MX", "1 dic 2024"),
        ("de-AT", "01.12.2024"),
        ("sv-SE", "1 dec. 2024"),
        ("cs-CZ", "1. 12. 2024"),
        ("uk-UA", "1 \u{433}\u{440}\u{443}\u{434}. 2024\u{202f}\u{440}."),
        ("th-TH", "1 \u{e18}.\u{e04}. 2024"),
        ("vi-VN", "1 thg 12, 2024"),
        ("id-ID", "1 Des 2024"),
        ("en-IN", "1 Dec 2024"),
        ("ar-SA", "01\u{200f}/12\u{200f}/2024"),
        ("fa-IR", "1 \u{62f}\u{633}\u{627}\u{645}\u{628}\u{631} 2024"),
        ("ja-JP", "2024/12/01"),
        ("pt-PT", "01/12/2024"),
    ];
    let mut mismatches = Vec::new();
    for (locale, expected) in cases {
        let actual = format_date(date, locale).unwrap();
        if actual != expected {
            mismatches.push(format!("{locale}: expected {expected:?}, got {actual:?}"));
        }
    }
    assert!(mismatches.is_empty(), "\n{}", mismatches.join("\n"));
}

#[test]
fn bool_and_date_and_invalid() {
    assert_eq!(format_value(&Value::Bool(true), "bool", "pt-BR", None, None).unwrap(), "Sim");
    assert_eq!(
        format_value(&Value::String("false".into()), "bool", "pt-BR", None, None).unwrap(),
        "Não"
    );
    assert_eq!(
        format_value(&Value::String("abc".into()), "int", "pt-BR", None, None).unwrap(),
        "abc"
    );
    assert_eq!(
        format_value(&Value::String("01/12/2024".into()), "date", "en-US", None, None).unwrap(),
        "01/12/2024"
    );
}

#[test]
fn unknown_locale_fails_closed() {
    assert!(format_value(&Value::Int(1), "int", "xx-YY", None, None).is_err());
    assert!(format_value(&Value::Int(1), "int", "pt_BR", None, None).is_ok());
}

#[test]
fn locale_matrix_matches_python() {
    use chrono::NaiveDate;

    let date = Value::Date(NaiveDate::from_ymd_opt(2024, 12, 1).unwrap());
    let cases = [
        ("pt-BR", "1.234,50", "R$\u{a0}1.234,50", "1 de dez. de 2024"),
        ("en-US", "1,234.50", "$1,234.50", "Dec 1, 2024"),
        ("de-DE", "1.234,50", "1.234,50\u{a0}€", "01.12.2024"),
        ("fr-FR", "1\u{202f}234,50", "1\u{202f}234,50\u{a0}€", "1 déc. 2024"),
        ("ja-JP", "1,234.50", "￥1,234", "2024/12/01"),
        (
            "ar-EG",
            "1,234.50",
            "\u{200f}1,234.50\u{a0}ج.م.\u{200f}",
            "01\u{200f}/12\u{200f}/2024",
        ),
        ("he-IL", "1,234.50", "\u{200f}1,234.50\u{a0}\u{200f}₪", "1 בדצמ׳ 2024"),
        ("ru-RU", "1\u{a0}234,50", "1\u{a0}234,50\u{a0}₽", "1 дек. 2024\u{202f}г."),
        ("zh-CN", "1,234.50", "¥1,234.50", "2024年12月1日"),
        ("hi-IN", "1,234.50", "₹1,234.50", "1 दिस॰ 2024"),
        ("pt-PT", "1\u{a0}234,50", "1\u{a0}234,50\u{a0}\u{20ac}", "01/12/2024"),
        ("es-ES", "1.234,50", "1.234,50\u{a0}\u{20ac}", "1 dic 2024"),
        ("en-GB", "1,234.50", "£1,234.50", "1 Dec 2024"),
    ];
    for (locale, number, currency, date_text) in cases {
        assert_eq!(
            format_value(&Value::Float(1234.5), "float", locale, None, None).unwrap(),
            number,
            "float {locale}"
        );
        assert_eq!(
            format_value(&Value::Float(1234.5), "currency", locale, None, None).unwrap(),
            currency,
            "currency {locale}"
        );
        assert_eq!(format_value(&date, "date", locale, None, None).unwrap(), date_text, "date {locale}");
    }

    for (locale, five_digit) in [("pt-PT", "12\u{a0}345,50"), ("es-ES", "12.345,50")] {
        assert_eq!(
            format_value(&Value::Float(12345.5), "float", locale, None, None).unwrap(),
            five_digit,
            "five digits {locale}"
        );
    }
    assert_eq!(format_value(&Value::Int(1234), "int", "pt-PT", None, None).unwrap(), "1\u{a0}234");
    assert_eq!(
        format_value(&Value::Float(-1234.5), "float", "es-ES", None, None).unwrap(),
        "-1.234,50"
    );
}

#[test]
fn field_text_and_substitutions() {
    let field = value(json!({"missing_text": "n/a", "substitutions": {"A": "Active"}}));
    assert_eq!(field_text(&Value::Null, Some(&field)).unwrap(), Some("n/a".into()));
    assert_eq!(field_text(&Value::String("A".into()), Some(&field)).unwrap(), Some("Active".into()));
    let number_field = value(json!({"substitutions": {"1": "one"}}));
    assert_eq!(field_text(&Value::Int(1), Some(&number_field)).unwrap(), Some("one".into()));
}

#[test]
fn match_rule_operators() {
    assert!(match_rule(&Value::Int(15), &value(json!({"gte": 10, "lt": 20})).as_object().unwrap().clone()).unwrap());
    assert!(!match_rule(&Value::Int(25), &value(json!({"gte": 10, "lt": 20})).as_object().unwrap().clone()).unwrap());
    assert!(match_rule(&Value::Int(10), &value(json!({"between": [10, 20]})).as_object().unwrap().clone()).unwrap());
    assert!(match_rule(
        &Value::String("cancelled by user".into()),
        &value(json!({"contains": "cancel"})).as_object().unwrap().clone()
    )
    .unwrap());
    assert!(match_rule(&Value::Null, &value(json!({"is_null": true})).as_object().unwrap().clone()).unwrap());
    assert!(match_rule(&Value::Int(1), &value(json!({"no_op_here": true})).as_object().unwrap().clone()).is_err());
}

#[test]
fn cell_style_first_match_wins() {
    let field = value(json!({"cell_rules": [{"lt": 0, "color": "#C00000", "bold": true}, {"lt": 100, "italic": true}]}));
    let style = cell_style_dict(&Value::Int(-5), &field).unwrap();
    assert_eq!(style.color.as_deref(), Some("#C00000"));
    assert!(style.bold);
    assert_eq!(cell_style(&Value::Int(-5), &field).unwrap(), "color:#C00000;font-weight:bold");
    assert_eq!(cell_style(&Value::Int(50), &field).unwrap(), "font-style:italic");
}

#[test]
fn footnote_marks_sequence_and_reuse() {
    let mut fields = vec![
        Value::from_json(json!({"footnote": {"mark": null, "text": "First"}})),
        Value::from_json(json!({"footnote": {"mark": null, "text": "Second"}})),
        Value::from_json(json!({"footnote": {"mark": null, "text": "First"}})),
        Value::from_json(json!({"footnote": {"mark": "‡", "text": "Pinned"}})),
    ];
    let mut state = FootnoteState::default();
    assign_footnote_marks(&mut fields, &mut state).unwrap();
    let marks: Vec<&str> = fields
        .iter()
        .map(|field| {
            field
                .get("footnote")
                .and_then(|note| note.get("mark"))
                .and_then(Value::as_str)
                .unwrap()
        })
        .collect();
    assert_eq!(marks, ["*", "†", "*", "‡"]);
}

#[test]
fn color_scale_interpolation() {
    assert_eq!(color_scale_fill(0.0, 0.0, 10.0, "#000000", "#FFFFFF"), "#000000");
    assert_eq!(color_scale_fill(10.0, 0.0, 10.0, "#000000", "#FFFFFF"), "#FFFFFF");
    assert_eq!(color_scale_fill(5.0, 0.0, 10.0, "#000000", "#FFFFFF"), "#808080");
    assert_eq!(color_scale_fill(99.0, 0.0, 10.0, "#000000", "#FFFFFF"), "#FFFFFF");
}

#[test]
fn sparkline_blocks() {
    assert_eq!(sparkline_text(&Value::from_json(json!([1, 2, 3, 4, 5, 6, 7, 8]))), "▁▂▃▄▅▆▇█");
    assert_eq!(sparkline_text(&Value::Null), "");
}

#[test]
fn format_field_defaults_and_validation() {
    let field = format_field("s", &value(json!({"label": "S"})).as_object().unwrap().clone()).unwrap();
    assert_eq!(field.get("format_mask").and_then(Value::as_str), Some("str"));
    assert_eq!(field.get("alignment").and_then(Value::as_str), Some("left"));
    assert!(format_field("v", &value(json!({"label": "V", "data_bar": "yes"})).as_object().unwrap().clone()).is_err());
    for spec in [
        json!({"label": "V", "aggregate": "bogus"}),
        json!({"label": "V", "spark_native": "yes"}),
        json!({"label": "V", "spanner": "  "}),
        json!({"label": "V", "markdown": "yes"}),
        json!({"label": "V", "width": 0}),
        json!({"label": "V", "validation": {"type": "list", "values": []}}),
        json!({"label": "V", "footnote": {"text": "T", "mark": 5}}),
    ] {
        assert!(
            format_field("v", &value(spec).as_object().unwrap().clone()).is_err(),
            "accepted invalid field"
        );
    }
}

#[test]
fn formatting_wrappers_patterns_and_footnote_edges() {
    assert_eq!(format_percent(0.091, "pt-BR").unwrap(), "9,10%");
    let date = chrono::NaiveDate::from_ymd_opt(2024, 12, 1).unwrap();
    assert_eq!(format_date(date, "en-US").unwrap(), "Dec 1, 2024");
    let datetime = chrono::DateTime::parse_from_rfc3339("2024-12-01T10:30:00+00:00").unwrap();
    assert_eq!(format_datetime(&datetime, "en-US").unwrap(), "Dec 1, 2024");

    assert!(normalize_footnote(&value(json!({"text": "T", "mark": 5})), "f").is_err());
    assert!(normalize_footnote(&value(json!(5)), "f").is_err());
    let mut fields = vec![
        Value::Int(1),
        value(json!({"footnote": {"text": ""}})),
        value(json!({"footnote": {"text": "First"}})),
        value(json!({"footnote": {"mark": "foo", "text": "Second"}})),
    ];
    let mut state = FootnoteState::default();
    assign_footnote_marks(&mut fields, &mut state).unwrap();
    assert_eq!(state.auto, 1);
    let note = Footnote::new("T").with_mark("*");
    assert_eq!(note.to_value().get("mark").and_then(Value::as_str), Some("*"));

    assert_eq!(color_scale_fill(5.0, 2.0, 2.0, "#000000", "#FFFFFF"), "#808080");
    assert_eq!(
        format_value(&Value::Date(date), "yyyy-MM-dd MMM d", "en-US", None, None).unwrap(),
        "2024-12-01 Dec 1"
    );
    assert_eq!(
        format_value(&Value::DateTime(datetime), "yyyy-MM-dd HH:mm %", "en-US", None, None).unwrap(),
        "2024-12-01 10:30 %"
    );
    let negative = format_value(&Value::Int(-1234), "#,##0.00;(#,##0.00)", "en-US", None, None).unwrap();
    assert!(negative.contains("1,234.00") && negative.starts_with('('), "{negative}");
    assert_eq!(format_value(&Value::Int(-5), "0.00", "en-US", None, None).unwrap(), "-5.00");
    assert_eq!(format_value(&Value::UInt(5), "0", "en-US", None, None).unwrap(), "5");
    assert_eq!(
        format_value(&Value::Decimal(rust_decimal::Decimal::new(125, 2)), "0.00", "en-US", None, None).unwrap(),
        "1.25"
    );
    assert!(format_value(&Value::Float(1.0), "float", "en-US", None, Some(&value(json!({"rounding": 5})))).is_err());
    assert!(format_value(
        &Value::Float(1.0),
        "float",
        "en-US",
        None,
        Some(&value(json!({"rounding": "nearest"})))
    )
    .is_err());
}

#[test]
fn style_visibility_rule_and_match_errors() {
    let field = value(json!({"cell_rules": [{"gte": 0, "color": "#123456", "italic": true}]}));
    assert!(cell_style(&Value::Int(1), &field).unwrap().contains("font-style:italic"));
    let rules = normalize_row_rules(
        Some(&value(json!([{"field": "x", "gte": 1, "color": "#112233", "italic": true}]))),
        "row_rules",
    )
    .unwrap();
    let style = row_style(&value(json!({"x": 2})), &rules);
    assert!(style.contains("color:#112233") && style.contains("font-style:italic"), "{style}");
    assert!(field_visible(&value(json!({"visible_when": "bad"})), &[]).is_err());
    assert!(field_text(&Value::String("x".into()), Some(&value(json!({"substitutions": ["A"]})))).is_err());
    for spec in [
        json!({"field": "x"}),
        json!([{"field": "x", "gte": 1}]),
        json!([{"field": "", "gte": 1, "bold": true}]),
        json!([{"field": "x", "gte": 1, "bold": true, "extra": 1}]),
        json!(["bad"]),
    ] {
        assert!(normalize_row_rules(Some(&value(spec)), "row_rules").is_err());
    }
    assert!(match_rule(&Value::Int(5), &IndexMap::from([("between".to_string(), Value::Int(10))])).is_err());
    assert!(match_rule(
        &Value::String("a".into()),
        &IndexMap::from([("contains".to_string(), Value::Int(5))])
    )
    .is_err());
    assert!(match_rule(&Value::String("a".into()), &IndexMap::from([("gt".to_string(), Value::Int(5))])).is_ok());
}

#[test]
fn width_validation_part_styles_and_non_finite_edges() {
    assert!(parse_hex_color(&value(json!(5)), "f").is_err());
    let scale = ColorScale::new("#000000", "#ffffff");
    assert_eq!(scale.to_value().get("min").and_then(Value::as_str), Some("#000000"));
    assert_eq!(localized_label("xx-YY", "bogus"), "");
    assert_eq!(normalize_column_width(&value(json!(50u64)), "w").unwrap(), "50%");
    assert_eq!(
        normalize_column_width(&Value::Decimal(rust_decimal::Decimal::new(50, 0)), "w").unwrap(),
        "50%"
    );
    assert!(normalize_column_width(&Value::Decimal(rust_decimal::Decimal::new(50, 1)), "w").is_ok());
    assert!(normalize_column_width(&value(json!(0.0000001)), "w").is_ok());
    assert!(normalize_column_width(&value(json!("0ch")), "w").is_err());
    assert_eq!(normalize_column_width(&value(json!("3ch")), "w").unwrap(), "3ch");
    assert!(normalize_part_styles(Some(&value(json!("bad")))).is_err());
    assert!(normalize_part_styles(Some(&value(json!({"header": 5})))).is_err());
    assert!(normalize_part_styles(Some(&value(json!({"header": {"color": 5}})))).is_err());
    assert!(normalize_part_styles(Some(&value(json!({"header": null}))))
        .unwrap()
        .as_object()
        .unwrap()
        .is_empty());

    assert!(normalize_validation(&value(json!("bad")), "v").is_err());
    assert!(normalize_validation(&value(json!({"type": "list", "values": ["a,b"]})), "v").is_err());
    assert!(normalize_validation(&value(json!({"type": "list", "values": ["a"]})), "v").is_ok());
    assert!(normalize_validation(&value(json!({"type": "number", "min": true})), "v").is_err());
    assert!(normalize_validation(&value(json!({"type": "number", "min": 5, "max": 1})), "v").is_err());
    assert_eq!(
        normalize_validation(&value(json!({"type": "number", "min": 1})), "v")
            .unwrap()
            .get("type")
            .and_then(Value::as_str),
        Some("number")
    );
    assert_eq!(format_value(&Value::String("x".into()), "yyyy", "en-US", None, None).unwrap(), "x");
    assert_eq!(format_value(&Value::String("x".into()), "0.00", "en-US", None, None).unwrap(), "x");
    let nan = format_value(
        &Value::Float(f64::NAN),
        "float",
        "en-US",
        None,
        Some(&value(json!({"rounding": "half_up"}))),
    )
    .unwrap();
    assert!(nan.to_lowercase().contains("nan"), "{nan}");
    let infinite = format_value(
        &Value::Float(f64::INFINITY),
        "percent",
        "en-US",
        None,
        Some(&value(json!({"rounding": "half_up"}))),
    )
    .unwrap();
    assert!(infinite.contains('∞') || infinite.contains("inf"), "{infinite}");
    assert!(
        field_text(&Value::String("A".into()), Some(&value(json!({"substitutions": {"A": "Active"}}))))
            .unwrap()
            .is_some()
    );
}
