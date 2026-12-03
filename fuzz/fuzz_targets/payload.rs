#![no_main]

use isis_report_lib::{prepare_report, Value};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(text) else {
        return;
    };
    let payload = if parsed.is_object() {
        Value::from_json(parsed)
    } else {
        let mut object = serde_json::Map::new();
        object.insert("data".to_string(), parsed);
        Value::from_json(serde_json::Value::Object(object))
    };
    if let Ok(prepared) = prepare_report(&payload, None) {
        assert!(prepared.dataset.is_object(), "prepared dataset must be an object");
        assert!(prepared.layout.is_object(), "prepared layout must be an object");
    }
});
