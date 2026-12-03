#![no_main]

use isis_report_lib::{build_report, Value};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(text) else {
        return;
    };
    let Some(raw_layout) = parsed.as_object() else {
        return;
    };
    let layout_value = Value::from_json(serde_json::Value::Object(raw_layout.clone()));
    let Some(layout) = layout_value.as_object() else {
        return;
    };
    let rows = vec![
        Value::from_json(serde_json::json!({
            "name": "a",
            "total": 1,
            "status": "ok",
            "when": "2024-01-01",
            "items": [{"x": 1}, {"x": 2}]
        })),
        Value::from_json(serde_json::json!({
            "name": "b",
            "total": -5,
            "status": "cancelled",
            "when": "2024-02-02",
            "items": []
        })),
    ];
    if let Ok((dataset, normalized)) = build_report(&rows, layout) {
        assert!(dataset.is_object(), "dataset must be an object");
        assert!(normalized.is_object(), "normalized layout must be an object");
    }
});
