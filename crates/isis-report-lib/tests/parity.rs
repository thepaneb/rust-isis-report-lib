//! Golden parity checks generated from the Python implementation.

use isis_report_lib::{generate_csv, render_html, render_text, Value};

#[cfg(feature = "xlsx")]
use isis_report_lib::generate_xlsx;

fn fixture(name: &str) -> serde_json::Value {
    let text = match name {
        "simple" => include_str!("../../../parity/golden/simple.json"),
        "sections" => include_str!("../../../parity/golden/sections.json"),
        "formatting" => include_str!("../../../parity/golden/formatting.json"),
        "rtl" => include_str!("../../../parity/golden/rtl.json"),
        other => panic!("Unknown fixture: {other}"),
    };
    serde_json::from_str(text).expect("fixture is valid JSON")
}

fn normalize_html(html: &str) -> String {
    html.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn assert_fixture(name: &str) {
    let fixture = fixture(name);
    let payload = Value::from_json(fixture["payload"].clone());

    let html = render_html(&payload, None, "tabular.jinja", false, None).unwrap();
    assert_eq!(
        normalize_html(&html),
        normalize_html(fixture["html"].as_str().unwrap()),
        "{name}: HTML differs"
    );

    let csv = generate_csv(&payload, ',', false, None).unwrap();
    assert_eq!(csv, fixture["csv"].as_str().unwrap(), "{name}: CSV differs");

    let text = render_text(&payload, true, None).unwrap();
    assert_eq!(text, fixture["text"].as_str().unwrap(), "{name}: text differs");
}

#[test]
fn simple_tabular_matches_python() {
    assert_fixture("simple");
}

#[test]
fn sections_match_python() {
    assert_fixture("sections");
}

#[test]
fn formatting_match_python() {
    assert_fixture("formatting");
}

#[test]
fn rtl_match_python() {
    assert_fixture("rtl");
}

#[cfg(feature = "xlsx")]
fn zip_text(bytes: &[u8], name: &str) -> String {
    use std::io::{Cursor, Read};
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut file = archive.by_name(name).unwrap();
    let mut text = String::new();
    file.read_to_string(&mut text).unwrap();
    text
}

#[cfg(feature = "xlsx")]
#[test]
fn xlsx_writes_native_dates() {
    use indexmap::IndexMap;
    use isis_report_lib::{build_workbook, Column, Table};

    let mut column = Column::new("day", "Day");
    column.mask = "date".to_string();
    let mut table = Table::new("Dates", vec![column]);
    let mut row = IndexMap::new();
    row.insert("day".to_string(), Value::Date(chrono::NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()));
    table.rows.push(row);
    let bytes = build_workbook(&[table], &[], None).unwrap();
    let sheet = zip_text(&bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("<v>25569</v>"), "Excel serial date missing: {sheet}");
    let styles = zip_text(&bytes, "xl/styles.xml");
    assert!(styles.contains("yyyy-mm-dd"));
}

#[cfg(feature = "xlsx")]
#[test]
fn xlsx_has_native_chart_and_data_bar() {
    let sections = fixture("sections");
    let payload = Value::from_json(sections["payload"].clone());
    let bytes = generate_xlsx(&payload, None).unwrap();
    let chart = zip_text(&bytes, "xl/charts/chart1.xml");
    assert!(chart.contains("<c:lineChart>"));
    assert!(chart.contains("Tendência"));

    let formatting = fixture("formatting");
    let payload = Value::from_json(formatting["payload"].clone());
    let bytes = generate_xlsx(&payload, None).unwrap();
    let sheet = zip_text(&bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("type=\"dataBar\""));
    assert!(sheet.contains("1200.5"));
    let styles = zip_text(&bytes, "xl/styles.xml");
    assert!(styles.contains("#,##0.00"));
}
