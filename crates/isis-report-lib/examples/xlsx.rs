//! Generate a native XLSX workbook.
//!
//! ```console
//! cargo run -p isis-report-lib --features xlsx --example xlsx
//! ```

use isis_report_lib::{generate_xlsx, Value};
use serde_json::json;

fn main() -> isis_report_lib::Result<()> {
    let payload = Value::from_json(json!({
        "meta": {"title": "Workbook example", "locale": "en-US"},
        "layout": {
            "name": {"label": "Name", "format_mask": "str"},
            "total": {"label": "Total", "format_mask": "currency", "aggregate": "sum"}
        },
        "data": [
            {"name": "Pen", "total": 12.5},
            {"name": "Notebook", "total": 30.0}
        ]
    }));

    let bytes = generate_xlsx(&payload, None)?;
    let path = std::env::temp_dir().join("isis-report-example.xlsx");
    std::fs::write(&path, &bytes)?;
    println!("wrote {} ({} bytes)", path.display(), bytes.len());
    Ok(())
}
