//! Tabular export to CSV/Markdown/JSON/XLSX (no browser needed).
//!
//! The exporters walk the same `(dataset, layout)` structure as the HTML
//! templates, so labels, numbers and totals match:
//! one table per detail key (context columns repeated), table footers as the
//! last row, group footers and the grand summary as `(label, value, mask)`.

use std::collections::HashSet;
use std::io::Write;

use indexmap::IndexMap;
use serde::ser::{Serialize, SerializeMap, SerializeSeq, Serializer};

use crate::error::{Error, Result};
use crate::formatting::{format_value, sparkline_text};
use crate::pyops;
use crate::value::Value;

/// A column: `key` reads values, `label` is the header, `mask` formats.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Column {
    /// Field key read from each row.
    pub key: String,
    /// Header label.
    pub label: String,
    /// Format mask.
    pub mask: String,
    /// Conditional formatting rules.
    pub rules: Vec<Value>,
    /// Normalized field definition.
    pub field: Value,
}

impl Column {
    /// Create a string column with no rules.
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            mask: "str".to_string(),
            rules: Vec::new(),
            field: Value::Null,
        }
    }
}

/// One flat table with shared `columns` and raw `rows`.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Table {
    /// Stable table key.
    pub key: String,
    /// Visible columns.
    pub columns: Vec<Column>,
    /// Raw row values keyed by column.
    pub rows: Vec<IndexMap<String, Value>>,
    /// Row indexes that are totals.
    pub total_rows: HashSet<usize>,
    /// Table note.
    pub note: String,
    /// Table footnotes.
    pub notes: Vec<(String, String)>,
    /// Optional chart definition.
    pub chart: Option<Value>,
    /// Row-level style rules ([{field, operator, style}]).
    pub row_rules: Vec<Value>,
}

impl Table {
    /// Create an empty table.
    pub fn new(key: impl Into<String>, columns: Vec<Column>) -> Self {
        Self {
            key: key.into(),
            columns,
            rows: Vec::new(),
            total_rows: HashSet::new(),
            note: String::new(),
            notes: Vec::new(),
            chart: None,
            row_rules: Vec::new(),
        }
    }
}

/// `(label, value, mask)` grand-summary row.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct SummaryRow {
    /// Summary label.
    pub label: String,
    /// Raw value.
    pub value: Value,
    /// Format mask.
    pub mask: String,
}

impl SummaryRow {
    /// Create a summary row.
    pub fn new(label: impl Into<String>, value: Value, mask: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value,
            mask: mask.into(),
        }
    }
}

fn column_from_field(field: &Value) -> Column {
    let object = field.as_object();
    let key = object
        .and_then(|object| object.get("name"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let label = object
        .and_then(|object| object.get("label"))
        .map(pyops::py_str)
        .unwrap_or_else(|| key.clone());
    let mask = object
        .and_then(|object| object.get("format_mask"))
        .and_then(Value::as_str)
        .unwrap_or("str")
        .to_string();
    let rules = object
        .and_then(|object| object.get("cell_rules"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Column {
        key,
        label,
        mask,
        rules,
        field: field.clone(),
    }
}

fn merge_columns(context: &[Column], table_fields: &[Value]) -> Vec<Column> {
    let mut columns = context.to_vec();
    let mut seen: HashSet<String> = columns.iter().map(|column| column.key.clone()).collect();
    for field in table_fields {
        let column = column_from_field(field);
        if seen.insert(column.key.clone()) {
            columns.push(column);
        }
    }
    columns
}

fn notes_from_field_dicts(fields: &[Value]) -> Vec<(String, String)> {
    let mut notes = Vec::new();
    let mut seen = HashSet::new();
    for field in fields {
        let Some(note) = field.get("footnote").and_then(Value::as_object) else {
            continue;
        };
        let Some(mark) = note.get("mark").and_then(Value::as_str) else {
            continue;
        };
        if mark.is_empty() || !seen.insert(mark.to_string()) {
            continue;
        }
        notes.push((
            mark.to_string(),
            note.get("text").and_then(Value::as_str).unwrap_or_default().to_string(),
        ));
    }
    notes
}

fn notes_from_columns(columns: &[Column]) -> Vec<(String, String)> {
    notes_from_field_dicts(&columns.iter().map(|column| column.field.clone()).collect::<Vec<_>>())
}

fn section_notes(section: &Value) -> Vec<(String, String)> {
    section
        .get("source")
        .and_then(Value::as_str)
        .filter(|source| !source.is_empty())
        .map(|source| vec![("source".to_string(), source.to_string())])
        .unwrap_or_default()
}

fn attach_notes(table: &mut Table, notes: Vec<(String, String)>) {
    let mut known: HashSet<String> = table.notes.iter().map(|(ref_, _)| ref_.clone()).collect();
    for (ref_, text) in notes {
        if known.insert(ref_.clone()) {
            table.notes.push((ref_, text));
        }
    }
}

fn column_mark(column: &Column) -> Option<&str> {
    column
        .field
        .get("footnote")
        .and_then(|note| note.get("mark"))
        .and_then(Value::as_str)
        .filter(|mark| !mark.is_empty())
}

fn column_label(column: &Column) -> String {
    match column_mark(column) {
        Some(mark) => format!("{} [{}]", column.label, mark),
        None => column.label.clone(),
    }
}

#[cfg(feature = "xlsx")]
fn sheet_name(base: &str, used: &mut HashSet<String>) -> String {
    let clean: String = base.chars().map(|ch| if "\\/*?:[]".contains(ch) { '-' } else { ch }).collect();
    let clean = clean.trim();
    let clean = if clean.is_empty() { "Sheet" } else { clean };
    let mut name = clean.chars().take(31).collect::<String>();
    let mut index = 2usize;
    while used.contains(&name) {
        let suffix = format!("_{index}");
        let available = 31usize.saturating_sub(suffix.len());
        name = format!("{}{suffix}", clean.chars().take(available).collect::<String>());
        index += 1;
    }
    used.insert(name.clone());
    name
}

fn crosstab_table(crosstab: &Value, meta: Option<&Value>) -> Table {
    let object = crosstab.as_object().cloned().unwrap_or_default();
    let locale = meta.and_then(|meta| meta.get("locale")).and_then(Value::as_str).unwrap_or("pt-BR");
    let currency = meta.and_then(|meta| meta.get("currency")).and_then(Value::as_str);
    let row_field = object.get("row_field").cloned().unwrap_or(Value::Null);
    let col_field = object.get("col_field").cloned().unwrap_or(Value::Null);
    let measure_field = object.get("measure_field").cloned().unwrap_or(Value::Null);
    let mask = object.get("mask").and_then(Value::as_str).unwrap_or("str").to_string();
    let row_label = object.get("row_label").and_then(Value::as_str).unwrap_or(" ");
    let total_label = object.get("total_label").and_then(Value::as_str).unwrap_or("Total");
    let totals = object.get("totals").and_then(Value::as_bool).unwrap_or(true);
    let has_data = object.get("has_data").and_then(Value::as_bool).unwrap_or(false);
    let col_headers = object.get("col_headers").and_then(Value::as_array).cloned().unwrap_or_default();
    let col_mask = col_field.get("format_mask").and_then(Value::as_str).unwrap_or("str");
    let mut columns = vec![Column {
        key: "__row__".to_string(),
        label: row_label.to_string(),
        mask: "str".to_string(),
        rules: Vec::new(),
        field: row_field,
    }];
    for (index, header) in col_headers.iter().enumerate() {
        let label = format_value(header, col_mask, locale, currency, Some(&col_field)).unwrap_or_else(|_| pyops::py_str(header));
        columns.push(Column {
            key: format!("__c{index}__"),
            label,
            mask: mask.clone(),
            rules: Vec::new(),
            field: measure_field.clone(),
        });
    }
    if totals {
        columns.push(Column {
            key: "__total__".to_string(),
            label: total_label.to_string(),
            mask: mask.clone(),
            rules: Vec::new(),
            field: measure_field.clone(),
        });
    }
    let empty_text = object.get("empty_text").and_then(Value::as_str).unwrap_or_default();
    let mut table = Table::new("crosstab", columns);
    table.note = if has_data { String::new() } else { empty_text.to_string() };
    let row_headers = object.get("row_headers").and_then(Value::as_array).cloned().unwrap_or_default();
    let cells = object.get("cells").and_then(Value::as_array).cloned().unwrap_or_default();
    let row_totals = object.get("row_totals").and_then(Value::as_array).cloned().unwrap_or_default();
    for (index, row_header) in row_headers.iter().enumerate() {
        let mut record = IndexMap::new();
        record.insert("__row__".to_string(), row_header.clone());
        if let Some(cells) = cells.get(index).and_then(Value::as_array) {
            for (cell_index, cell) in cells.iter().enumerate() {
                record.insert(format!("__c{cell_index}__"), cell.clone());
            }
        }
        if totals {
            record.insert("__total__".to_string(), row_totals.get(index).cloned().unwrap_or(Value::Null));
        }
        table.rows.push(record);
    }
    if totals && has_data {
        let mut record = IndexMap::new();
        record.insert("__row__".to_string(), Value::String(total_label.to_string()));
        if let Some(col_totals) = object.get("col_totals").and_then(Value::as_array) {
            for (index, total) in col_totals.iter().enumerate() {
                record.insert(format!("__c{index}__"), total.clone());
            }
        }
        record.insert("__total__".to_string(), object.get("grand_total").cloned().unwrap_or(Value::Null));
        table.rows.push(record);
        table.total_rows.insert(table.rows.len() - 1);
    }
    table
}

fn collect_inner(dataset: &Value, layout: &Value, meta: Option<&Value>, default_name: &str) -> (Vec<Table>, Vec<SummaryRow>) {
    let mut summaries = Vec::new();
    let mut by_key: IndexMap<String, Table> = IndexMap::new();

    fn table_for<'a>(by_key: &'a mut IndexMap<String, Table>, key: &str, columns: &[Column]) -> &'a mut Table {
        by_key.entry(key.to_string()).or_insert_with(|| Table::new(key, columns.to_vec()))
    }

    fn visit(
        items: &[Value],
        fragment: &Value,
        context: &[(Column, Value)],
        by_key: &mut IndexMap<String, Table>,
        summaries: &mut Vec<SummaryRow>,
    ) {
        let header = fragment.get("header").and_then(Value::as_array).cloned().unwrap_or_default();
        for item in items {
            let Some(item) = item.as_object() else {
                continue;
            };
            let fields = item.get("fields").and_then(Value::as_object).cloned().unwrap_or_default();
            let mut ctx = context.to_vec();
            for field in &header {
                let column = column_from_field(field);
                let value = fields.get(&column.key).cloned().unwrap_or(Value::Null);
                ctx.push((column, value));
            }
            let details = item.get("details").and_then(Value::as_object).cloned().unwrap_or_default();
            let layouts = fragment.get("details").and_then(Value::as_object).cloned().unwrap_or_default();
            let row_rules = fragment.get("row_rules").and_then(Value::as_object).cloned().unwrap_or_default();
            for (table_key, table_layout) in &layouts {
                let table_data = details.get(table_key).and_then(Value::as_object).cloned().unwrap_or_default();
                let rows: Vec<Value> = table_data
                    .get("rows")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(Value::is_object)
                    .collect();
                let footer = table_data.get("footer").and_then(Value::as_object).cloned();
                let empty_text = table_data.get("empty_text").and_then(Value::as_str);
                if rows.is_empty() && footer.is_none() && empty_text.is_none() {
                    continue;
                }
                let table_fields = table_layout.as_array().cloned().unwrap_or_default();
                let columns = merge_columns(&ctx.iter().map(|(column, _)| column.clone()).collect::<Vec<_>>(), &table_fields);
                let sheet = table_for(by_key, table_key, &columns);
                if let Some(rules) = row_rules.get(table_key).and_then(Value::as_array) {
                    if sheet.row_rules.is_empty() {
                        sheet.row_rules = rules.clone();
                    }
                }
                if let Some(empty_text) = empty_text {
                    sheet.note = empty_text.to_string();
                }
                attach_notes(sheet, notes_from_columns(&columns));
                let mut base = IndexMap::new();
                for (column, value) in &ctx {
                    base.insert(column.key.clone(), value.clone());
                }
                for row in &rows {
                    let mut record: IndexMap<String, Value> = columns.iter().map(|column| (column.key.clone(), Value::Null)).collect();
                    record.extend(base.clone());
                    if let Some(row) = row.as_object() {
                        record.extend(row.clone());
                    }
                    sheet.rows.push(record);
                }
                if let Some(footer) = footer {
                    sheet.rows.push(footer.clone());
                    sheet.total_rows.insert(sheet.rows.len() - 1);
                }
            }
            if let Some(groups) = item.get("groups").and_then(Value::as_array) {
                if let Some(child_fragment) = fragment.get("groups") {
                    visit(groups, child_fragment, &ctx, by_key, summaries);
                }
            }
            if let Some(footer) = item.get("footer").and_then(Value::as_object) {
                if let Some(footer_layout) = fragment.get("footer").and_then(Value::as_array) {
                    let path = ctx
                        .iter()
                        .filter(|(_, value)| !value.is_null() && !matches!(value, Value::String(text) if text.is_empty()))
                        .map(|(_, value)| pyops::py_str(value))
                        .collect::<Vec<_>>()
                        .join(" / ");
                    for field in footer_layout {
                        let Some(name) = field.get("name").and_then(Value::as_str) else {
                            continue;
                        };
                        let Some(value) = footer.get(name) else {
                            continue;
                        };
                        if value.is_null() || matches!(value, Value::String(text) if text.is_empty()) {
                            continue;
                        }
                        let label = field.get("label").map(pyops::py_str).unwrap_or_else(|| name.to_string());
                        let label = if path.is_empty() { label } else { format!("{path} / {label}") };
                        summaries.push(SummaryRow {
                            label,
                            value: value.clone(),
                            mask: field.get("format_mask").and_then(Value::as_str).unwrap_or("str").to_string(),
                        });
                    }
                }
            }
        }
    }

    let top = dataset.get("groups").and_then(Value::as_array).cloned().unwrap_or_default();
    let root = layout.get("groups").cloned().unwrap_or(Value::Null);
    visit(&top, &root, &[], &mut by_key, &mut summaries);

    if let Some(summary) = dataset.get("summary").and_then(Value::as_object) {
        if let Some(summary_layout) = layout.get("summary").and_then(Value::as_array) {
            for field in summary_layout {
                let Some(name) = field.get("name").and_then(Value::as_str) else {
                    continue;
                };
                if let Some(value) = summary.get(name) {
                    summaries.push(SummaryRow {
                        label: field.get("label").map(pyops::py_str).unwrap_or_else(|| name.to_string()),
                        value: value.clone(),
                        mask: field.get("format_mask").and_then(Value::as_str).unwrap_or("str").to_string(),
                    });
                }
            }
        }
    }

    if let Some(sections) = dataset.get("sections").and_then(Value::as_array) {
        for section in sections {
            let Some(section) = section.as_object() else {
                continue;
            };
            let section_type = section.get("type").and_then(Value::as_str).unwrap_or("table");
            match section_type {
                "table" => {
                    let title = section.get("title").and_then(Value::as_str);
                    let sub_dataset = section.get("dataset").cloned().unwrap_or(Value::Null);
                    let sub_layout = section.get("layout").cloned().unwrap_or(Value::Null);
                    let (sub_tables, sub_summaries) = collect_inner(&sub_dataset, &sub_layout, meta, title.unwrap_or("table"));
                    for mut table in sub_tables {
                        let key = match title {
                            Some(title) if !title.is_empty() && table.key != title => {
                                format!("{title} - {}", table.key)
                            }
                            _ => table.key.clone(),
                        };
                        let mut suffix = key.clone();
                        let mut index = 2usize;
                        while by_key.contains_key(&suffix) {
                            suffix = format!("{key}_{index}");
                            index += 1;
                        }
                        table.key = suffix.clone();
                        attach_notes(&mut table, section_notes(&Value::Object(section.clone())));
                        by_key.insert(suffix, table);
                    }
                    for row in sub_summaries {
                        summaries.push(SummaryRow {
                            label: match title {
                                Some(title) if !title.is_empty() => format!("{title} / {}", row.label),
                                _ => row.label,
                            },
                            value: row.value,
                            mask: row.mask,
                        });
                    }
                }
                "text" => {
                    let paragraphs: Vec<String> = section
                        .get("paragraphs")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|value| value.as_str().map(str::to_string))
                        .collect();
                    if !paragraphs.is_empty() {
                        let key = section.get("title").and_then(Value::as_str).unwrap_or("notes").to_string();
                        let mut table = Table::new(key.clone(), vec![Column::new("text", "Text")]);
                        table.rows = paragraphs
                            .into_iter()
                            .map(|paragraph| {
                                let mut row = IndexMap::new();
                                row.insert("text".to_string(), Value::String(paragraph));
                                row
                            })
                            .collect();
                        attach_notes(&mut table, section_notes(&Value::Object(section.clone())));
                        by_key.insert(key, table);
                    }
                }
                "kpi" => {
                    let items = section.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
                    let rows: Vec<IndexMap<String, Value>> = items
                        .iter()
                        .filter_map(Value::as_object)
                        .map(|item| {
                            let mut row = IndexMap::new();
                            row.insert("label".to_string(), item.get("label").cloned().unwrap_or(Value::Null));
                            row.insert("value".to_string(), item.get("value").cloned().unwrap_or(Value::Null));
                            row
                        })
                        .collect();
                    if !rows.is_empty() {
                        let key = section.get("title").and_then(Value::as_str).unwrap_or("kpi").to_string();
                        let mut table = Table::new(key.clone(), vec![Column::new("label", "Label"), Column::new("value", "Value")]);
                        table.rows = rows;
                        attach_notes(&mut table, notes_from_field_dicts(&items));
                        attach_notes(&mut table, section_notes(&Value::Object(section.clone())));
                        by_key.insert(key, table);
                    }
                }
                "chart" => {
                    let spec = section.get("chart").and_then(Value::as_object).cloned().unwrap_or_default();
                    let labels = spec.get("labels").and_then(Value::as_array).cloned().unwrap_or_default();
                    let values = spec.get("values").and_then(Value::as_array).cloned().unwrap_or_default();
                    let mut rows = Vec::new();
                    for (label, value) in labels.iter().zip(values.iter()) {
                        let mut row = IndexMap::new();
                        row.insert("label".to_string(), label.clone());
                        row.insert("value".to_string(), value.clone());
                        rows.push(row);
                    }
                    if !rows.is_empty() {
                        let key = section
                            .get("title")
                            .and_then(Value::as_str)
                            .or_else(|| spec.get("title").and_then(Value::as_str))
                            .unwrap_or("chart")
                            .to_string();
                        let mut table = Table::new(key.clone(), vec![Column::new("label", "Label"), Column::new("value", "Value")]);
                        table.rows = rows;
                        let mut chart = IndexMap::new();
                        chart.insert(
                            "kind".to_string(),
                            spec.get("kind").cloned().unwrap_or_else(|| Value::String("bar".to_string())),
                        );
                        chart.insert("title".to_string(), Value::String(key.clone()));
                        chart.insert("color".to_string(), spec.get("color").cloned().unwrap_or(Value::Null));
                        chart.insert("orientation".to_string(), spec.get("orientation").cloned().unwrap_or(Value::Null));
                        for key in ["x_title", "y_title", "width", "height", "style", "legend"] {
                            if let Some(value) = spec.get(key) {
                                chart.insert(key.to_string(), value.clone());
                            }
                        }
                        table.chart = Some(Value::Object(chart));
                        attach_notes(&mut table, section_notes(&Value::Object(section.clone())));
                        by_key.insert(key, table);
                    }
                }
                "image" => {
                    let label = section
                        .get("alt")
                        .and_then(Value::as_str)
                        .or_else(|| section.get("caption").and_then(Value::as_str))
                        .unwrap_or("image");
                    let key = section.get("title").and_then(Value::as_str).unwrap_or("image");
                    let mut suffix = key.to_string();
                    let mut index = 2usize;
                    while by_key.contains_key(&suffix) {
                        suffix = format!("{key}_{index}");
                        index += 1;
                    }
                    let mut table = Table::new(suffix.clone(), vec![Column::new("image", "Image")]);
                    let mut row = IndexMap::new();
                    row.insert("image".to_string(), Value::String(label.to_string()));
                    table.rows.push(row);
                    attach_notes(&mut table, section_notes(&Value::Object(section.clone())));
                    by_key.insert(suffix, table);
                }
                "toc" => {
                    let rows: Vec<IndexMap<String, Value>> = section
                        .get("items")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default()
                        .iter()
                        .filter_map(Value::as_object)
                        .filter_map(|item| item.get("title"))
                        .filter(|value| value.truthy())
                        .map(|title| {
                            let mut row = IndexMap::new();
                            row.insert("section".to_string(), title.clone());
                            row
                        })
                        .collect();
                    if !rows.is_empty() {
                        let key = section.get("title").and_then(Value::as_str).unwrap_or("contents");
                        let mut suffix = key.to_string();
                        let mut index = 2usize;
                        while by_key.contains_key(&suffix) {
                            suffix = format!("{key}_{index}");
                            index += 1;
                        }
                        let mut table = Table::new(suffix.clone(), vec![Column::new("section", "Section")]);
                        table.rows = rows;
                        attach_notes(&mut table, section_notes(&Value::Object(section.clone())));
                        by_key.insert(suffix, table);
                    }
                }
                "crosstab" => {
                    if let Some(crosstab) = section.get("crosstab") {
                        let mut table = crosstab_table(crosstab, meta);
                        if !table.rows.is_empty() || !table.note.is_empty() {
                            let title = section.get("title").and_then(Value::as_str);
                            let key = title.unwrap_or(table.key.as_str()).to_string();
                            let mut suffix = key.clone();
                            let mut index = 2usize;
                            while by_key.contains_key(&suffix) {
                                suffix = format!("{key}_{index}");
                                index += 1;
                            }
                            table.key = suffix.clone();
                            let notes = notes_from_columns(&table.columns);
                            attach_notes(&mut table, notes);
                            attach_notes(&mut table, section_notes(&Value::Object(section.clone())));
                            by_key.insert(suffix, table);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    if by_key.is_empty() && !top.is_empty() {
        let header = layout
            .get("groups")
            .and_then(|groups| groups.get("header"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let columns: Vec<Column> = header.iter().map(column_from_field).collect();
        if !columns.is_empty() {
            let mut sheet = Table::new(default_name, columns.clone());
            attach_notes(&mut sheet, notes_from_columns(&columns));
            for item in &top {
                let Some(fields) = item.get("fields").and_then(Value::as_object) else {
                    continue;
                };
                let mut row = IndexMap::new();
                for column in &columns {
                    row.insert(column.key.clone(), fields.get(&column.key).cloned().unwrap_or(Value::Null));
                }
                sheet.rows.push(row);
            }
            by_key.insert(default_name.to_string(), sheet);
        }
    }

    (by_key.into_values().collect(), summaries)
}

/// Flatten (dataset, layout) into tables plus summary rows.
pub fn collect_tables(dataset: &Value, layout: &Value, meta: Option<&Value>) -> (Vec<Table>, Vec<SummaryRow>) {
    collect_inner(dataset, layout, meta, "data")
}

fn needs_formula_guard(value: &str, raw: &Value) -> bool {
    let numeric = matches!(
        raw,
        Value::Int(_) | Value::UInt(_) | Value::Float(_) | Value::Decimal(_) | Value::Bool(_)
    );
    !numeric && value.starts_with(['=', '+', '-', '@', '\t', '\r'])
}

fn guard_formula(value: &str, raw: &Value) -> String {
    if needs_formula_guard(value, raw) {
        format!("'{value}")
    } else {
        value.to_string()
    }
}

fn cell_text(row: &IndexMap<String, Value>, column: &Column, meta: Option<&Value>) -> Result<String> {
    let value = row.get(&column.key).unwrap_or(&Value::Null);
    if column.mask == "sparkline" {
        return Ok(sparkline_text(value));
    }
    let locale = meta.and_then(|meta| meta.get("locale")).and_then(Value::as_str).unwrap_or("pt-BR");
    let currency = meta.and_then(|meta| meta.get("currency")).and_then(Value::as_str);
    format_value(value, &column.mask, locale, currency, Some(&column.field))
}

/// Write tables + summary as CSV (locale-formatted values) to a writer.
///
/// ```
/// use isis_report_lib::{collect_tables, prepare_report, write_csv, Value};
/// use serde_json::json;
///
/// let payload = Value::from_json(json!({"meta": {"title": "Sales"}, "data": [{"a": 1}]}));
/// let prepared = prepare_report(&payload, None)?;
/// let meta = prepared.meta.to_value();
/// let (tables, summaries) = collect_tables(&prepared.dataset, &prepared.layout, Some(&meta));
/// let mut output = Vec::new();
/// write_csv(&tables, &summaries, Some(&meta), ',', &mut output)?;
/// assert!(String::from_utf8(output).unwrap().contains("Sales"));
/// # Ok::<(), isis_report_lib::Error>(())
/// ```
pub fn write_csv<W: Write>(tables: &[Table], summaries: &[SummaryRow], meta: Option<&Value>, delimiter: char, writer: W) -> Result<()> {
    if !delimiter.is_ascii() {
        return Err(Error::option_field(
            "delimiter",
            format!("Invalid CSV delimiter (must be a single ASCII character): {delimiter:?}"),
        ));
    }
    let mut writer = csv::WriterBuilder::new()
        .delimiter(delimiter as u8)
        .terminator(csv::Terminator::Any(b'\n'))
        .quote_style(csv::QuoteStyle::Necessary)
        .flexible(true)
        .from_writer(writer);
    let title = meta.and_then(|meta| meta.get("title")).and_then(Value::as_str);
    if let Some(title) = title {
        writer.write_record([format!("# {title}")])?;
    }
    if let Some(source_note) = meta.and_then(|meta| meta.get("source_note")).and_then(Value::as_str) {
        writer.write_record([format!("# [source] {source_note}")])?;
    }
    for table in tables {
        writer.write_record([format!("# table: {}", table.key)])?;
        writer.write_record(table.columns.iter().map(column_label))?;
        if table.rows.is_empty() && !table.note.is_empty() {
            writer.write_record([format!("# {}", table.note)])?;
        }
        for row in &table.rows {
            let mut record = Vec::with_capacity(table.columns.len());
            for column in &table.columns {
                let raw = row.get(&column.key).cloned().unwrap_or(Value::Null);
                let text = cell_text(row, column, meta)?;
                record.push(guard_formula(&text, &raw));
            }
            writer.write_record(record)?;
        }
        for (ref_, text) in &table.notes {
            writer.write_record([format!("# [{ref_}] {text}")])?;
        }
    }
    if !summaries.is_empty() {
        writer.write_record(["# summary"])?;
        writer.write_record(["Item", "Value"])?;
        let locale = meta.and_then(|meta| meta.get("locale")).and_then(Value::as_str).unwrap_or("pt-BR");
        let currency = meta.and_then(|meta| meta.get("currency")).and_then(Value::as_str);
        for row in summaries {
            let text = format_value(&row.value, &row.mask, locale, currency, None)?;
            writer.write_record([row.label.clone(), guard_formula(&text, &row.value)])?;
        }
    }
    writer.flush().map_err(|error| Error::message(format!("CSV writer error: {error}")))
}

/// Render tables + summary as CSV text (locale-formatted values).
pub fn render_csv(tables: &[Table], summaries: &[SummaryRow], meta: Option<&Value>, delimiter: char) -> Result<String> {
    let mut bytes = Vec::new();
    write_csv(tables, summaries, meta, delimiter, &mut bytes)?;
    String::from_utf8(bytes).map_err(|error| Error::message(format!("CSV is not UTF-8: {error}")))
}

fn push_markdown_escaped(out: &mut String, text: &str) {
    if !text.contains(['\\', '|', '\r', '\n']) {
        out.push_str(text);
        return;
    }
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '|' => out.push_str("\\|"),
            '\r' | '\n' => out.push(' '),
            _ => out.push(ch),
        }
    }
}

/// Render tables + summary as GitHub-flavored Markdown text.
pub fn render_markdown(tables: &[Table], summaries: &[SummaryRow], meta: Option<&Value>) -> Result<String> {
    let mut out = String::new();
    if let Some(title) = meta.and_then(|meta| meta.get("title")).and_then(Value::as_str) {
        out.push_str("# ");
        out.push_str(title);
        out.push_str("\n\n");
    }
    if let Some(sub_title) = meta.and_then(|meta| meta.get("sub_title")).and_then(Value::as_str) {
        out.push('_');
        out.push_str(sub_title);
        out.push_str("_\n\n");
    }
    if let Some(source_note) = meta.and_then(|meta| meta.get("source_note")).and_then(Value::as_str) {
        out.push_str("> ");
        out.push_str(source_note);
        out.push_str("\n\n");
    }
    let null = Value::Null;
    for table in tables {
        out.push_str("## ");
        out.push_str(&table.key);
        out.push_str("\n\n");
        if !table.columns.is_empty() {
            out.push('|');
            for column in &table.columns {
                out.push(' ');
                push_markdown_escaped(&mut out, &column_label(column));
                out.push(' ');
                out.push('|');
            }
            out.push_str("\n|");
            for index in 0..table.columns.len() {
                if index > 0 {
                    out.push('|');
                }
                out.push_str(" --- ");
            }
            out.push_str("|\n");
            for row in &table.rows {
                out.push('|');
                for column in &table.columns {
                    out.push(' ');
                    let raw = row.get(&column.key).unwrap_or(&null);
                    let text = cell_text(row, column, meta)?;
                    if needs_formula_guard(&text, raw) {
                        out.push('\'');
                    }
                    push_markdown_escaped(&mut out, &text);
                    out.push(' ');
                    out.push('|');
                }
                out.push('\n');
            }
        }
        if table.rows.is_empty() && !table.note.is_empty() {
            out.push('_');
            out.push_str(&table.note);
            out.push_str("_\n");
        }
        for (ref_, text) in &table.notes {
            out.push('[');
            out.push_str(ref_);
            out.push_str("] ");
            out.push_str(text);
            out.push('\n');
        }
        out.push('\n');
    }
    if !summaries.is_empty() {
        out.push_str("## Summary\n\n");
        let locale = meta.and_then(|meta| meta.get("locale")).and_then(Value::as_str).unwrap_or("pt-BR");
        let currency = meta.and_then(|meta| meta.get("currency")).and_then(Value::as_str);
        for row in summaries {
            let text = format_value(&row.value, &row.mask, locale, currency, None)?;
            out.push_str("- **");
            out.push_str(&row.label);
            out.push_str("**: ");
            out.push_str(&text);
            out.push('\n');
        }
        out.push('\n');
    }
    let trimmed = out.trim_end().len();
    out.truncate(trimmed);
    out.push('\n');
    Ok(out)
}

const JSON_META_KEYS: [&str; 5] = ["title", "sub_title", "locale", "currency", "direction"];

fn json_meta_entries(meta: Option<&Value>) -> Vec<(&'static str, &Value)> {
    let mut entries = Vec::new();
    if let Some(meta) = meta {
        for key in JSON_META_KEYS {
            if let Some(value) = meta.get(key).filter(|value| !value.is_null()) {
                entries.push((key, value));
            }
        }
    }
    entries
}

struct JsonMetaRef<'a>(Option<&'a Value>);

impl Serialize for JsonMetaRef<'_> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let entries = json_meta_entries(self.0);
        let mut map = serializer.serialize_map(Some(entries.len()))?;
        for (key, value) in entries {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

struct JsonMetaLine<'a>(Option<&'a Value>);

impl Serialize for JsonMetaLine<'_> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(1))?;
        map.serialize_entry("meta", &JsonMetaRef(self.0))?;
        map.end()
    }
}

struct JsonRowRef<'a>(&'a IndexMap<String, Value>);

impl Serialize for JsonRowRef<'_> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, value) in self.0 {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

struct JsonColumnRef<'a>(&'a Column);

impl Serialize for JsonColumnRef<'_> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(3))?;
        map.serialize_entry("key", &self.0.key)?;
        map.serialize_entry("label", &self.0.label)?;
        map.serialize_entry("mask", &self.0.mask)?;
        map.end()
    }
}

struct JsonColumnsRef<'a>(&'a [Column]);

impl Serialize for JsonColumnsRef<'_> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for column in self.0 {
            sequence.serialize_element(&JsonColumnRef(column))?;
        }
        sequence.end()
    }
}

struct JsonRowsRef<'a>(&'a [IndexMap<String, Value>]);

impl Serialize for JsonRowsRef<'_> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for row in self.0 {
            sequence.serialize_element(&JsonRowRef(row))?;
        }
        sequence.end()
    }
}

struct JsonTableRef<'a>(&'a Table);

impl Serialize for JsonTableRef<'_> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut totals: Vec<usize> = self.0.total_rows.iter().copied().collect();
        totals.sort_unstable();
        let mut map = serializer.serialize_map(Some(4))?;
        map.serialize_entry("key", &self.0.key)?;
        map.serialize_entry("columns", &JsonColumnsRef(&self.0.columns))?;
        map.serialize_entry("rows", &JsonRowsRef(&self.0.rows))?;
        map.serialize_entry("totals", &totals)?;
        map.end()
    }
}

struct JsonTablesRef<'a>(&'a [Table]);

impl Serialize for JsonTablesRef<'_> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for table in self.0 {
            sequence.serialize_element(&JsonTableRef(table))?;
        }
        sequence.end()
    }
}

struct JsonSummaryRef<'a>(&'a SummaryRow);

impl Serialize for JsonSummaryRef<'_> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(3))?;
        map.serialize_entry("label", &self.0.label)?;
        map.serialize_entry("value", &self.0.value)?;
        map.serialize_entry("mask", &self.0.mask)?;
        map.end()
    }
}

struct JsonSummariesRef<'a>(&'a [SummaryRow]);

impl Serialize for JsonSummariesRef<'_> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for row in self.0 {
            sequence.serialize_element(&JsonSummaryRef(row))?;
        }
        sequence.end()
    }
}

struct JsonDocumentRef<'a> {
    meta: Option<&'a Value>,
    tables: &'a [Table],
    summaries: &'a [SummaryRow],
}

impl Serialize for JsonDocumentRef<'_> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(3))?;
        map.serialize_entry("meta", &JsonMetaRef(self.meta))?;
        map.serialize_entry("tables", &JsonTablesRef(self.tables))?;
        map.serialize_entry("summary", &JsonSummariesRef(self.summaries))?;
        map.end()
    }
}

/// Render tables + summary as a JSON document (raw values, masks included).
pub fn render_json(tables: &[Table], summaries: &[SummaryRow], meta: Option<&Value>) -> Result<String> {
    let document = JsonDocumentRef { meta, tables, summaries };
    let mut text = serde_json::to_string_pretty(&document).map_err(|error| Error::message(format!("JSON export error: {error}")))?;
    text.push('\n');
    Ok(text)
}

struct PythonJsonFormatter;

impl serde_json::ser::Formatter for PythonJsonFormatter {
    fn begin_array_value<W>(&mut self, writer: &mut W, first: bool) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        if first {
            Ok(())
        } else {
            writer.write_all(b", ")
        }
    }

    fn begin_object_key<W>(&mut self, writer: &mut W, first: bool) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        if first {
            Ok(())
        } else {
            writer.write_all(b", ")
        }
    }

    fn begin_object_value<W>(&mut self, writer: &mut W) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        writer.write_all(b": ")
    }
}

struct JsonRowLine<'a> {
    table: &'a str,
    row: &'a IndexMap<String, Value>,
}

impl Serialize for JsonRowLine<'_> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("table", self.table)?;
        map.serialize_entry("row", &JsonRowRef(self.row))?;
        map.end()
    }
}

struct JsonSummaryLine<'a>(&'a SummaryRow);

impl Serialize for JsonSummaryLine<'_> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(1))?;
        map.serialize_entry("summary", &JsonSummaryRef(self.0))?;
        map.end()
    }
}

fn append_json_line<T: Serialize>(out: &mut String, buffer: &mut Vec<u8>, value: &T) -> Result<()> {
    buffer.clear();
    let mut serializer = serde_json::Serializer::with_formatter(&mut *buffer, PythonJsonFormatter);
    value
        .serialize(&mut serializer)
        .map_err(|error| Error::message(format!("JSON export error: {error}")))?;
    out.push_str(std::str::from_utf8(buffer).map_err(|error| Error::message(format!("JSON Lines is not UTF-8: {error}")))?);
    out.push('\n');
    Ok(())
}

/// Render tables + summary as JSON Lines (one object per line, for streaming).
pub fn render_jsonl(tables: &[Table], summaries: &[SummaryRow], meta: Option<&Value>) -> Result<String> {
    let mut out = String::new();
    let mut buffer = Vec::new();
    if !json_meta_entries(meta).is_empty() {
        append_json_line(&mut out, &mut buffer, &JsonMetaLine(meta))?;
    }
    for table in tables {
        for row in &table.rows {
            append_json_line(&mut out, &mut buffer, &JsonRowLine { table: &table.key, row })?;
        }
    }
    for row in summaries {
        append_json_line(&mut out, &mut buffer, &JsonSummaryLine(row))?;
    }
    Ok(out)
}

/// Write one collected table as Parquet to a writer (feature `parquet`).
///
/// `table` selects the table by key (default: the first one).
#[cfg(feature = "parquet")]
pub fn write_parquet<W: Write + Send>(tables: &[Table], table: Option<&str>, writer: W) -> Result<()> {
    use std::sync::Arc;

    use arrow::array::{ArrayRef, BooleanArray, Float64Array, Int64Array, StringArray};
    use arrow::datatypes::{DataType, Field, Schema};
    use arrow::record_batch::RecordBatch;
    use parquet::arrow::ArrowWriter;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum ColumnKind {
        Bool,
        Int,
        Float,
        Text,
    }

    let Some(first) = tables.first() else {
        return Err(Error::option_field("tables", "Parquet export needs at least one table"));
    };
    let selected = match table {
        Some(key) => tables
            .iter()
            .find(|item| item.key == key)
            .ok_or_else(|| Error::option_field("table", format!("Unknown table for Parquet export: {key:?}")))?,
        None => first,
    };
    let mut keys: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for row in &selected.rows {
        for key in row.keys() {
            if seen.insert(key.clone()) {
                keys.push(key.clone());
            }
        }
    }
    if selected.rows.is_empty() {
        for column in &selected.columns {
            if seen.insert(column.key.clone()) {
                keys.push(column.key.clone());
            }
        }
    }
    if keys.is_empty() {
        return Err(Error::option_field("table", "Parquet export table has no columns"));
    }
    let mut fields = Vec::with_capacity(keys.len());
    let mut arrays: Vec<ArrayRef> = Vec::with_capacity(keys.len());
    for key in &keys {
        let values: Vec<Value> = selected
            .rows
            .iter()
            .map(|row| row.get(key).cloned().unwrap_or(Value::Null))
            .collect();
        let mut has_bool = false;
        let mut has_number = false;
        let mut has_float = false;
        let mut has_text = false;
        for value in values.iter().filter(|value| !value.is_null()) {
            match value {
                Value::Bool(_) => {
                    if has_number || has_text {
                        has_text = true;
                    } else {
                        has_bool = true;
                    }
                }
                Value::Int(_) | Value::UInt(_) => {
                    if has_bool || has_text {
                        has_text = true;
                    } else {
                        has_number = true;
                        if matches!(value, Value::UInt(number) if i64::try_from(*number).is_err()) {
                            has_float = true;
                        }
                    }
                }
                Value::Float(_) | Value::Decimal(_) => {
                    if has_bool || has_text {
                        has_text = true;
                    } else {
                        has_number = true;
                        has_float = true;
                    }
                }
                _ => has_text = true,
            }
        }
        let kind = if has_text {
            ColumnKind::Text
        } else if has_number {
            if has_float {
                ColumnKind::Float
            } else {
                ColumnKind::Int
            }
        } else if has_bool {
            ColumnKind::Bool
        } else {
            ColumnKind::Text
        };
        let data_type = match kind {
            ColumnKind::Bool => DataType::Boolean,
            ColumnKind::Int => DataType::Int64,
            ColumnKind::Float => DataType::Float64,
            ColumnKind::Text => DataType::Utf8,
        };
        fields.push(Field::new(key, data_type, true));
        let array: ArrayRef = match kind {
            ColumnKind::Bool => Arc::new(BooleanArray::from(
                values
                    .iter()
                    .map(|value| match value {
                        Value::Bool(flag) => Some(*flag),
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
            )),
            ColumnKind::Int => Arc::new(Int64Array::from(
                values
                    .iter()
                    .map(|value| match value {
                        Value::Int(number) => Some(*number),
                        Value::UInt(number) => i64::try_from(*number).ok(),
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
            )),
            ColumnKind::Float => Arc::new(Float64Array::from(
                values
                    .iter()
                    .map(|value| match value {
                        Value::Int(number) => Some(*number as f64),
                        Value::UInt(number) => Some(*number as f64),
                        Value::Float(number) => Some(*number),
                        Value::Decimal(number) => number.to_string().parse::<f64>().ok(),
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
            )),
            ColumnKind::Text => Arc::new(StringArray::from(
                values
                    .iter()
                    .map(|value| if value.is_null() { None } else { Some(pyops::py_str(value)) })
                    .collect::<Vec<_>>(),
            )),
        };
        arrays.push(array);
    }
    let schema = Arc::new(Schema::new(fields));
    let batch = RecordBatch::try_new(Arc::clone(&schema), arrays).map_err(|error| Error::message(format!("Parquet error: {error}")))?;
    let mut parquet = ArrowWriter::try_new(writer, schema, None).map_err(|error| Error::message(format!("Parquet error: {error}")))?;
    parquet
        .write(&batch)
        .map_err(|error| Error::message(format!("Parquet error: {error}")))?;
    parquet.close().map_err(|error| Error::message(format!("Parquet error: {error}")))?;
    Ok(())
}

/// Write one collected table as Parquet (feature disabled).
#[cfg(not(feature = "parquet"))]
#[allow(dead_code)]
pub fn write_parquet<W: Write + Send>(_tables: &[Table], _table: Option<&str>, _writer: W) -> Result<()> {
    Err(Error::FeatureDisabled(
        "Parquet export requires the 'parquet' feature (arrow/parquet)",
    ))
}

/// Build an .xlsx workbook (feature `xlsx`).
#[cfg(feature = "xlsx")]
pub fn build_workbook(tables: &[Table], summaries: &[SummaryRow], meta: Option<&Value>) -> Result<Vec<u8>> {
    build_workbook_with_options(tables, summaries, meta, &crate::options::XlsxOptions::default())
}

/// Build an .xlsx workbook with explicit options (feature `xlsx`).
#[cfg(feature = "xlsx")]
pub fn build_workbook_with_options(
    tables: &[Table],
    summaries: &[SummaryRow],
    meta: Option<&Value>,
    options: &crate::options::XlsxOptions,
) -> Result<Vec<u8>> {
    xlsx_impl::build_workbook(tables, summaries, meta, options)
}

/// Write an .xlsx workbook to a writer (feature `xlsx`).
#[cfg(feature = "xlsx")]
pub fn write_workbook<W: Write + Send>(tables: &[Table], summaries: &[SummaryRow], meta: Option<&Value>, writer: W) -> Result<()> {
    write_workbook_with_options(tables, summaries, meta, &crate::options::XlsxOptions::default(), writer)
}

/// Write an .xlsx workbook to a writer with explicit options (feature `xlsx`).
#[cfg(feature = "xlsx")]
pub fn write_workbook_with_options<W: Write + Send>(
    tables: &[Table],
    summaries: &[SummaryRow],
    meta: Option<&Value>,
    options: &crate::options::XlsxOptions,
    writer: W,
) -> Result<()> {
    xlsx_impl::write_workbook(tables, summaries, meta, options, writer)
}

/// Build an .xlsx workbook (feature disabled).
#[cfg(not(feature = "xlsx"))]
pub fn build_workbook(_tables: &[Table], _summaries: &[SummaryRow], _meta: Option<&Value>) -> Result<Vec<u8>> {
    Err(Error::FeatureDisabled("XLSX export requires the 'xlsx' feature (rust_xlsxwriter)"))
}

/// Build an .xlsx workbook with explicit options (feature disabled).
#[cfg(not(feature = "xlsx"))]
pub fn build_workbook_with_options(
    _tables: &[Table],
    _summaries: &[SummaryRow],
    _meta: Option<&Value>,
    _options: &crate::options::XlsxOptions,
) -> Result<Vec<u8>> {
    Err(Error::FeatureDisabled("XLSX export requires the 'xlsx' feature (rust_xlsxwriter)"))
}

/// Write an .xlsx workbook (feature disabled).
#[cfg(not(feature = "xlsx"))]
pub fn write_workbook<W: Write + Send>(_tables: &[Table], _summaries: &[SummaryRow], _meta: Option<&Value>, _writer: W) -> Result<()> {
    Err(Error::FeatureDisabled("XLSX export requires the 'xlsx' feature (rust_xlsxwriter)"))
}

/// Write an .xlsx workbook with explicit options (feature disabled).
#[cfg(not(feature = "xlsx"))]
pub fn write_workbook_with_options<W: Write + Send>(
    _tables: &[Table],
    _summaries: &[SummaryRow],
    _meta: Option<&Value>,
    _options: &crate::options::XlsxOptions,
    _writer: W,
) -> Result<()> {
    Err(Error::FeatureDisabled("XLSX export requires the 'xlsx' feature (rust_xlsxwriter)"))
}

#[cfg(any())]
mod xlsx {
    use super::*;
    use rust_xlsxwriter::{Chart, ChartType, Color, Format, FormatAlign, FormatBorder, Workbook, Worksheet};

    fn argb(spec: &str) -> String {
        let hex = spec.trim_start_matches('#');
        let hex = if hex.len() == 3 {
            hex.chars().flat_map(|ch| [ch, ch]).collect::<String>()
        } else {
            hex.to_string()
        };
        if hex.len() == 6 {
            format!("FF{hex}")
        } else {
            hex
        }
    }

    fn number_format(mask: &str, currency_symbol: &str) -> Option<&'static str> {
        match mask {
            "int" => Some("#,##0"),
            "float" => Some("#,##0.00"),
            "percent" => Some("0.00%"),
            "currency" => {
                let _ = currency_symbol;
                None
            }
            "date" => Some("yyyy-mm-dd"),
            _ => None,
        }
    }

    fn currency_symbol(meta: Option<&Value>) -> String {
        let locale = meta.and_then(|meta| meta.get("locale")).and_then(Value::as_str).unwrap_or("pt-BR");
        let code = meta
            .and_then(|meta| meta.get("currency"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| crate::formatting::default_currency(locale).ok())
            .unwrap_or_else(|| "USD".to_string());
        crate::formatting::format_currency(0.0, &code, locale)
            .ok()
            .map(|text| {
                text.chars()
                    .filter(|ch| !ch.is_ascii_digit() && !matches!(ch, ',' | '.' | '-' | '\u{a0}' | ' '))
                    .collect::<String>()
            })
            .filter(|symbol| !symbol.is_empty())
            .unwrap_or_else(|| "$".to_string())
    }

    fn apply_cell_style(cell: &mut rust_xlsxwriter::Cell, raw: &Value, column: &Column, base: &Format) -> Result<()> {
        let style = crate::formatting::cell_style_dict(
            raw,
            &Value::Object(
                [("cell_rules".to_string(), Value::Array(column.rules.clone()))]
                    .into_iter()
                    .collect(),
            ),
        )?;
        let mut format = base.clone();
        if let Some(color) = style.color {
            format = format.set_font_color(Color::RGB(u32::from_str_radix(&argb(&color)[2..], 16).unwrap_or(0)));
        }
        if style.bold {
            format = format.set_bold();
        }
        if style.italic {
            format = format.set_italic();
        }
        if let Some(background) = style.background.or_else(|| crate::formatting::scale_fill(raw, &column.field)) {
            format = format.set_background_color(Color::RGB(u32::from_str_radix(&argb(&background)[2..], 16).unwrap_or(0xFFFFFF)));
        }
        cell.set_format(format);
        Ok(())
    }

    pub fn build_workbook(tables: &[Table], summaries: &[SummaryRow], meta: Option<&Value>) -> Result<Vec<u8>> {
        let mut workbook = Workbook::new();
        let mut used = HashSet::new();
        let title = meta.and_then(|meta| meta.get("title")).and_then(Value::as_str);
        let sub_title = meta.and_then(|meta| meta.get("sub_title")).and_then(Value::as_str);
        let symbol = currency_symbol(meta);
        let locale = meta.and_then(|meta| meta.get("locale")).and_then(Value::as_str).unwrap_or("pt-BR");
        let currency = meta.and_then(|meta| meta.get("currency")).and_then(Value::as_str);

        let header_format = Format::new()
            .set_bold()
            .set_font_color(Color::White)
            .set_background_color(Color::RGB(0x0A2F46));
        let note_format = Format::new().set_italic().set_font_color(Color::RGB(0x6B7280));
        let total_format = Format::new().set_bold().set_border_top(FormatBorder::Thin);
        let title_format = Format::new().set_bold().set_font_size(14);

        if tables.is_empty() && summaries.is_empty() {
            let sheet = workbook.add_worksheet();
            let name = sheet_name(title.unwrap_or("Report"), &mut used);
            sheet.set_name(&name)?;
            sheet.write_string_with_format(0, 0, title.unwrap_or("Report"), &title_format)?;
            return workbook
                .save_to_buffer()
                .map_err(|error| Error::message(format!("XLSX error: {error}")));
        }

        for table in tables {
            let sheet = workbook.add_worksheet();
            sheet.set_name(sheet_name(&table.key, &mut used))?;
            let mut row_index: u32 = 0;
            if let Some(title) = title {
                sheet.write_string_with_format(row_index, 0, title, &title_format)?;
                row_index += 1;
            }
            if let Some(sub_title) = sub_title {
                sheet.write_string(row_index, 0, sub_title)?;
                row_index += 1;
            }
            let header_row = row_index;
            let mut widths: Vec<usize> = vec![0; table.columns.len()];
            for (column_index, column) in table.columns.iter().enumerate() {
                let label = column_label(column);
                sheet.write_string_with_format(row_index, column_index as u16, &label, &header_format)?;
                widths[column_index] = widths[column_index].max(label.chars().count());
            }
            if !table.columns.is_empty() {
                sheet.set_freeze_panes(header_row + 1, 0)?;
                sheet.set_autofilter(header_row, 0, header_row, (table.columns.len() - 1) as u16)?;
                sheet.set_print_title_rows(header_row, header_row)?;
            }
            if table.rows.is_empty() && !table.note.is_empty() {
                row_index += 1;
                sheet.write_string_with_format(row_index, 0, &table.note, &note_format)?;
                if let Some(width) = widths.first_mut() {
                    *width = (*width).max(table.note.chars().count());
                }
            }
            for (position, record) in table.rows.iter().enumerate() {
                row_index += 1;
                let is_total = table.total_rows.contains(&position);
                for (column_index, column) in table.columns.iter().enumerate() {
                    let raw = record.get(&column.key).cloned().unwrap_or(Value::Null);
                    let mapped = crate::formatting::field_text(&raw, Some(&column.field))?;
                    let value = mapped.unwrap_or_else(|| match &raw {
                        Value::Null => String::new(),
                        Value::Date(date) => date.format("%Y-%m-%d").to_string(),
                        Value::DateTime(datetime) => datetime.to_rfc3339(),
                        Value::Int(value) => value.to_string(),
                        Value::UInt(value) => value.to_string(),
                        Value::Float(value) => value.to_string(),
                        Value::Decimal(value) => value.to_string(),
                        Value::Bool(value) => {
                            if *value {
                                "Yes".to_string()
                            } else {
                                "No".to_string()
                            }
                        }
                        Value::String(value) => value.clone(),
                        other => pyops::py_str(other),
                    });
                    let value = guard_formula(&value, &raw);
                    let cell = sheet.write_string(row_index, column_index as u16, &value)?;
                    if is_total {
                        cell.set_format(total_format.clone());
                    }
                    apply_cell_style(cell, &raw, column, &Format::new())?;
                    if let Some(format) = number_format(&column.mask, &symbol) {
                        if let Ok(number) = value.replace(',', ".").parse::<f64>() {
                            let cell = sheet.write_number(row_index, column_index as u16, number)?;
                            cell.set_format(Format::new().set_num_format(format));
                        }
                    } else if column.mask == "currency" {
                        if let Ok(number) = value.replace('.', "").replace(',', ".").parse::<f64>() {
                            let cell = sheet.write_number(row_index, column_index as u16, number)?;
                            cell.set_format(Format::new().set_num_format(format!("\"{symbol}\"#,##0.00")));
                        }
                    }
                    widths[column_index] = widths[column_index].max(value.chars().count());
                }
            }
            for (column_index, width) in widths.iter().enumerate() {
                let width = (*width + 2).clamp(10, 50) as f64;
                sheet.set_column_width(column_index as u16, width)?;
            }
            if let Some(chart) = &table.chart {
                let _ = chart;
            }
            let _: &Worksheet = sheet;
            let _ = locale;
            let _ = currency;
        }

        if !summaries.is_empty() {
            let sheet = workbook.add_worksheet();
            sheet.set_name(sheet_name("Summary", &mut used))?;
            let mut row_index: u32 = 0;
            if let Some(title) = title {
                sheet.write_string_with_format(row_index, 0, title, &title_format)?;
                row_index += 1;
            }
            sheet.write_string_with_format(row_index, 0, localized_label(locale, "item"), &header_format)?;
            sheet.write_string_with_format(row_index, 1, localized_label(locale, "value"), &header_format)?;
            let mut widths = [4usize, 5usize];
            for row in summaries {
                row_index += 1;
                sheet.write_string(row_index, 0, &row.label)?;
                let text = format_value(&row.value, &row.mask, locale, currency, None)?;
                sheet.write_string(row_index, 1, &text)?;
                widths[0] = widths[0].max(row.label.chars().count());
                widths[1] = widths[1].max(text.chars().count());
            }
            sheet.set_column_width(0, widths[0].clamp(4, 60) as f64)?;
            sheet.set_column_width(1, widths[1].clamp(5, 30) as f64)?;
        }

        let mut note_rows: Vec<(String, String, String)> = Vec::new();
        if let Some(source_note) = meta.and_then(|meta| meta.get("source_note")).and_then(Value::as_str) {
            note_rows.push((String::new(), "source".to_string(), source_note.to_string()));
        }
        for table in tables {
            for (ref_, text) in &table.notes {
                note_rows.push((table.key.clone(), ref_.clone(), text.clone()));
            }
        }
        if !note_rows.is_empty() {
            let sheet = workbook.add_worksheet();
            sheet.set_name(sheet_name("Notes", &mut used))?;
            sheet.write_string_with_format(0, 0, localized_label(locale, "table"), &header_format)?;
            sheet.write_string_with_format(0, 1, localized_label(locale, "ref"), &header_format)?;
            sheet.write_string_with_format(0, 2, localized_label(locale, "note"), &header_format)?;
            let mut widths = [5usize, 3usize, 4usize];
            for (index, (table, ref_, text)) in note_rows.iter().enumerate() {
                let row = index as u32 + 1;
                sheet.write_string(row, 0, table)?;
                sheet.write_string(row, 1, ref_)?;
                sheet.write_string(row, 2, text)?;
                widths[0] = widths[0].max(table.chars().count());
                widths[1] = widths[1].max(ref_.chars().count());
                widths[2] = widths[2].max(text.chars().count());
            }
            sheet.set_column_width(0, widths[0].clamp(5, 40) as f64)?;
            sheet.set_column_width(1, widths[1].clamp(3, 12) as f64)?;
            sheet.set_column_width(2, widths[2].clamp(4, 80) as f64)?;
        }

        workbook
            .save_to_buffer()
            .map_err(|error| Error::message(format!("XLSX error: {error}")))
    }

    // Keep ChartType/Chart imports meaningful for the native-chart phase.
    #[allow(dead_code)]
    fn _chart_placeholder() -> Chart {
        Chart::new(ChartType::Bar)
    }
}

#[cfg(feature = "xlsx")]
mod xlsx_impl {
    use super::*;
    use rust_xlsxwriter::{
        Chart, ChartFormat, ChartLine, ChartSolidFill, ChartType, Color, ConditionalFormatDataBar, ConditionalFormatType, Format,
        FormatBorder, Workbook, Worksheet,
    };
    use std::io::Write;

    use crate::formatting::localized_label;

    fn rgb(spec: &str) -> Color {
        let hex = spec.trim_start_matches('#');
        let hex = if hex.len() == 3 {
            hex.chars().flat_map(|ch| [ch, ch]).collect::<String>()
        } else {
            hex.to_string()
        };
        Color::RGB(u32::from_str_radix(&hex, 16).unwrap_or(0))
    }

    fn style_spec<'a>(meta: Option<&'a Value>, location: &str) -> Option<&'a Value> {
        meta.and_then(|meta| meta.get("style"))
            .and_then(|style| style.get(location))
            .filter(|spec| spec.is_object())
    }

    fn styled_format(meta: Option<&Value>, location: &str, bold_default: bool, italic_default: bool, size: Option<f64>) -> Format {
        let spec = style_spec(meta, location);
        let mut format = Format::new();
        if let Some(size) = size {
            format = format.set_font_size(size);
        }
        let bold = spec
            .and_then(|spec| spec.get("bold"))
            .and_then(Value::as_bool)
            .unwrap_or(bold_default);
        let italic = spec
            .and_then(|spec| spec.get("italic"))
            .and_then(Value::as_bool)
            .unwrap_or(italic_default);
        if bold {
            format = format.set_bold();
        }
        if italic {
            format = format.set_italic();
        }
        if let Some(color) = spec.and_then(|spec| spec.get("color")).and_then(Value::as_str) {
            format = format.set_font_color(rgb(color));
        }
        if let Some(background) = spec.and_then(|spec| spec.get("background")).and_then(Value::as_str) {
            format = format.set_background_color(rgb(background));
        }
        format
    }

    fn xlsx_header_format(meta: Option<&Value>) -> Format {
        let brand = meta
            .and_then(|meta| meta.get("theme_tokens"))
            .and_then(|tokens| tokens.get("brand_color"))
            .and_then(Value::as_str)
            .unwrap_or("#0A2F46");
        let spec = style_spec(meta, "header");
        let mut format = Format::new();
        let bold = spec.and_then(|spec| spec.get("bold")).and_then(Value::as_bool).unwrap_or(true);
        let italic = spec.and_then(|spec| spec.get("italic")).and_then(Value::as_bool).unwrap_or(false);
        if bold {
            format = format.set_bold();
        }
        if italic {
            format = format.set_italic();
        }
        let color = spec.and_then(|spec| spec.get("color")).and_then(Value::as_str).unwrap_or("#FFFFFF");
        let background = spec
            .and_then(|spec| spec.get("background"))
            .and_then(Value::as_str)
            .unwrap_or(brand);
        format.set_font_color(rgb(color)).set_background_color(rgb(background))
    }

    fn number_format(mask: &str, symbol: &str) -> Option<String> {
        match mask {
            "int" => Some("#,##0".to_string()),
            "float" => Some("#,##0.00".to_string()),
            "percent" => Some("0.00%".to_string()),
            "currency" => Some(format!("\"{symbol}\"#,##0.00")),
            "date" => Some("yyyy-mm-dd".to_string()),
            _ => None,
        }
    }

    fn currency_symbol(meta: Option<&Value>) -> String {
        let locale = meta.and_then(|meta| meta.get("locale")).and_then(Value::as_str).unwrap_or("pt-BR");
        let code = meta
            .and_then(|meta| meta.get("currency"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let symbol = crate::formatting::xlsx_currency_symbol(code, locale);
        if symbol.is_empty() {
            "$".to_string()
        } else {
            symbol
        }
    }

    fn numeric_value(raw: &Value, mask: &str) -> Option<f64> {
        match mask {
            "int" => pyops::py_int(raw).ok().map(|value| value as f64),
            "float" | "percent" | "currency" => pyops::py_float(raw).ok(),
            _ => match raw {
                Value::Int(value) => Some(*value as f64),
                Value::UInt(value) => Some(*value as f64),
                Value::Float(value) => Some(*value),
                Value::Decimal(value) => value.to_string().parse::<f64>().ok(),
                _ => None,
            },
        }
    }

    enum NativeCell {
        Empty,
        Bool(bool),
        Number(f64),
        DateTime(rust_xlsxwriter::ExcelDateTime),
        Text(String),
    }

    fn boolean_text(raw: &Value) -> String {
        let truthy = match raw {
            Value::String(value) => matches!(value.trim().to_lowercase().as_str(), "true" | "yes" | "y" | "1"),
            other => other.truthy(),
        };
        if truthy { "Yes" } else { "No" }.to_string()
    }

    fn excel_datetime(raw: &Value) -> Option<rust_xlsxwriter::ExcelDateTime> {
        use chrono::{Datelike, Timelike};
        match raw {
            Value::Date(date) => rust_xlsxwriter::ExcelDateTime::from_ymd(date.year() as u16, date.month() as u8, date.day() as u8).ok(),
            Value::DateTime(datetime) => {
                let local = datetime.naive_local();
                rust_xlsxwriter::ExcelDateTime::from_ymd(local.year() as u16, local.month() as u8, local.day() as u8)
                    .ok()?
                    .and_hms(local.hour() as u16, local.minute() as u8, local.second() as f64)
                    .ok()
            }
            _ => None,
        }
    }

    fn native_cell(raw: &Value, column: &Column, meta: Option<&Value>) -> Result<NativeCell> {
        if let Some(mapped) = crate::formatting::field_text(raw, Some(&column.field))? {
            return Ok(NativeCell::Text(mapped));
        }
        match column.mask.as_str() {
            "sparkline" => return Ok(NativeCell::Text(sparkline_text(raw))),
            "bool" => return Ok(NativeCell::Text(boolean_text(raw))),
            _ => {}
        }
        if let Some(datetime) = excel_datetime(raw) {
            return Ok(NativeCell::DateTime(datetime));
        }
        if let Some(number) = numeric_value(raw, &column.mask) {
            return Ok(NativeCell::Number(number));
        }
        Ok(match raw {
            Value::Null => NativeCell::Empty,
            Value::Bool(value) => NativeCell::Bool(*value),
            other => NativeCell::Text(display_text(other, column, meta)?),
        })
    }

    fn base_format(raw: &Value, column: &Column, total: bool, row_style: &IndexMap<String, Value>) -> Format {
        let mut format = Format::new();
        if total {
            format = format.set_bold().set_border_top(FormatBorder::Thin);
        }
        // The row-level style is the base; explicit cell formatting wins over it.
        if let Some(background) = row_style.get("background").and_then(Value::as_str) {
            format = format.set_background_color(rgb(background));
        }
        if let Some(color) = row_style.get("color").and_then(Value::as_str) {
            format = format.set_font_color(rgb(color));
        }
        if row_style.get("bold").is_some_and(Value::truthy) {
            format = format.set_bold();
        }
        if row_style.get("italic").is_some_and(Value::truthy) {
            format = format.set_italic();
        }
        if let Ok(style) = crate::formatting::cell_style_dict(raw, &column.field) {
            if let Some(color) = style.color {
                format = format.set_font_color(rgb(&color));
            }
            if style.bold {
                format = format.set_bold();
            }
            if style.italic {
                format = format.set_italic();
            }
            if let Some(background) = style.background.or_else(|| crate::formatting::scale_fill(raw, &column.field)) {
                format = format.set_background_color(rgb(&background));
            }
        }
        format
    }

    fn display_text(raw: &Value, column: &Column, meta: Option<&Value>) -> Result<String> {
        if let Some(mapped) = crate::formatting::field_text(raw, Some(&column.field))? {
            return Ok(mapped);
        }
        let locale = meta.and_then(|meta| meta.get("locale")).and_then(Value::as_str).unwrap_or("pt-BR");
        let currency = meta.and_then(|meta| meta.get("currency")).and_then(Value::as_str);
        if column.mask == "sparkline" {
            return Ok(sparkline_text(raw));
        }
        crate::formatting::format_value(raw, &column.mask, locale, currency, Some(&column.field))
    }

    fn sheet_ref(name: &str) -> String {
        let plain = !name.is_empty()
            && !name.chars().next().is_some_and(|ch| ch.is_ascii_digit())
            && name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '.');
        if plain {
            name.to_string()
        } else {
            format!("'{}'", name.replace('\'', "''"))
        }
    }

    /// Apply each field's `validation` spec to its data cells.
    fn add_validations(sheet: &mut Worksheet, header_row: u32, table: &Table) -> Result<()> {
        if table.rows.is_empty() {
            return Ok(());
        }
        for (column_index, column) in table.columns.iter().enumerate() {
            let Some(spec) = column.field.get("validation") else {
                continue;
            };
            if spec.is_null() {
                continue;
            }
            let validation = if spec.get("type").and_then(Value::as_str) == Some("list") {
                let values: Vec<&str> = spec
                    .get("values")
                    .and_then(Value::as_array)
                    .map(|values| values.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                rust_xlsxwriter::DataValidation::new().allow_list_strings(&values)?
            } else {
                let low = spec.get("min").and_then(|value| pyops::py_float(value).ok());
                let high = spec.get("max").and_then(|value| pyops::py_float(value).ok());
                let rule = match (low, high) {
                    (Some(low), Some(high)) => rust_xlsxwriter::DataValidationRule::Between(low, high),
                    (Some(low), None) => rust_xlsxwriter::DataValidationRule::GreaterThanOrEqualTo(low),
                    (None, Some(high)) => rust_xlsxwriter::DataValidationRule::LessThanOrEqualTo(high),
                    (None, None) => continue,
                };
                rust_xlsxwriter::DataValidation::new().allow_decimal_number(rule)
            };
            sheet.add_data_validation(
                header_row + 1,
                column_index as u16,
                header_row + table.rows.len() as u32,
                column_index as u16,
                &validation,
            )?;
        }
        Ok(())
    }

    fn add_data_bars(sheet: &mut Worksheet, header_row: u32, table: &Table) -> Result<()> {
        if table.rows.is_empty() {
            return Ok(());
        }
        for (column_index, column) in table.columns.iter().enumerate() {
            let Some(field) = column.field.as_object() else {
                continue;
            };
            if field.get("data_bar") != Some(&Value::Bool(true)) {
                continue;
            }
            let numbers: Vec<f64> = table
                .rows
                .iter()
                .filter_map(|record| record.get(&column.key))
                .filter(|value| !matches!(value, Value::Bool(_)))
                .filter_map(|value| pyops::py_float(value).ok())
                .collect();
            if numbers.len() < 2 {
                continue;
            }
            let min = numbers.iter().copied().fold(f64::INFINITY, f64::min);
            let max = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            if min >= max {
                continue;
            }
            let format = ConditionalFormatDataBar::new()
                .set_minimum(ConditionalFormatType::Number, min)
                .set_maximum(ConditionalFormatType::Number, max)
                .set_fill_color(Color::RGB(0x0A2F46));
            sheet.add_conditional_format(
                header_row + 1,
                column_index as u16,
                header_row + table.rows.len() as u32,
                column_index as u16,
                &format,
            )?;
        }
        Ok(())
    }

    fn add_native_chart(sheet: &mut Worksheet, header_row: u32, table: &Table) -> Result<()> {
        let Some(spec) = table.chart.as_ref().and_then(Value::as_object) else {
            return Ok(());
        };
        if table.rows.is_empty() || table.columns.len() < 2 {
            return Ok(());
        }
        let kind = spec.get("kind").and_then(Value::as_str).unwrap_or("bar");
        let horizontal = spec.get("orientation").and_then(Value::as_str) == Some("horizontal");
        let chart_type = match kind {
            "line" => ChartType::Line,
            "area" => ChartType::Area,
            "scatter" => ChartType::Scatter,
            "radar" => ChartType::Radar,
            "pie" => ChartType::Pie,
            "donut" | "doughnut" => ChartType::Doughnut,
            "stacked" if horizontal => ChartType::BarStacked,
            "stacked" => ChartType::ColumnStacked,
            _ if horizontal => ChartType::Bar,
            _ => ChartType::Column,
        };
        let mut chart = Chart::new(chart_type);
        let last_row = header_row + table.rows.len() as u32;
        let sheet_name = sheet.name().to_string();
        let series_label = column_label(&table.columns[1]);
        let series_format = spec
            .get("color")
            .and_then(Value::as_str)
            .filter(|color| matches!(color.trim_start_matches('#').len(), 3 | 6))
            .and_then(|color| {
                let color = rgb(color);
                let mut format = ChartFormat::new();
                match kind {
                    "line" | "scatter" | "radar" => {
                        let mut line = ChartLine::new();
                        line.set_color(color).set_width(2.25);
                        format.set_line(&line);
                    }
                    "bar" | "column" | "stacked" | "area" => {
                        let mut fill = ChartSolidFill::new();
                        fill.set_color(color);
                        format.set_solid_fill(&fill);
                    }
                    _ => return None,
                }
                Some(format)
            });
        let series = chart.add_series();
        series
            .set_name(series_label.as_str())
            .set_values((sheet_name.as_str(), header_row + 1, 1, last_row, 1))
            .set_categories((sheet_name.as_str(), header_row + 1, 0, last_row, 0));
        if let Some(mut format) = series_format {
            series.set_format(&mut format);
        }
        let title = spec.get("title").and_then(Value::as_str).unwrap_or(&table.key);
        chart.title().set_name(title);
        if let Some(x_title) = spec.get("x_title").and_then(Value::as_str).filter(|title| !title.is_empty()) {
            chart.x_axis().set_name(x_title);
        }
        if let Some(y_title) = spec.get("y_title").and_then(Value::as_str).filter(|title| !title.is_empty()) {
            chart.y_axis().set_name(y_title);
        }
        let width = spec
            .get("width")
            .and_then(|value| pyops::py_int(value).ok())
            .and_then(|value| u32::try_from(value).ok())
            .filter(|value| *value > 0)
            .unwrap_or(600);
        let height = spec
            .get("height")
            .and_then(|value| pyops::py_int(value).ok())
            .and_then(|value| u32::try_from(value).ok())
            .filter(|value| *value > 0)
            .unwrap_or(300);
        let style = spec
            .get("style")
            .and_then(|value| pyops::py_int(value).ok())
            .filter(|value| (1..=48).contains(value))
            .unwrap_or(10) as u8;
        chart.set_style(style).set_width(width).set_height(height);
        if spec.get("legend").and_then(Value::as_bool) == Some(false) {
            chart.legend().set_hidden();
        }
        sheet.insert_chart(header_row, 3, &chart)?;
        Ok(())
    }

    pub fn build_workbook(
        tables: &[Table],
        summaries: &[SummaryRow],
        meta: Option<&Value>,
        options: &crate::options::XlsxOptions,
    ) -> Result<Vec<u8>> {
        let mut workbook = Workbook::new();
        if options.reproducible {
            let epoch = rust_xlsxwriter::ExcelDateTime::from_ymd(1970, 1, 1)?;
            workbook.set_properties(&rust_xlsxwriter::DocProperties::new().set_creation_datetime(&epoch));
        }
        let mut used = HashSet::new();
        let mut table_names = HashSet::new();
        let title = meta.and_then(|meta| meta.get("title")).and_then(Value::as_str);
        let sub_title = meta.and_then(|meta| meta.get("sub_title")).and_then(Value::as_str);
        let symbol = currency_symbol(meta);
        let locale = meta.and_then(|meta| meta.get("locale")).and_then(Value::as_str).unwrap_or("");

        let header_format = xlsx_header_format(meta);
        let note_format = Format::new().set_italic().set_font_color(Color::RGB(0x6B7280));
        let title_format = styled_format(meta, "title", true, false, Some(14.0));
        let subtitle_format = styled_format(meta, "subtitle", false, false, None);
        let summary_format = styled_format(meta, "summary", false, false, None);

        if tables.is_empty() && summaries.is_empty() {
            let sheet = workbook.add_worksheet();
            sheet.set_name(sheet_name(title.unwrap_or("Report"), &mut used))?;
            sheet.write_string_with_format(0, 0, title.unwrap_or("Report"), &title_format)?;
            return workbook
                .save_to_buffer()
                .map_err(|error| Error::message(format!("XLSX error: {error}")));
        }

        for table in tables {
            let sheet = workbook.add_worksheet();
            let sheet_title = sheet_name(&table.key, &mut used);
            sheet.set_name(&sheet_title)?;
            let mut row_index: u32 = 0;
            let merge_title = options.merge_title && table.columns.len() > 1;
            let last_column = table.columns.len().saturating_sub(1) as u16;
            if let Some(title) = title {
                if merge_title {
                    sheet.merge_range(row_index, 0, row_index, last_column, title, &title_format)?;
                } else {
                    sheet.write_string_with_format(row_index, 0, title, &title_format)?;
                }
                row_index += 1;
            }
            if let Some(sub_title) = sub_title {
                if merge_title {
                    sheet.merge_range(row_index, 0, row_index, last_column, sub_title, &subtitle_format)?;
                } else {
                    sheet.write_string_with_format(row_index, 0, sub_title, &subtitle_format)?;
                }
                row_index += 1;
            }
            let header_row = row_index;
            let headers = unique_headers(&table.columns.iter().map(column_label).collect::<Vec<_>>());
            let mut widths: Vec<usize> = vec![0; table.columns.len()];
            for (column_index, header) in headers.iter().enumerate() {
                sheet.write_string_with_format(row_index, column_index as u16, header, &header_format)?;
                widths[column_index] = widths[column_index].max(header.chars().count());
            }
            let use_table = options.excel_table && !table.rows.is_empty() && !table.columns.is_empty();
            if !table.columns.is_empty() {
                sheet.set_freeze_panes(header_row + 1, 0)?;
                if !use_table {
                    sheet.autofilter(header_row, 0, header_row, (table.columns.len() - 1) as u16)?;
                }
                sheet.set_repeat_rows(header_row, header_row)?;
            }
            if table.rows.is_empty() && !table.note.is_empty() {
                row_index += 1;
                sheet.write_string_with_format(row_index, 0, &table.note, &note_format)?;
                if let Some(width) = widths.first_mut() {
                    *width = (*width).max(table.note.chars().count());
                }
            }
            let mut spark_bases: Vec<Option<u16>> = vec![None; table.columns.len()];
            {
                let mut next = table.columns.len() as u16;
                for (index, column) in table.columns.iter().enumerate() {
                    let native = options.native_sparklines || column.field.get("spark_native").is_some_and(Value::truthy);
                    if column.mask != "sparkline" || !native {
                        continue;
                    }
                    let max_len = table
                        .rows
                        .iter()
                        .filter_map(|record| record.get(&column.key))
                        .filter_map(Value::as_array)
                        .map(Vec::len)
                        .max()
                        .unwrap_or(0);
                    if max_len == 0 {
                        continue;
                    }
                    spark_bases[index] = Some(next);
                    for offset in 0..max_len as u16 {
                        sheet.set_column_hidden(next + offset)?;
                    }
                    next += max_len as u16;
                }
            }
            for (position, record) in table.rows.iter().enumerate() {
                let row_style = if table.row_rules.is_empty() {
                    IndexMap::new()
                } else {
                    crate::formatting::match_row_rule(&Value::Object(record.clone()), &table.row_rules)
                };
                row_index += 1;
                let is_total = table.total_rows.contains(&position);
                for (column_index, column) in table.columns.iter().enumerate() {
                    if let Some(base) = spark_bases[column_index] {
                        let raw = record.get(&column.key).cloned().unwrap_or(Value::Null);
                        if let Some(values) = raw.as_array() {
                            for (offset, value) in values.iter().enumerate() {
                                if let Ok(number) = pyops::py_float(value) {
                                    sheet.write_number(row_index, base + offset as u16, number)?;
                                }
                            }
                            if !values.is_empty() {
                                let last = base + (values.len() - 1) as u16;
                                let range = format!(
                                    "{}!{}{row_index}:{}{row_index}",
                                    sheet_ref(&sheet_title),
                                    rust_xlsxwriter::utility::column_number_to_name(base),
                                    rust_xlsxwriter::utility::column_number_to_name(last)
                                );
                                let color = rgb(column.field.get("spark_color").and_then(Value::as_str).unwrap_or("#0A2F46"));
                                let sparkline = rust_xlsxwriter::Sparkline::new()
                                    .set_range(range.as_str())
                                    .set_type(rust_xlsxwriter::SparklineType::Line)
                                    .set_sparkline_color(color);
                                sheet.add_sparkline(row_index, column_index as u16, &sparkline)?;
                            }
                        }
                        continue;
                    }
                    let raw = record.get(&column.key).cloned().unwrap_or(Value::Null);
                    let format = base_format(&raw, column, is_total, &row_style);
                    let format = match number_format(&column.mask, &symbol) {
                        Some(number_format) => format.set_num_format(number_format),
                        None => format,
                    };
                    let cell = native_cell(&raw, column, meta)?;
                    let width_text = match &cell {
                        NativeCell::Number(number) => number.to_string(),
                        NativeCell::DateTime(_) => pyops::py_str(&raw),
                        NativeCell::Bool(value) => value.to_string(),
                        NativeCell::Text(text) => text.clone(),
                        NativeCell::Empty => String::new(),
                    };
                    widths[column_index] = widths[column_index].max(width_text.chars().count());
                    if is_total && options.totals_formula {
                        if let Some(formula) = subtotal_formula(column, column_index, header_row, position) {
                            sheet.write_formula_with_format(row_index, column_index as u16, formula.as_str(), &format)?;
                            continue;
                        }
                    }
                    match cell {
                        NativeCell::Number(number) => {
                            sheet.write_number_with_format(row_index, column_index as u16, number, &format)?;
                        }
                        NativeCell::DateTime(datetime) => {
                            sheet.write_datetime_with_format(row_index, column_index as u16, &datetime, &format)?;
                        }
                        NativeCell::Bool(value) => {
                            sheet.write_boolean_with_format(row_index, column_index as u16, value, &format)?;
                        }
                        NativeCell::Text(text) => {
                            let text = guard_formula(&text, &raw);
                            sheet.write_string_with_format(row_index, column_index as u16, &text, &format)?;
                        }
                        NativeCell::Empty => {
                            sheet.write_blank(row_index, column_index as u16, &format)?;
                        }
                    }
                }
            }
            for (column_index, width) in widths.iter().enumerate() {
                let width = match table.columns.get(column_index) {
                    Some(column) => explicit_width(column, (*width + 2).clamp(10, 50) as f64),
                    None => (*width + 2).clamp(10, 50) as f64,
                };
                sheet.set_column_width(column_index as u16, width)?;
            }
            add_data_bars(sheet, header_row, table)?;
            add_validations(sheet, header_row, table)?;
            add_native_chart(sheet, header_row, table)?;
            if use_table {
                let columns: Vec<rust_xlsxwriter::TableColumn> = headers
                    .iter()
                    .map(|header| {
                        rust_xlsxwriter::TableColumn::new()
                            .set_header(header.clone())
                            .set_header_format(header_format.clone())
                    })
                    .collect();
                let name = table_name(&table.key, &mut table_names);
                let xlsx_table = rust_xlsxwriter::Table::new().set_name(name).set_columns(&columns);
                sheet.add_table(
                    header_row,
                    0,
                    header_row + table.rows.len() as u32,
                    (table.columns.len() - 1) as u16,
                    &xlsx_table,
                )?;
            }
        }

        if !summaries.is_empty() {
            let sheet = workbook.add_worksheet();
            sheet.set_name(sheet_name("Summary", &mut used))?;
            let mut row_index: u32 = 0;
            if let Some(title) = title {
                sheet.write_string_with_format(row_index, 0, title, &title_format)?;
                row_index += 1;
            }
            sheet.write_string_with_format(row_index, 0, localized_label(locale, "item"), &header_format)?;
            sheet.write_string_with_format(row_index, 1, localized_label(locale, "value"), &header_format)?;
            let mut widths = [4usize, 5usize];
            for row in summaries {
                row_index += 1;
                sheet.write_string_with_format(row_index, 0, &row.label, &summary_format)?;
                if let Some(number) = numeric_value(&row.value, &row.mask) {
                    let mut format = summary_format.clone();
                    if let Some(mask_format) = number_format(&row.mask, &symbol) {
                        format = format.set_num_format(mask_format);
                    }
                    sheet.write_number_with_format(row_index, 1, number, &format)?;
                } else {
                    let text = display_text(
                        &row.value,
                        &Column {
                            key: String::new(),
                            label: String::new(),
                            mask: row.mask.clone(),
                            rules: Vec::new(),
                            field: Value::Null,
                        },
                        meta,
                    )?;
                    sheet.write_string_with_format(row_index, 1, &text, &summary_format)?;
                }
                widths[0] = widths[0].max(row.label.chars().count());
                widths[1] = widths[1].max(16);
            }
            sheet.set_column_width(0, widths[0].clamp(4, 60) as f64)?;
            sheet.set_column_width(1, widths[1].clamp(5, 30) as f64)?;
        }

        let mut note_rows: Vec<(String, String, String)> = Vec::new();
        if let Some(source_note) = meta.and_then(|meta| meta.get("source_note")).and_then(Value::as_str) {
            note_rows.push((String::new(), "source".to_string(), source_note.to_string()));
        }
        for table in tables {
            for (ref_, text) in &table.notes {
                note_rows.push((table.key.clone(), ref_.clone(), text.clone()));
            }
        }
        if !note_rows.is_empty() {
            let sheet = workbook.add_worksheet();
            sheet.set_name(sheet_name("Notes", &mut used))?;
            sheet.write_string_with_format(0, 0, localized_label(locale, "table"), &header_format)?;
            sheet.write_string_with_format(0, 1, localized_label(locale, "ref"), &header_format)?;
            sheet.write_string_with_format(0, 2, localized_label(locale, "note"), &header_format)?;
            let mut widths = [5usize, 3usize, 4usize];
            for (index, (table, ref_, text)) in note_rows.iter().enumerate() {
                let row = index as u32 + 1;
                sheet.write_string(row, 0, table)?;
                sheet.write_string(row, 1, ref_)?;
                sheet.write_string(row, 2, text)?;
                widths[0] = widths[0].max(table.chars().count());
                widths[1] = widths[1].max(ref_.chars().count());
                widths[2] = widths[2].max(text.chars().count());
            }
            sheet.set_column_width(0, widths[0].clamp(5, 40) as f64)?;
            sheet.set_column_width(1, widths[1].clamp(3, 12) as f64)?;
            sheet.set_column_width(2, widths[2].clamp(4, 80) as f64)?;
        }

        workbook
            .save_to_buffer()
            .map_err(|error| Error::message(format!("XLSX error: {error}")))
    }

    pub fn write_workbook<W: Write + Send>(
        tables: &[Table],
        summaries: &[SummaryRow],
        meta: Option<&Value>,
        options: &crate::options::XlsxOptions,
        mut writer: W,
    ) -> Result<()> {
        let bytes = build_workbook(tables, summaries, meta, options)?;
        writer
            .write_all(&bytes)
            .map_err(|error| Error::message(format!("XLSX write error: {error}")))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn native_cells_cover_bool_and_dates() {
            assert_eq!(rgb("#abc"), Color::RGB(0xAABBCC));
            assert_eq!(boolean_text(&Value::String("YES".into())), "Yes");
            assert_eq!(boolean_text(&Value::String("no".into())), "No");
            assert_eq!(numeric_value(&Value::Decimal(rust_decimal::Decimal::new(15, 1)), "str"), Some(1.5));
            let column = Column {
                key: "v".to_string(),
                label: "V".to_string(),
                mask: "str".to_string(),
                rules: Vec::new(),
                field: Value::Null,
            };
            assert!(matches!(
                native_cell(&Value::Bool(true), &column, None).unwrap(),
                NativeCell::Bool(true)
            ));
            assert!(matches!(
                native_cell(&Value::UInt(3), &column, None).unwrap(),
                NativeCell::Number(3.0)
            ));
            let date_column = Column {
                mask: "date".to_string(),
                ..column.clone()
            };
            let date = chrono::NaiveDate::from_ymd_opt(2024, 1, 2).unwrap();
            assert!(matches!(
                native_cell(&Value::Date(date), &date_column, None).unwrap(),
                NativeCell::DateTime(_)
            ));
            let datetime = chrono::DateTime::parse_from_rfc3339("2024-01-02T03:04:05+00:00").unwrap();
            assert!(matches!(
                native_cell(&Value::DateTime(datetime), &date_column, None).unwrap(),
                NativeCell::DateTime(_)
            ));

            let bool_column = Column {
                mask: "bool".to_string(),
                ..column.clone()
            };
            assert!(matches!(
                native_cell(&Value::Bool(true), &bool_column, None).unwrap(),
                NativeCell::Text(text) if text == "Yes"
            ));
            let text_column = Column {
                mask: "str".to_string(),
                ..column
            };
            assert!(matches!(
                native_cell(&Value::String("x".into()), &text_column, None).unwrap(),
                NativeCell::Text(text) if text == "x"
            ));
        }
    }
}

#[cfg(feature = "xlsx")]
fn unique_headers(labels: &[String]) -> Vec<String> {
    let mut seen: IndexMap<String, usize> = IndexMap::new();
    let mut headers = Vec::with_capacity(labels.len());
    for label in labels {
        let trimmed = label.trim();
        let base = if trimmed.is_empty() { "Column" } else { trimmed };
        let count = seen.entry(base.to_string()).or_insert(0);
        *count += 1;
        headers.push(if *count == 1 {
            base.to_string()
        } else {
            format!("{base} ({count})")
        });
    }
    headers
}

#[cfg(feature = "xlsx")]
fn table_name(base: &str, used: &mut HashSet<String>) -> String {
    let cleaned: String = base
        .chars()
        .map(|ch| if ch.is_alphanumeric() || matches!(ch, '.' | '_') { ch } else { '_' })
        .collect();
    let cleaned = cleaned.trim_matches('_');
    let mut clean = if cleaned.is_empty() {
        "Table".to_string()
    } else {
        cleaned.to_string()
    };
    if !clean.chars().next().is_some_and(|ch| ch.is_alphabetic() || ch == '_') {
        clean = format!("T_{clean}");
    }
    let clean: String = clean.chars().take(200).collect();
    let mut name = clean.clone();
    let mut index = 2usize;
    while used.contains(&name.to_lowercase()) {
        let prefix: String = clean.chars().take(195).collect();
        name = format!("{prefix}_{index}");
        index += 1;
    }
    used.insert(name.to_lowercase());
    name
}

#[cfg(feature = "xlsx")]
fn subtotal_formula(column: &Column, column_index: usize, header_row: u32, total_pos: usize) -> Option<String> {
    let aggregate = column.field.get("aggregate").and_then(Value::as_str)?;
    let code = match aggregate {
        "sum" => 109,
        "avg" => 101,
        "count" => 103,
        "min" => 105,
        "max" => 104,
        _ => return None,
    };
    if total_pos < 1 {
        return None;
    }
    let letter = rust_xlsxwriter::utility::column_number_to_name(column_index as u16);
    let first = header_row + 2;
    let last = header_row + 1 + total_pos as u32;
    if last < first {
        return None;
    }
    Some(format!("=SUBTOTAL({code},{letter}{first}:{letter}{last})"))
}

#[cfg(feature = "xlsx")]
/// Excel column width from the field width: `ch` exact, `%` scales the computed width.
fn explicit_width(column: &Column, computed: f64) -> f64 {
    let Some(width) = column.field.get("width").and_then(Value::as_str) else {
        return computed;
    };
    if let Some(number) = width.strip_suffix("ch") {
        return number.parse().unwrap_or(computed);
    }
    if let Some(number) = width.strip_suffix('%') {
        return computed * number.parse::<f64>().unwrap_or(100.0) / 100.0;
    }
    computed
}

#[cfg(test)]
mod tests {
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
}
