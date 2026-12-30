use super::*;
use crate::service::prepare_report;
use serde_json::json;

fn value(value: serde_json::Value) -> Value {
    Value::from_json(value)
}

#[cfg(feature = "xlsx")]
#[test]
fn explicit_width_maps_ch_and_percent() {
    let mut column = Column::new("a", "A");
    column.field = Value::from_json(json!({"width": "12ch"}));
    assert_eq!(explicit_width(&column, 20.0), 12.0);
    column.field = Value::from_json(json!({"width": "50%"}));
    assert_eq!(explicit_width(&column, 20.0), 10.0);
    column.field = Value::from_json(json!({"width": "2in"}));
    assert_eq!(explicit_width(&column, 20.0), 20.0);
    column.field = Value::Null;
    assert_eq!(explicit_width(&column, 20.0), 20.0);
}

#[test]
fn summary_row_constructor_sets_fields() {
    let row = SummaryRow::new("Total", Value::Int(7), "int");
    assert_eq!(row.label, "Total");
    assert_eq!(row.value, Value::Int(7));
    assert_eq!(row.mask, "int");
}

fn prepared(payload: serde_json::Value) -> (Value, Value, Value) {
    let payload = value(payload);
    let prepared = prepare_report(&payload, None).unwrap();
    (prepared.dataset, prepared.layout, prepared.meta.to_value())
}

#[test]
fn collects_tables_structure() {
    let (dataset, layout, _meta) = prepared(json!({
        "meta": {"title": "Order", "mode": "exact"},
        "layout": {
            "company": {"label": "Company", "format_mask": "str", "alignment": "left"},
            "orders": {
                "order": {"label": "Code", "format_mask": "int", "alignment": "right"},
                "total": {"label": "Total", "format_mask": "float", "alignment": "right", "aggregate": "sum"},
                "items": {
                    "qty": {"label": "Qty", "format_mask": "int", "alignment": "right", "aggregate": "sum"},
                    "unit_price": {"label": "Unit", "format_mask": "float", "alignment": "right"}
                }
            }
        },
        "data": [{"company": "ACME", "orders": [
            {"order": 1, "total": 4000, "items": [{"qty": 1, "unit_price": 1500}, {"qty": 2, "unit_price": 1250}]},
            {"order": 2, "total": 2000, "items": [{"qty": 4, "unit_price": 500}]}
        ]}]
    }));
    let (tables, summaries) = collect_tables(&dataset, &layout, None);
    assert_eq!(tables.len(), 1);
    let items = &tables[0];
    assert_eq!(items.key, "items");
    assert_eq!(
        items.columns.iter().map(|column| column.label.clone()).collect::<Vec<_>>(),
        ["Company", "Code", "Total", "Qty", "Unit"]
    );
    assert_eq!(items.rows.len(), 5);
    assert_eq!(items.total_rows, HashSet::from([2, 4]));
    assert!(summaries.iter().any(|row| row.label == "ACME / Total"));
    assert!(summaries.iter().any(|row| row.label == "Total"));
}

#[test]
fn csv_content_and_delimiter() {
    let (dataset, layout, meta) = prepared(json!({
        "meta": {"title": "Order", "mode": "exact"},
        "layout": {
            "company": {"label": "Company", "format_mask": "str", "alignment": "left"},
            "orders": {
                "order": {"label": "Code", "format_mask": "int", "alignment": "right"},
                "total": {"label": "Total", "format_mask": "float", "alignment": "right", "aggregate": "sum"}
            }
        },
        "data": [{"company": "ACME", "orders": [{"order": 750, "total": 4000}]}]
    }));
    let (tables, summaries) = collect_tables(&dataset, &layout, Some(&meta));
    let text = render_csv(&tables, &summaries, Some(&meta), ',').unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "# Order");
    assert_eq!(lines[1], "# table: orders");
    assert_eq!(lines[2], "Company,Code,Total");
    assert!(text.contains("ACME,750,\"4.000,00\""));
    assert!(text.contains("# summary"));
    let semi = render_csv(&tables, &summaries, Some(&meta), ';').unwrap();
    assert!(semi.contains("Company;Code;Total"));
}

#[test]
fn csv_guards_formulas_but_not_numbers() {
    let (dataset, layout, meta) = prepared(json!({
        "meta": {"title": "T"},
        "layout": {"a": {"label": "A"}, "n": {"label": "N", "format_mask": "float"}},
        "data": [{"a": "=1+1", "n": -5}, {"a": "@SUM(A1)", "n": 3}]
    }));
    let (tables, summaries) = collect_tables(&dataset, &layout, Some(&meta));
    let text = render_csv(&tables, &summaries, Some(&meta), ',').unwrap();
    assert!(text.contains("'=1+1"));
    assert!(text.contains("'@SUM(A1)"));
    assert!(!text.contains("'-5"));
}

#[test]
fn notes_from_fields_skip_invalid_marks() {
    use crate::tabular::notes_from_field_dicts;
    let notes = notes_from_field_dicts(&[
        value(json!({"footnote": {"text": "no mark"}})),
        value(json!({"footnote": {"mark": "", "text": "empty"}})),
        value(json!({"footnote": {"mark": "*", "text": "one"}})),
        value(json!({"footnote": {"mark": "*", "text": "dup"}})),
        value(json!({"label": "no note"})),
    ]);
    assert_eq!(notes, vec![("*".to_string(), "one".to_string())]);
}

#[test]
fn summaries_and_footer_layout_edges() {
    let dataset = value(json!({
        "groups": [{
            "fields": {"company": "ACME"},
            "footer": {"total": 10, "blank": ""},
            "details": {"items": {"rows": [], "footer": {"qty": 2}, "empty_text": "No items"}}
        }],
        "summary": {"grand": 20}
    }));
    let layout = value(json!({
        "groups": {
            "header": [{"name": "company", "label": "Company", "format_mask": "str", "alignment": "left"}],
            "footer": [
                {"name": "total", "label": "Total", "format_mask": "float"},
                {"label": "No name"},
                {"name": "blank"}
            ],
            "details": {"items": [{"name": "qty", "label": "Qty", "format_mask": "int", "alignment": "right"}]}
        },
        "summary": [{"name": "grand", "label": "Grand"}, {"name": "missing"}]
    }));
    let (tables, summaries) = collect_tables(&dataset, &layout, None);
    let items = tables.iter().find(|table| table.key == "items").unwrap();
    assert_eq!(items.rows.len(), 1);
    assert!(items.total_rows.contains(&0));
    assert_eq!(items.note, "No items");
    assert!(summaries.iter().any(|row| row.label == "ACME / Total"), "{summaries:?}");
    assert!(summaries.iter().any(|row| row.label == "Grand"), "{summaries:?}");
    assert_eq!(summaries.len(), 2, "{summaries:?}");
}

#[test]
fn sections_export() {
    let (dataset, layout, meta) = prepared(json!({
        "meta": {"title": "Board Pack", "mode": "exact"},
        "sections": [
            {"type": "text", "title": "Intro", "paragraphs": ["Hello."]},
            {"type": "table", "title": "Sales", "layout": {"product": {"label": "Product", "format_mask": "str", "alignment": "left"}}, "data": [{"product": "Pen"}]},
            {"type": "kpi", "title": "Totals", "items": [{"label": "Orders", "value": 42}]},
            {"type": "chart", "title": "Trend", "chart": {"kind": "bar", "labels": ["Jan", "Feb"], "values": [10, 20]}}
        ]
    }));
    let (tables, _summaries) = collect_tables(&dataset, &layout, Some(&meta));
    let keys: HashSet<String> = tables.iter().map(|table| table.key.clone()).collect();
    assert!(keys.contains("Sales"));
    assert!(keys.contains("Intro"));
    assert!(keys.contains("Totals"));
    assert!(keys.contains("Trend"));
    let text = render_csv(&tables, &_summaries, Some(&meta), ',').unwrap();
    assert!(text.contains("# table: Sales"));
    assert!(text.contains("Pen"));
}

#[test]
fn markdown_export_renders_tables_and_summary() {
    let (dataset, layout, meta) = prepared(json!({
        "meta": {"title": "Order", "sub_title": "Q1", "source_note": "ERP"},
        "layout": {
            "company": {"label": "Company", "format_mask": "str", "alignment": "left"},
            "orders": {
                "order": {"label": "Code", "format_mask": "int", "alignment": "right"},
                "total": {"label": "Total", "format_mask": "float", "alignment": "right", "aggregate": "sum"}
            }
        },
        "data": [{"company": "ACME | Ltd", "orders": [{"order": 1, "total": 4000}]}]
    }));
    let (tables, summaries) = collect_tables(&dataset, &layout, Some(&meta));
    let text = render_markdown(&tables, &summaries, Some(&meta)).unwrap();
    assert!(text.starts_with("# Order\n\n_Q1_\n\n> ERP\n\n## orders\n"), "{text}");
    assert!(text.contains("| Company | Code | Total |"), "{text}");
    assert!(text.contains("| --- | --- | --- |"), "{text}");
    assert!(text.contains("ACME \\| Ltd"), "{text}");
    assert!(text.contains("## Summary\n"), "{text}");
    assert!(text.contains("- **Total**: 4.000,00"), "{text}");
    assert!(text.ends_with('\n') && !text.ends_with("\n\n"), "{text:?}");
}

#[test]
fn json_export_contains_raw_tables_and_summary() {
    let (dataset, layout, meta) = prepared(json!({
        "meta": {"title": "Order", "locale": "en-US"},
        "layout": {
            "company": {"label": "Company", "format_mask": "str", "alignment": "left"},
            "orders": {
                "order": {"label": "Code", "format_mask": "int", "alignment": "right"},
                "total": {"label": "Total", "format_mask": "float", "alignment": "right", "aggregate": "sum"}
            }
        },
        "data": [{"company": "ACME", "orders": [{"order": 1, "total": 4000}]}]
    }));
    let (tables, summaries) = collect_tables(&dataset, &layout, Some(&meta));
    let filtered = Value::from_json(json!({"title": "Order", "locale": "en-US", "extra": "skipped"}));
    let text = render_json(&tables, &summaries, Some(&filtered)).unwrap();
    let document: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(document["meta"], json!({"title": "Order", "locale": "en-US"}));
    assert_eq!(document["tables"][0]["key"], "orders");
    assert_eq!(document["tables"][0]["columns"][0]["label"], "Company");
    assert_eq!(document["tables"][0]["rows"][0]["total"], 4000);
    let totals: Vec<u64> = {
        let mut totals: Vec<u64> = tables[0].total_rows.iter().map(|index| *index as u64).collect();
        totals.sort_unstable();
        totals
    };
    assert_eq!(document["tables"][0]["totals"], json!(totals));
    assert_eq!(document["summary"][0]["label"], "Total");
    assert_eq!(document["summary"][0]["value"], summaries[0].value.to_json());
    assert_eq!(document["summary"][0]["mask"], summaries[0].mask);
    assert!(text.ends_with('\n'));
}

#[test]
fn jsonl_export_writes_meta_rows_and_summaries() {
    let (dataset, layout, meta) = prepared(json!({
        "meta": {"title": "Order"},
        "layout": {
            "company": {"label": "Company", "format_mask": "str", "alignment": "left"},
            "orders": {
                "order": {"label": "Code", "format_mask": "int", "alignment": "right"},
                "total": {"label": "Total", "format_mask": "float", "alignment": "right", "aggregate": "sum"}
            }
        },
        "data": [
            {"company": "A", "orders": [{"order": 1, "total": 10}, {"order": 2, "total": 20}]},
            {"company": "B", "orders": [{"order": 3, "total": 30}]}
        ]
    }));
    let (tables, summaries) = collect_tables(&dataset, &layout, Some(&meta));
    let text = render_jsonl(&tables, &summaries, Some(&meta)).unwrap();
    assert!(
        text.lines().next().unwrap().starts_with("{\"meta\": {\"title\": \"Order\""),
        "{text}"
    );
    let lines: Vec<serde_json::Value> = text.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert_eq!(lines[0]["meta"]["title"], "Order");
    let rows: Vec<&serde_json::Value> = lines.iter().filter(|line| line.get("table").is_some()).collect();
    assert_eq!(rows.len(), tables.iter().map(|table| table.rows.len()).sum::<usize>());
    assert_eq!(rows[0]["table"], "orders");
    let summary_lines: Vec<&serde_json::Value> = lines.iter().filter(|line| line.get("summary").is_some()).collect();
    assert_eq!(summary_lines.len(), summaries.len());
    assert_eq!(render_jsonl(&[], &[], None).unwrap(), "");
    assert_eq!(render_jsonl(&[], &[], Some(&Value::Null)).unwrap(), "");
}

#[cfg(feature = "parquet")]
#[test]
fn parquet_export_roundtrips_and_selects_tables() {
    let mut first = Table::new("first", vec![Column::new("a", "A"), Column::new("b", "B")]);
    let mut row = IndexMap::new();
    row.insert("a".to_string(), Value::Int(1));
    row.insert("b".to_string(), Value::String("x".to_string()));
    first.rows.push(row);
    let mut second = Table::new("second", vec![Column::new("v", "V")]);
    let mut row = IndexMap::new();
    row.insert("v".to_string(), Value::Float(1.5));
    second.rows.push(row);
    let mut row = IndexMap::new();
    row.insert("v".to_string(), Value::Null);
    second.rows.push(row);

    let directory = tempfile::tempdir().unwrap();
    let mut bytes = Vec::new();
    write_parquet(&[first.clone(), second.clone()], Some("second"), &mut bytes).unwrap();
    assert!(bytes.starts_with(b"PAR1"));
    let path = directory.path().join("second.parquet");
    std::fs::write(&path, &bytes).unwrap();
    let payload = crate::inputs::from_parquet(&path, None, None).unwrap();
    let rows = payload.get("data").and_then(Value::as_array).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].get("v").and_then(Value::as_f64), Some(1.5));
    assert_eq!(rows[1].get("v"), Some(&Value::Null));

    let mut bytes = Vec::new();
    write_parquet(&[first], None, &mut bytes).unwrap();
    let path = directory.path().join("first.parquet");
    std::fs::write(&path, &bytes).unwrap();
    let payload = crate::inputs::from_parquet(&path, None, None).unwrap();
    let rows = payload.get("data").and_then(Value::as_array).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get("a"), Some(&Value::Int(1)));
    assert_eq!(rows[0].get("b").and_then(Value::as_str), Some("x"));

    let mut bytes = Vec::new();
    assert!(write_parquet(&[], None, &mut bytes)
        .unwrap_err()
        .to_string()
        .contains("at least one table"));
    assert!(write_parquet(&[second], Some("nope"), &mut bytes)
        .unwrap_err()
        .to_string()
        .contains("Unknown table"));

    let empty = Table::new("empty", vec![Column::new("a", "A")]);
    let mut bytes = Vec::new();
    assert!(write_parquet(&[empty], None, &mut bytes).is_ok());
    let no_columns = Table::new("none", Vec::new());
    let mut bytes = Vec::new();
    assert!(write_parquet(&[no_columns], None, &mut bytes)
        .unwrap_err()
        .to_string()
        .contains("no columns"));

    let mut mixed = Table::new(
        "mixed",
        vec![
            Column::new("flag", "Flag"),
            Column::new("big", "Big"),
            Column::new("mix", "Mix"),
            Column::new("amount", "Amount"),
            Column::new("empty", "Empty"),
        ],
    );
    for values in [
        (
            Value::Bool(true),
            Value::UInt(u64::MAX),
            Value::Bool(true),
            Value::Decimal(rust_decimal::Decimal::new(125, 2)),
            Value::Null,
        ),
        (Value::Bool(false), Value::Null, Value::Int(2), Value::Int(3), Value::Null),
    ] {
        let mut row = IndexMap::new();
        row.insert("flag".to_string(), values.0);
        row.insert("big".to_string(), values.1);
        row.insert("mix".to_string(), values.2);
        row.insert("amount".to_string(), values.3);
        row.insert("empty".to_string(), values.4);
        mixed.rows.push(row);
    }
    let mut bytes = Vec::new();
    write_parquet(&[mixed], None, &mut bytes).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("mixed.parquet");
    std::fs::write(&path, &bytes).unwrap();
    let payload = crate::inputs::from_parquet(&path, None, None).unwrap();
    let rows = payload.get("data").and_then(Value::as_array).unwrap();
    assert_eq!(rows[0].get("flag"), Some(&Value::Bool(true)));
    assert_eq!(rows[0].get("big").and_then(Value::as_f64), Some(u64::MAX as f64));
    assert_eq!(rows[0].get("mix").and_then(Value::as_str), Some("True"));
    assert_eq!(rows[0].get("amount").and_then(Value::as_f64), Some(1.25));
    assert_eq!(rows[1].get("mix").and_then(Value::as_str), Some("2"));
    assert_eq!(rows[0].get("empty"), Some(&Value::Null));
    assert_eq!(rows[1].get("big"), Some(&Value::Null));

    let mut branches = Table::new(
        "branches",
        vec![
            Column::new("flag", "Flag"),
            Column::new("count", "Count"),
            Column::new("label", "Label"),
        ],
    );
    let row = IndexMap::from([
        ("flag".to_string(), Value::Bool(true)),
        ("count".to_string(), Value::UInt(2)),
        ("label".to_string(), Value::Int(3)),
    ]);
    branches.rows.push(row);
    let row = IndexMap::from([
        ("flag".to_string(), Value::String("true".to_string())),
        ("count".to_string(), Value::Null),
        ("label".to_string(), Value::String("text".to_string())),
    ]);
    branches.rows.push(row);
    let mut bytes = Vec::new();
    write_parquet(&[branches], None, &mut bytes).unwrap();
    assert!(bytes.starts_with(b"PAR1"));
}

#[cfg(feature = "xlsx")]
#[test]
fn workbook_wrapper_and_rich_xlsx_features_cover_branches() {
    use crate::options::XlsxOptions;

    let mut table = Table::new(
        "data",
        vec![
            {
                let mut column = Column::new("name", "Name");
                column.field = Value::from_json(json!({"substitutions": {"A": "Alpha"}}));
                column
            },
            Column::new("flag", "Flag"),
            {
                let mut column = Column::new("spark", "Spark");
                column.mask = "sparkline".to_string();
                column
            },
            {
                let mut column = Column::new("score", "Score");
                column.mask = "float".to_string();
                column.field = Value::from_json(json!({
                    "cell_rules": [{"lt": 50, "color": "#ff0000", "italic": true, "bold": true}],
                    "validation": {"type": "number", "min": 0},
                    "data_bar": true
                }));
                column
            },
            {
                let mut column = Column::new("kind", "Kind");
                column.field = Value::from_json(json!({"validation": {"type": "list", "values": ["a", "b"]}}));
                column
            },
            {
                let mut column = Column::new("optional", "Optional");
                column.field = Value::from_json(json!({"validation": {"type": "number", "max": 10}}));
                column
            },
            {
                let mut column = Column::new("empty_validation", "Empty");
                column.field = Value::from_json(json!({"validation": {"type": "number"}}));
                column
            },
        ],
    );
    table.rows.push(IndexMap::from([
        ("name".to_string(), Value::String("A".to_string())),
        ("flag".to_string(), Value::Bool(true)),
        ("spark".to_string(), Value::from_json(json!([1, 2, 3]))),
        ("score".to_string(), Value::Float(10.0)),
        ("kind".to_string(), Value::String("a".to_string())),
        ("optional".to_string(), Value::Float(2.0)),
        ("empty_validation".to_string(), Value::Float(1.0)),
    ]));
    table.rows.push(IndexMap::from([
        ("name".to_string(), Value::String("B".to_string())),
        ("flag".to_string(), Value::Bool(false)),
        ("spark".to_string(), Value::from_json(json!([3, 2]))),
        ("score".to_string(), Value::Float(80.0)),
        ("kind".to_string(), Value::String("b".to_string())),
        ("optional".to_string(), Value::Float(3.0)),
        ("empty_validation".to_string(), Value::Float(2.0)),
    ]));
    table.chart = Some(Value::from_json(json!({
        "kind": "line", "color": "#123456", "title": "Trend"
    })));
    table.row_rules = vec![Value::from_json(json!({
        "field": "name", "equals": "A", "color": "#0000ff", "background": "#eeeeee", "bold": true, "italic": true
    }))];
    let summaries = [
        SummaryRow::new("Avg", Value::Float(45.0), "float"),
        SummaryRow::new("Note", Value::String("text".to_string()), "str"),
    ];
    let meta = value(json!({
        "title": "Rich",
        "sub_title": "Sub",
        "locale": "en-US",
        "style": {"title": {"bold": true, "color": "#112233"}, "subtitle": {"italic": true}}
    }));
    let options = XlsxOptions::new()
        .with_reproducible(true)
        .with_merge_title(true)
        .with_native_sparklines(true);
    let mut bytes = Vec::new();
    write_workbook_with_options(&[table.clone()], &summaries, Some(&meta), &options, &mut bytes).unwrap();
    assert!(bytes.starts_with(b"PK"));

    let mut default_bytes = Vec::new();
    write_workbook(&[table.clone()], &summaries, Some(&meta), &mut default_bytes).unwrap();
    assert!(default_bytes.starts_with(b"PK"));
    for (kind, extra) in [
        ("area", serde_json::json!({})),
        ("scatter", serde_json::json!({})),
        ("radar", serde_json::json!({})),
        ("pie", serde_json::json!({})),
        ("donut", serde_json::json!({})),
        ("bar", serde_json::json!({"orientation": "horizontal"})),
        ("column", serde_json::json!({})),
        ("stacked", serde_json::json!({"orientation": "horizontal"})),
        ("stacked", serde_json::json!({})),
    ] {
        let mut spec = serde_json::json!({"kind": kind, "color": "#123456"});
        if let (Some(target), Some(extra)) = (spec.as_object_mut(), extra.as_object()) {
            for (key, value) in extra {
                target.insert(key.clone(), value.clone());
            }
        }
        let mut chart_table = table.clone();
        chart_table.chart = Some(Value::from_json(spec));
        let mut bytes = Vec::new();
        write_workbook_with_options(
            &[chart_table],
            &[],
            Some(&meta),
            &XlsxOptions::new().with_reproducible(true),
            &mut bytes,
        )
        .unwrap();
        assert!(bytes.starts_with(b"PK"), "{kind}");
    }

    let mut aggregates = Table::new(
        "agg",
        [("sum", "sum"), ("avg", "avg"), ("count", "count"), ("min", "min"), ("max", "max")]
            .into_iter()
            .map(|(key, aggregate)| {
                let mut column = Column::new(key, key.to_uppercase());
                column.mask = "float".to_string();
                column.field = Value::from_json(json!({"aggregate": aggregate}));
                column
            })
            .collect(),
    );
    aggregates.rows.push(IndexMap::from([
        ("sum".to_string(), Value::Float(1.0)),
        ("avg".to_string(), Value::Float(1.0)),
        ("count".to_string(), Value::Float(1.0)),
        ("min".to_string(), Value::Float(1.0)),
        ("max".to_string(), Value::Float(1.0)),
    ]));
    aggregates.rows.push(IndexMap::from([
        ("sum".to_string(), Value::Float(2.0)),
        ("avg".to_string(), Value::Float(2.0)),
        ("count".to_string(), Value::Float(2.0)),
        ("min".to_string(), Value::Float(2.0)),
        ("max".to_string(), Value::Float(2.0)),
    ]));
    aggregates.total_rows.insert(1);
    let mut bytes = Vec::new();
    write_workbook_with_options(&[aggregates], &[], None, &XlsxOptions::new().with_totals_formula(true), &mut bytes).unwrap();
    assert!(bytes.starts_with(b"PK"));
}

#[test]
fn markdown_escaping_notes_guards_and_csv_delimiter_errors() {
    let mut table = Table::new("t", vec![Column::new("a", "A")]);
    let mut row = IndexMap::new();
    row.insert("a".to_string(), Value::String("=1+1\nline\\with|pipe".to_string()));
    table.rows.push(row);
    table.notes.push(("1".to_string(), "Note text".to_string()));
    let markdown = render_markdown(&[table], &[], None).unwrap();
    assert!(markdown.contains("| '=1+1 line\\\\with\\|pipe |"), "{markdown}");
    assert!(markdown.contains("[1] Note text"), "{markdown}");

    let mut empty = Table::new("empty", vec![Column::new("a", "A")]);
    empty.note = "No rows".to_string();
    let markdown = render_markdown(&[empty], &[], None).unwrap();
    assert!(markdown.contains("_No rows_"), "{markdown}");

    let mut output = Vec::new();
    let error = write_csv(&[], &[], None, 'é', &mut output).unwrap_err();
    assert!(error.to_string().contains("delimiter"), "{error}");
    assert!(render_csv(&[], &[], None, 'é').is_err());
}

#[cfg(feature = "xlsx")]
fn xlsx_part(bytes: &[u8], name: &str) -> String {
    use std::io::Read;

    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut text = String::new();
    archive.by_name(name).unwrap().read_to_string(&mut text).unwrap();
    text
}

#[cfg(feature = "xlsx")]
#[test]
fn unique_headers_and_table_names_follow_rules() {
    assert_eq!(
        unique_headers(&["A".to_string(), "A".to_string(), "B".to_string(), String::new()]),
        ["A", "A (2)", "B", "Column"]
    );
    let mut used = HashSet::new();
    assert_eq!(table_name("items", &mut used), "items");
    assert_eq!(table_name("items", &mut used), "items_2");
    assert_eq!(table_name("1 bad name", &mut used), "T_1_bad_name");
    assert_eq!(table_name("___", &mut used), "Table");
}

#[cfg(feature = "xlsx")]
#[test]
fn excel_table_option_wraps_the_table() {
    let (dataset, layout, meta) = prepared(json!({
        "meta": {"title": "T"},
        "layout": {"a": {"label": "A"}, "b": {"label": "A"}},
        "data": [{"a": 1, "b": 2}, {"a": 3, "b": 4}]
    }));
    let (tables, summaries) = collect_tables(&dataset, &layout, Some(&meta));
    let options = crate::options::XlsxOptions::new().with_excel_table(true);
    let bytes = build_workbook_with_options(&tables, &summaries, Some(&meta), &options).unwrap();
    let sheet = xlsx_part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("tableParts"), "{sheet}");
    assert!(!sheet.contains("<autoFilter"), "{sheet}");
    let table = xlsx_part(&bytes, "xl/tables/table1.xml");
    assert!(table.contains(r#"displayName="data""#), "{table}");
    assert!(table.contains(r#"name="A""#), "{table}");
    assert!(table.contains(r#"name="A (2)""#), "{table}");
    let shared = xlsx_part(&bytes, "xl/sharedStrings.xml");
    assert!(shared.contains("A (2)"), "{shared}");
}

#[cfg(feature = "xlsx")]
#[test]
fn totals_formula_option_writes_subtotal_formulas() {
    let (dataset, layout, meta) = prepared(json!({
        "meta": {"title": "Order"},
        "layout": {
            "company": {"label": "Company", "format_mask": "str", "alignment": "left"},
            "orders": {
                "order": {"label": "Code", "format_mask": "int", "alignment": "right"},
                "total": {"label": "Total", "format_mask": "float", "alignment": "right", "aggregate": "sum"}
            }
        },
        "data": [{"company": "ACME", "orders": [{"order": 1, "total": 4000}, {"order": 2, "total": 2000}]}]
    }));
    let (tables, summaries) = collect_tables(&dataset, &layout, Some(&meta));
    let options = crate::options::XlsxOptions::new().with_totals_formula(true);
    let bytes = build_workbook_with_options(&tables, &summaries, Some(&meta), &options).unwrap();
    let sheet = xlsx_part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("SUBTOTAL(109,C3:C4)"), "{sheet}");
}

#[cfg(feature = "xlsx")]
#[test]
fn merge_title_option_merges_title_and_subtitle_rows() {
    let (dataset, layout, meta) = prepared(json!({
        "meta": {"title": "T", "sub_title": "S"},
        "layout": {"a": {"label": "A"}, "b": {"label": "B"}},
        "data": [{"a": 1, "b": 2}]
    }));
    let (tables, summaries) = collect_tables(&dataset, &layout, Some(&meta));
    let plain = build_workbook(&tables, &summaries, Some(&meta)).unwrap();
    assert!(!xlsx_part(&plain, "xl/worksheets/sheet1.xml").contains("mergeCells"));
    let options = crate::options::XlsxOptions::new().with_merge_title(true);
    let bytes = build_workbook_with_options(&tables, &summaries, Some(&meta), &options).unwrap();
    let sheet = xlsx_part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains(r#"ref="A1:B1""#), "{sheet}");
    assert!(sheet.contains(r#"ref="A2:B2""#), "{sheet}");
}

#[cfg(feature = "xlsx")]
#[test]
fn native_sparklines_option_writes_helpers_and_groups() {
    let (dataset, layout, meta) = prepared(json!({
        "meta": {"title": "T"},
        "layout": {
            "v": {"label": "V"},
            "trend": {"label": "Trend", "format_mask": "sparkline"}
        },
        "data": [{"v": 1, "trend": [1, 3, 2]}, {"v": 2, "trend": [4, 2, 5]}]
    }));
    let (tables, summaries) = collect_tables(&dataset, &layout, Some(&meta));
    let options = crate::options::XlsxOptions::new().with_native_sparklines(true);
    let bytes = build_workbook_with_options(&tables, &summaries, Some(&meta), &options).unwrap();
    let sheet = xlsx_part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("x14:sparklineGroups"), "{sheet}");
    assert!(sheet.contains("<xm:sqref>B3</xm:sqref>") || sheet.contains("B3"), "{sheet}");
    assert!(sheet.contains("data!C3:E3"), "{sheet}");
    let styles = xlsx_part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(styles.contains(r#"hidden="1""#) || styles.contains(r#"hidden="true""#), "{styles}");
}

#[cfg(feature = "xlsx")]
#[test]
fn reproducible_xlsx_has_fixed_document_dates() {
    use std::io::Read;

    let (dataset, layout, meta) = prepared(json!({
        "meta": {"title": "Repro"},
        "data": [{"a": 1}]
    }));
    let (tables, summaries) = collect_tables(&dataset, &layout, Some(&meta));
    let options = crate::options::XlsxOptions::new().with_reproducible(true);
    let first = build_workbook_with_options(&tables, &summaries, Some(&meta), &options).unwrap();
    let second = build_workbook_with_options(&tables, &summaries, Some(&meta), &options).unwrap();
    assert_eq!(first, second);
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(first)).unwrap();
    let mut core = String::new();
    archive.by_name("docProps/core.xml").unwrap().read_to_string(&mut core).unwrap();
    assert!(
        core.contains(r#"<dcterms:created xsi:type="dcterms:W3CDTF">1970-01-01T00:00:00Z</dcterms:created>"#),
        "{core}"
    );
    assert!(
        core.contains(r#"<dcterms:modified xsi:type="dcterms:W3CDTF">1970-01-01T00:00:00Z</dcterms:modified>"#),
        "{core}"
    );
    let default = build_workbook(&tables, &summaries, Some(&meta)).unwrap();
    assert_eq!(&default[..2], b"PK");
}
