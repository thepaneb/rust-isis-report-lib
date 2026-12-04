//! Build a validated report and render HTML, CSV and plain text.
//!
//! ```console
//! cargo run -p isis-report-lib --example quickstart
//! ```

use isis_report_lib::{CsvOptions, RenderOptions, Report};
use serde_json::json;

fn main() -> isis_report_lib::Result<()> {
    let report = Report::builder()
        .title("Quarterly sales")
        .subtitle("Example report")
        .company("ACME")
        .locale("en-US")
        .layout(json!({
            "company": {"label": "Company", "format_mask": "str"},
            "orders": {
                "product": {"label": "Product", "format_mask": "str"},
                "total": {"label": "Total", "format_mask": "currency", "aggregate": "sum"}
            }
        }))
        .data(json!([
            {"company": "ACME", "orders": [
                {"product": "Pen", "total": 12.5},
                {"product": "Notebook", "total": 30.0}
            ]}
        ]))
        .build()?;

    let html = report.render_html(&RenderOptions::default())?;
    let csv = report.export_csv(CsvOptions::default())?;
    let text = report.render_text(true)?;

    println!("HTML: {} bytes", html.len());
    println!("\nCSV:\n{csv}");
    println!("\nText:\n{text}");
    Ok(())
}
