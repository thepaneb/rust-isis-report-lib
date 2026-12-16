//! Cold start of the Chromium PDF pool: first render versus warm renders.
//!
//! ```console
//! cargo run --example pool_cold_start --features pdf
//! ```

use std::time::Instant;

use isis_report_lib::{from_json_str, PdfOptions, ReportService};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let payload = from_json_str(&std::fs::read_to_string("demo/board_pack.json")?, None, None)?;
    let service = ReportService::default().with_pdf_options(PdfOptions::default().with_display_header_footer(false));
    let prepared = service.prepare(&payload)?;
    let options = service.resolve_pdf_options(&prepared.meta)?;

    let start = Instant::now();
    service.generate_pdf_prepared(&prepared, &options)?;
    let cold = start.elapsed();

    let iterations = 5;
    let start = Instant::now();
    for _ in 0..iterations {
        service.generate_pdf_prepared(&prepared, &options)?;
    }
    let warm = start.elapsed() / iterations;

    println!("first render (pool + browser launch): {cold:?}");
    println!("warm render: {warm:?} ({iterations} renders)");
    isis_report_lib::shutdown_pdf_pool();
    Ok(())
}
