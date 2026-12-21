//! Pipeline benchmarks for shaping, HTML rendering and CSV/XLSX export.
//!
//! ```console
//! cargo bench -p isis-report-lib --features xlsx --bench pipeline
//! ```

use std::hint::black_box;

use criterion::{criterion_group, criterion_main, Criterion};
use isis_report_lib::{
    build_workbook, collect_tables, generate_csv, generate_json, generate_jsonl, generate_markdown, generate_xlsx, parse_toon,
    prepare_report, render_csv, render_report_html, render_text, validate_payload_shape, Value,
};
use serde_json::json;

const ORDERS: usize = 5;
const ITEMS_PER_ORDER: usize = 60;

fn make_payload() -> Value {
    let orders: Vec<serde_json::Value> = (0..ORDERS)
        .map(|order| {
            let items: Vec<serde_json::Value> = (0..ITEMS_PER_ORDER)
                .map(|item| {
                    json!({
                        "qty": item,
                        "unit_price": 10.0 * item as f64,
                        "line_total": 10.0 * item as f64
                    })
                })
                .collect();
            json!({
                "order": order,
                "total": order as f64 * 100.0,
                "items": items
            })
        })
        .collect();
    Value::from_json(json!({
        "meta": {"title": "Bench", "mode": "exact"},
        "layout": {
            "company": {"label": "Company", "format_mask": "str", "alignment": "left"},
            "orders": {
                "order": {"label": "Code", "format_mask": "int", "alignment": "right"},
                "total": {"label": "Total", "format_mask": "float", "alignment": "right", "aggregate": "sum"},
                "items": {
                    "qty": {"label": "Qty", "format_mask": "int", "alignment": "right", "aggregate": "sum"},
                    "unit_price": {"label": "Unit", "format_mask": "float", "alignment": "right"},
                    "line_total": {"label": "Line", "format_mask": "float", "alignment": "right"}
                }
            }
        },
        "data": [{"company": "ACME", "orders": orders}]
    }))
}

fn bench_pipeline(c: &mut Criterion) {
    let payload = make_payload();
    let prepared = prepare_report(&payload, None).expect("bench payload");
    let meta = prepared.meta.to_value();
    let toon = include_str!("../examples/sales_order.toon");

    let mut group = c.benchmark_group("report");
    group.bench_function("prepare_report", |b| {
        b.iter(|| black_box(prepare_report(black_box(&payload), None).expect("prepare")));
    });
    group.bench_function("render_html", |b| {
        b.iter(|| {
            black_box(
                render_report_html(
                    black_box(&prepared.dataset),
                    black_box(&prepared.layout),
                    black_box(&meta),
                    "tabular.jinja",
                    None,
                    false,
                )
                .expect("render"),
            )
        });
    });
    group.bench_function("collect_tables+render_csv", |b| {
        b.iter(|| {
            let (tables, summaries) = collect_tables(black_box(&prepared.dataset), black_box(&prepared.layout), Some(&meta));
            black_box(render_csv(&tables, &summaries, Some(&meta), ',').expect("csv"))
        });
    });
    group.bench_function("generate_csv", |b| {
        b.iter(|| black_box(generate_csv(black_box(&payload), ',', false, None).expect("csv")));
    });
    group.bench_function("generate_markdown", |b| {
        b.iter(|| black_box(generate_markdown(black_box(&payload), None).expect("markdown")));
    });
    group.bench_function("generate_json", |b| {
        b.iter(|| black_box(generate_json(black_box(&payload), None).expect("json")));
    });
    group.bench_function("generate_jsonl", |b| {
        b.iter(|| black_box(generate_jsonl(black_box(&payload), None).expect("jsonl")));
    });
    group.bench_function("render_text", |b| {
        b.iter(|| black_box(render_text(black_box(&payload), true, None).expect("text")));
    });
    group.bench_function("validate_payload_shape", |b| {
        b.iter(|| black_box(validate_payload_shape(black_box(&payload)).is_ok()));
    });
    group.bench_function("generate_xlsx", |b| {
        b.iter(|| black_box(generate_xlsx(black_box(&payload), None).expect("xlsx")));
    });
    #[cfg(feature = "barcode")]
    {
        let qr_value = Value::String("https://example.com/order/42?token=isis-report".to_string());
        group.bench_function("qr_code", |b| {
            b.iter(|| black_box(isis_report_lib::qr_code(black_box(&qr_value), 4, 2, "#0A2F46", "#ffffff", "m").expect("qr")));
        });
    }
    group.bench_function("collect_tables+build_workbook", |b| {
        b.iter(|| {
            let (tables, summaries) = collect_tables(black_box(&prepared.dataset), black_box(&prepared.layout), Some(&meta));
            black_box(build_workbook(&tables, &summaries, Some(&meta)).expect("xlsx"))
        });
    });
    group.bench_function("parse_toon", |b| {
        b.iter(|| black_box(parse_toon(black_box(toon)).expect("toon")));
    });
    group.finish();
}

criterion_group!(benches, bench_pipeline);
criterion_main!(benches);
