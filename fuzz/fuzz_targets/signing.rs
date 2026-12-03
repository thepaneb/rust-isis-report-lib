#![no_main]

use isis_report_lib::{verify_pdf, KeyMaterial, SignatureAlg};
use libfuzzer_sys::fuzz_target;

const KEY: &[u8] = b"0123456789abcdef0123456789abcdef";

fuzz_target!(|data: &[u8]| {
    let _ = verify_pdf(data, KeyMaterial::Single(KEY), SignatureAlg::HmacSha256);
});
