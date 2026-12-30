//! Payload builders from external data sources.
//!
//! CSV/JSON/JSONL are always available. Reader-based variants accept any
//! `Read`/`BufRead` source and can enforce row/byte limits while consuming the
//! input. Arrow, Polars, DuckDB and SQLite are feature-gated; `from_rows` is
//! the driver-agnostic adapter equivalent to the Python DB-API builder.

use std::cell::Cell;
use std::io::{BufRead, Read};
use std::path::Path;
use std::rc::Rc;

use indexmap::IndexMap;
use serde_json::json;

use crate::error::{Error, Result};
use crate::payload::{check_quotas, type_name, Limits};
use crate::toon::{convert_value, parse_toon};
use crate::value::Value;

/// Options shared by reader-based input adapters.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ReadOptions {
    /// Abort early when the input exceeds these caps.
    pub limits: Option<Limits>,
    /// CSV field delimiter (ignored by JSON/JSONL/TOON).
    pub delimiter: char,
}

impl Default for ReadOptions {
    fn default() -> Self {
        Self {
            limits: None,
            delimiter: ',',
        }
    }
}

impl ReadOptions {
    /// Create options with no limits and a comma delimiter.
    pub fn new() -> Self {
        Self::default()
    }

    /// Enforce input limits while reading.
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = Some(limits);
        self
    }

    /// Set the CSV delimiter.
    pub fn with_delimiter(mut self, delimiter: char) -> Self {
        self.delimiter = delimiter;
        self
    }
}

/// Sheet selector for [`from_excel_with_options`] / [`from_excel_reader_with_options`].
#[cfg(feature = "excel")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExcelSheet {
    /// Select the sheet by zero-based index.
    Index(usize),
    /// Select the sheet by name.
    Name(String),
}

/// Options for the Excel workbook readers.
#[cfg(feature = "excel")]
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ExcelOptions {
    /// Sheet to read; `None` selects the first sheet.
    pub sheet: Option<ExcelSheet>,
    /// 1-based row containing the column names.
    pub header_row: usize,
    /// Maximum number of data rows to read.
    pub limit: Option<usize>,
}

#[cfg(feature = "excel")]
impl Default for ExcelOptions {
    fn default() -> Self {
        Self {
            sheet: None,
            header_row: 1,
            limit: None,
        }
    }
}

#[cfg(feature = "excel")]
impl ExcelOptions {
    /// Create options with the first sheet, header row 1 and no limit.
    pub fn new() -> Self {
        Self::default()
    }

    /// Select a sheet by name.
    pub fn with_sheet_name(mut self, name: impl Into<String>) -> Self {
        self.sheet = Some(ExcelSheet::Name(name.into()));
        self
    }

    /// Select a sheet by zero-based index.
    pub fn with_sheet_index(mut self, index: usize) -> Self {
        self.sheet = Some(ExcelSheet::Index(index));
        self
    }

    /// Set the 1-based header row (default 1).
    pub fn with_header_row(mut self, header_row: usize) -> Self {
        self.header_row = header_row;
        self
    }

    /// Cap the number of data rows read.
    pub fn with_limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }
}

/// Options for the XML reader adapters.
#[cfg(feature = "xml")]
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct XmlOptions {
    /// Only direct children with this tag become records.
    pub record_tag: Option<String>,
    /// Lightly coerce text values to int/float/bool (default `true`).
    pub coerce: bool,
}

#[cfg(feature = "xml")]
impl Default for XmlOptions {
    fn default() -> Self {
        Self {
            record_tag: None,
            coerce: true,
        }
    }
}

#[cfg(feature = "xml")]
impl XmlOptions {
    /// Create options with every direct child as a record and coercion on.
    pub fn new() -> Self {
        Self::default()
    }

    /// Only use direct children with this tag as records.
    pub fn with_record_tag(mut self, tag: impl Into<String>) -> Self {
        self.record_tag = Some(tag.into());
        self
    }

    /// Enable or disable light type coercion.
    pub fn with_coerce(mut self, coerce: bool) -> Self {
        self.coerce = coerce;
        self
    }
}

fn check_read_rows(count: usize, limits: Option<Limits>) -> Result<()> {
    if let Some(max_rows) = limits.and_then(|limits| limits.max_rows) {
        if count > max_rows {
            return Err(Error::option_field(
                "json",
                format!("Input has {count} data records, exceeding the max_rows limit ({max_rows})"),
            ));
        }
    }
    Ok(())
}

fn check_read_bytes(count: usize, limits: Option<Limits>) -> Result<()> {
    if let Some(max_bytes) = limits.and_then(|limits| limits.max_bytes) {
        if count > max_bytes {
            return Err(Error::option_field(
                "jsonl",
                format!("Input is {count} bytes, exceeding the max_bytes limit ({max_bytes})"),
            ));
        }
    }
    Ok(())
}

fn finish_payload(payload: Value, limits: Option<Limits>) -> Result<Value> {
    if let Some(limits) = limits {
        check_quotas(&payload, limits)?;
    }
    Ok(payload)
}

struct CountingReader<R> {
    inner: R,
    bytes: Rc<Cell<usize>>,
}

impl<R> CountingReader<R> {
    fn new(inner: R) -> (Self, Rc<Cell<usize>>) {
        let bytes = Rc::new(Cell::new(0));
        (
            Self {
                inner,
                bytes: Rc::clone(&bytes),
            },
            bytes,
        )
    }
}

impl<R: Read> Read for CountingReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.bytes.set(self.bytes.get() + read);
        Ok(read)
    }
}

fn read_all<R: Read>(mut reader: R, limits: Option<Limits>) -> Result<String> {
    let max_bytes = limits.and_then(|limits| limits.max_bytes);
    let mut buffer = Vec::new();
    if let Some(max_bytes) = max_bytes {
        reader
            .by_ref()
            .take((max_bytes as u64).saturating_add(1))
            .read_to_end(&mut buffer)
            .map_err(|error| Error::option_field("input", format!("Cannot read input: {error}")))?;
        if buffer.len() > max_bytes {
            return Err(Error::option_field(
                "max_bytes",
                format!("Input exceeds the max_bytes limit ({max_bytes})"),
            ));
        }
    } else {
        reader
            .read_to_end(&mut buffer)
            .map_err(|error| Error::option_field("input", format!("Cannot read input: {error}")))?;
    }
    String::from_utf8(buffer).map_err(|error| Error::option_field("input", format!("Input is not valid UTF-8: {error}")))
}

fn with_meta_layout(mut payload: IndexMap<String, Value>, meta: Option<&Value>, layout: Option<&Value>) -> Value {
    if let Some(meta) = meta {
        payload.insert("meta".to_string(), meta.clone());
    }
    if let Some(layout) = layout {
        payload.insert("layout".to_string(), layout.clone());
    }
    Value::Object(payload)
}

fn payload_from_records(records: Vec<Value>, meta: Option<&Value>, layout: Option<&Value>) -> Value {
    let mut payload = IndexMap::new();
    payload.insert("data".to_string(), Value::Array(records));
    with_meta_layout(payload, meta, layout)
}

/// Build a payload from ordered columns and rows.
///
/// ```
/// use isis_report_lib::{from_rows, Value};
///
/// let payload = from_rows(
///     &["name".to_string(), "total".to_string()],
///     &[vec![Value::from("Pen"), Value::from(12.5)]],
///     None,
///     None,
/// )?;
/// assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(1));
/// # Ok::<(), isis_report_lib::Error>(())
/// ```
pub fn from_rows(columns: &[String], rows: &[Vec<Value>], meta: Option<&Value>, layout: Option<&Value>) -> Result<Value> {
    let mut records = Vec::with_capacity(rows.len());
    for row in rows {
        if row.len() != columns.len() {
            return Err(Error::option_field("rows", "DB-API row width does not match the result columns"));
        }
        let mut record = IndexMap::new();
        for (column, value) in columns.iter().zip(row) {
            record.insert(column.clone(), clean_value(value.clone()));
        }
        records.push(Value::Object(record));
    }
    Ok(payload_from_records(records, meta, layout))
}

fn clean_value(value: Value) -> Value {
    match value {
        Value::Float(value) if value.is_nan() => Value::Null,
        other => other,
    }
}

fn csv_records<R: Read>(reader: R, delimiter: u8, limits: Option<Limits>) -> Result<Vec<Value>> {
    let (reader, bytes) = CountingReader::new(reader);
    let mut reader = csv::ReaderBuilder::new().delimiter(delimiter).flexible(true).from_reader(reader);
    let headers: Vec<String> = reader
        .headers()
        .map_err(|error| Error::option_field("csv.header", format!("Invalid CSV header: {error}")))?
        .iter()
        .map(str::to_string)
        .collect();
    check_read_bytes(bytes.get(), limits)?;
    let mut records = Vec::new();
    for record in reader.records() {
        check_read_bytes(bytes.get(), limits)?;
        let record = record.map_err(|error| Error::option_field("csv.row", format!("Invalid CSV row: {error}")))?;
        let mut row = IndexMap::new();
        for (index, column) in headers.iter().enumerate() {
            let value = record.get(index).unwrap_or_default();
            row.insert(column.clone(), convert_value(value));
        }
        records.push(Value::Object(row));
        check_read_rows(records.len(), limits)?;
    }
    check_read_bytes(bytes.get(), limits)?;
    Ok(records)
}

/// Build a payload from a CSV file.
pub fn from_csv(source: impl AsRef<Path>, meta: Option<&Value>, layout: Option<&Value>, delimiter: char) -> Result<Value> {
    if !delimiter.is_ascii() {
        return Err(Error::option_field(
            "max_bytes",
            format!("Invalid CSV delimiter (must be a single ASCII character): {delimiter:?}"),
        ));
    }
    let file = std::fs::File::open(source.as_ref())
        .map_err(|error| Error::option_field("path", format!("Input file not found: {:?} ({error})", source.as_ref())))?;
    let records = csv_records(file, delimiter as u8, None)?;
    Ok(payload_from_records(records, meta, layout))
}

/// Build a payload from a CSV reader.
///
/// ```
/// use std::io::Cursor;
/// use isis_report_lib::{from_csv_reader, Value};
///
/// let payload = from_csv_reader(Cursor::new("name,total\nPen,12.5\n"), None, None, ',')?;
/// assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(1));
/// # Ok::<(), isis_report_lib::Error>(())
/// ```
pub fn from_csv_reader<R: Read>(reader: R, meta: Option<&Value>, layout: Option<&Value>, delimiter: char) -> Result<Value> {
    from_csv_reader_with_options(reader, meta, layout, ReadOptions { limits: None, delimiter })
}

/// Build a payload from a CSV reader with explicit options and limits.
///
/// Limits are checked while the CSV is consumed; the final payload is also
/// validated with [`check_quotas`].
///
/// ```
/// use std::io::Cursor;
/// use isis_report_lib::{from_csv_reader_with_options, ReadOptions, Value};
///
/// let options = ReadOptions::new().with_delimiter(';');
/// let payload = from_csv_reader_with_options(Cursor::new("name;total\nPen;1\n"), None, None, options)?;
/// assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(1));
/// # Ok::<(), isis_report_lib::Error>(())
/// ```
pub fn from_csv_reader_with_options<R: Read>(
    reader: R,
    meta: Option<&Value>,
    layout: Option<&Value>,
    options: ReadOptions,
) -> Result<Value> {
    if !options.delimiter.is_ascii() {
        return Err(Error::option_field(
            "input",
            format!("Invalid CSV delimiter (must be a single ASCII character): {:?}", options.delimiter),
        ));
    }
    let records = csv_records(reader, options.delimiter as u8, options.limits)?;
    finish_payload(payload_from_records(records, meta, layout), options.limits)
}

fn markdown_cells(line: &str) -> Vec<String> {
    let mut text = line.trim();
    if let Some(rest) = text.strip_prefix('|') {
        text = rest;
    }
    if text.ends_with('|') && !text.ends_with("\\|") {
        text = &text[..text.len() - 1];
    }
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut escaped = false;
    for ch in text.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '|' {
            cells.push(current.trim().to_string());
            current.clear();
        } else {
            current.push(ch);
        }
    }
    cells.push(current.trim().to_string());
    cells
}

fn is_markdown_delimiter(line: &str) -> bool {
    let cells = markdown_cells(line);
    !cells.is_empty() && cells.iter().all(|cell| is_markdown_delimiter_cell(cell))
}

fn is_markdown_delimiter_cell(cell: &str) -> bool {
    let trimmed = cell.strip_prefix(':').unwrap_or(cell);
    let trimmed = trimmed.strip_suffix(':').unwrap_or(trimmed);
    trimmed.len() >= 3 && trimmed.chars().all(|ch| ch == '-')
}

fn markdown_tables(text: &str) -> Vec<(Vec<String>, Vec<Vec<String>>)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut tables = Vec::new();
    let mut index = 0usize;
    while index + 1 < lines.len() {
        if lines[index].contains('|') && lines[index + 1].contains('|') && is_markdown_delimiter(lines[index + 1]) {
            let header = markdown_cells(lines[index]);
            let mut rows = Vec::new();
            index += 2;
            while index < lines.len() && !lines[index].trim().is_empty() && lines[index].contains('|') {
                rows.push(markdown_cells(lines[index]));
                index += 1;
            }
            tables.push((header, rows));
        } else {
            index += 1;
        }
    }
    tables
}

fn markdown_payload(
    text: &str,
    meta: Option<&Value>,
    layout: Option<&Value>,
    table: usize,
    coerce: bool,
    limits: Option<Limits>,
) -> Result<Value> {
    let tables = markdown_tables(text);
    if tables.is_empty() {
        return Err(Error::option_field("markdown", "No Markdown table found"));
    }
    if table >= tables.len() {
        return Err(Error::option_field(
            "table",
            format!("Markdown table index out of range: {table} (found {})", tables.len()),
        ));
    }
    let (header, rows) = &tables[table];
    let mut seen: IndexMap<String, usize> = IndexMap::new();
    let mut names: Vec<String> = Vec::with_capacity(header.len());
    for (position, name) in header.iter().enumerate() {
        let base = if name.is_empty() {
            format!("column_{}", position + 1)
        } else {
            name.clone()
        };
        let count = seen.entry(base.clone()).or_insert(0);
        *count += 1;
        names.push(if *count == 1 { base } else { format!("{base} ({count})") });
    }
    let mut records = Vec::with_capacity(rows.len());
    for row in rows {
        let mut record = IndexMap::new();
        for (position, name) in names.iter().enumerate() {
            let value = match row.get(position) {
                Some(text) if !text.is_empty() => {
                    if coerce {
                        convert_value(text)
                    } else {
                        Value::String(text.clone())
                    }
                }
                _ => Value::Null,
            };
            record.insert(name.clone(), value);
        }
        records.push(Value::Object(record));
        check_read_rows(records.len(), limits)?;
    }
    Ok(payload_from_records(records, meta, layout))
}

/// Build a payload from the nth Markdown table of a file.
///
/// Cells are trimmed and, when `coerce` is true, lightly converted to
/// int/float/bool like [`from_csv`]; duplicate column names are suffixed.
pub fn from_markdown(source: impl AsRef<Path>, meta: Option<&Value>, layout: Option<&Value>, table: usize, coerce: bool) -> Result<Value> {
    let file = std::fs::File::open(source.as_ref())
        .map_err(|error| Error::option_field("markdown", format!("Cannot read Markdown file {:?}: {error}", source.as_ref())))?;
    from_markdown_reader_with_options(file, meta, layout, table, coerce, ReadOptions::default())
}

/// Build a payload from Markdown text.
pub fn from_markdown_str(text: &str, meta: Option<&Value>, layout: Option<&Value>, table: usize, coerce: bool) -> Result<Value> {
    from_markdown_reader_with_options(text.as_bytes(), meta, layout, table, coerce, ReadOptions::default())
}

/// Build a payload from any Markdown reader.
pub fn from_markdown_reader<R: Read>(reader: R, meta: Option<&Value>, layout: Option<&Value>, table: usize, coerce: bool) -> Result<Value> {
    from_markdown_reader_with_options(reader, meta, layout, table, coerce, ReadOptions::default())
}

/// Build a payload from any Markdown reader with explicit limits.
pub fn from_markdown_reader_with_options<R: Read>(
    reader: R,
    meta: Option<&Value>,
    layout: Option<&Value>,
    table: usize,
    coerce: bool,
    options: ReadOptions,
) -> Result<Value> {
    let text = read_all(reader, options.limits)?;
    let payload = markdown_payload(&text, meta, layout, table, coerce, options.limits)?;
    finish_payload(payload, options.limits)
}

/// Build a payload from an already-parsed JSON value.
pub fn from_json_value(loaded: Value, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value> {
    match loaded {
        Value::Object(mut object) => {
            if let Some(meta) = meta {
                let mut merged = object.get("meta").and_then(Value::as_object).cloned().unwrap_or_default();
                if let Some(meta) = meta.as_object() {
                    for (key, value) in meta {
                        merged.insert(key.clone(), value.clone());
                    }
                } else {
                    return Err(Error::option_field("meta", "Invalid meta (must be an object)"));
                }
                object.insert("meta".to_string(), Value::Object(merged));
            }
            if let Some(layout) = layout {
                object.insert("layout".to_string(), layout.clone());
            }
            Ok(Value::Object(object))
        }
        Value::Array(values) => Ok(payload_from_records(values, meta, layout)),
        other => Err(Error::option_field(
            "meta",
            format!("JSON input must be a list or a payload object, got {}", type_name(&other)),
        )),
    }
}

/// Build a payload from JSON text.
///
/// ```
/// use isis_report_lib::{from_json_str, Value};
///
/// let payload = from_json_str(r#"[{"name": "Pen", "total": 12.5}]"#, None, None)?;
/// assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(1));
/// # Ok::<(), isis_report_lib::Error>(())
/// ```
pub fn from_json_str(text: &str, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value> {
    let loaded: serde_json::Value =
        serde_json::from_str(text).map_err(|error| Error::option_field("json", format!("Invalid JSON: {error}")))?;
    from_json_value(Value::from_json(loaded), meta, layout)
}

/// Build a payload from a JSON file.
pub fn from_json(source: impl AsRef<Path>, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value> {
    let text = std::fs::read_to_string(source.as_ref())
        .map_err(|error| Error::option_field("json", format!("Cannot read JSON file {:?}: {error}", source.as_ref())))?;
    from_json_str(&text, meta, layout)
}

/// Build a payload from any JSON reader.
///
/// ```
/// use std::io::Cursor;
/// use isis_report_lib::{from_json_reader, Value};
///
/// let payload = from_json_reader(Cursor::new(r#"[{"name": "Pen", "total": 12.5}]"#), None, None)?;
/// assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(1));
/// # Ok::<(), isis_report_lib::Error>(())
/// ```
pub fn from_json_reader<R: Read>(reader: R, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value> {
    from_json_reader_with_options(reader, meta, layout, ReadOptions::default())
}

/// Build a payload from any JSON reader with explicit options and limits.
pub fn from_json_reader_with_options<R: Read>(
    reader: R,
    meta: Option<&Value>,
    layout: Option<&Value>,
    options: ReadOptions,
) -> Result<Value> {
    let text = read_all(reader, options.limits)?;
    let loaded: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| Error::option_field("json", format!("Invalid JSON: {error}")))?;
    let payload = from_json_value(Value::from_json(loaded), meta, layout)?;
    finish_payload(payload, options.limits)
}

fn read_jsonl<R: BufRead>(mut reader: R, limits: Option<Limits>) -> Result<Vec<Value>> {
    let mut records = Vec::new();
    let mut bytes = 0usize;
    let mut line_number = 0usize;
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader
            .read_line(&mut line)
            .map_err(|error| Error::option_field("jsonl", format!("Cannot read JSONL: {error}")))?;
        if read == 0 {
            break;
        }
        line_number += 1;
        bytes += read;
        check_read_bytes(bytes, limits)?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let parsed: serde_json::Value = serde_json::from_str(line).map_err(|error| {
            Error::option_field(
                format!("jsonl.line.{line_number}"),
                format!("Malformed JSON on line {line_number}: {error}"),
            )
        })?;
        if !parsed.is_object() {
            return Err(Error::option_field(
                format!("jsonl.line.{line_number}"),
                format!("JSON value on line {line_number} is not an object"),
            ));
        }
        records.push(Value::from_json(parsed));
        check_read_rows(records.len(), limits)?;
    }
    Ok(records)
}

/// Build a payload from JSON Lines text.
pub fn from_jsonl_str(text: &str, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value> {
    let records = read_jsonl(std::io::Cursor::new(text.as_bytes()), None)?;
    Ok(payload_from_records(records, meta, layout))
}

/// Build a payload from a JSON Lines file.
pub fn from_jsonl(source: impl AsRef<Path>, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value> {
    let file = std::fs::File::open(source.as_ref())
        .map_err(|error| Error::option_field("jsonl", format!("Cannot read JSONL file {:?}: {error}", source.as_ref())))?;
    let records = read_jsonl(std::io::BufReader::new(file), None)?;
    Ok(payload_from_records(records, meta, layout))
}

/// Build a payload from any JSON Lines reader.
///
/// ```
/// use std::io::Cursor;
/// use isis_report_lib::{from_jsonl_reader, Value};
///
/// let payload = from_jsonl_reader(Cursor::new("{\"a\": 1}\n{\"a\": 2}\n"), None, None)?;
/// assert_eq!(payload.get("data").and_then(Value::as_array).map(Vec::len), Some(2));
/// # Ok::<(), isis_report_lib::Error>(())
/// ```
pub fn from_jsonl_reader<R: BufRead>(reader: R, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value> {
    from_jsonl_reader_with_options(reader, meta, layout, ReadOptions::default())
}

/// Build a payload from any JSON Lines reader with explicit options and limits.
pub fn from_jsonl_reader_with_options<R: BufRead>(
    reader: R,
    meta: Option<&Value>,
    layout: Option<&Value>,
    options: ReadOptions,
) -> Result<Value> {
    let records = read_jsonl(reader, options.limits)?;
    finish_payload(payload_from_records(records, meta, layout), options.limits)
}

/// Build a payload from any TOON reader.
///
/// ```
/// use std::io::Cursor;
/// use isis_report_lib::{from_toon_reader, Value};
///
/// let toon = "meta:\n  title: Reader\ndata[1]{a}:\n  1";
/// let payload = from_toon_reader(Cursor::new(toon), None, None)?;
/// assert_eq!(payload.get("meta").and_then(|meta| meta.get("title")).and_then(Value::as_str), Some("Reader"));
/// # Ok::<(), isis_report_lib::Error>(())
/// ```
pub fn from_toon_reader<R: Read>(reader: R, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value> {
    from_toon_reader_with_options(reader, meta, layout, ReadOptions::default())
}

/// Build a payload from any TOON reader with explicit options and limits.
pub fn from_toon_reader_with_options<R: Read>(
    reader: R,
    meta: Option<&Value>,
    layout: Option<&Value>,
    options: ReadOptions,
) -> Result<Value> {
    let text = read_all(reader, options.limits)?;
    let payload = from_json_value(parse_toon(&text)?, meta, layout)?;
    finish_payload(payload, options.limits)
}

/// JSON Schema of the report payload (editors/validation).
pub fn payload_schema() -> serde_json::Value {
    json!({
        "title": "ReportPayload",
        "type": "object",
        "properties": {
            "meta": {"anyOf": [{"$ref": "#/$defs/MetaInfo"}, {"type": "null"}]},
            "layout": {"anyOf": [{"type": "object"}, {"type": "null"}]},
            "data": {"type": "array", "items": {}},
            "group_by": {"anyOf": [{"type": "array", "items": {"type": "string"}}, {"type": "null"}]},
            "sections": {"anyOf": [{"type": "array", "items": {"type": "object"}}, {"type": "null"}]}
        },
        "additionalProperties": false,
        "$defs": {
            "MetaInfo": {
                "title": "MetaInfo",
                "type": "object",
                "properties": {
                    "title": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                    "sub_title": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                    "company": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                    "author": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                    "subject": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                    "keywords": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                    "mode": {"type": "string", "default": "exact"},
                    "page": {"anyOf": [{"type": "object"}, {"type": "null"}]},
                    "locale": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                    "direction": {"anyOf": [{"enum": ["ltr", "rtl"], "type": "string"}, {"type": "null"}]},
                    "currency": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                    "accent_color": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                    "theme": {"anyOf": [{"type": "string"}, {"type": "object"}, {"type": "null"}]},
                    "style": {"anyOf": [{"$ref": "#/$defs/PartStyles"}, {"type": "null"}]},
                    "logo": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                    "watermark": {},
                    "printed_at": {},
                    "summary_side": {},
                    "source_note": {},
                    "empty_text": {},
                    "limits": {}
                },
                "additionalProperties": false
            },
            "PartStyle": {
                "title": "PartStyle",
                "type": "object",
                "properties": {
                    "color": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                    "background": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                    "bold": {"type": "boolean"},
                    "italic": {"type": "boolean"}
                },
                "additionalProperties": false
            },
            "PartStyles": {
                "title": "PartStyles",
                "type": "object",
                "properties": {
                    "header": {"anyOf": [{"$ref": "#/$defs/PartStyle"}, {"type": "null"}]},
                    "title": {"anyOf": [{"$ref": "#/$defs/PartStyle"}, {"type": "null"}]},
                    "subtitle": {"anyOf": [{"$ref": "#/$defs/PartStyle"}, {"type": "null"}]},
                    "summary": {"anyOf": [{"$ref": "#/$defs/PartStyle"}, {"type": "null"}]}
                },
                "additionalProperties": false
            }
        }
    })
}

/// Build a payload from Arrow record batches (feature `arrow`).
#[cfg(feature = "arrow")]
pub fn from_arrow(batches: &[arrow::record_batch::RecordBatch], meta: Option<&Value>, layout: Option<&Value>) -> Result<Value> {
    let mut records = Vec::new();
    for batch in batches {
        records.extend(arrow_batch_records(batch)?);
    }
    Ok(payload_from_records(records, meta, layout))
}

/// Build a payload from an Arrow record batch (feature `arrow`).
#[cfg(feature = "arrow")]
pub fn from_arrow_batch(batch: &arrow::record_batch::RecordBatch, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value> {
    Ok(payload_from_records(arrow_batch_records(batch)?, meta, layout))
}

#[cfg(feature = "arrow")]
fn arrow_batch_records(batch: &arrow::record_batch::RecordBatch) -> Result<Vec<Value>> {
    let schema = batch.schema();
    let mut records = Vec::with_capacity(batch.num_rows());
    for row_index in 0..batch.num_rows() {
        let mut record = IndexMap::new();
        for (column_index, field) in schema.fields().iter().enumerate() {
            record.insert(field.name().clone(), arrow_value(batch.column(column_index).as_ref(), row_index));
        }
        records.push(Value::Object(record));
    }
    Ok(records)
}

#[cfg(feature = "arrow")]
macro_rules! isis_primitive {
    ($array:expr, $type:ty, $index:expr, |$value:ident| $body:expr) => {
        $array
            .as_any()
            .downcast_ref::<$type>()
            .map(|array| {
                let $value = array.value($index);
                $body
            })
            .unwrap_or(Value::Null)
    };
}

#[cfg(feature = "arrow")]
macro_rules! isis_primitive_value {
    ($array:expr, $type:ty, $index:expr) => {
        $array.as_any().downcast_ref::<$type>().map(|array| array.value($index))
    };
}

#[cfg(feature = "arrow")]
macro_rules! isis_text {
    ($array:expr, $type:ty, $index:expr) => {
        $array
            .as_any()
            .downcast_ref::<$type>()
            .map(|array| Value::String(array.value($index).to_string()))
            .unwrap_or(Value::Null)
    };
}

#[cfg(feature = "arrow")]
macro_rules! isis_binary {
    ($array:expr, $type:ty, $index:expr) => {
        $array
            .as_any()
            .downcast_ref::<$type>()
            .map(|array| {
                Value::String(base64::Engine::encode(
                    &base64::engine::general_purpose::STANDARD,
                    array.value($index),
                ))
            })
            .unwrap_or(Value::Null)
    };
}

#[cfg(feature = "arrow")]
fn arrow_value(array: &dyn arrow::array::Array, index: usize) -> Value {
    use arrow::array::*;
    use arrow::datatypes::{DataType, TimeUnit};

    if array.is_null(index) {
        return Value::Null;
    }
    match array.data_type() {
        DataType::Boolean => array
            .as_any()
            .downcast_ref::<BooleanArray>()
            .map(|array| Value::Bool(array.value(index)))
            .unwrap_or(Value::Null),
        DataType::Int8 => isis_primitive!(array, Int8Array, index, |v| Value::Int(v as i64)),
        DataType::Int16 => isis_primitive!(array, Int16Array, index, |v| Value::Int(v as i64)),
        DataType::Int32 => isis_primitive!(array, Int32Array, index, |v| Value::Int(v as i64)),
        DataType::Int64 => isis_primitive!(array, Int64Array, index, |v| Value::Int(v)),
        DataType::UInt8 => isis_primitive!(array, UInt8Array, index, |v| Value::UInt(v as u64)),
        DataType::UInt16 => isis_primitive!(array, UInt16Array, index, |v| Value::UInt(v as u64)),
        DataType::UInt32 => isis_primitive!(array, UInt32Array, index, |v| Value::UInt(v as u64)),
        DataType::UInt64 => isis_primitive!(array, UInt64Array, index, |v| Value::UInt(v)),
        DataType::Float32 => {
            isis_primitive!(array, Float32Array, index, |v| clean_value(Value::Float(v as f64)))
        }
        DataType::Float64 => {
            isis_primitive!(array, Float64Array, index, |v| clean_value(Value::Float(v)))
        }
        DataType::Utf8 => isis_text!(array, StringArray, index),
        DataType::LargeUtf8 => isis_text!(array, LargeStringArray, index),
        DataType::Utf8View => isis_text!(array, StringViewArray, index),
        DataType::Binary => isis_binary!(array, BinaryArray, index),
        DataType::LargeBinary => isis_binary!(array, LargeBinaryArray, index),
        DataType::Date32 => isis_primitive!(array, Date32Array, index, |v| date_from_days(v as i64)),
        DataType::Date64 => isis_primitive!(array, Date64Array, index, |v| date_from_millis(v)),
        DataType::Timestamp(unit, _) => {
            let value = match unit {
                TimeUnit::Second => isis_primitive_value!(array, TimestampSecondArray, index),
                TimeUnit::Millisecond => isis_primitive_value!(array, TimestampMillisecondArray, index),
                TimeUnit::Microsecond => isis_primitive_value!(array, TimestampMicrosecondArray, index),
                TimeUnit::Nanosecond => isis_primitive_value!(array, TimestampNanosecondArray, index),
            };
            value.map(|value| timestamp_value_arrow(value, unit)).unwrap_or(Value::Null)
        }
        DataType::Decimal128(_, scale) => array
            .as_any()
            .downcast_ref::<Decimal128Array>()
            .map(|array| decimal_value(array.value(index), *scale as i32))
            .unwrap_or(Value::Null),
        DataType::List(_) => array
            .as_any()
            .downcast_ref::<ListArray>()
            .map(|array| {
                let values = array.value(index);
                Value::Array((0..values.len()).map(|offset| arrow_value(values.as_ref(), offset)).collect())
            })
            .unwrap_or(Value::Null),
        DataType::LargeList(_) => array
            .as_any()
            .downcast_ref::<LargeListArray>()
            .map(|array| {
                let values = array.value(index);
                Value::Array((0..values.len()).map(|offset| arrow_value(values.as_ref(), offset)).collect())
            })
            .unwrap_or(Value::Null),
        DataType::FixedSizeList(_, _) => array
            .as_any()
            .downcast_ref::<FixedSizeListArray>()
            .map(|array| {
                let values = array.value(index);
                Value::Array((0..values.len()).map(|offset| arrow_value(values.as_ref(), offset)).collect())
            })
            .unwrap_or(Value::Null),
        DataType::Struct(_) => array
            .as_any()
            .downcast_ref::<StructArray>()
            .map(|array| {
                let mut object = IndexMap::new();
                for (field_index, field) in array.fields().iter().enumerate() {
                    object.insert(field.name().clone(), arrow_value(array.column(field_index).as_ref(), index));
                }
                Value::Object(object)
            })
            .unwrap_or(Value::Null),
        DataType::Dictionary(_, _) => match arrow::compute::cast(array, &DataType::Utf8) {
            Ok(values) => arrow_value(values.as_ref(), index),
            Err(_) => Value::Null,
        },
        _ => arrow::util::display::array_value_to_string(array, index)
            .map(Value::String)
            .unwrap_or(Value::Null),
    }
}

#[cfg(any(feature = "arrow", feature = "polars"))]
fn date_from_days(days: i64) -> Value {
    chrono::NaiveDate::from_ymd_opt(1970, 1, 1)
        .and_then(|epoch| epoch.checked_add_signed(chrono::Duration::days(days)))
        .map(Value::Date)
        .unwrap_or(Value::Null)
}

#[cfg(feature = "arrow")]
fn date_from_millis(millis: i64) -> Value {
    use chrono::TimeZone;
    chrono::Utc
        .timestamp_millis_opt(millis)
        .single()
        .map(|value| Value::Date(value.date_naive()))
        .unwrap_or(Value::Null)
}

#[cfg(feature = "arrow")]
fn timestamp_value_arrow(value: i64, unit: &arrow::datatypes::TimeUnit) -> Value {
    use arrow::datatypes::TimeUnit;
    let (seconds, nanos) = match unit {
        TimeUnit::Second => (value, 0),
        TimeUnit::Millisecond => (value.div_euclid(1000), (value.rem_euclid(1000) * 1_000_000) as u32),
        TimeUnit::Microsecond => (value.div_euclid(1_000_000), (value.rem_euclid(1_000_000) * 1000) as u32),
        TimeUnit::Nanosecond => (value.div_euclid(1_000_000_000), value.rem_euclid(1_000_000_000) as u32),
    };
    timestamp_from_parts(seconds, nanos)
}

#[cfg(any(feature = "arrow", feature = "polars"))]
fn timestamp_from_parts(seconds: i64, nanos: u32) -> Value {
    use chrono::TimeZone;
    match chrono::Utc.timestamp_opt(seconds, nanos).single() {
        Some(value) => match chrono::FixedOffset::east_opt(0) {
            Some(offset) => Value::DateTime(value.with_timezone(&offset)),
            None => Value::Null,
        },
        None => Value::Null,
    }
}

#[cfg(any(feature = "arrow", feature = "polars"))]
fn decimal_value(value: i128, scale: i32) -> Value {
    use rust_decimal::Decimal;
    use std::str::FromStr;
    let negative = value < 0;
    let digits = value.abs().to_string();
    let text = if scale <= 0 {
        format!("{}{}", if negative { "-" } else { "" }, digits)
    } else {
        let scale = scale as usize;
        let body = if digits.len() <= scale {
            format!("0.{}{}", "0".repeat(scale - digits.len()), digits)
        } else {
            let split = digits.len() - scale;
            format!("{}.{}", &digits[..split], &digits[split..])
        };
        format!("{}{}", if negative { "-" } else { "" }, body)
    };
    Decimal::from_str(&text).map(Value::Decimal).unwrap_or(Value::String(text))
}

/// Build a payload from Arrow tables (feature `arrow`).
///
/// Without the feature this returns [`Error::FeatureDisabled`].
#[cfg(not(feature = "arrow"))]
pub fn from_arrow<T: ?Sized>(_table: &T, _meta: Option<&Value>, _layout: Option<&Value>) -> Result<Value> {
    Err(Error::FeatureDisabled("Arrow input requires the 'arrow' feature"))
}

/// Build a payload from a Parquet file (features `parquet` and `arrow`).
#[cfg(feature = "parquet")]
pub fn from_parquet(path: impl AsRef<std::path::Path>, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value> {
    use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;

    let path = path.as_ref();
    let file =
        std::fs::File::open(path).map_err(|error| Error::option_field("path", format!("Cannot open {}: {error}", path.display())))?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|error| Error::option_field("parquet", format!("Invalid Parquet input: {error}")))?;
    let batches = builder
        .build()
        .map_err(|error| Error::option_field("parquet", format!("Cannot read the Parquet input: {error}")))?;
    let mut records = Vec::new();
    for batch in batches {
        let batch = batch.map_err(|error| Error::option_field("parquet", format!("Cannot read the Parquet input: {error}")))?;
        records.extend(arrow_batch_records(&batch)?);
    }
    Ok(payload_from_records(records, meta, layout))
}

/// Build a payload from the first (or named) sheet of an Excel workbook
/// (feature `excel`). The first row is the header row.
///
/// Use [`from_excel_with_options`] for sheet indexes, another header row or a
/// row limit.
#[cfg(feature = "excel")]
pub fn from_excel(path: impl AsRef<std::path::Path>, sheet: Option<&str>, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value> {
    let options = match sheet {
        Some(name) => ExcelOptions::new().with_sheet_name(name),
        None => ExcelOptions::new(),
    };
    from_excel_with_options(path, options, meta, layout)
}

/// Build a payload from an Excel workbook with explicit options (feature `excel`).
///
/// `header_row` is 1-based, `limit` caps the data rows read, empty rows are
/// skipped and duplicate/blank header cells become `Name (2)` / `column_N`.
#[cfg(feature = "excel")]
pub fn from_excel_with_options(
    path: impl AsRef<std::path::Path>,
    options: ExcelOptions,
    meta: Option<&Value>,
    layout: Option<&Value>,
) -> Result<Value> {
    validate_excel_options(&options)?;
    let workbook = calamine::open_workbook_auto(path.as_ref())
        .map_err(|error| Error::option_field("path", format!("Cannot read the Excel workbook: {error}")))?;
    excel_payload(workbook, options, meta, layout)
}

/// Build a payload from an in-memory Excel workbook (feature `excel`).
///
/// The first row is the header row and the first sheet is read by default; use
/// [`from_excel_reader_with_options`] for more control.
#[cfg(feature = "excel")]
pub fn from_excel_reader<R: std::io::Read + std::io::Seek + Clone>(
    reader: R,
    sheet: Option<&str>,
    meta: Option<&Value>,
    layout: Option<&Value>,
) -> Result<Value> {
    let options = match sheet {
        Some(name) => ExcelOptions::new().with_sheet_name(name),
        None => ExcelOptions::new(),
    };
    from_excel_reader_with_options(reader, options, meta, layout)
}

/// Build a payload from an in-memory Excel workbook with explicit options (feature `excel`).
#[cfg(feature = "excel")]
pub fn from_excel_reader_with_options<R: std::io::Read + std::io::Seek + Clone>(
    reader: R,
    options: ExcelOptions,
    meta: Option<&Value>,
    layout: Option<&Value>,
) -> Result<Value> {
    validate_excel_options(&options)?;
    let workbook = calamine::open_workbook_auto_from_rs(reader)
        .map_err(|error| Error::option_field("excel", format!("Cannot read the Excel workbook: {error}")))?;
    excel_payload(workbook, options, meta, layout)
}

#[cfg(feature = "excel")]
fn validate_excel_options(options: &ExcelOptions) -> Result<()> {
    if options.header_row == 0 {
        return Err(Error::option_field(
            "header_row",
            "Invalid header_row (must be a positive integer): 0",
        ));
    }
    if options.limit == Some(0) {
        return Err(Error::option_field("limit", "Invalid limit (must be a positive integer): 0"));
    }
    Ok(())
}

#[cfg(feature = "excel")]
fn excel_payload<RS: std::io::Read + std::io::Seek>(
    mut workbook: calamine::Sheets<RS>,
    options: ExcelOptions,
    meta: Option<&Value>,
    layout: Option<&Value>,
) -> Result<Value> {
    use calamine::Reader as _;
    let names = workbook.sheet_names();
    let name = match &options.sheet {
        None => names
            .first()
            .cloned()
            .ok_or_else(|| Error::option_field("excel", "The Excel workbook has no sheets"))?,
        Some(ExcelSheet::Name(name)) => {
            if !names.iter().any(|candidate| candidate == name) {
                return Err(Error::option_field("sheet", format!("Sheet not found: {name:?}")));
            }
            name.clone()
        }
        Some(ExcelSheet::Index(index)) => names
            .get(*index)
            .cloned()
            .ok_or_else(|| Error::option_field("sheet", format!("Sheet index out of range: {index}")))?,
    };
    let range = workbook
        .worksheet_range(&name)
        .map_err(|error| Error::option_field("excel", format!("Cannot read sheet {name:?}: {error}")))?;
    Ok(payload_from_records(
        excel_records(&range, options.header_row, options.limit),
        meta,
        layout,
    ))
}

#[cfg(feature = "excel")]
fn excel_records(range: &calamine::Range<calamine::Data>, header_row: usize, limit: Option<usize>) -> Vec<Value> {
    let mut rows = range.rows();
    for _ in 1..header_row {
        if rows.next().is_none() {
            return Vec::new();
        }
    }
    let Some(header) = rows.next() else {
        return Vec::new();
    };
    let mut seen: IndexMap<String, usize> = IndexMap::new();
    let headers: Vec<String> = header
        .iter()
        .enumerate()
        .map(|(index, cell)| {
            let value = excel_cell(cell);
            let base = match &value {
                Value::Null => format!("column_{}", index + 1),
                other => {
                    let text = crate::pyops::py_str(other);
                    if text.trim().is_empty() {
                        format!("column_{}", index + 1)
                    } else {
                        text
                    }
                }
            };
            let count = seen.entry(base.clone()).or_insert(0);
            *count += 1;
            if *count == 1 {
                base
            } else {
                format!("{base} ({count})")
            }
        })
        .collect();
    let mut records = Vec::new();
    for row in rows {
        if row.iter().all(|cell| matches!(cell, calamine::Data::Empty)) {
            continue;
        }
        if limit.is_some_and(|limit| records.len() >= limit) {
            break;
        }
        let mut record = IndexMap::new();
        for (index, name) in headers.iter().enumerate() {
            let value = row.get(index).map(excel_cell).unwrap_or(Value::Null);
            record.insert(name.clone(), value);
        }
        records.push(Value::Object(record));
    }
    records
}

#[cfg(feature = "excel")]
fn excel_cell(cell: &calamine::Data) -> Value {
    use calamine::Data;

    match cell {
        Data::Empty => Value::Null,
        Data::String(text) => Value::String(text.clone()),
        Data::Int(number) => Value::Int(*number),
        Data::Float(number) => Value::Float(*number),
        Data::Bool(flag) => Value::Bool(*flag),
        Data::DateTime(datetime) => match datetime.as_datetime() {
            Some(value) => Value::DateTime(value.and_utc().fixed_offset()),
            None => Value::Null,
        },
        Data::DateTimeIso(text) | Data::DurationIso(text) => Value::String(text.clone()),
        Data::Error(error) => Value::String(format!("{error:?}")),
    }
}

/// Build a payload from a Polars dataframe (feature `polars`).
#[cfg(feature = "polars")]
pub fn from_polars(df: &polars::prelude::DataFrame, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value> {
    let columns = df.columns();
    let names: Vec<String> = columns.iter().map(|series| series.name().to_string()).collect();
    let mut records = Vec::with_capacity(df.height());
    for row_index in 0..df.height() {
        let mut record = IndexMap::new();
        for (series, name) in columns.iter().zip(&names) {
            record.insert(name.clone(), polars_value(series, row_index)?);
        }
        records.push(Value::Object(record));
    }
    Ok(payload_from_records(records, meta, layout))
}

#[cfg(feature = "polars")]
fn polars_value(column: &polars::prelude::Column, row_index: usize) -> Result<Value> {
    Ok(any_value_to_value(column.get(row_index)?))
}

#[cfg(feature = "polars")]
fn any_value_to_value(value: polars::prelude::AnyValue<'_>) -> Value {
    use polars::prelude::AnyValue;
    match value {
        AnyValue::Null => Value::Null,
        AnyValue::Boolean(value) => Value::Bool(value),
        AnyValue::Int8(value) => Value::Int(value as i64),
        AnyValue::Int16(value) => Value::Int(value as i64),
        AnyValue::Int32(value) => Value::Int(value as i64),
        AnyValue::Int64(value) => Value::Int(value),
        AnyValue::Int128(value) => i64::try_from(value)
            .map(Value::Int)
            .unwrap_or_else(|_| Value::String(value.to_string())),
        AnyValue::UInt128(value) => u64::try_from(value)
            .map(Value::UInt)
            .unwrap_or_else(|_| Value::String(value.to_string())),
        AnyValue::UInt8(value) => Value::UInt(value as u64),
        AnyValue::UInt16(value) => Value::UInt(value as u64),
        AnyValue::UInt32(value) => Value::UInt(value as u64),
        AnyValue::UInt64(value) => Value::UInt(value),
        AnyValue::Float32(value) => clean_value(Value::Float(value as f64)),
        AnyValue::Float64(value) => clean_value(Value::Float(value)),
        AnyValue::String(value) => Value::String(value.to_string()),
        AnyValue::StringOwned(value) => Value::String(value.to_string()),
        AnyValue::Binary(value) => Value::String(base64::Engine::encode(&base64::engine::general_purpose::STANDARD, value)),
        AnyValue::Date(days) => date_from_days(days as i64),
        AnyValue::Datetime(value, unit, _) => polars_timestamp(value, unit),
        AnyValue::Duration(value, unit) => Value::Int(polars_duration_millis(value, unit)),
        AnyValue::Time(value) => Value::String(polars_time(value)),
        AnyValue::List(values) => Value::Array(
            (0..values.len())
                .map(|offset| values.get(offset).map(any_value_to_value).unwrap_or(Value::Null))
                .collect(),
        ),
        AnyValue::Decimal(value, _, scale) => decimal_value(value, scale as i32),
        other => Value::String(format!("{other:?}")),
    }
}

#[cfg(feature = "polars")]
fn polars_timestamp(value: i64, unit: polars::prelude::TimeUnit) -> Value {
    use polars::prelude::TimeUnit;
    let (seconds, nanos) = match unit {
        TimeUnit::Nanoseconds => (value.div_euclid(1_000_000_000), value.rem_euclid(1_000_000_000) as u32),
        TimeUnit::Microseconds => (value.div_euclid(1_000_000), (value.rem_euclid(1_000_000) * 1000) as u32),
        TimeUnit::Milliseconds => (value.div_euclid(1000), (value.rem_euclid(1000) * 1_000_000) as u32),
    };
    timestamp_from_parts(seconds, nanos)
}

#[cfg(feature = "polars")]
fn polars_duration_millis(value: i64, unit: polars::prelude::TimeUnit) -> i64 {
    use polars::prelude::TimeUnit;
    match unit {
        TimeUnit::Nanoseconds => value / 1_000_000,
        TimeUnit::Microseconds => value / 1000,
        TimeUnit::Milliseconds => value,
    }
}

#[cfg(feature = "polars")]
fn polars_time(nanos: i64) -> String {
    let seconds = nanos.div_euclid(1_000_000_000);
    let nanos = nanos.rem_euclid(1_000_000_000) as u32;
    let hour = seconds / 3600;
    let minute = (seconds % 3600) / 60;
    let second = seconds % 60;
    format!("{hour:02}:{minute:02}:{second:02}.{:09}", nanos)
}

/// Build a payload from a Polars dataframe (feature `polars`).
///
/// Without the feature this returns [`Error::FeatureDisabled`].
#[cfg(not(feature = "polars"))]
pub fn from_polars<T: ?Sized>(_df: &T, _meta: Option<&Value>, _layout: Option<&Value>) -> Result<Value> {
    Err(Error::FeatureDisabled("Polars input requires the 'polars' feature"))
}

/// Build a payload from a SQLite query (feature `sqlite`).
#[cfg(feature = "sqlite")]
pub fn from_sqlite(source: impl AsRef<Path>, query: &str, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value> {
    validate_sql(query, "SQLite")?;
    let connection = rusqlite::Connection::open(source.as_ref())
        .map_err(|error| Error::option_field("path", format!("Cannot open SQLite database {:?}: {error}", source.as_ref())))?;
    from_sqlite_connection(&connection, query, meta, layout)
}

/// Build a payload from an open SQLite connection.
#[cfg(feature = "sqlite")]
pub fn from_sqlite_connection(
    connection: &rusqlite::Connection,
    query: &str,
    meta: Option<&Value>,
    layout: Option<&Value>,
) -> Result<Value> {
    validate_sql(query, "SQLite")?;
    let mut statement = connection.prepare(query)?;
    let columns: Vec<String> = statement.column_names().map(str::to_string).collect();
    let mut rows = statement.query([])?;
    let mut records = Vec::new();
    while let Some(row) = rows.next()? {
        let mut record = IndexMap::new();
        for (index, column) in columns.iter().enumerate() {
            record.insert(column.clone(), sqlite_value(row.get_ref(index)?));
        }
        records.push(Value::Object(record));
    }
    Ok(payload_from_records(records, meta, layout))
}

#[cfg(feature = "sqlite")]
fn sqlite_value(value: rusqlite::types::ValueRef<'_>) -> Value {
    use rusqlite::types::ValueRef;
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(value) => Value::Int(value),
        ValueRef::Real(value) => clean_value(Value::Float(value)),
        ValueRef::Text(value) => Value::String(String::from_utf8_lossy(value).into_owned()),
        ValueRef::Blob(value) => Value::String(base64::Engine::encode(&base64::engine::general_purpose::STANDARD, value)),
    }
}

/// Build a payload from a SQLite query (feature `sqlite`).
///
/// Without the feature this returns [`Error::FeatureDisabled`].
#[cfg(not(feature = "sqlite"))]
pub fn from_sqlite(_source: impl AsRef<Path>, _query: &str, _meta: Option<&Value>, _layout: Option<&Value>) -> Result<Value> {
    Err(Error::FeatureDisabled("SQLite input requires the 'sqlite' feature"))
}

/// Build a payload from a DuckDB database query (feature `duckdb`).
#[cfg(feature = "duckdb")]
pub fn from_duckdb(source: impl AsRef<Path>, query: Option<&str>, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value> {
    let connection = duckdb::Connection::open(source.as_ref())
        .map_err(|error| Error::option_field("path", format!("Cannot open DuckDB database {:?}: {error}", source.as_ref())))?;
    from_duckdb_connection(&connection, query, meta, layout)
}

/// Build a payload from an open DuckDB connection.
#[cfg(feature = "duckdb")]
pub fn from_duckdb_connection(
    connection: &duckdb::Connection,
    query: Option<&str>,
    meta: Option<&Value>,
    layout: Option<&Value>,
) -> Result<Value> {
    let query = query.ok_or_else(|| Error::option_field("duckdb.query", "DuckDB input requires a query when a connection is passed"))?;
    validate_sql(query, "DuckDB")?;
    let mut statement = connection.prepare(query)?;
    let mut rows = statement.query([])?;
    let columns: Vec<String> = rows
        .as_ref()
        .ok_or_else(|| Error::option_field("duckdb", "DuckDB result has no column metadata"))?
        .column_names();
    if columns.is_empty() {
        return Err(Error::option_field("duckdb", "DuckDB result has no column metadata"));
    }
    let mut records = Vec::new();
    while let Some(row) = rows.next()? {
        let mut record = IndexMap::new();
        for (index, column) in columns.iter().enumerate() {
            record.insert(column.clone(), duckdb_value(row.get_ref(index)?));
        }
        records.push(Value::Object(record));
    }
    Ok(payload_from_records(records, meta, layout))
}

#[cfg(feature = "duckdb")]
fn duckdb_value(value: duckdb::types::ValueRef<'_>) -> Value {
    use duckdb::types::ValueRef;
    use rust_decimal::Decimal;
    use std::str::FromStr;

    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Boolean(value) => Value::Bool(value),
        ValueRef::TinyInt(value) => Value::Int(value as i64),
        ValueRef::SmallInt(value) => Value::Int(value as i64),
        ValueRef::Int(value) => Value::Int(value as i64),
        ValueRef::BigInt(value) => Value::Int(value),
        ValueRef::HugeInt(value) => {
            if let Ok(value) = i64::try_from(value) {
                Value::Int(value)
            } else {
                Value::String(value.to_string())
            }
        }
        ValueRef::UTinyInt(value) => Value::UInt(value as u64),
        ValueRef::USmallInt(value) => Value::UInt(value as u64),
        ValueRef::UInt(value) => Value::UInt(value as u64),
        ValueRef::UBigInt(value) => Value::UInt(value),
        ValueRef::Float(value) => clean_value(Value::Float(value as f64)),
        ValueRef::Double(value) => clean_value(Value::Float(value)),
        ValueRef::Decimal(value) => Decimal::from_str(&decimal_text(&value))
            .map(Value::Decimal)
            .unwrap_or_else(|_| Value::String(decimal_text(&value))),
        ValueRef::Text(value) => Value::String(String::from_utf8_lossy(value).into_owned()),
        ValueRef::Blob(value) => Value::String(base64::Engine::encode(&base64::engine::general_purpose::STANDARD, value)),
        ValueRef::Date32(days) => chrono::NaiveDate::from_ymd_opt(1970, 1, 1)
            .and_then(|epoch| epoch.checked_add_signed(chrono::Duration::days(days as i64)))
            .map(Value::Date)
            .unwrap_or(Value::Null),
        ValueRef::Timestamp(unit, value) => timestamp_value(value, unit).map(Value::DateTime).unwrap_or(Value::Null),
        other => Value::String(format!("{other:?}")),
    }
}

#[cfg(feature = "duckdb")]
fn decimal_text(value: &duckdb::types::Decimal) -> String {
    // DuckDB exposes `Decimal { width, scale, value }`; render the scaled
    // integer without losing precision.
    let scale = value.scale() as i32;
    let digits = value.value().abs().to_string();
    let sign = if value.value() < 0 { "-" } else { "" };
    if scale <= 0 {
        return format!("{sign}{digits}");
    }
    let scale = scale as usize;
    if digits.len() <= scale {
        format!("{sign}0.{}{}", "0".repeat(scale - digits.len()), digits)
    } else {
        let split = digits.len() - scale;
        format!("{sign}{}.{}", &digits[..split], &digits[split..])
    }
}

#[cfg(feature = "duckdb")]
fn timestamp_value(value: i64, unit: duckdb::types::TimeUnit) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    use chrono::{TimeZone, Utc};
    let (seconds, nanos) = match unit {
        duckdb::types::TimeUnit::Second => (value, 0),
        duckdb::types::TimeUnit::Millisecond => (value.div_euclid(1000), (value.rem_euclid(1000) * 1_000_000) as u32),
        duckdb::types::TimeUnit::Microsecond => (value.div_euclid(1_000_000), (value.rem_euclid(1_000_000) * 1000) as u32),
        duckdb::types::TimeUnit::Nanosecond => (value.div_euclid(1_000_000_000), value.rem_euclid(1_000_000_000) as u32),
    };
    let value = Utc.timestamp_opt(seconds, nanos).single()?;
    let offset = chrono::FixedOffset::east_opt(0)?;
    Some(value.with_timezone(&offset))
}

/// Build a payload from a DuckDB database query (feature `duckdb`).
///
/// Without the feature this returns [`Error::FeatureDisabled`].
#[cfg(not(feature = "duckdb"))]
pub fn from_duckdb(_source: impl AsRef<Path>, _query: Option<&str>, _meta: Option<&Value>, _layout: Option<&Value>) -> Result<Value> {
    Err(Error::FeatureDisabled("DuckDB input requires the 'duckdb' feature"))
}

#[cfg(any(feature = "sqlite", feature = "duckdb"))]
fn validate_sql(query: &str, backend: &str) -> Result<()> {
    if query.trim().is_empty() {
        return Err(Error::option_field(
            "query",
            format!("Invalid {backend} query (expected a non-empty SQL string)"),
        ));
    }
    Ok(())
}

/// Build a payload from an XML file (feature `xml`).
///
/// Each direct child of the root element becomes a record (or only the ones
/// named `record_tag`): child elements become fields (their full text) and
/// attributes become `@name` fields. Documents with a DOCTYPE or entity
/// declarations are rejected, and the input is capped at the default payload
/// size.
#[cfg(feature = "xml")]
pub fn from_xml(source: impl AsRef<Path>, meta: Option<&Value>, layout: Option<&Value>, record_tag: Option<&str>) -> Result<Value> {
    let options = XmlOptions {
        record_tag: record_tag.map(str::to_string),
        ..XmlOptions::default()
    };
    from_xml_with_options(source, meta, layout, options)
}

/// Build a payload from an XML file with explicit options (feature `xml`).
#[cfg(feature = "xml")]
pub fn from_xml_with_options(source: impl AsRef<Path>, meta: Option<&Value>, layout: Option<&Value>, options: XmlOptions) -> Result<Value> {
    let path = source.as_ref();
    let data = std::fs::read(path).map_err(|error| Error::option_field("xml", format!("Cannot read {}: {error}", path.display())))?;
    from_xml_bytes(&data, meta, layout, &options)
}

/// Build a payload from XML text (feature `xml`).
#[cfg(feature = "xml")]
pub fn from_xml_str(text: &str, meta: Option<&Value>, layout: Option<&Value>, record_tag: Option<&str>) -> Result<Value> {
    let options = XmlOptions {
        record_tag: record_tag.map(str::to_string),
        ..XmlOptions::default()
    };
    from_xml_str_with_options(text, meta, layout, options)
}

/// Build a payload from XML text with explicit options (feature `xml`).
#[cfg(feature = "xml")]
pub fn from_xml_str_with_options(text: &str, meta: Option<&Value>, layout: Option<&Value>, options: XmlOptions) -> Result<Value> {
    from_xml_bytes(text.as_bytes(), meta, layout, &options)
}

/// Build a payload from any XML reader (feature `xml`).
#[cfg(feature = "xml")]
pub fn from_xml_reader<R: Read>(reader: R, meta: Option<&Value>, layout: Option<&Value>, record_tag: Option<&str>) -> Result<Value> {
    let options = XmlOptions {
        record_tag: record_tag.map(str::to_string),
        ..XmlOptions::default()
    };
    from_xml_reader_with_options(reader, meta, layout, options)
}

/// Build a payload from any XML reader with explicit options (feature `xml`).
#[cfg(feature = "xml")]
pub fn from_xml_reader_with_options<R: Read>(
    mut reader: R,
    meta: Option<&Value>,
    layout: Option<&Value>,
    options: XmlOptions,
) -> Result<Value> {
    let max_bytes = crate::payload::DEFAULT_MAX_BYTES;
    let mut data = Vec::new();
    reader
        .by_ref()
        .take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut data)
        .map_err(|error| Error::option_field("xml", format!("Cannot read XML input: {error}")))?;
    from_xml_bytes(&data, meta, layout, &options)
}

#[cfg(feature = "xml")]
fn from_xml_bytes(data: &[u8], meta: Option<&Value>, layout: Option<&Value>, options: &XmlOptions) -> Result<Value> {
    let max_bytes = crate::payload::DEFAULT_MAX_BYTES;
    if data.len() > max_bytes {
        return Err(Error::option_field(
            "xml",
            format!("XML input is {} bytes, exceeding the {max_bytes} byte limit", data.len()),
        ));
    }
    let contains = |needle: &[u8]| data.windows(needle.len()).any(|window| window == needle);
    if contains(b"<!DOCTYPE") || contains(b"<!ENTITY") {
        return Err(Error::option_field(
            "xml",
            "XML input with a DOCTYPE or entity declarations is not accepted",
        ));
    }
    let text = std::str::from_utf8(data).map_err(|error| Error::option_field("xml", format!("XML input is not valid UTF-8: {error}")))?;
    let document = roxmltree::Document::parse(text).map_err(|error| Error::option_field("xml", format!("Invalid XML: {error}")))?;
    let convert = |text: &str| {
        if options.coerce {
            convert_value(text)
        } else {
            Value::String(text.to_string())
        }
    };
    let mut records = Vec::new();
    for element in document.root_element().children().filter(|node| node.is_element()) {
        if options.record_tag.as_deref().is_some_and(|tag| element.tag_name().name() != tag) {
            continue;
        }
        let mut record = IndexMap::new();
        for attribute in element.attributes() {
            record.insert(format!("@{}", attribute.name()), convert(attribute.value()));
        }
        for child in element.children().filter(|node| node.is_element()) {
            let text = element_text(&child).trim().to_string();
            let value = if text.is_empty() { Value::Null } else { convert(&text) };
            record.insert(child.tag_name().name().to_string(), value);
        }
        records.push(Value::Object(record));
    }
    Ok(payload_from_records(records, meta, layout))
}

/// Concatenated text of an element and its descendants.
#[cfg(feature = "xml")]
fn element_text(node: &roxmltree::Node<'_, '_>) -> String {
    let mut text = String::new();
    for descendant in node.descendants() {
        if descendant.is_text() {
            if let Some(part) = descendant.text() {
                text.push_str(part);
            }
        }
    }
    text
}

#[cfg(test)]
mod tests;
