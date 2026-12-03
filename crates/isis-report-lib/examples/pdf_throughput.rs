//! Measure cold vs. warm PDF renders through the Chromium pool.
//!
//! ```console
//! cargo run -p isis-report-lib --features pdf --example pdf_throughput --release
//! ```

use std::time::Instant;

use isis_report_lib::{generate_many, generate_pdf, pdf_pool_stats, shutdown_pdf_pool, Value};
use serde_json::json;

fn main() {
    let rows: Vec<serde_json::Value> = (1..=100)
        .map(|index| json!({"name": format!("Item {index}"), "total": index * 10}))
        .collect();
    let payload = Value::from_json(json!({
        "meta": {"title": "PDF throughput", "locale": "en-US"},
        "layout": {"name": {"label": "Name", "format_mask": "str"}, "total": {"label": "Total", "format_mask": "int"}},
        "data": rows
    }));

    let start = Instant::now();
    let pdf = generate_pdf(&payload, None).expect("cold PDF");
    println!("cold : {:>8.2?} ({} bytes)", start.elapsed(), pdf.len());

    for index in 1..=3 {
        let start = Instant::now();
        let pdf = generate_pdf(&payload, None).expect("warm PDF");
        println!("warm{index}: {:>8.2?} ({} bytes)", start.elapsed(), pdf.len());
    }
    println!("pool after warm renders: {:?}", pdf_pool_stats());

    for concurrency in [2, 4] {
        let payloads = vec![payload.clone(); concurrency];
        let start = Instant::now();
        let pdfs = generate_many(&payloads, concurrency, None).expect("batch PDFs");
        println!("batch of {concurrency}: {:>8.2?} ({} PDFs)", start.elapsed(), pdfs.len());
    }
    println!("pool final: {:?}", pdf_pool_stats());
    shutdown_pdf_pool();
}
