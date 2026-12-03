//! Render one payload to HTML, CSV and plain text.
//!
//! ```console
//! cargo run -p isis-report-lib --example quickstart
//! ```

use isis_report_lib::{generate_csv, render_html, render_text, Value};
use serde_json::json;

fn main() -> isis_report_lib::Result<()> {
    let payload = Value::from_json(json!({
        "meta": {
            "title": "Quarterly sales",
            "sub_title": "Example report",
            "company": "ACME",
            "locale": "en-US"
        },
        "layout": {
            "company": {"label": "Company", "format_mask": "str"},
            "orders": {
                "product": {"label": "Product", "format_mask": "str"},
                "total": {"label": "Total", "format_mask": "currency", "aggregate": "sum"}
            }
        },
        "data": [
            {"company": "ACME", "orders": [
                {"product": "Pen", "total": 12.5},
                {"product": "Notebook", "total": 30.0}
            ]}
        ]
    }));

    let html = render_html(&payload, None, "tabular.jinja", false, None)?;
    let csv = generate_csv(&payload, ',', false, None)?;
    let text = render_text(&payload, true, None)?;

    println!("HTML: {} bytes", html.len());
    println!("\nCSV:\n{csv}");
    println!("\nText:\n{text}");
    Ok(())
}
