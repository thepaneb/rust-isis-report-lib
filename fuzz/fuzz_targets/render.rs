#![no_main]

use isis_report_lib::{prepare_report, render_report_html, Value};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(text) else {
        return;
    };
    let payload = Value::from_json(parsed);
    if let Ok(prepared) = prepare_report(&payload, None) {
        let meta = prepared.meta.to_value();
        let _ = render_report_html(&prepared.dataset, &prepared.layout, &meta, "tabular.jinja", None, false);
    }
});
