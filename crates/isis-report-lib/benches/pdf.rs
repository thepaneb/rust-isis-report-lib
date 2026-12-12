//! PDF benchmark through the Chromium worker pool.
//!
//! Requires a local Chromium/Chrome and the `pdf` feature:
//!
//! ```console
//! cargo bench -p isis-report-lib --features pdf --bench pdf
//! ```
//!
//! The first sample starts a browser; later samples reuse the pool. Run it on a
//! quiet machine and compare medians, not single samples.

use std::hint::black_box;
use std::time::Duration;

use criterion::{criterion_group, criterion_main, Criterion};
use isis_report_lib::{generate_many, generate_pdf, Value};
use serde_json::json;

fn make_payload() -> Value {
    let rows: Vec<serde_json::Value> = (1..=100)
        .map(|index| {
            json!({
                "name": format!("Item {index}"),
                "total": index * 10,
                "status": if index % 3 == 0 { "review" } else { "ok" }
            })
        })
        .collect();
    Value::from_json(json!({
        "meta": {"title": "PDF benchmark", "locale": "en-US"},
        "layout": {
            "name": {"label": "Name", "format_mask": "str"},
            "total": {"label": "Total", "format_mask": "int", "aggregate": "sum"},
            "status": {"label": "Status", "format_mask": "str"}
        },
        "data": rows
    }))
}

fn bench_pdf(c: &mut Criterion) {
    let payload = make_payload();
    let mut group = c.benchmark_group("pdf");
    group.sample_size(10).measurement_time(Duration::from_secs(20));
    group.bench_function("generate_pdf", |b| {
        b.iter(|| black_box(generate_pdf(black_box(&payload), None).expect("pdf")));
    });
    let batch = vec![payload.clone(); 4];
    group.bench_function("generate_many_4", |b| {
        b.iter(|| black_box(generate_many(black_box(&batch), 2, None).expect("many")));
    });
    group.finish();
}

criterion_group!(benches, bench_pdf);
criterion_main!(benches);
