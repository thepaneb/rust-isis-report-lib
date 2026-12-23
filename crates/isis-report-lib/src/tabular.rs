//! Tabular projection of report dataset/layout.

use std::collections::HashSet;

use indexmap::IndexMap;

use crate::error::Result;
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

pub(crate) fn column_from_field(field: &Value) -> Column {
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

pub(crate) fn merge_columns(context: &[Column], table_fields: &[Value]) -> Vec<Column> {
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

pub(crate) fn notes_from_field_dicts(fields: &[Value]) -> Vec<(String, String)> {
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

pub(crate) fn notes_from_columns(columns: &[Column]) -> Vec<(String, String)> {
    notes_from_field_dicts(&columns.iter().map(|column| column.field.clone()).collect::<Vec<_>>())
}

pub(crate) fn section_notes(section: &Value) -> Vec<(String, String)> {
    section
        .get("source")
        .and_then(Value::as_str)
        .filter(|source| !source.is_empty())
        .map(|source| vec![("source".to_string(), source.to_string())])
        .unwrap_or_default()
}

pub(crate) fn attach_notes(table: &mut Table, notes: Vec<(String, String)>) {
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

pub(crate) fn column_label(column: &Column) -> String {
    match column_mark(column) {
        Some(mark) => format!("{} [{}]", column.label, mark),
        None => column.label.clone(),
    }
}

#[cfg(feature = "xlsx")]
pub(crate) fn sheet_name(base: &str, used: &mut HashSet<String>) -> String {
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

pub(crate) fn crosstab_table(crosstab: &Value, meta: Option<&Value>) -> Table {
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

pub(crate) fn collect_inner(dataset: &Value, layout: &Value, meta: Option<&Value>, default_name: &str) -> (Vec<Table>, Vec<SummaryRow>) {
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

pub(crate) fn needs_formula_guard(value: &str, raw: &Value) -> bool {
    let numeric = matches!(
        raw,
        Value::Int(_) | Value::UInt(_) | Value::Float(_) | Value::Decimal(_) | Value::Bool(_)
    );
    !numeric && value.starts_with(['=', '+', '-', '@', '\t', '\r'])
}

pub(crate) fn guard_formula(value: &str, raw: &Value) -> String {
    if needs_formula_guard(value, raw) {
        format!("'{value}")
    } else {
        value.to_string()
    }
}

pub(crate) fn cell_text(row: &IndexMap<String, Value>, column: &Column, meta: Option<&Value>) -> Result<String> {
    let value = row.get(&column.key).unwrap_or(&Value::Null);
    if column.mask == "sparkline" {
        return Ok(sparkline_text(value));
    }
    let locale = meta.and_then(|meta| meta.get("locale")).and_then(Value::as_str).unwrap_or("pt-BR");
    let currency = meta.and_then(|meta| meta.get("currency")).and_then(Value::as_str);
    format_value(value, &column.mask, locale, currency, Some(&column.field))
}
