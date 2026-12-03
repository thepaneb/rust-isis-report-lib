//! Sign and verify a PDF with HMAC-SHA256.
//!
//! ```console
//! cargo run -p isis-report-lib --example signing
//! ```

use isis_report_lib::{generate_hmac_key, sign_pdf, verify_pdf, KeyMaterial, SignatureAlg};

fn main() -> isis_report_lib::Result<()> {
    let key = generate_hmac_key(32)?;
    let pdf = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n";
    let signed = sign_pdf(pdf, &key, SignatureAlg::HmacSha256, Some("example-key"), None)?;

    let info = verify_pdf(&signed, KeyMaterial::Single(&key), SignatureAlg::HmacSha256);
    println!("valid={} reason={} sha256={:?}", info.valid, info.reason, info.sha256);
    assert!(info.valid);

    let mut tampered = signed.clone();
    tampered[5] = b'2';
    let info = verify_pdf(&tampered, KeyMaterial::Single(&key), SignatureAlg::HmacSha256);
    println!("tampered: valid={} reason={}", info.valid, info.reason);
    assert!(!info.valid);
    Ok(())
}
