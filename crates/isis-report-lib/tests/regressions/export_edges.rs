//! Table collection and workbook edge cases ported from the Python export tests.

use isis_report_lib::{collect_tables, generate_csv, prepare_report, render_html, Value};
#[cfg(feature = "xlsx")]
use isis_report_lib::{generate_xlsx, generate_xlsx_with_options, XlsxOptions};
use serde_json::json;

fn prepared(payload: serde_json::Value) -> (Value, Value) {
    let payload = Value::from_json(payload);
    let report = prepare_report(&payload, None).unwrap();
    (report.dataset, report.layout)
}

#[test]
fn collect_tables_from_sections() {
    let payload = json!({
        "meta": {"title": "Board Pack", "mode": "exact"},
        "sections": [
            {"type": "text", "title": "Intro", "paragraphs": ["Hello."]},
            {
                "type": "table",
                "title": "Sales",
                "layout": {"product": {"label": "Product", "format_mask": "str", "alignment": "left"}},
                "data": [{"product": "Pen"}]
            },
            {"type": "kpi", "title": "Totals", "items": [{"label": "Orders", "value": 42}]},
            {"type": "chart", "title": "Trend", "chart": {"kind": "bar", "labels": ["Jan", "Feb"], "values": [10, 20]}}
        ]
    });
    let (dataset, layout) = prepared(payload);
    let (tables, _) = collect_tables(&dataset, &layout, None);
    let by_key: std::collections::HashMap<&str, &isis_report_lib::Table> = tables.iter().map(|table| (table.key.as_str(), table)).collect();
    assert_eq!(by_key.len(), 4, "{:?}", tables.iter().map(|table| &table.key).collect::<Vec<_>>());
    assert_eq!(by_key["Sales"].rows[0].get("product"), Some(&Value::String("Pen".into())));
    assert_eq!(by_key["Intro"].rows[0].get("text"), Some(&Value::String("Hello.".into())));
    assert_eq!(by_key["Totals"].rows[0].get("value"), Some(&Value::Int(42)));
    let chart = by_key["Trend"].chart.as_ref().unwrap();
    assert_eq!(chart.get("kind").and_then(Value::as_str), Some("bar"));
    assert_eq!(chart.get("title").and_then(Value::as_str), Some("Trend"));
}

#[test]
fn collect_tables_skips_non_dict_items_and_missing_tables() {
    let dataset = Value::from_json(json!({
        "groups": ["nope", {"fields": {"a": 1}}],
        "summary": null
    }));
    let layout = Value::from_json(json!({
        "groups": {"header": [{"name": "a", "label": "A", "format_mask": "str", "alignment": "left"}]}
    }));
    let (tables, summaries) = collect_tables(&dataset, &layout, None);
    assert_eq!(tables.iter().map(|table| table.key.as_str()).collect::<Vec<_>>(), ["data"]);
    assert!(summaries.is_empty());

    let dataset = Value::from_json(json!({
        "groups": [{"fields": {"company": "ACME"}, "groups": [{"fields": {"order": 1}}]}],
        "summary": null
    }));
    let layout = Value::from_json(json!({
        "groups": {
            "header": [{"name": "company", "label": "Company", "format_mask": "str", "alignment": "left"}],
            "groups": {
                "header": [{"name": "order", "label": "Code", "format_mask": "int", "alignment": "right"}],
                "details": {"items": [{"name": "qty", "label": "Qty", "format_mask": "int", "alignment": "right"}]}
            }
        }
    }));
    let (tables, summaries) = collect_tables(&dataset, &layout, None);
    assert_eq!(tables.iter().map(|table| table.key.as_str()).collect::<Vec<_>>(), ["data"]);
    assert!(summaries.is_empty());
}

#[test]
fn collect_tables_keeps_footer_only_tables() {
    let dataset = Value::from_json(json!({
        "groups": [{
            "fields": {"company": "ACME"},
            "groups": [{"fields": {"order": 1}, "details": {"items": {"rows": [], "footer": {"qty": 3}}}}]
        }],
        "summary": null
    }));
    let layout = Value::from_json(json!({
        "groups": {
            "header": [{"name": "company", "label": "Company", "format_mask": "str", "alignment": "left"}],
            "groups": {
                "header": [{"name": "order", "label": "Code", "format_mask": "int", "alignment": "right"}],
                "details": {"items": [{"name": "qty", "label": "Qty", "format_mask": "int", "alignment": "right"}]}
            }
        }
    }));
    let (tables, _) = collect_tables(&dataset, &layout, None);
    assert_eq!(tables.iter().map(|table| table.key.as_str()).collect::<Vec<_>>(), ["items"]);
    assert_eq!(tables[0].rows, vec![indexmap::IndexMap::from([("qty".to_string(), Value::Int(3))])]);
}

#[cfg(feature = "xlsx")]
#[test]
fn empty_workbook_gets_a_title() {
    use std::io::{Cursor, Read};

    let meta = Value::from_json(json!({"title": "T"}));
    let bytes = isis_report_lib::build_workbook(&[], &[], Some(&meta)).unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut shared = String::new();
    archive
        .by_name("xl/sharedStrings.xml")
        .unwrap()
        .read_to_string(&mut shared)
        .unwrap();
    assert!(shared.contains("<t>T</t>"), "{shared}");
}

#[cfg(feature = "xlsx")]
#[test]
fn sheet_names_are_sanitized_and_deduped() {
    let payload = Value::from_json(json!({
        "meta": {"title": "T"},
        "sections": [
            {"type": "text", "title": "a/b:c*d?e[f]g", "paragraphs": ["x"]},
            {"type": "text", "title": "items", "paragraphs": ["x"]},
            {"type": "text", "title": format!("{}A", "x".repeat(40)), "paragraphs": ["x"]},
            {"type": "text", "title": format!("{}B", "x".repeat(40)), "paragraphs": ["x"]}
        ]
    }));
    let expected = payload.clone();
    let bytes = isis_report_lib::generate_xlsx(&expected, None).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut workbook = String::new();
    {
        use std::io::Read;
        archive.by_name("xl/workbook.xml").unwrap().read_to_string(&mut workbook).unwrap();
    }
    let document = roxmltree::Document::parse(&workbook).unwrap();
    let names: Vec<String> = document
        .descendants()
        .filter(|node| node.has_tag_name("sheet"))
        .filter_map(|node| node.attribute("name").map(str::to_string))
        .collect();
    assert!(names.contains(&"a-b-c-d-e-f-g".to_string()), "{names:?}");
    assert!(names.contains(&"items".to_string()), "{names:?}");
    assert!(names.iter().filter(|name| name.starts_with('x')).count() >= 2, "{names:?}");
    assert!(names.iter().all(|name| name.chars().count() <= 31), "{names:?}");
    assert_eq!(names.len(), 4, "{names:?}");
    assert_eq!(
        names.len(),
        names.iter().collect::<std::collections::HashSet<_>>().len(),
        "{names:?}"
    );
}

#[cfg(feature = "xlsx")]
#[test]
fn native_charts_match_the_requested_kind() {
    use std::io::{Cursor, Read};

    let cases = [
        ("bar", "<c:barChart>"),
        ("line", "<c:lineChart>"),
        ("area", "<c:areaChart>"),
        ("scatter", "<c:scatterChart>"),
        ("radar", "<c:radarChart>"),
        ("pie", "<c:pieChart>"),
        ("donut", "<c:doughnutChart>"),
        ("stacked", "<c:barChart>"),
    ];
    for (kind, tag) in cases {
        let payload = Value::from_json(json!({
            "meta": {"title": "T"},
            "sections": [{"type": "chart", "title": "C", "chart": {"kind": kind, "labels": ["A", "B", "C"], "values": [1, 2, 3]}}]
        }));
        let bytes = isis_report_lib::generate_xlsx(&payload, None).unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut chart = String::new();
        archive.by_name("xl/charts/chart1.xml").unwrap().read_to_string(&mut chart).unwrap();
        assert!(chart.contains(tag), "{kind}: {chart}");
    }

    let payload = Value::from_json(json!({
        "meta": {"title": "T"},
        "sections": [{"type": "chart", "title": "C", "chart": {"kind": "bar", "orientation": "horizontal", "labels": ["A"], "values": [1]}}]
    }));
    let bytes = isis_report_lib::generate_xlsx(&payload, None).unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut chart = String::new();
    archive.by_name("xl/charts/chart1.xml").unwrap().read_to_string(&mut chart).unwrap();
    assert!(chart.contains("<c:barDir val=\"bar\"/>"), "{chart}");

    let payload = Value::from_json(json!({
        "meta": {"title": "T"},
        "sections": [{
            "type": "chart",
            "title": "C",
            "chart": {
                "kind": "radar",
                "labels": ["A", "B", "C"],
                "values": [1, 2, 3],
                "color": "#FF0000",
                "x_title": "Stage",
                "y_title": "Score"
            }
        }]
    }));
    let bytes = isis_report_lib::generate_xlsx(&payload, None).unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut chart = String::new();
    archive.by_name("xl/charts/chart1.xml").unwrap().read_to_string(&mut chart).unwrap();
    assert!(chart.contains("<c:radarChart>"), "{chart}");
    assert!(chart.contains("FF0000"), "{chart}");
    assert!(chart.contains("Stage") && chart.contains("Score"), "{chart}");

    let payload = Value::from_json(json!({
        "meta": {"title": "T"},
        "sections": [{
            "type": "chart",
            "title": "C",
            "chart": {"kind": "bar", "labels": ["A"], "values": [1], "width": 900, "height": 450, "style": 42, "legend": false}
        }]
    }));
    let bytes = isis_report_lib::generate_xlsx(&payload, None).unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut chart = String::new();
    archive.by_name("xl/charts/chart1.xml").unwrap().read_to_string(&mut chart).unwrap();
    assert!(chart.contains("<c:style val=\"42\"/>"), "{chart}");
    assert!(!chart.contains("<c:legend>"), "{chart}");
    let mut drawing = String::new();
    archive
        .by_name("xl/drawings/drawing1.xml")
        .unwrap()
        .read_to_string(&mut drawing)
        .unwrap();

    let default_payload = Value::from_json(json!({
        "meta": {"title": "T"},
        "sections": [{"type": "chart", "title": "C", "chart": {"kind": "bar", "labels": ["A"], "values": [1]}}]
    }));
    let default_bytes = isis_report_lib::generate_xlsx(&default_payload, None).unwrap();
    let mut default_archive = zip::ZipArchive::new(Cursor::new(default_bytes)).unwrap();
    let mut default_drawing = String::new();
    default_archive
        .by_name("xl/drawings/drawing1.xml")
        .unwrap()
        .read_to_string(&mut default_drawing)
        .unwrap();
    assert_ne!(drawing, default_drawing, "width/height should resize the chart anchor");
}

#[test]
fn duplicate_section_keys_get_suffixes() {
    let (dataset, layout) = prepared(json!({
        "meta": {"title": "T"},
        "sections": [
            {"type": "table", "title": "Sales", "layout": {"a": {"label": "A", "format_mask": "str"}}, "data": [{"a": "x"}]},
            {"type": "table", "title": "Sales", "layout": {"a": {"label": "A", "format_mask": "str"}}, "data": [{"a": "y"}]},
            {"type": "image", "title": "Logo", "alt": "Logo", "src": "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=="},
            {"type": "image", "title": "Logo", "alt": "Logo", "src": "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=="},
            {"type": "toc", "title": "Contents", "items": [{"title": "A"}]},
            {"type": "toc", "title": "Contents", "items": [{"title": "B"}]},
            {"type": "crosstab", "title": "Pivot", "rows": "r", "columns": "c", "measure": "v", "function": "sum", "data": [{"r": "x", "c": "y", "v": 1}]},
            {"type": "crosstab", "title": "Pivot", "rows": "r", "columns": "c", "measure": "v", "function": "sum", "data": [{"r": "x", "c": "y", "v": 2}]},
            {"type": "chart", "title": "Trend", "chart": {"kind": "bar", "labels": ["A"], "values": [1]}},
            {"type": "chart", "title": "Trend", "chart": {"kind": "bar", "labels": ["A"], "values": [2]}}
        ]
    }));
    let (tables, _) = collect_tables(&dataset, &layout, None);
    let keys: Vec<&str> = tables.iter().map(|table| table.key.as_str()).collect();
    for expected in [
        "Sales",
        "Sales_2",
        "Logo",
        "Logo_2",
        "Contents",
        "Contents_2",
        "Pivot",
        "Pivot_2",
        "Trend",
    ] {
        assert!(keys.contains(&expected), "{keys:?}");
    }
}

#[test]
fn crosstab_renders_html_csv_and_xlsx() {
    let payload = Value::from_json(json!({
        "meta": {"title": "T"},
        "sections": [{
            "type": "crosstab",
            "title": "Sales",
            "rows": "region",
            "columns": "q",
            "measure": "total",
            "function": "sum",
            "data": [
                {"region": "N", "q": "Q1", "total": 10},
                {"region": "N", "q": "Q2", "total": 20},
                {"region": "S", "q": "Q1", "total": 5}
            ]
        }]
    }));

    let html = render_html(&payload, None, "tabular.jinja", false, None).unwrap();
    assert!(html.contains("<table"), "{html}");
    assert!(html.contains("Sales"), "{html}");
    assert!(html.contains("35,00"), "{html}");
    assert!(html.contains("Total"), "{html}");

    let csv = generate_csv(&payload, ',', false, None).unwrap();
    assert!(csv.contains("# table: Sales"), "{csv}");
    assert!(csv.contains("Total"), "{csv}");

    #[cfg(feature = "xlsx")]
    {
        use std::io::{Cursor, Read};

        let bytes = generate_xlsx(&payload, None).unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut workbook = String::new();
        archive.by_name("xl/workbook.xml").unwrap().read_to_string(&mut workbook).unwrap();
        assert!(workbook.contains("name=\"Sales\""), "{workbook}");
        let mut sheet = String::new();
        archive
            .by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut sheet)
            .unwrap();
        assert!(sheet.contains("35"), "{sheet}");
    }
}

#[cfg(feature = "xlsx")]
#[test]
fn field_validation_is_written_to_the_xlsx() {
    let payload = Value::from_json(json!({
        "meta": {"title": "T", "locale": "en-US"},
        "layout": {
            "status": {"label": "Status", "format_mask": "str", "validation": {"type": "list", "values": ["open", "closed"]}},
            "amount": {"label": "Amount", "format_mask": "float", "validation": {"type": "number", "min": 0, "max": 100}}
        },
        "data": [{"status": "open", "amount": 10.0}, {"status": "closed", "amount": 20.0}]
    }));
    let bytes = isis_report_lib::generate_xlsx(&payload, None).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut sheet = String::new();
    {
        use std::io::Read;
        archive
            .by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut sheet)
            .unwrap();
    }
    assert!(sheet.contains("<dataValidation"), "{sheet}");
    assert!(sheet.contains("open,closed"), "{sheet}");
}

#[cfg(feature = "xlsx")]
#[test]
fn summary_headers_are_localized() {
    use std::io::{Cursor, Read};

    let meta = Value::from_json(json!({"title": "T", "locale": "pt-BR"}));
    let summary = isis_report_lib::SummaryRow::new("Total", Value::Int(10), "int");
    let bytes = isis_report_lib::build_workbook(&[], &[summary], Some(&meta)).unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut shared = String::new();
    archive
        .by_name("xl/sharedStrings.xml")
        .unwrap()
        .read_to_string(&mut shared)
        .unwrap();
    assert!(shared.contains("<t>Item</t>"), "{shared}");
    assert!(shared.contains("<t>Valor</t>"), "{shared}");
}

#[cfg(feature = "xlsx")]
#[test]
fn row_rules_style_the_xlsx_cells() {
    let payload = Value::from_json(json!({
        "meta": {"title": "T", "locale": "en-US"},
        "layout": {
            "company": {"label": "Company"},
            "orders": {
                "$row_rules": [{"field": "total", "gte": 10, "background": "#ABCDEF"}],
                "total": {"label": "Total"}
            }
        },
        "data": [{"company": "ACME", "orders": [{"total": 20}, {"total": 5}]}]
    }));
    let bytes = isis_report_lib::generate_xlsx(&payload, None).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut styles = String::new();
    {
        use std::io::Read;
        archive.by_name("xl/styles.xml").unwrap().read_to_string(&mut styles).unwrap();
    }
    assert!(styles.contains("FFABCDEF"), "{styles}");
}

#[cfg(feature = "xlsx")]
#[test]
fn native_sparklines_are_written_to_the_xlsx() {
    let payload = Value::from_json(json!({
        "meta": {"title": "T", "locale": "en-US"},
        "layout": {
            "company": {"label": "Company"},
            "trend": {"label": "Trend", "format_mask": "sparkline", "spark_native": true}
        },
        "data": [
            {"company": "ACME", "trend": [1, 2, 3]},
            {"company": "Beta", "trend": [3, 2, 1]}
        ]
    }));
    let bytes = isis_report_lib::generate_xlsx(&payload, None).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut sheet = String::new();
    {
        use std::io::Read;
        archive
            .by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut sheet)
            .unwrap();
    }
    assert!(sheet.contains("sparkline"), "{sheet}");
}

#[test]
fn exports_agree_across_threads() {
    let payload = Value::from_json(json!({
        "meta": {"title": "Threads", "locale": "en-US"},
        "layout": {
            "company": {"label": "Company", "format_mask": "str"},
            "items": {
                "qty": {"label": "Qty", "format_mask": "int", "aggregate": "sum"},
                "price": {"label": "Price", "format_mask": "float"}
            }
        },
        "data": [{"company": "ACME", "items": [{"qty": 1, "price": 2.5}, {"qty": 3, "price": 4.0}]}]
    }));
    let expected = (
        generate_csv(&payload, ',', false, None).unwrap(),
        render_html(&payload, None, "tabular.jinja", false, None).unwrap(),
    );
    let results: Vec<(String, String)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    (
                        generate_csv(&payload, ',', false, None).unwrap(),
                        render_html(&payload, None, "tabular.jinja", false, None).unwrap(),
                    )
                })
            })
            .collect();
        handles.into_iter().map(|handle| handle.join().unwrap()).collect()
    });
    assert!(results.iter().all(|result| result == &expected));

    #[cfg(feature = "xlsx")]
    {
        let options = XlsxOptions::new().with_reproducible(true);
        let expected = generate_xlsx_with_options(&payload, None, &options).unwrap();
        let results: Vec<Vec<u8>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| generate_xlsx_with_options(&payload, None, &options).unwrap()))
                .collect();
            handles.into_iter().map(|handle| handle.join().unwrap()).collect()
        });
        assert!(results.iter().all(|result| result == &expected));
    }
}

#[cfg(feature = "xlsx")]
#[test]
fn meta_style_reaches_the_xlsx() {
    use std::io::{Cursor, Read};

    let payload = Value::from_json(json!({
        "meta": {
            "title": "Budget",
            "sub_title": "FY26",
            "style": {
                "header": {"background": "#123456", "color": "#00ff00", "bold": false, "italic": true},
                "title": {"color": "#0a2f46", "background": "#abcdef", "bold": false, "italic": true},
                "subtitle": {"color": "#112233", "background": "#f5f5f5", "bold": true},
                "summary": {"background": "#dce7ee", "color": "#334455", "bold": true, "italic": true}
            }
        },
        "layout": {"v": {"label": "V", "format_mask": "int", "aggregate": "sum"}},
        "data": [{"v": 1}, {"v": 2}]
    }));
    let bytes = isis_report_lib::generate_xlsx(&payload, None).unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut styles = String::new();
    archive.by_name("xl/styles.xml").unwrap().read_to_string(&mut styles).unwrap();
    let upper = styles.to_uppercase();
    for color in [
        "FF123456", "FF00FF00", "FF0A2F46", "FFABCDEF", "FF112233", "FFF5F5F5", "FFDCE7EE", "FF334455",
    ] {
        assert!(upper.contains(color), "missing {color} in {styles}");
    }
    assert!(styles.contains("<i/>"), "{styles}");

    let plain = Value::from_json(json!({
        "meta": {"title": "T", "style": {"header": {"bold": false}, "title": {"bold": false}}},
        "layout": {"v": {"label": "V"}},
        "data": [{"v": 1}]
    }));
    let bytes = isis_report_lib::generate_xlsx(&plain, None).unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut styles = String::new();
    archive.by_name("xl/styles.xml").unwrap().read_to_string(&mut styles).unwrap();
    assert!(!styles.contains("<b/>"), "{styles}");
}

#[cfg(feature = "xlsx")]
#[test]
fn theme_brand_color_reaches_the_xlsx_header() {
    use std::io::{Cursor, Read};

    fn styles(payload: &Value) -> String {
        let bytes = isis_report_lib::generate_xlsx(payload, None).unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut styles = String::new();
        archive.by_name("xl/styles.xml").unwrap().read_to_string(&mut styles).unwrap();
        styles
    }

    let forest = Value::from_json(json!({
        "meta": {"title": "T", "theme": "forest"},
        "layout": {"v": {"label": "V"}},
        "data": [{"v": 1}]
    }));
    let forest_styles = styles(&forest).to_uppercase();
    assert!(forest_styles.contains("FF1B7A3D"), "{forest_styles}");
    assert!(!forest_styles.contains("FF0A2F46"), "{forest_styles}");

    let custom = Value::from_json(json!({
        "meta": {"title": "T", "theme": {"brand_color": "#0B5C8A"}},
        "layout": {"v": {"label": "V"}},
        "data": [{"v": 1}]
    }));
    assert!(styles(&custom).to_uppercase().contains("FF0B5C8A"));

    let default = Value::from_json(json!({
        "meta": {"title": "T"},
        "layout": {"v": {"label": "V"}},
        "data": [{"v": 1}]
    }));
    assert!(styles(&default).to_uppercase().contains("FF0A2F46"));
}
