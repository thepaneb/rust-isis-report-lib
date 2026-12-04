//! 100k-row reader/writer benchmarks.
//!
//! ```console
//! cargo bench -p isis-report-lib --features xlsx --bench large
//! ```

use std::hint::black_box;
use std::io::Cursor;

use criterion::{criterion_group, criterion_main, Criterion};
use isis_report_lib::{from_csv_reader_with_options, from_jsonl_reader, CsvOptions, ReadOptions, Report, TextOptions, XlsxOptions};
use serde_json::json;

const ROWS: usize = 100_000;

fn rows() -> Vec<serde_json::Value> {
    (0..ROWS)
        .map(|index| {
            json!({
                "id": index,
                "name": format!("item-{index}"),
                "total": index as f64 * 0.5
            })
        })
        .collect()
}

fn jsonl() -> String {
    (0..ROWS)
        .map(|index| format!("{{\"id\":{index},\"name\":\"item-{index}\",\"total\":{}}}\n", index as f64 * 0.5))
        .collect()
}

fn csv() -> String {
    let mut text = String::from("id,name,total\n");
    for index in 0..ROWS {
        text.push_str(&format!("{index},item-{index},{}\n", index as f64 * 0.5));
    }
    text
}

fn bench_large(c: &mut Criterion) {
    let report = Report::from_rows(rows()).expect("large report");
    let jsonl = jsonl();
    let csv = csv();

    let mut group = c.benchmark_group("large");
    group.sample_size(10);
    group.bench_function("read_jsonl_100k", |b| {
        b.iter(|| black_box(from_jsonl_reader(black_box(Cursor::new(jsonl.as_bytes())), None, None).expect("jsonl")));
    });
    group.bench_function("read_csv_100k", |b| {
        b.iter(|| {
            black_box(
                from_csv_reader_with_options(black_box(Cursor::new(csv.as_bytes())), None, None, ReadOptions::default()).expect("csv"),
            )
        });
    });
    group.bench_function("write_csv_100k", |b| {
        b.iter(|| {
            let mut output = Vec::new();
            report.write_csv(&mut output, CsvOptions::default()).expect("csv");
            black_box(output)
        });
    });
    group.bench_function("write_text_100k", |b| {
        b.iter(|| {
            let mut output = Vec::new();
            report.write_text(&mut output, TextOptions::default()).expect("text");
            black_box(output)
        });
    });
    group.bench_function("write_xlsx_100k", |b| {
        b.iter(|| {
            let mut output = Vec::new();
            report.write_xlsx(&mut output, XlsxOptions::default()).expect("xlsx");
            black_box(output)
        });
    });
    group.finish();
}

criterion_group!(benches, bench_large);
criterion_main!(benches);
