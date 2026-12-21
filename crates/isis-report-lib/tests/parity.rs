//! Golden parity checks generated from the Python implementation.

#![cfg(not(target_arch = "wasm32"))]

use isis_report_lib::{generate_csv, generate_json, generate_markdown, render_html, render_text, Value};

#[cfg(feature = "xlsx")]
use isis_report_lib::generate_xlsx;

fn fixture(name: &str) -> serde_json::Value {
    let text = match name {
        "simple" => include_str!("fixtures/golden/simple.json"),
        "nested" => include_str!("fixtures/golden/nested.json"),
        "sections" => include_str!("fixtures/golden/sections.json"),
        "formatting" => include_str!("fixtures/golden/formatting.json"),
        "rtl" => include_str!("fixtures/golden/rtl.json"),
        "missing" => include_str!("fixtures/golden/missing.json"),
        "footnotes" => include_str!("fixtures/golden/footnotes.json"),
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
fn nested_tables_match_python() {
    assert_fixture("nested");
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

#[test]
fn missing_data_match_python() {
    assert_fixture("missing");
}

#[test]
fn missing_layout_key_renders_empty_like_python() {
    let payload = Value::from_json(serde_json::json!({
        "meta": {"title": "T"},
        "layout": {
            "a": {"label": "A", "format_mask": "str"},
            "b": {"label": "B", "format_mask": "str"}
        },
        "data": [{"a": "x"}]
    }));
    assert_eq!(generate_csv(&payload, ',', false, None).unwrap(), "# T\n# table: data\nA,B\nx,\n");
    assert_eq!(
        generate_markdown(&payload, None).unwrap(),
        "# T\n\n## data\n\n| A | B |\n| --- | --- |\n| x |  |\n"
    );
    let json = generate_json(&payload, None).unwrap();
    assert!(json.contains("\"a\": \"x\""), "{json}");
    let html = render_html(&payload, None, "tabular.jinja", false, None).unwrap();
    assert!(html.contains(">x<"), "missing key should render as empty cell");
}

#[test]
fn footnotes_match_python() {
    assert_fixture("footnotes");
}

#[cfg(feature = "xlsx")]
#[derive(Default, Clone)]
struct XlsxFont {
    bold: bool,
    italic: bool,
    color: Option<String>,
}

#[cfg(feature = "xlsx")]
#[derive(Default, Clone)]
struct XlsxXf {
    num_fmt_id: u32,
    font_id: u32,
    fill_id: u32,
    border_id: u32,
}

#[cfg(feature = "xlsx")]
#[derive(Default)]
struct XlsxStyles {
    num_fmts: std::collections::HashMap<u32, String>,
    fonts: Vec<XlsxFont>,
    fills: Vec<Option<String>>,
    borders: Vec<Option<String>>,
    xfs: Vec<XlsxXf>,
}

#[cfg(feature = "xlsx")]
fn builtin_num_fmt(id: u32) -> String {
    match id {
        0 => "General",
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        9 => "0%",
        10 => "0.00%",
        14 => "mm-dd-yy",
        22 => "m/d/yy h:mm",
        _ => "General",
    }
    .to_string()
}

#[cfg(feature = "xlsx")]
fn parse_styles(xml: &str) -> XlsxStyles {
    let document = roxmltree::Document::parse(xml).unwrap();
    let mut styles = XlsxStyles::default();
    for node in document.root_element().children().filter(|node| node.is_element()) {
        match node.tag_name().name() {
            "numFmts" => {
                for item in node.children().filter(|node| node.has_tag_name("numFmt")) {
                    if let (Some(id), Some(code)) = (item.attribute("numFmtId"), item.attribute("formatCode")) {
                        styles.num_fmts.insert(id.parse().unwrap(), code.to_string());
                    }
                }
            }
            "fonts" => {
                for font in node.children().filter(|node| node.has_tag_name("font")) {
                    let mut info = XlsxFont::default();
                    for child in font.children().filter(|node| node.is_element()) {
                        match child.tag_name().name() {
                            "b" => info.bold = true,
                            "i" => info.italic = true,
                            "color" => {
                                if let Some(rgb) = child.attribute("rgb") {
                                    info.color = Some(rgb.to_string());
                                }
                            }
                            _ => {}
                        }
                    }
                    styles.fonts.push(info);
                }
            }
            "fills" => {
                for fill in node.children().filter(|node| node.has_tag_name("fill")) {
                    let mut color = None;
                    for pattern in fill.children().filter(|node| node.has_tag_name("patternFill")) {
                        for item in pattern.children().filter(|node| node.has_tag_name("fgColor")) {
                            if let Some(rgb) = item.attribute("rgb") {
                                color = Some(rgb.to_string());
                            }
                        }
                    }
                    styles.fills.push(color);
                }
            }
            "borders" => {
                for border in node.children().filter(|node| node.has_tag_name("border")) {
                    let mut top = None;
                    for item in border.children().filter(|node| node.has_tag_name("top")) {
                        if let Some(style) = item.attribute("style") {
                            top = Some(style.to_string());
                        }
                    }
                    styles.borders.push(top);
                }
            }
            "cellXfs" => {
                for xf in node.children().filter(|node| node.has_tag_name("xf")) {
                    let mut info = XlsxXf::default();
                    if let Some(value) = xf.attribute("numFmtId") {
                        info.num_fmt_id = value.parse().unwrap_or(0);
                    }
                    if let Some(value) = xf.attribute("fontId") {
                        info.font_id = value.parse().unwrap_or(0);
                    }
                    if let Some(value) = xf.attribute("fillId") {
                        info.fill_id = value.parse().unwrap_or(0);
                    }
                    if let Some(value) = xf.attribute("borderId") {
                        info.border_id = value.parse().unwrap_or(0);
                    }
                    styles.xfs.push(info);
                }
            }
            _ => {}
        }
    }
    styles
}

#[cfg(feature = "xlsx")]
fn xlsx_shared_strings(xml: &str) -> Vec<String> {
    let document = roxmltree::Document::parse(xml).unwrap();
    document
        .root_element()
        .children()
        .filter(|node| node.has_tag_name("si"))
        .map(|node| {
            node.descendants()
                .filter(|child| child.has_tag_name("t"))
                .filter_map(|child| child.text())
                .collect::<String>()
        })
        .collect()
}

#[cfg(feature = "xlsx")]
fn xlsx_sheet_paths(bytes: &[u8]) -> Vec<(String, String)> {
    const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let workbook_xml = zip_text(bytes, "xl/workbook.xml");
    let rels_xml = zip_text(bytes, "xl/_rels/workbook.xml.rels");
    let workbook = roxmltree::Document::parse(&workbook_xml).unwrap();
    let rels = roxmltree::Document::parse(&rels_xml).unwrap();
    let mut targets = std::collections::HashMap::new();
    for rel in rels.root_element().children().filter(|node| node.has_tag_name("Relationship")) {
        if let (Some(id), Some(target)) = (rel.attribute("Id"), rel.attribute("Target")) {
            targets.insert(id.to_string(), format!("xl/{target}"));
        }
    }
    workbook
        .root_element()
        .descendants()
        .filter(|node| node.has_tag_name("sheet"))
        .filter_map(|sheet| {
            let name = sheet.attribute("name")?.to_string();
            let id = sheet.attribute((REL_NS, "id"))?;
            Some((name, targets.get(id)?.clone()))
        })
        .collect()
}

#[cfg(feature = "xlsx")]
type ParsedCell = (
    String,
    serde_json::Value,
    String,
    bool,
    bool,
    Option<String>,
    Option<String>,
    Option<String>,
);

#[cfg(feature = "xlsx")]
fn parse_cells(xml: &str, shared: &[String], styles: &XlsxStyles) -> Vec<ParsedCell> {
    let document = roxmltree::Document::parse(xml).unwrap();
    let mut cells = Vec::new();
    for cell in document.root_element().descendants().filter(|node| node.has_tag_name("c")) {
        let reference = cell.attribute("r").unwrap_or_default().to_string();
        let kind = cell.attribute("t").unwrap_or("n");
        let style_index = cell.attribute("s").and_then(|value| value.parse::<usize>().ok()).unwrap_or(0);
        let style = styles.xfs.get(style_index).cloned().unwrap_or_default();
        let raw_value = cell.children().find(|node| node.has_tag_name("v")).and_then(|node| node.text());
        let value = match (kind, raw_value) {
            ("s", Some(index)) => serde_json::Value::String(
                shared
                    .get(index.parse::<usize>().unwrap_or(usize::MAX))
                    .cloned()
                    .unwrap_or_default(),
            ),
            ("b", Some(value)) => serde_json::Value::Bool(value == "1"),
            ("str", Some(value)) => serde_json::Value::String(value.to_string()),
            ("inlineStr", _) => serde_json::Value::String(
                cell.descendants()
                    .filter(|node| node.has_tag_name("t"))
                    .filter_map(|node| node.text())
                    .collect::<String>(),
            ),
            (_, Some(value)) => serde_json::Value::Number(serde_json::Number::from_f64(value.parse::<f64>().unwrap_or(0.0)).unwrap()),
            _ => continue,
        };
        let number_format = if style.num_fmt_id == 0 {
            "General".to_string()
        } else {
            styles
                .num_fmts
                .get(&style.num_fmt_id)
                .cloned()
                .unwrap_or_else(|| builtin_num_fmt(style.num_fmt_id))
        };
        let font = styles.fonts.get(style.font_id as usize).cloned().unwrap_or_default();
        let fill = styles.fills.get(style.fill_id as usize).cloned().flatten();
        let border_top = styles.borders.get(style.border_id as usize).cloned().flatten();
        cells.push((
            reference,
            value,
            number_format,
            font.bold,
            font.italic,
            font.color,
            fill,
            border_top,
        ));
    }
    cells
}

#[cfg(feature = "xlsx")]
#[test]
fn xlsx_cells_match_python_semantics() {
    let fixtures: serde_json::Value = serde_json::from_str(include_str!("fixtures/golden/xlsx_cells.json")).unwrap();
    let fixtures = fixtures.as_object().expect("fixture map");
    assert!(!fixtures.is_empty());
    for (name, fixture) in fixtures {
        let payload = Value::from_json(fixture["payload"].clone());
        let bytes = generate_xlsx(&payload, None).unwrap();

        let styles = parse_styles(&zip_text(&bytes, "xl/styles.xml"));
        let shared = xlsx_shared_strings(&zip_text(&bytes, "xl/sharedStrings.xml"));
        let sheets = xlsx_sheet_paths(&bytes);
        let expected_sheets: Vec<String> = fixture["sheets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap().to_string())
            .collect();
        let actual_sheets: Vec<String> = sheets.iter().map(|(name, _)| name.clone()).collect();
        assert_eq!(actual_sheets, expected_sheets, "{name}: sheets");

        let mut actual = std::collections::HashMap::new();
        for (sheet, path) in &sheets {
            for cell in parse_cells(&zip_text(&bytes, path), &shared, &styles) {
                actual.insert((sheet.clone(), cell.0.clone()), cell);
            }
        }

        for expected in fixture["cells"].as_array().unwrap() {
            let sheet = expected["sheet"].as_str().unwrap();
            let reference = expected["ref"].as_str().unwrap();
            let Some((_, value, number_format, bold, italic, font_color, fill, border_top)) =
                actual.get(&(sheet.to_string(), reference.to_string()))
            else {
                panic!("{name}: missing cell {sheet}!{reference}");
            };
            let expected_value = &expected["value"];
            let values_equal = match (value, expected_value) {
                (serde_json::Value::Number(left), serde_json::Value::Number(right)) => {
                    (left.as_f64().unwrap_or_default() - right.as_f64().unwrap_or_default()).abs() < 1e-9
                }
                _ => value == expected_value,
            };
            assert!(
                values_equal,
                "{name}: value differs at {sheet}!{reference}: {value} != {expected_value}"
            );
            assert_eq!(
                number_format,
                expected["number_format"].as_str().unwrap(),
                "{name}: number_format at {sheet}!{reference}"
            );
            assert_eq!(*bold, expected["bold"].as_bool().unwrap(), "{name}: bold at {sheet}!{reference}");
            assert_eq!(
                *italic,
                expected["italic"].as_bool().unwrap(),
                "{name}: italic at {sheet}!{reference}"
            );
            assert_eq!(
                font_color.as_deref(),
                expected["font_color"].as_str(),
                "{name}: font_color at {sheet}!{reference}"
            );
            assert_eq!(fill.as_deref(), expected["fill"].as_str(), "{name}: fill at {sheet}!{reference}");
            assert_eq!(
                border_top.as_deref(),
                expected["border_top"].as_str(),
                "{name}: border_top at {sheet}!{reference}"
            );
        }
    }
}

#[cfg(feature = "xlsx")]
#[test]
fn xlsx_print_setup_matches_python() {
    let cases = [
        ("simple", "orders", "A4", "A3:D3", "orders!$3:$3"),
        ("formatting", "data", "A3", "A2:D2", "data!$2:$2"),
    ];
    for (name, sheet_name, freeze, filter, print_titles) in cases {
        let fixture = fixture(name);
        let payload = Value::from_json(fixture["payload"].clone());
        let bytes = generate_xlsx(&payload, None).unwrap();
        let sheets = xlsx_sheet_paths(&bytes);
        let (_, path) = sheets.iter().find(|(name, _)| name == sheet_name).unwrap();
        let xml = zip_text(&bytes, path);
        let document = roxmltree::Document::parse(&xml).unwrap();
        let pane = document
            .descendants()
            .find(|node| node.has_tag_name("pane"))
            .unwrap_or_else(|| panic!("{name}: missing frozen pane"));
        assert_eq!(pane.attribute("state"), Some("frozen"), "{name}: pane state");
        assert_eq!(pane.attribute("topLeftCell"), Some(freeze), "{name}: freeze cell");
        let autofilter = document
            .descendants()
            .find(|node| node.has_tag_name("autoFilter"))
            .unwrap_or_else(|| panic!("{name}: missing auto filter"));
        assert_eq!(autofilter.attribute("ref"), Some(filter), "{name}: auto filter");

        let workbook = zip_text(&bytes, "xl/workbook.xml");
        assert!(
            workbook.contains(print_titles),
            "{name}: missing print titles {print_titles}: {workbook}"
        );
    }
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
