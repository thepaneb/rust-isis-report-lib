#![no_main]

use isis_report_lib::parse_toon;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(payload) = parse_toon(text) {
        assert!(payload.is_object(), "parse_toon must return a payload object");
    }
});
