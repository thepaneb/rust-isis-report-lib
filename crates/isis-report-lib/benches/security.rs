//! Encrypted-PDF and conformance post-processing benchmark.
//!
//! Requires a local Chromium/Chrome and the `pdf` feature:
//!
//! ```console
//! cargo bench -p isis-report-lib --features pdf --bench security
//! ```

use std::hint::black_box;

use criterion::{criterion_group, criterion_main, Criterion};
use isis_report_lib::{
    decrypt_pdf, extract_pdf_attachment_with_password, inspect_pdf_security, list_pdf_attachments_with_password, PdfAttachment,
    PdfEncryption, PdfProfile, Report, Value,
};
use serde_json::json;

fn encrypted_pdf_with_attachment() -> Vec<u8> {
    let payload = Value::from_json(json!({
        "meta": {"title": "Security benchmark", "locale": "en-US"},
        "layout": {"name": {"label": "Name", "format_mask": "str"}},
        "data": [{"name": "A"}]
    }));
    let report = Report::from_value(payload).expect("report");
    let profile = PdfProfile::new()
        .with_attachment(PdfAttachment::new("data.bin", "application/octet-stream", vec![0x5a; 256 * 1024]))
        .with_encryption(PdfEncryption::new("user", "owner"));
    report
        .export_pdf_with_profile(&Default::default(), &Default::default(), &profile)
        .expect("encrypted pdf")
}

fn bench_pdf_security(c: &mut Criterion) {
    let pdf = encrypted_pdf_with_attachment();
    let mut group = c.benchmark_group("security");
    group.bench_function("inspect", |b| {
        b.iter(|| black_box(inspect_pdf_security(black_box(&pdf), Some("user")).expect("inspect")));
    });
    group.bench_function("list_encrypted", |b| {
        b.iter(|| black_box(list_pdf_attachments_with_password(black_box(&pdf), Some("user")).expect("list")));
    });
    group.bench_function("extract_encrypted", |b| {
        b.iter(|| black_box(extract_pdf_attachment_with_password(black_box(&pdf), "data.bin", Some("user")).expect("extract")));
    });
    group.bench_function("decrypt", |b| {
        b.iter(|| black_box(decrypt_pdf(black_box(&pdf), "user").expect("decrypt")));
    });
    group.finish();
    isis_report_lib::shutdown_pdf_pool();
}

criterion_group!(benches, bench_pdf_security);
criterion_main!(benches);
