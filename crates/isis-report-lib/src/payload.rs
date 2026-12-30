//! Payload envelope validation, metadata defaults and operator quotas.
//!
//! The envelope is validated against the same contract as the Python library:
//! unknown top-level/meta keys and mistyped values fail closed, before any
//! shaping or rendering. Error messages name fields and shapes, never payload
//! values.

use chrono::Local;
use indexmap::IndexMap;

use crate::error::{Error, Result};
use crate::media::{normalize_image_src, normalize_watermark};
use crate::value::Value;
pub use isis_report_core::limits::{Limits, DEFAULT_LIMITS, DEFAULT_MAX_BYTES, DEFAULT_MAX_ROWS};
pub use isis_report_core::meta::Meta;

const META_KEYS: [&str; 21] = [
    "title",
    "sub_title",
    "company",
    "author",
    "subject",
    "keywords",
    "mode",
    "page",
    "locale",
    "direction",
    "currency",
    "accent_color",
    "theme",
    "style",
    "logo",
    "watermark",
    "printed_at",
    "summary_side",
    "source_note",
    "empty_text",
    "limits",
];

/// A validated payload ready for shaping.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Payload {
    /// Original payload value.
    pub raw: Value,
    /// Normalized metadata.
    pub meta: Meta,
    /// Layout object, when provided.
    pub layout: Option<IndexMap<String, Value>>,
    /// Validated data rows.
    pub data: Vec<Value>,
    /// Optional row-grouping field names for flat table reports.
    pub group_by: Option<Vec<String>>,
    /// `None` means the key was absent; `Some` means it was present (possibly
    /// null or empty), which switches the pipeline to composed sections.
    pub sections: Option<Vec<IndexMap<String, Value>>>,
    /// Quotas declared inside the payload.
    pub payload_limits: Option<Limits>,
}

#[derive(Default)]
struct Problems {
    messages: Vec<String>,
    first_field: Option<String>,
    total: usize,
}

impl Problems {
    fn push(&mut self, path: &str, message: &str) {
        if self.first_field.is_none() {
            self.first_field = Some(path.to_string());
        }
        self.total += 1;
        if self.messages.len() < 3 {
            self.messages.push(format!("{path}: {message}"));
        }
    }

    fn finish(self) -> Result<()> {
        if self.total == 0 {
            return Ok(());
        }
        let more = if self.total > 3 {
            format!(" (+{} more)", self.total - 3)
        } else {
            String::new()
        };
        let problems = if self.total == 1 { "problem" } else { "problems" };
        let field = self.first_field.unwrap_or_else(|| "payload".to_string());
        Err(Error::payload_field(
            field,
            format!("Invalid payload ({} {problems}): {}{more}", self.total, self.messages.join("; ")),
        ))
    }
}

/// Human-readable value type used in validation messages.
pub fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Int(_) | Value::UInt(_) => "int",
        Value::Float(_) => "float",
        Value::Decimal(_) => "Decimal",
        Value::String(_) => "str",
        Value::Date(_) => "date",
        Value::DateTime(_) => "datetime",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

fn is_string_or_null(value: &Value) -> bool {
    matches!(value, Value::String(_) | Value::Null)
}

pub(crate) fn validate_group_by_value(value: &Value, field: &str) -> Result<()> {
    let Some(items) = value.as_array() else {
        return Err(Error::option_field(
            field,
            format!("Invalid {field} (must be a list of field names)"),
        ));
    };
    if items.is_empty() {
        return Err(Error::option_field(field, format!("Invalid {field} (must be a non-empty list)")));
    }
    for (index, item) in items.iter().enumerate() {
        match item.as_str() {
            Some(name) if !name.is_empty() => {}
            _ => {
                return Err(Error::option_field(
                    format!("{field}.{index}"),
                    format!("Invalid {field}.{index} (must be a non-empty string)"),
                ))
            }
        }
    }
    Ok(())
}

fn validate_group_by_shape(value: &Value, field: &str, problems: &mut Problems) {
    let Some(items) = value.as_array() else {
        problems.push(field, "Input should be a valid list");
        return;
    };
    if items.is_empty() {
        problems.push(field, "Input should be a non-empty list");
        return;
    }
    for (index, item) in items.iter().enumerate() {
        match item.as_str() {
            Some(name) if !name.is_empty() => {}
            _ => problems.push(&format!("{field}.{index}"), "Input should be a valid non-empty string"),
        }
    }
}

fn validate_meta(meta: &Value, problems: &mut Problems) {
    if meta.is_null() {
        return;
    }
    let Some(object) = meta.as_object() else {
        problems.push("meta", "Input should be a valid dictionary or instance of MetaInfo");
        return;
    };
    for (key, value) in object {
        if !META_KEYS.contains(&key.as_str()) {
            problems.push(&format!("meta.{key}"), "Extra inputs are not permitted");
            continue;
        }
        let string_field = matches!(
            key.as_str(),
            "title"
                | "sub_title"
                | "company"
                | "author"
                | "subject"
                | "keywords"
                | "mode"
                | "locale"
                | "currency"
                | "accent_color"
                | "logo"
        );
        if key == "mode" && value.is_null() {
            problems.push("meta.mode", "Input should be a valid string");
        } else if key == "theme" && !(value.is_null() || value.is_string() || value.is_object()) {
            problems.push("meta.theme", "Input should be a valid string or dictionary");
        } else if key == "style" && !(value.is_null() || value.is_object()) {
            problems.push("meta.style", "Input should be a valid dictionary");
        } else if string_field && !is_string_or_null(value) {
            problems.push(&format!("meta.{key}"), "Input should be a valid string");
        }
        match key.as_str() {
            "page" if !value.is_null() && !value.is_object() => {
                problems.push("meta.page", "Input should be a valid dictionary");
            }
            "direction" if !value.is_null() => match value.as_str() {
                Some("ltr" | "rtl") => {}
                _ => problems.push("meta.direction", "Input should be 'ltr' or 'rtl'"),
            },
            _ => {}
        }
    }
}

/// Validate the top-level envelope against the ReportPayload model.
pub fn validate_payload_shape(payload: &Value) -> Result<()> {
    let Some(object) = payload.as_object() else {
        return Err(Error::payload_field(
            "payload",
            format!("Invalid payload (must be an object): {}", type_name(payload)),
        ));
    };
    let mut problems = Problems::default();
    for key in object.keys() {
        if !matches!(key.as_str(), "meta" | "layout" | "data" | "sections" | "group_by") {
            problems.push(key, "Extra inputs are not permitted");
        }
    }
    if let Some(meta) = object.get("meta") {
        validate_meta(meta, &mut problems);
    }
    if let Some(layout) = object.get("layout") {
        if !layout.is_null() && !layout.is_object() {
            problems.push("layout", "Input should be a valid dictionary");
        }
    }
    if let Some(data) = object.get("data") {
        if !data.is_array() {
            problems.push("data", "Input should be a valid list");
        }
    }
    if let Some(sections) = object.get("sections") {
        if !sections.is_null() {
            match sections {
                Value::Array(items) => {
                    for (index, item) in items.iter().enumerate() {
                        if !item.is_object() {
                            problems.push(&format!("sections.{index}"), "Input should be a valid dictionary");
                        }
                    }
                }
                _ => problems.push("sections", "Input should be a valid list"),
            }
        }
    }
    if let Some(group_by) = object.get("group_by") {
        validate_group_by_shape(group_by, "group_by", &mut problems);
    }
    problems.finish()
}

/// Fill display metadata the payload did not provide (print timestamp,
/// direction) and normalize logo/watermark/limits.
pub fn with_meta_defaults(meta: Option<&Value>) -> Result<Meta> {
    let mut object = match meta {
        Some(Value::Object(object)) => object.clone(),
        Some(Value::Null) | None => IndexMap::new(),
        Some(_) => {
            return Err(Error::payload_field(
                "meta",
                "Invalid payload (1 problem): meta: Input should be a valid dictionary or instance of MetaInfo",
            ))
        }
    };

    let printed_at_missing = object.get("printed_at").map(|value| !value.truthy()).unwrap_or(true);
    if printed_at_missing {
        object.insert(
            "printed_at".to_string(),
            Value::String(Local::now().format("%Y-%m-%d %H:%M").to_string()),
        );
    }

    let direction_missing = object.get("direction").map(|value| !value.truthy()).unwrap_or(true);
    if direction_missing {
        object.insert("direction".to_string(), Value::String("ltr".to_string()));
    }

    if let Some(theme) = object.get("theme").cloned() {
        if let Some(tokens) = crate::themes::normalize_theme(Some(&theme))? {
            object.insert("theme_tokens".to_string(), tokens);
        }
    }

    if let Some(style) = object.get("style").cloned() {
        if !style.is_null() {
            let normalized = crate::formatting::normalize_part_styles(Some(&style))?;
            object.insert("style".to_string(), normalized);
        }
    }

    if let Some(source_note) = object.get("source_note") {
        if !source_note.is_null() {
            match source_note.as_str() {
                Some(text) if !text.is_empty() => {}
                _ => {
                    return Err(Error::option_field(
                        "meta.source_note",
                        "Invalid meta.source_note (must be a non-empty string)",
                    ))
                }
            }
        }
    }

    if let Some(summary_side) = object.get("summary_side") {
        if !summary_side.is_null() && !matches!(summary_side.as_str(), Some("top" | "bottom")) {
            return Err(Error::option_field(
                "meta.summary_side",
                "Invalid meta.summary_side (expected top|bottom)",
            ));
        }
    }

    if let Some(logo) = object.get("logo").cloned() {
        if !logo.is_null() {
            let normalized = normalize_image_src(&logo, "meta.logo")?;
            object.insert("logo".to_string(), Value::String(normalized));
        }
    }

    if let Some(watermark) = object.get("watermark").cloned() {
        if !watermark.is_null() {
            let normalized = normalize_watermark(&watermark)?;
            if let Some(watermark) = normalized {
                object.insert("watermark".to_string(), watermark.to_value());
            }
        }
    }

    if let Some(limits) = object.get("limits").cloned() {
        if !limits.is_null() {
            let normalized = normalize_limits(&limits)?;
            object.insert("limits".to_string(), normalized.to_value());
        }
    }

    Ok(Meta::from_object(object))
}

/// Validate and normalize a limits object.
pub fn normalize_limits(value: &Value) -> Result<Limits> {
    isis_report_core::limits::parse_limits(value).map_err(|error| Error::option_field(error.field(), error.message()))
}

fn count_data_records(value: &Value) -> usize {
    let mut count = 0usize;
    let mut stack: Vec<&Value> = vec![value];
    while let Some(node) = stack.pop() {
        match node {
            Value::Array(values) => stack.extend(values.iter()),
            Value::Object(values) => {
                count += 1;
                stack.extend(values.values());
            }
            _ => {}
        }
    }
    count
}

fn count_payload_records(payload: &Value) -> usize {
    let Some(object) = payload.as_object() else {
        return 0;
    };
    if object.contains_key("sections") {
        let Some(sections) = object.get("sections").and_then(Value::as_array) else {
            return 0;
        };
        let mut total = 0usize;
        for section in sections {
            let Some(section) = section.as_object() else {
                continue;
            };
            let section_type = section.get("type").and_then(Value::as_str).unwrap_or("table");
            match section_type {
                "table" | "crosstab" => {
                    total += section.get("data").map(count_data_records).unwrap_or_default();
                }
                "kpi" => {
                    total += section.get("items").map(count_data_records).unwrap_or_default();
                }
                _ => {}
            }
        }
        return total;
    }
    object.get("data").map(count_data_records).unwrap_or_default()
}

/// Counts serialized bytes without keeping the JSON buffer in memory.
#[derive(Default)]
struct ByteCounter(usize);

impl std::io::Write for ByteCounter {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.0 += buffer.len();
        Ok(buffer.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Enforce the effective quotas before any expensive shaping.
pub fn check_quotas(payload: &Value, limits: Limits) -> Result<()> {
    if limits.is_empty() {
        return Ok(());
    }
    if let Some(max_bytes) = limits.max_bytes {
        // Serialize straight into a counter: a large payload would otherwise be
        // cloned into a JSON value and then into a full byte buffer just to be
        // measured.
        let mut counter = ByteCounter::default();
        serde_json::to_writer(&mut counter, payload)
            .map_err(|error| Error::payload_field("payload", format!("Payload is nested too deeply to measure its size: {error}")))?;
        if counter.0 > max_bytes {
            return Err(Error::option_field(
                "max_bytes",
                format!("Payload is {} bytes, exceeding the max_bytes limit ({max_bytes})", counter.0),
            ));
        }
    }
    if let Some(max_rows) = limits.max_rows {
        let total = count_payload_records(payload);
        if total > max_rows {
            return Err(Error::option_field(
                "max_rows",
                format!("Payload has {total} data records, exceeding the max_rows limit ({max_rows})"),
            ));
        }
    }
    Ok(())
}

/// Validate and normalize a payload. `operator_limits = None` applies the
/// default operator caps; `Some(Limits::none())` disables them.
pub fn normalize_payload(payload: &Value, operator_limits: Option<Limits>) -> Result<Payload> {
    validate_payload_shape(payload)?;
    let object = payload.as_object().expect("validated object");
    let meta = with_meta_defaults(object.get("meta"))?;
    let payload_limits = meta.limits();
    let operator = operator_limits.unwrap_or_else(Limits::defaults);
    let effective = operator.tightened_with(payload_limits.unwrap_or_default());
    check_quotas(payload, effective)?;

    let layout = object.get("layout").and_then(Value::as_object).cloned();
    let data = object.get("data").and_then(Value::as_array).cloned().unwrap_or_default();
    let group_by = match object.get("group_by") {
        None => None,
        Some(value) => {
            let names: Vec<String> = value
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect();
            if let Some(layout) = &layout {
                if !layout.is_empty() {
                    for name in &names {
                        if !layout.contains_key(name) {
                            return Err(Error::option_field(
                                "group_by",
                                format!("Unknown group_by field {name:?} (not present in layout)"),
                            ));
                        }
                    }
                }
            }
            Some(names)
        }
    };
    let sections = if object.contains_key("sections") {
        Some(
            object
                .get("sections")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|section| section.as_object().cloned())
                .collect(),
        )
    } else {
        None
    };
    Ok(Payload {
        raw: payload.clone(),
        meta,
        layout,
        data,
        group_by,
        sections,
        payload_limits,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn value(value: serde_json::Value) -> Value {
        Value::from_json(value)
    }

    #[test]
    fn limit_builders_set_caps() {
        let limits = Limits::none().with_max_rows(10).with_max_bytes(2048);
        assert_eq!(limits.max_rows, Some(10));
        assert_eq!(limits.max_bytes, Some(2048));
        assert!(!limits.is_empty());
        assert_eq!(Limits::defaults().max_rows, Some(DEFAULT_MAX_ROWS));
        assert_eq!(Limits::defaults().max_bytes, Some(DEFAULT_MAX_BYTES));
        assert_eq!(DEFAULT_LIMITS, Limits::defaults());
    }

    #[test]
    fn quota_byte_measurement_uses_the_serialized_size() {
        let payload = value(json!({"meta": {"title": "T"}, "data": [{"a": 1}]}));
        let size = serde_json::to_vec(&payload).unwrap().len();
        assert!(check_quotas(&payload, Limits::none().with_max_bytes(size)).is_ok());
        let error = check_quotas(&payload, Limits::none().with_max_bytes(size - 1)).unwrap_err();
        assert!(error.to_string().contains(&size.to_string()), "{error}");
        assert!(check_quotas(&payload, Limits::none()).is_ok());
    }

    #[test]
    fn meta_and_section_validation_edges() {
        assert!(normalize_payload(&value(json!({"meta": null, "data": []})), None).is_ok());
        assert!(normalize_payload(&value(json!({"meta": 1, "data": []})), None).is_err());
        assert!(normalize_payload(&value(json!({"meta": {"summary_side": "middle"}, "data": []})), None).is_err());
        assert!(normalize_payload(&value(json!({"meta": {"source_note": 1}, "data": []})), None).is_err());
        assert!(normalize_payload(&value(json!({"meta": {"source_note": ""}, "data": []})), None).is_err());
        assert!(normalize_payload(&value(json!({"meta": {"logo": "not-a-data-uri"}, "data": []})), None).is_err());
        assert!(normalize_payload(&value(json!({"meta": {"watermark": 1}, "data": []})), None).is_err());
        assert!(normalize_payload(&value(json!({"meta": {"limits": {"max_rows": 0}}, "data": []})), None).is_err());
        assert!(normalize_payload(&value(json!({"meta": {"limits": {"bogus": 1}}, "data": []})), None).is_err());
        assert!(normalize_payload(&value(json!({"sections": 1})), None).is_err());
        assert!(normalize_payload(&value(json!({"sections": [1]})), None).is_err());
        assert_eq!(count_payload_records(&Value::Int(1)), 0);
        assert_eq!(count_payload_records(&value(json!({"sections": 1}))), 0);
        assert_eq!(
            count_payload_records(&value(json!({"sections": [1, {"type": "table", "data": [{"a": 1}]}]}))),
            1
        );
    }

    #[test]
    fn rejects_unknown_top_level_keys() {
        let error = normalize_payload(&value(json!({"meta": {"title": "T"}, "data": [], "bogus": 1})), None).unwrap_err();
        assert!(error.to_string().contains("Invalid payload"));
        assert!(error.to_string().contains("bogus"));
    }

    #[test]
    fn rejects_unknown_meta_keys_and_mistyped_values() {
        let error = normalize_payload(&value(json!({"meta": {"title": "T", "bogus": 1}, "data": []})), None).unwrap_err();
        assert!(error.to_string().contains("meta.bogus"));
        let error = normalize_payload(&value(json!({"meta": {"title": 123}, "data": []})), None).unwrap_err();
        assert!(error.to_string().contains("meta.title"));
    }

    #[test]
    fn fills_printed_at_and_direction() {
        let payload = normalize_payload(&value(json!({"meta": {"title": "T"}, "data": []})), None).unwrap();
        assert!(payload.meta.get("printed_at").is_some());
        assert_eq!(payload.meta.direction(), "ltr");
    }

    #[test]
    fn quotas_only_tighten() {
        let payload = value(json!({
            "meta": {"title": "T", "limits": {"max_rows": 100}},
            "data": [{"a": 1}, {"a": 2}]
        }));
        let error = normalize_payload(&payload, Some(Limits::new(Some(1), None))).unwrap_err();
        assert!(error.to_string().contains("max_rows limit (1)"));
    }

    #[test]
    fn counts_nested_records() {
        let payload = value(json!({"meta": {"title": "T"}, "data": [{"g": "x", "items": [{"a": 1}, {"a": 2}]}]}));
        let error = normalize_payload(&payload, Some(Limits::new(Some(2), None))).unwrap_err();
        assert!(error.to_string().contains("3 data records"));
    }

    #[test]
    fn sections_switch_the_pipeline() {
        let payload = normalize_payload(&value(json!({"meta": {"title": "T"}, "sections": []})), None).unwrap();
        assert!(payload.sections.is_some());
        assert!(payload.data.is_empty());
    }

    #[test]
    fn invalid_limits_fail_closed() {
        for limits in [
            json!("10"),
            json!([10]),
            json!({"max_rows": 0}),
            json!({"max_rows": -1}),
            json!({"max_rows": 1.5}),
            json!({"max_rows": true}),
            json!({"max_row": 5}),
        ] {
            let payload = value(json!({"meta": {"title": "T", "limits": limits}, "data": []}));
            assert!(normalize_payload(&payload, None).is_err());
        }
    }

    #[test]
    fn meta_accessors_limits_and_type_names() {
        use chrono::{FixedOffset, NaiveDate};
        use rust_decimal::Decimal;

        let png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAFgwJ/lK3Q6wAAAABJRU5ErkJggg==";
        let payload = value(json!({
            "meta": {
                "title": "T",
                "sub_title": "S",
                "company": "C",
                "author": "A",
                "subject": "Sub",
                "keywords": "one,two",
                "mode": "exact",
                "page": {"orientation": "landscape"},
                "locale": "en-US",
                "direction": "rtl",
                "currency": "USD",
                "accent_color": "#112233",
                "logo": png,
                "watermark": {"text": "Draft"},
                "printed_at": "2024-01-01 10:00",
                "summary_side": "top",
                "source_note": "Source",
                "empty_text": "Empty",
                "limits": {"max_rows": 3, "max_bytes": 100000}
            },
            "data": []
        }));
        let normalized = normalize_payload(&payload, Some(Limits::none())).unwrap();
        let meta = &normalized.meta;
        assert_eq!(meta.title(), Some("T"));
        assert_eq!(meta.sub_title(), Some("S"));
        assert_eq!(meta.company(), Some("C"));
        assert_eq!(meta.author(), Some("A"));
        assert_eq!(meta.subject(), Some("Sub"));
        assert_eq!(meta.keywords(), Some("one,two"));
        assert_eq!(meta.mode(), Some("exact"));
        assert_eq!(meta.locale(), "en-US");
        assert_eq!(meta.direction(), "rtl");
        assert_eq!(meta.currency(), Some("USD"));
        assert_eq!(meta.accent_color(), Some("#112233"));
        assert_eq!(meta.logo(), Some(png));
        assert!(meta.watermark().is_some());
        assert!(meta.page().is_some());
        assert_eq!(meta.printed_at_text().as_deref(), Some("2024-01-01 10:00"));
        assert_eq!(meta.summary_side(), Some("top"));
        assert_eq!(meta.source_note(), Some("Source"));
        assert_eq!(meta.empty_text().and_then(Value::as_str), Some("Empty"));
        assert_eq!(meta.limits().and_then(|limits| limits.max_rows), Some(3));
        assert!(!meta.as_object().is_empty());

        let mut meta = meta.clone();
        meta.set("note", "x");
        assert_eq!(meta.get("note").and_then(Value::as_str), Some("x"));

        let limits = Limits::new(Some(1), Some(2));
        assert_eq!(limits.to_value().to_json(), json!({"max_rows": 1, "max_bytes": 2}));
        assert!(limits.to_string().contains("max_rows: Some(1)"));

        let cases = [
            (Value::Null, "NoneType"),
            (Value::Bool(true), "bool"),
            (Value::Int(1), "int"),
            (Value::UInt(1), "int"),
            (Value::Float(1.0), "float"),
            (Value::Decimal(Decimal::new(1, 0)), "Decimal"),
            (Value::String("x".into()), "str"),
            (Value::Date(NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()), "date"),
            (
                Value::DateTime(chrono::DateTime::<FixedOffset>::parse_from_rfc3339("2024-01-01T00:00:00+00:00").unwrap()),
                "datetime",
            ),
            (Value::Array(vec![]), "list"),
            (Value::Object(IndexMap::new()), "dict"),
        ];
        for (value, expected) in cases {
            assert_eq!(type_name(&value), expected);
        }
    }

    #[test]
    fn validates_shapes_limits_and_quota_errors() {
        assert!(validate_payload_shape(&value(json!([])))
            .unwrap_err()
            .to_string()
            .contains("must be an object"));
        assert!(with_meta_defaults(Some(&value(json!(1)))).is_err());

        for bad in [
            json!({"meta": "x", "data": []}),
            json!({"meta": {"mode": null}, "data": []}),
            json!({"meta": {"page": 1}, "data": []}),
            json!({"meta": {"direction": "up"}, "data": []}),
            json!({"layout": 1, "data": []}),
            json!({"meta": {}, "data": 1}),
            json!({"meta": {}, "sections": "x"}),
            json!({"meta": {}, "sections": [1]}),
            json!({"meta": {}, "extra": 1}),
        ] {
            assert!(
                normalize_payload(&value(bad), Some(Limits::none())).is_err(),
                "accepted invalid payload"
            );
        }

        let many = value(json!({"meta": {}, "a": 1, "b": 2, "c": 3, "d": 4}));
        assert!(validate_payload_shape(&many).unwrap_err().to_string().contains("(+1 more)"));

        assert_eq!(
            normalize_limits(&value(json!({"max_rows": 3, "max_bytes": 4}))).unwrap(),
            Limits::new(Some(3), Some(4))
        );
        assert!(normalize_limits(&value(json!({"max_rows": null}))).unwrap().is_empty());
        assert!(normalize_limits(&value(json!({"bogus": 1}))).is_err());
        assert!(normalize_limits(&value(json!({"max_rows": 1.5}))).is_err());

        let payload = value(json!({"meta": {"title": "T"}, "data": []}));
        let error = check_quotas(&payload, Limits::new(None, Some(1))).unwrap_err();
        assert!(error.to_string().contains("max_bytes limit"));
    }

    #[test]
    fn group_by_shape_and_field_validation() {
        let payload = normalize_payload(
            &value(json!({
                "meta": {"title": "T"},
                "layout": {"region": {"label": "Region", "format_mask": "str"}, "amount": {"label": "Amount", "format_mask": "float"}},
                "data": [{"region": "S", "amount": 1.0}],
                "group_by": ["region"]
            })),
            None,
        )
        .unwrap();
        assert_eq!(payload.group_by, Some(vec!["region".to_string()]));

        let bad_shape = normalize_payload(
            &value(json!({"layout": {"region": {"label": "Region"}}, "data": [], "group_by": "region"})),
            None,
        )
        .unwrap_err();
        assert!(bad_shape.to_string().contains("group_by"), "{bad_shape}");

        let bad_field = normalize_payload(
            &value(json!({
                "layout": {"region": {"label": "Region"}},
                "data": [],
                "group_by": ["missing"]
            })),
            None,
        )
        .unwrap_err();
        assert!(bad_field.to_string().contains("Unknown group_by field"), "{bad_field}");
    }
}
