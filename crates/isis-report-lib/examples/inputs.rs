//! Build the same payload from JSON, CSV and DB-API-style rows.
//!
//! ```console
//! cargo run -p isis-report-lib --example inputs
//! ```

use std::io::Cursor;

use isis_report_lib::{from_csv_reader, from_json_str, from_rows, generate_csv, Value};
use serde_json::json;

fn main() -> isis_report_lib::Result<()> {
    let meta = Value::from_json(json!({"title": "Input adapters", "locale": "en-US"}));
    let layout = Value::from_json(json!({
        "name": {"label": "Name", "format_mask": "str"},
        "total": {"label": "Total", "format_mask": "float"}
    }));

    let from_json = from_json_str(r#"[{"name":"Pen","total":10.5}]"#, Some(&meta), Some(&layout))?;
    let from_csv = from_csv_reader(
        Cursor::new(b"name,total\nNotebook,20.0\n".as_slice()),
        Some(&meta),
        Some(&layout),
        ',',
    )?;
    let columns = vec!["name".to_string(), "total".to_string()];
    let rows = vec![vec![Value::String("Pencil".to_string()), Value::Int(3)]];
    let from_dbapi = from_rows(&columns, &rows, Some(&meta), Some(&layout))?;

    for (source, payload) in [("json", from_json), ("csv", from_csv), ("rows", from_dbapi)] {
        let rows = payload.get("data").and_then(Value::as_array).map(Vec::len).unwrap_or(0);
        let csv = generate_csv(&payload, ',', false, None)?;
        println!("{source}: {rows} row(s), {} CSV bytes", csv.len());
    }
    Ok(())
}
