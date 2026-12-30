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

use crate::tabular::{cell_text, column_label, guard_formula, needs_formula_guard, sheet_name};
pub use crate::tabular::{collect_tables, Column, SummaryRow, Table};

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
mod tests;
