//! Signature edge cases ported from the Python signing tests.

use indexmap::IndexMap;
#[cfg(feature = "sign")]
use isis_report_lib::verify_pdf_with_key;
use isis_report_lib::{generate_hmac_key, sign_pdf, verify_pdf, KeyMaterial, SignatureAlg, HMAC_MIN_KEY_BYTES};

const PDF: &[u8] = b"%PDF-1.4\ntrailer\n%%EOF\n";

fn hmac_key() -> Vec<u8> {
    generate_hmac_key(HMAC_MIN_KEY_BYTES).unwrap()
}

#[test]
fn hmac_roundtrip_metadata_and_wrong_keys() {
    let key = hmac_key();
    let signed = sign_pdf(PDF, &key, SignatureAlg::HmacSha256, Some("k1"), Some("2024-01-01T00:00:00Z")).unwrap();
    let info = verify_pdf(&signed, KeyMaterial::Single(&key), SignatureAlg::HmacSha256);
    assert!(info.valid, "{:?}", info.reason);
    assert_eq!(info.alg.as_deref(), Some("hmac-sha256"));
    assert_eq!(info.key_id.as_deref(), Some("k1"));
    assert!(info.sha256.as_deref().is_some_and(|digest| digest.len() == 64));

    let wrong = verify_pdf(&signed, KeyMaterial::Single(&hmac_key()), SignatureAlg::HmacSha256);
    assert!(!wrong.valid);
    assert!(wrong.reason.contains("signature"), "{}", wrong.reason);
}

#[test]
fn keyring_and_list_try_each_key() {
    let key1 = hmac_key();
    let key2 = hmac_key();
    let signed = sign_pdf(PDF, &key2, SignatureAlg::HmacSha256, Some("k2"), None).unwrap();

    let mut keyring = IndexMap::new();
    keyring.insert("k1".to_string(), key1.clone());
    keyring.insert("k2".to_string(), key2.clone());
    assert!(verify_pdf(&signed, KeyMaterial::Keyring(&keyring), SignatureAlg::HmacSha256).valid);
    assert!(verify_pdf(&signed, KeyMaterial::List(&[key1, key2]), SignatureAlg::HmacSha256).valid);
}

#[test]
fn signing_requires_a_pdf_and_rejects_short_hmac_keys() {
    let error = sign_pdf(b"not a pdf", &hmac_key(), SignatureAlg::HmacSha256, None, None).unwrap_err();
    assert!(error.to_string().contains("Not a PDF"), "{error}");
    let error = sign_pdf(PDF, b"short", SignatureAlg::HmacSha256, None, None).unwrap_err();
    assert!(error.to_string().contains("at least"), "{error}");
}

#[test]
fn resign_keeps_only_the_latest_envelope() {
    let key1 = hmac_key();
    let key2 = hmac_key();
    let signed = sign_pdf(PDF, &key1, SignatureAlg::HmacSha256, Some("k1"), None).unwrap();
    let resigned = sign_pdf(&signed, &key2, SignatureAlg::HmacSha256, Some("k2"), None).unwrap();
    assert_eq!(resigned.windows(16).filter(|window| *window == b"%ISIS-SIGNATURE ").count(), 1);
    let info = verify_pdf(&resigned, KeyMaterial::Single(&key2), SignatureAlg::HmacSha256);
    assert!(info.valid, "{:?}", info.reason);
    assert_eq!(info.key_id.as_deref(), Some("k2"));
    assert!(!verify_pdf(&resigned, KeyMaterial::Single(&key1), SignatureAlg::HmacSha256).valid);
}

#[test]
fn unknown_algorithms_and_unsigned_input_fail_closed() {
    let key = hmac_key();
    let signed = sign_pdf(PDF, &key, SignatureAlg::HmacSha256, None, None).unwrap();
    let text = String::from_utf8(signed).unwrap();
    let tampered = text.replace("\"alg\":\"hmac-sha256\"", "\"alg\":\"unknown-alg\"").into_bytes();
    let info = verify_pdf(&tampered, KeyMaterial::Single(&key), SignatureAlg::HmacSha256);
    assert!(!info.valid);
    assert!(info.reason.contains("algorithm"), "{}", info.reason);

    let info = verify_pdf(PDF, KeyMaterial::Single(&key), SignatureAlg::HmacSha256);
    assert!(!info.valid);
    assert!(info.reason.contains("no signature"), "{}", info.reason);
}

#[cfg(feature = "sign")]
#[test]
fn ed25519_roundtrip_and_wrong_keys() {
    let (private, public) = isis_report_lib::generate_ed25519_keypair().unwrap();
    let signed = sign_pdf(PDF, &private, SignatureAlg::Ed25519, Some("ed"), None).unwrap();
    let info = verify_pdf_with_key(&signed, &public, SignatureAlg::Ed25519);
    assert!(info.valid, "{:?}", info.reason);
    assert_eq!(info.alg.as_deref(), Some("ed25519"));

    let (_, other_public) = isis_report_lib::generate_ed25519_keypair().unwrap();
    assert!(!verify_pdf_with_key(&signed, &other_public, SignatureAlg::Ed25519).valid);
    assert!(!verify_pdf(&signed, KeyMaterial::Single(&public), SignatureAlg::HmacSha256).valid);
    assert!(sign_pdf(PDF, b"not-a-pem", SignatureAlg::Ed25519, None, None).is_err());
}
