//! Attachment listing and extraction benchmark.
//!
//! Requires a local Chromium/Chrome and the `pdf` feature:
//!
//! ```console
//! cargo bench -p isis-report-lib --features pdf --bench attachments
//! ```
//!
//! The PDF is generated once in the setup; the benchmark then measures the
//! reader path only.

use std::hint::black_box;

use criterion::{criterion_group, criterion_main, Criterion};
use isis_report_lib::{extract_pdf_attachment, list_pdf_attachments, PdfAttachment, PdfProfile, Report, Value};
use serde_json::json;

fn pdf_with_attachments() -> Vec<u8> {
    let payload = Value::from_json(json!({
        "meta": {"title": "Attachment benchmark", "locale": "en-US"},
        "layout": {"name": {"label": "Name", "format_mask": "str"}},
        "data": [{"name": "A"}]
    }));
    let report = Report::from_value(payload).expect("report");
    let profile = PdfProfile::new()
        .with_attachment(PdfAttachment::new("small.txt", "text/plain", b"hello".to_vec()))
        .with_attachment(PdfAttachment::new("large.bin", "application/octet-stream", vec![0x5a; 1024 * 1024]));
    report
        .export_pdf_with_profile(&Default::default(), &Default::default(), &profile)
        .expect("pdf with attachments")
}

fn bench_attachments(c: &mut Criterion) {
    let pdf = pdf_with_attachments();
    let mut group = c.benchmark_group("attachments");
    group.bench_function("list", |b| {
        b.iter(|| black_box(list_pdf_attachments(black_box(&pdf)).expect("list")));
    });
    group.bench_function("extract_large", |b| {
        b.iter(|| black_box(extract_pdf_attachment(black_box(&pdf), "large.bin").expect("extract")));
    });
    group.finish();
    isis_report_lib::shutdown_pdf_pool();
}

criterion_group!(benches, bench_attachments);
criterion_main!(benches);
