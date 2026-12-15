//! Throughput and memory of the Chromium and fulgur renderers.
//!
//! ```console
//! cargo build --example fulgur_throughput --features fulgur
//! target/debug/examples/fulgur_throughput chromium 5
//! target/debug/examples/fulgur_throughput fulgur 5
//! ```
//!
//! Each mode renders the demo board pack in its own process, so the caller
//! can read the peak working set of one engine at a time.

use std::time::Instant;

use isis_report_lib::{from_json_str, FulgurRenderer, PdfOptions, PdfProfile, ReportService};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "fulgur".to_string());
    let iterations: usize = std::env::args().nth(2).and_then(|value| value.parse().ok()).unwrap_or(5);
    let payload = from_json_str(&std::fs::read_to_string("demo/board_pack.json")?, None, None)?;
    let service = ReportService::default().with_pdf_options(PdfOptions::default().with_display_header_footer(false));
    let prepared = service.prepare(&payload)?;
    let options = service.resolve_pdf_options(&prepared.meta)?;
    let profile = PdfProfile::default();

    let render = |service: &ReportService| -> isis_report_lib::Result<Vec<u8>> {
        match mode.as_str() {
            "chromium" => service.generate_pdf_prepared(&prepared, &options),
            "fulgur" => service.render_pdf_prepared_with_profile(&prepared, &options, &profile, &FulgurRenderer),
            other => Err(isis_report_lib::Error::option(format!("unknown mode {other} (chromium|fulgur)"))),
        }
    };

    render(&service)?; // warm up the pool, fonts and caches
    let start = Instant::now();
    let mut bytes = 0;
    for _ in 0..iterations {
        bytes += render(&service)?.len();
    }
    let elapsed = start.elapsed();
    println!(
        "{mode}: {iterations} renders in {elapsed:?} ({:.0} ms/render), average {} bytes",
        elapsed.as_millis() as f64 / iterations as f64,
        bytes / iterations as usize
    );
    isis_report_lib::shutdown_pdf_pool();
    Ok(())
}
