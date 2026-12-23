//! Report pipeline: prepare -> HTML -> (PDF). CSV/XLSX reuse the prepared shape.

#[cfg(feature = "pdf")]
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use indexmap::IndexMap;

use crate::charts::build_chart;
use crate::crosstab::build_crosstab;
#[cfg(test)]
use crate::crosstab::Crosstab;
use crate::error::{Error, Result};
use crate::formatting::normalize_footnote;
use crate::layout::{assign_report_footnotes, build_report, collect_footnotes, infer_layout, is_template_format, template_header_layout};
use crate::media::normalize_image_src;
use crate::payload::{normalize_payload, Limits, Meta, Payload};
#[cfg(test)]
use crate::pyops;
use crate::value::Value;

#[cfg(feature = "pdf")]
use crate::pdf::{
    default_footer, Margins, PageFormat, PdfAConformance, PdfBackend, PdfMetadata, PdfOptions, PdfProfile, PdfRenderRequest, PdfRenderer,
};

/// Prepared report: dataset, layout and normalized metadata.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct PreparedReport {
    /// Template-ready dataset.
    pub dataset: Value,
    /// Template-ready layout.
    pub layout: Value,
    /// Normalized metadata.
    pub meta: Meta,
}

fn footnotes_value(footnotes: &[(String, String)]) -> Value {
    Value::Array(
        footnotes
            .iter()
            .map(|(mark, text)| Value::Array(vec![Value::String(mark.clone()), Value::String(text.clone())]))
            .collect(),
    )
}

fn section_source(section: &IndexMap<String, Value>) -> Result<String> {
    match section.get("source") {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(source)) if source.is_empty() => Ok(String::new()),
        Some(Value::String(source)) => Ok(source.clone()),
        Some(_) => Err(Error::option_field("sections.source", "Invalid section source (must be a string)")),
    }
}

fn crosstab_footnotes(crosstab: &Value) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let Some(crosstab) = crosstab.as_object() else {
        return found;
    };
    for key in ["row_field", "col_field", "measure_field"] {
        let Some(note) = crosstab.get(key).and_then(|field| field.get("footnote")).and_then(Value::as_object) else {
            continue;
        };
        let Some(mark) = note.get("mark").and_then(Value::as_str) else {
            continue;
        };
        if mark.is_empty() || !seen.insert(mark.to_string()) {
            continue;
        }
        found.push((
            mark.to_string(),
            note.get("text").and_then(Value::as_str).unwrap_or_default().to_string(),
        ));
    }
    found
}

fn item_footnotes(items: &[Value]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in items {
        let Some(note) = item.get("footnote").and_then(Value::as_object) else {
            continue;
        };
        let Some(mark) = note.get("mark").and_then(Value::as_str) else {
            continue;
        };
        if mark.is_empty() || !seen.insert(mark.to_string()) {
            continue;
        }
        found.push((
            mark.to_string(),
            note.get("text").and_then(Value::as_str).unwrap_or_default().to_string(),
        ));
    }
    found
}

#[cfg(feature = "pdf")]
fn margin_value(value: Option<&Value>, default: &str) -> Result<String> {
    match value {
        None | Some(Value::Null) => Ok(default.to_string()),
        Some(Value::String(value)) if !value.trim().is_empty() => Ok(value.clone()),
        Some(Value::Int(value)) if *value >= 0 => Ok(format!("{value}in")),
        Some(Value::UInt(value)) => Ok(format!("{value}in")),
        Some(Value::Float(value)) if *value >= 0.0 => Ok(format!("{value}in")),
        Some(_) => Err(Error::option_field(
            "meta.page.margins",
            "Invalid page margin (expected a positive CSS length)",
        )),
    }
}

fn prepare_sections(sections: &[IndexMap<String, Value>], _meta: &Meta) -> Result<(Value, Value)> {
    let mut built: Vec<Value> = Vec::new();
    for section in sections {
        let section_type = section.get("type").and_then(Value::as_str).unwrap_or("table");
        if matches!(section_type, "table" | "crosstab") {
            match section.get("data") {
                None | Some(Value::Null) => {}
                Some(Value::Array(_)) => {}
                Some(_) => {
                    return Err(Error::option_field(
                        format!("sections.{section_type}.data"),
                        format!("Invalid {section_type} section data (must be a list of records)"),
                    ))
                }
            }
        }
        match section_type {
            "table" => {
                let data = section.get("data").and_then(Value::as_array).cloned().unwrap_or_default();
                let layout_raw = match section.get("layout") {
                    None | Some(Value::Null) => IndexMap::new(),
                    Some(Value::Object(object)) => object.clone(),
                    Some(_) => {
                        return Err(Error::option_field(
                            "sections.table.layout",
                            "Invalid table section layout (must be an object)",
                        ))
                    }
                };
                let (dataset, layout) = build_report(&data, &layout_raw)?;
                let mut entry = IndexMap::new();
                entry.insert("type".to_string(), Value::String("table".to_string()));
                entry.insert("title".to_string(), section.get("title").cloned().unwrap_or(Value::Null));
                entry.insert("dataset".to_string(), dataset);
                entry.insert("layout".to_string(), layout);
                if let Some(empty_text) = section.get("empty_text").and_then(Value::as_str) {
                    if !empty_text.is_empty() {
                        entry.insert("empty_text".to_string(), Value::String(empty_text.to_string()));
                    }
                }
                built.push(Value::Object(entry));
            }
            "text" => {
                let paragraphs = match section.get("paragraphs") {
                    Some(value) => value.clone(),
                    None => match section.get("body") {
                        Some(body) if !body.is_null() => Value::Array(vec![body.clone()]),
                        _ => Value::Array(Vec::new()),
                    },
                };
                let Some(paragraphs) = paragraphs.as_array() else {
                    return Err(Error::option_field(
                        "sections.text.paragraphs",
                        "Invalid text section (need paragraphs: [...])",
                    ));
                };
                if !paragraphs.iter().all(Value::is_string) {
                    return Err(Error::option_field(
                        "sections.text.paragraphs",
                        "Invalid text section (need paragraphs: [...])",
                    ));
                }
                let mut entry = IndexMap::new();
                entry.insert("type".to_string(), Value::String("text".to_string()));
                entry.insert("title".to_string(), section.get("title").cloned().unwrap_or(Value::Null));
                entry.insert("paragraphs".to_string(), Value::Array(paragraphs.clone()));
                built.push(Value::Object(entry));
            }
            "kpi" => {
                let Some(raw_items) = section.get("items").and_then(Value::as_array) else {
                    return Err(Error::option_field("sections.kpi.items", "Invalid kpi section (need items: [...])"));
                };
                let mut items = Vec::new();
                for (index, raw) in raw_items.iter().enumerate() {
                    let Some(raw) = raw.as_object() else {
                        return Err(Error::option_field(
                            "sections.kpi.items",
                            "Invalid kpi item (need at least a label)",
                        ));
                    };
                    if !raw.contains_key("label") {
                        return Err(Error::option_field(
                            "sections.kpi.items",
                            "Invalid kpi item (need at least a label)",
                        ));
                    }
                    let mut item = raw.clone();
                    if let Some(note) = item.get("footnote").cloned() {
                        let note = normalize_footnote(&note, &format!("kpi item {}", index + 1))?;
                        item.insert("footnote".to_string(), note.to_value());
                    }
                    items.push(Value::Object(item));
                }
                let mut entry = IndexMap::new();
                entry.insert("type".to_string(), Value::String("kpi".to_string()));
                entry.insert("title".to_string(), section.get("title").cloned().unwrap_or(Value::Null));
                entry.insert("items".to_string(), Value::Array(items));
                built.push(Value::Object(entry));
            }
            "chart" => {
                let chart_spec = match section.get("chart") {
                    Some(Value::Object(object)) => object.clone(),
                    _ => IndexMap::new(),
                };
                let title = section
                    .get("title")
                    .filter(|value| value.truthy())
                    .or_else(|| chart_spec.get("title"))
                    .cloned()
                    .unwrap_or(Value::Null);
                let svg = build_chart(&chart_spec)?;
                let svg_accessible = match title.as_str() {
                    Some(title) if !title.is_empty() => svg_with_title(&svg, title),
                    _ => svg.clone(),
                };
                let mut entry = IndexMap::new();
                entry.insert("type".to_string(), Value::String("chart".to_string()));
                entry.insert("title".to_string(), title);
                entry.insert("svg".to_string(), Value::String(svg));
                entry.insert("svg_accessible".to_string(), Value::String(svg_accessible));
                entry.insert("chart".to_string(), Value::Object(chart_spec));
                built.push(Value::Object(entry));
            }
            "crosstab" => {
                let spec = Value::Object(section.clone());
                let crosstab = build_crosstab(
                    section.get("data").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]),
                    &spec,
                )?;
                let mut entry = IndexMap::new();
                entry.insert("type".to_string(), Value::String("crosstab".to_string()));
                entry.insert("title".to_string(), section.get("title").cloned().unwrap_or(Value::Null));
                entry.insert("crosstab".to_string(), crosstab.to_value());
                built.push(Value::Object(entry));
            }
            "image" => {
                let src = normalize_image_src(section.get("src").unwrap_or(&Value::Null), "image section src")?;
                let alt = match section.get("alt") {
                    None | Some(Value::Null) => String::new(),
                    Some(Value::String(alt)) => alt.clone(),
                    Some(_) => {
                        return Err(Error::option_field(
                            "sections.image.alt",
                            "Invalid image section alt (must be a string)",
                        ))
                    }
                };
                let caption = match section.get("caption") {
                    None | Some(Value::Null) => String::new(),
                    Some(Value::String(caption)) => caption.clone(),
                    Some(_) => {
                        return Err(Error::option_field(
                            "sections.image.caption",
                            "Invalid image section caption (must be a string)",
                        ))
                    }
                };
                let width = match section.get("width") {
                    None | Some(Value::Null) => None,
                    Some(Value::Int(width)) if (16..=1600).contains(width) => Some(*width),
                    Some(Value::UInt(width)) if (16..=1600).contains(width) => Some(*width as i64),
                    Some(_) => {
                        return Err(Error::option_field(
                            "sections.image.width",
                            "Invalid image section width (must be an integer 16..1600)",
                        ))
                    }
                };
                let align = section.get("align").and_then(Value::as_str).unwrap_or("center");
                if !matches!(align, "left" | "center" | "right") {
                    return Err(Error::option_field(
                        "sections.image.align",
                        "Invalid image section align (expected left|center|right)",
                    ));
                }
                let mut entry = IndexMap::new();
                entry.insert("type".to_string(), Value::String("image".to_string()));
                entry.insert("title".to_string(), section.get("title").cloned().unwrap_or(Value::Null));
                entry.insert("src".to_string(), Value::String(src));
                entry.insert("alt".to_string(), Value::String(alt));
                entry.insert("caption".to_string(), Value::String(caption));
                entry.insert("width".to_string(), width.map(Value::Int).unwrap_or(Value::Null));
                entry.insert("align".to_string(), Value::String(align.to_string()));
                built.push(Value::Object(entry));
            }
            "toc" => {
                let mut entry = IndexMap::new();
                entry.insert("type".to_string(), Value::String("toc".to_string()));
                entry.insert("title".to_string(), section.get("title").cloned().unwrap_or(Value::Null));
                entry.insert("items".to_string(), Value::Array(Vec::new()));
                built.push(Value::Object(entry));
            }
            "html" => {
                let Some(html) = section.get("html").and_then(Value::as_str) else {
                    return Err(Error::option_field("sections.html", "Invalid html section (need html: \"...\")"));
                };
                let mut entry = IndexMap::new();
                entry.insert("type".to_string(), Value::String("html".to_string()));
                entry.insert("title".to_string(), section.get("title").cloned().unwrap_or(Value::Null));
                entry.insert("html".to_string(), Value::String(crate::text::sanitize_html(html)));
                built.push(Value::Object(entry));
            }
            other => {
                let _ = other;
                return Err(Error::option_field(
                    "sections.type",
                    "Unknown section type (expected table|text|kpi|chart|crosstab|image|toc|html)",
                ));
            }
        }
    }

    let mut anchors: Vec<Value> = Vec::new();
    let mut anchor_index = 0usize;
    for entry in &mut built {
        let Some(entry) = entry.as_object_mut() else {
            continue;
        };
        let has_title = entry.get("title").is_some_and(Value::truthy);
        let is_toc = entry.get("type").and_then(Value::as_str) == Some("toc");
        if has_title && !is_toc {
            anchor_index += 1;
            let anchor = format!("section-{anchor_index}");
            entry.insert("anchor".to_string(), Value::String(anchor.clone()));
            let mut item = IndexMap::new();
            item.insert("title".to_string(), entry.get("title").cloned().unwrap_or(Value::Null));
            item.insert("anchor".to_string(), Value::String(anchor));
            anchors.push(Value::Object(item));
        }
    }
    for entry in &mut built {
        let Some(entry) = entry.as_object_mut() else {
            continue;
        };
        if entry.get("type").and_then(Value::as_str) == Some("toc") {
            entry.insert("items".to_string(), Value::Array(anchors.clone()));
        }
    }
    for (entry, section) in built.iter_mut().zip(sections) {
        let source = section_source(section)?;
        if !source.is_empty() {
            if let Some(object) = entry.as_object_mut() {
                object.insert("source".to_string(), Value::String(source));
            }
        }
    }

    let mut layout_object = IndexMap::new();
    let mut header = IndexMap::new();
    header.insert("header".to_string(), Value::Array(Vec::new()));
    layout_object.insert("groups".to_string(), Value::Object(header));
    let mut layout = Value::Object(layout_object);
    assign_report_footnotes(&mut layout, Some(&mut built))?;

    for section in &mut built {
        let Some(object) = section.as_object_mut() else {
            continue;
        };
        let section_type = object.get("type").and_then(Value::as_str).unwrap_or("table").to_string();
        let footnotes = match section_type.as_str() {
            "table" => object.get("layout").map(collect_footnotes).unwrap_or_default(),
            "crosstab" => object.get("crosstab").map(crosstab_footnotes).unwrap_or_default(),
            "kpi" => object
                .get("items")
                .and_then(Value::as_array)
                .map(|items| item_footnotes(items))
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        object.insert("footnotes".to_string(), footnotes_value(&footnotes));
    }

    let mut dataset = IndexMap::new();
    dataset.insert("sections".to_string(), Value::Array(built));
    Ok((Value::Object(dataset), layout))
}

/// Build (dataset, layout, meta) from a normalized payload (shared by all outputs).
///
/// ```
/// use isis_report_lib::{prepare_report, ReportService, Value};
/// use serde_json::json;
///
/// let payload = Value::from_json(json!({
///     "meta": {"title": "Sales"},
///     "data": [{"name": "Pen", "total": 12.5}]
/// }));
/// let prepared = prepare_report(&payload, None)?;
/// assert_eq!(prepared.meta.title(), Some("Sales"));
///
/// let service = ReportService::new();
/// let html = service.render_html(&payload)?;
/// assert!(html.contains("Sales"));
/// # Ok::<(), isis_report_lib::Error>(())
/// ```
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all, fields(limits = operator_limits.is_some())))]
pub fn prepare_report(payload: &Value, operator_limits: Option<Limits>) -> Result<PreparedReport> {
    let payload: Payload = normalize_payload(payload, operator_limits)?;
    if let Some(sections) = &payload.sections {
        let (dataset, layout) = prepare_sections(sections, &payload.meta)?;
        return Ok(PreparedReport {
            dataset,
            layout,
            meta: payload.meta,
        });
    }

    let data = &payload.data;
    let layout_raw = payload.layout.as_ref().filter(|layout| !layout.is_empty());
    let (mut dataset, mut layout) = if let Some(layout_raw) = layout_raw {
        build_report(data, layout_raw)?
    } else if is_template_format(data) {
        let layout = template_header_layout(data)?;
        let mut dataset = IndexMap::new();
        dataset.insert("groups".to_string(), Value::Array(data.clone()));
        dataset.insert("summary".to_string(), Value::Null);
        (Value::Object(dataset), layout)
    } else {
        let layout = infer_layout(data);
        let groups: Vec<Value> = data
            .iter()
            .map(|row| {
                let mut fields = IndexMap::new();
                if let Some(object) = row.as_object() {
                    for (key, value) in object {
                        fields.insert(key.clone(), value.clone());
                    }
                } else {
                    fields.insert("value".to_string(), row.clone());
                }
                let mut item = IndexMap::new();
                item.insert("fields".to_string(), Value::Object(fields));
                Value::Object(item)
            })
            .collect();
        let mut dataset = IndexMap::new();
        dataset.insert("groups".to_string(), Value::Array(groups));
        dataset.insert("summary".to_string(), Value::Null);
        (Value::Object(dataset), layout)
    };
    assign_report_footnotes(&mut layout, None)?;
    let footnotes = collect_footnotes(&layout);
    if let Some(object) = layout.as_object_mut() {
        object.insert("footnotes".to_string(), footnotes_value(&footnotes));
    }
    if let Some(object) = dataset.as_object_mut() {
        object.entry("summary".to_string()).or_insert(Value::Null);
    }
    Ok(PreparedReport {
        dataset,
        layout,
        meta: payload.meta,
    })
}

/// Validate a payload and return a JSON summary of its prepared shape.
fn error_field(error: &Error) -> Option<&str> {
    match error {
        Error::Payload(detail)
        | Error::Layout(detail)
        | Error::Option(detail)
        | Error::Template(detail)
        | Error::Pdf(detail)
        | Error::Signature(detail) => detail.field.as_deref(),
        _ => None,
    }
}

fn validation_error_entry(error: &Error) -> Value {
    let mut entry = IndexMap::new();
    entry.insert("kind".to_string(), Value::String(format!("{:?}", error.kind()).to_lowercase()));
    if let Some(field) = error_field(error) {
        entry.insert("field".to_string(), Value::String(field.to_string()));
    }
    entry.insert("message".to_string(), Value::String(error.to_string()));
    Value::Object(entry)
}

fn effective_template_name(has_sections: bool, template_name: &str) -> String {
    if has_sections && template_name == "tabular.jinja" {
        "sections.jinja".to_string()
    } else {
        template_name.to_string()
    }
}

fn effective_limits(limits: Option<Limits>, payload: Option<&Value>) -> Limits {
    let operator = limits.unwrap_or_else(Limits::defaults);
    let payload_limits = payload
        .and_then(|payload| payload.get("meta"))
        .and_then(|meta| meta.get("limits"))
        .filter(|limits| !limits.is_null())
        .and_then(|limits| crate::payload::normalize_limits(limits).ok())
        .unwrap_or_default();
    operator.tightened_with(payload_limits)
}

fn template_validation_report(template_name: &str, template_dir: Option<&Path>, meta: &Value) -> (Value, Vec<Value>) {
    let mut template = IndexMap::new();
    template.insert("name".to_string(), Value::String(template_name.to_string()));
    let mut errors = Vec::new();
    match crate::rendering::lint_template(template_name, template_dir, meta) {
        Ok(lint) => {
            let valid = lint.unknown_variables.is_empty();
            template.insert("valid".to_string(), Value::Bool(valid));
            template.insert(
                "variables".to_string(),
                Value::Array(lint.variables.iter().cloned().map(Value::String).collect()),
            );
            template.insert(
                "unknown_variables".to_string(),
                Value::Array(lint.unknown_variables.iter().cloned().map(Value::String).collect()),
            );
            if !valid {
                let mut error = IndexMap::new();
                error.insert("kind".to_string(), Value::String("template".to_string()));
                error.insert("field".to_string(), Value::String("template.unknown_variables".to_string()));
                error.insert(
                    "message".to_string(),
                    Value::String(format!(
                        "Template {template_name:?} uses unknown variables: {}",
                        lint.unknown_variables.join(", ")
                    )),
                );
                errors.push(Value::Object(error));
            }
        }
        Err(error) => {
            template.insert("valid".to_string(), Value::Bool(false));
            template.insert("variables".to_string(), Value::Array(Vec::new()));
            template.insert("unknown_variables".to_string(), Value::Array(Vec::new()));
            let mut entry = IndexMap::new();
            entry.insert("kind".to_string(), Value::String("template".to_string()));
            entry.insert(
                "field".to_string(),
                Value::String(error_field(&error).unwrap_or("template").to_string()),
            );
            entry.insert("message".to_string(), Value::String(error.to_string()));
            errors.push(Value::Object(entry));
        }
    }
    (Value::Object(template), errors)
}

/// Validate a payload and the template that will render it, returning one
/// consolidated report with the payload summary, effective limits, template
/// variables/unknown variables and any validation errors.
pub(crate) fn validate_project_summary(
    payload: &Value,
    limits: Option<Limits>,
    template_name: &str,
    template_dir: Option<&Path>,
) -> Result<Value> {
    let prepared = prepare_report(payload, limits)?;
    let meta = prepared.meta.to_value();
    let (tables, summaries) = crate::tabular::collect_tables(&prepared.dataset, &prepared.layout, Some(&meta));
    let tables_json = tables
        .iter()
        .map(|table| {
            let mut entry = IndexMap::new();
            entry.insert("key".to_string(), Value::String(table.key.clone()));
            entry.insert("rows".to_string(), Value::Int(table.rows.len() as i64));
            entry.insert(
                "columns".to_string(),
                Value::Array(table.columns.iter().map(|column| Value::String(column.key.clone())).collect()),
            );
            Value::Object(entry)
        })
        .collect();
    let sections = prepared
        .dataset
        .get("sections")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    let effective_template = effective_template_name(prepared.dataset.get("sections").is_some(), template_name);
    let (template, errors) = template_validation_report(&effective_template, template_dir, &meta);
    let mut summary = IndexMap::new();
    summary.insert("valid".to_string(), Value::Bool(errors.is_empty()));
    summary.insert("title".to_string(), meta.get("title").cloned().unwrap_or(Value::Null));
    summary.insert("locale".to_string(), Value::String(prepared.meta.locale()));
    summary.insert("tables".to_string(), Value::Array(tables_json));
    summary.insert("summary".to_string(), Value::Int(summaries.len() as i64));
    summary.insert("sections".to_string(), Value::Int(sections as i64));
    summary.insert("limits".to_string(), effective_limits(limits, Some(payload)).to_value());
    summary.insert("template".to_string(), template);
    summary.insert("errors".to_string(), Value::Array(errors));
    Ok(Value::Object(summary))
}

/// Build a consolidated failure report when the payload cannot be prepared.
/// Template errors are still collected when the template can be linted from
/// the raw metadata, so CI receives all findings in one JSON document.
pub(crate) fn validation_failure_report(
    payload: Option<&Value>,
    error: &Error,
    limits: Option<Limits>,
    template_name: &str,
    template_dir: Option<&Path>,
) -> Value {
    let meta = payload
        .and_then(|payload| payload.get("meta"))
        .filter(|meta| meta.is_object())
        .cloned()
        .unwrap_or(Value::Null);
    let has_sections = payload.and_then(|payload| payload.get("sections")).is_some();
    let effective_template = effective_template_name(has_sections, template_name);
    let (template, template_errors) = template_validation_report(&effective_template, template_dir, &meta);
    let mut errors = vec![validation_error_entry(error)];
    errors.extend(template_errors);
    let mut summary = IndexMap::new();
    summary.insert("valid".to_string(), Value::Bool(false));
    summary.insert("title".to_string(), meta.get("title").cloned().unwrap_or(Value::Null));
    summary.insert("locale".to_string(), meta.get("locale").cloned().unwrap_or(Value::Null));
    summary.insert("tables".to_string(), Value::Array(Vec::new()));
    summary.insert("summary".to_string(), Value::Int(0));
    let sections = payload
        .and_then(|payload| payload.get("sections"))
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    summary.insert("sections".to_string(), Value::Int(sections as i64));
    summary.insert("limits".to_string(), effective_limits(limits, payload).to_value());
    summary.insert("template".to_string(), template);
    summary.insert("errors".to_string(), Value::Array(errors));
    Value::Object(summary)
}

/// Default pipeline service.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ReportService {
    /// Custom template directory.
    pub template_dir: Option<PathBuf>,
    /// Template name.
    pub template_name: String,
    /// Inline CSS (requires the `email` feature).
    pub inline_css: bool,
    /// Add the interactive table filter/sort script to the HTML.
    pub interactive: bool,
    /// Operator quotas.
    pub limits: Option<Limits>,
    /// Explicit PDF options. When `None`, `meta.page` drives the page format,
    /// orientation and margins (matching the Python service).
    #[cfg(feature = "pdf")]
    pub pdf_options: Option<PdfOptions>,
}

impl Default for ReportService {
    fn default() -> Self {
        Self {
            template_dir: None,
            template_name: "tabular.jinja".to_string(),
            inline_css: false,
            interactive: false,
            limits: None,
            #[cfg(feature = "pdf")]
            pdf_options: None,
        }
    }
}

impl ReportService {
    /// Create a service with defaults.
    pub fn new() -> Self {
        Self::default()
    }

    /// Use a custom template directory.
    pub fn with_template_dir(mut self, directory: impl Into<PathBuf>) -> Self {
        self.template_dir = Some(directory.into());
        self
    }

    /// Select the template name.
    pub fn with_template_name(mut self, name: impl Into<String>) -> Self {
        self.template_name = name.into();
        self
    }

    /// Enable inline CSS. Requires the `email` feature.
    pub fn with_inline_css(mut self, inline_css: bool) -> Self {
        self.inline_css = inline_css;
        self
    }

    /// Enable the interactive table filter/sort script in the HTML output.
    pub fn with_interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }

    /// Apply operator quotas.
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = Some(limits);
        self
    }

    /// Override the PDF options resolved from `meta.page`.
    #[cfg(feature = "pdf")]
    pub fn with_pdf_options(mut self, options: PdfOptions) -> Self {
        self.pdf_options = Some(options);
        self
    }

    /// Resolve the effective PDF options: `meta.page` first, then explicit
    /// `pdf_options`, then the localized default footer.
    #[cfg(feature = "pdf")]
    pub fn resolve_pdf_options(&self, meta: &Meta) -> Result<PdfOptions> {
        // Python `_page_pdf_options` turns bookmarks on by default.
        let mut options = PdfOptions {
            outline: true,
            ..PdfOptions::default()
        };

        if let Some(page) = meta.page() {
            if let Some(size) = page.get("size") {
                let size = size
                    .as_str()
                    .ok_or_else(|| Error::option_field("meta.page.size", "Invalid page size (must be a string such as A4)"))?;
                options.format = size
                    .parse::<PageFormat>()
                    .map_err(|error| Error::option_field("meta.page.size", error.to_string()))?;
            }
            match page.get("orientation").and_then(Value::as_str) {
                None | Some("portrait") => {}
                Some("landscape") => options.landscape = true,
                Some(_) => {
                    return Err(Error::option_field(
                        "meta.page.orientation",
                        "Invalid page orientation (expected portrait|landscape)",
                    ))
                }
            }
            if let Some(margins) = page.get("margins") {
                let margins = margins
                    .as_object()
                    .ok_or_else(|| Error::option_field("meta.page.margins", "Invalid page margins (must be an object)"))?;
                options.margin = Margins {
                    top: margin_value(margins.get("top"), ".15in")?,
                    bottom: margin_value(margins.get("bottom"), ".4in")?,
                    left: margin_value(margins.get("left"), ".15in")?,
                    right: margin_value(margins.get("right"), ".15in")?,
                };
            }
        }

        if let Some(explicit) = &self.pdf_options {
            options = explicit.clone();
        }
        options.backend = options
            .resolve_backend()
            .map_err(|error| Error::pdf_field("backend", error.to_string()))?;

        if options.backend != PdfBackend::ExternalWeasyPrint && options.display_header_footer && options.footer_template.is_none() {
            options.footer_template = Some(default_footer(meta.printed_at_text().as_deref(), &meta.locale()));
        }
        if options.backend == PdfBackend::ExternalWeasyPrint {
            if options.header_template.is_none() && options.footer_template.is_none() {
                // WeasyPrint has no Playwright header/footer templates.
                options.display_header_footer = false;
            }
            if options.weasyprint_footer_left.is_none() {
                if let Some(printed_at) = meta.printed_at_text() {
                    let (label, _, _) = crate::pdf::footer_labels(&meta.locale());
                    options.weasyprint_footer_left = Some(format!("{label} {printed_at}"));
                }
            }
        }
        Ok(options)
    }

    /// Resolve the metadata passed to the renderer; the WeasyPrint shim does
    /// not post-process metadata, attachments or encryption (parity with the
    /// Python backend validation).
    #[cfg(feature = "pdf")]
    fn resolve_render_metadata(profile: &PdfProfile, options: &PdfOptions, meta: &Meta) -> Result<PdfMetadata> {
        if options.backend == PdfBackend::ExternalWeasyPrint {
            if profile.metadata.as_ref().is_some_and(|metadata| !metadata.is_empty()) {
                return Err(Error::pdf_field(
                    "metadata",
                    "WeasyPrint backend does not support PDF metadata overrides",
                ));
            }
            if !profile.attachments.is_empty() {
                return Err(Error::pdf_field(
                    "attachments",
                    "WeasyPrint backend does not support PDF attachments",
                ));
            }
            if profile.encryption.is_some() {
                return Err(Error::pdf_field("encryption", "WeasyPrint backend does not support PDF encryption"));
            }
            return Ok(PdfMetadata::default());
        }
        Ok(profile.resolved_metadata(meta))
    }

    /// Render HTML from an already prepared report, applying this service's
    /// template, inline-CSS and section-template settings.
    pub fn render_prepared_html(&self, prepared: &PreparedReport) -> Result<String> {
        self.render_prepared_html_with_accessibility(prepared, false)
    }

    #[cfg(feature = "pdf")]
    fn toc_titles(prepared: &PreparedReport) -> BTreeMap<String, String> {
        let mut titles = BTreeMap::new();
        let Some(sections) = prepared.dataset.get("sections").and_then(Value::as_array) else {
            return titles;
        };
        for section in sections {
            if section.get("type").and_then(Value::as_str) != Some("toc") {
                continue;
            }
            let Some(items) = section.get("items").and_then(Value::as_array) else {
                continue;
            };
            for item in items {
                if let (Some(anchor), Some(title)) = (
                    item.get("anchor").and_then(Value::as_str),
                    item.get("title").and_then(Value::as_str),
                ) {
                    if !anchor.is_empty() && !title.is_empty() {
                        titles.insert(anchor.to_string(), title.to_string());
                    }
                }
            }
        }
        titles
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all, fields(template = %self.template_name, accessible)))]
    fn render_prepared_html_with_accessibility(&self, prepared: &PreparedReport, accessible: bool) -> Result<String> {
        let mut template_name = self.template_name.clone();
        if prepared.dataset.get("sections").is_some() && template_name == "tabular.jinja" {
            template_name = "sections.jinja".to_string();
        }
        crate::rendering::render_report_html_with_accessibility(
            &prepared.dataset,
            &prepared.layout,
            &prepared.meta.to_value(),
            &template_name,
            self.template_dir.as_deref(),
            self.inline_css,
            accessible,
            self.interactive,
        )
    }

    /// Render a PDF from an already prepared report with an explicit profile
    /// through the given renderer.
    #[cfg(feature = "pdf")]
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip_all, fields(pdf_a = ?profile.pdf_a, pdf_ua = profile.pdf_ua, pdf_ua2 = profile.pdf_ua2))
    )]
    pub fn render_pdf_prepared_with_profile(
        &self,
        prepared: &PreparedReport,
        options: &PdfOptions,
        profile: &PdfProfile,
        renderer: &dyn PdfRenderer,
    ) -> Result<Vec<u8>> {
        let html = self.render_prepared_html_with_accessibility(
            prepared,
            profile.is_pdf_ua() || profile.pdf_a.is_some_and(PdfAConformance::is_level_a),
        )?;
        let metadata = Self::resolve_render_metadata(profile, options, &prepared.meta)?;
        let toc_titles = Self::toc_titles(prepared);
        std::thread::scope(|scope| {
            scope
                .spawn(|| -> std::result::Result<Vec<u8>, String> {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|error| format!("Cannot start the PDF runtime: {error}"))?;
                    let request = PdfRenderRequest {
                        html: &html,
                        options,
                        metadata: &metadata,
                        pdf_ua: profile.pdf_ua,
                        pdf_ua2: profile.pdf_ua2,
                        pdf_a: profile.pdf_a,
                        attachments: &profile.attachments,
                        toc: &toc_titles,
                        encryption: profile.encryption.as_ref(),
                    };
                    runtime.block_on(renderer.render_async(request)).map_err(|error| error.to_string())
                })
                .join()
        })
        .map_err(|_| Error::pdf_field("worker", "PDF worker thread panicked"))?
        .map_err(|message| Error::pdf_field("pdf", message))
    }

    /// Render a PDF from an already prepared report without blocking, with an
    /// explicit profile and renderer.
    #[cfg(feature = "pdf")]
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip_all, fields(pdf_a = ?profile.pdf_a, pdf_ua = profile.pdf_ua, pdf_ua2 = profile.pdf_ua2))
    )]
    pub async fn render_pdf_prepared_with_profile_async(
        &self,
        prepared: &PreparedReport,
        options: &PdfOptions,
        profile: &PdfProfile,
        renderer: &dyn PdfRenderer,
    ) -> Result<Vec<u8>> {
        let html = self.render_prepared_html_with_accessibility(
            prepared,
            profile.is_pdf_ua() || profile.pdf_a.is_some_and(PdfAConformance::is_level_a),
        )?;
        let metadata = Self::resolve_render_metadata(profile, options, &prepared.meta)?;
        let toc_titles = Self::toc_titles(prepared);
        let request = PdfRenderRequest {
            html: &html,
            options,
            metadata: &metadata,
            pdf_ua: profile.pdf_ua,
            pdf_ua2: profile.pdf_ua2,
            pdf_a: profile.pdf_a,
            attachments: &profile.attachments,
            toc: &toc_titles,
            encryption: profile.encryption.as_ref(),
        };
        renderer
            .render_async(request)
            .await
            .map_err(|error| Error::pdf_field("backend", error.to_string()))
    }

    /// Validate and shape a payload with this service's quotas.
    pub fn prepare(&self, payload: &Value) -> Result<PreparedReport> {
        prepare_report(payload, self.limits)
    }

    /// Render HTML with this service's template settings.
    pub fn render_html(&self, payload: &Value) -> Result<String> {
        let prepared = self.prepare(payload)?;
        self.render_prepared_html(&prepared)
    }
}

/// Python-compatible alias.
pub type TabularReportService = ReportService;

/// Convenience helper used by tests and embedders.
#[cfg(test)]
pub fn meta_value(meta: &Meta) -> Value {
    meta.to_value()
}

/// Convenience helper for callers that already have a `Crosstab`.
#[cfg(test)]
pub fn crosstab_value(crosstab: &Crosstab) -> Value {
    crosstab.to_value()
}

/// Validate a section source without building the section.
#[cfg(test)]
pub fn validate_section_source(section: &IndexMap<String, Value>) -> Result<String> {
    section_source(section)
}

/// Python-like text for diagnostics.
#[cfg(test)]
pub fn value_text(value: &Value) -> String {
    pyops::py_str(value)
}

fn svg_with_title(svg: &str, title: &str) -> String {
    let escaped = title.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    svg.replacen('>', &format!("><title>{escaped}</title>"), 1)
}

/// Template directory validation used by the API layer.
#[cfg(test)]
pub fn validate_template_dir(directory: Option<&Path>) -> Result<Option<PathBuf>> {
    match directory {
        None => Ok(None),
        Some(directory) if directory.is_dir() => Ok(Some(directory.to_path_buf())),
        Some(directory) => Err(Error::TemplateDirNotFound(directory.to_path_buf())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn value(value: serde_json::Value) -> Value {
        Value::from_json(value)
    }

    #[cfg(feature = "tracing")]
    #[test]
    fn prepare_report_emits_a_tracing_span() {
        use std::sync::{Arc, Mutex};

        struct Recorder(Arc<Mutex<Vec<String>>>);

        impl tracing::Subscriber for Recorder {
            fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
                true
            }
            fn new_span(&self, span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
                let mut names = self.0.lock().unwrap();
                names.push(span.metadata().name().to_string());
                tracing::span::Id::from_u64(names.len() as u64)
            }
            fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
            fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
            fn event(&self, _: &tracing::Event<'_>) {}
            fn enter(&self, _: &tracing::span::Id) {}
            fn exit(&self, _: &tracing::span::Id) {}
        }

        let names = Arc::new(Mutex::new(Vec::new()));
        // A global subscriber keeps the callsite interest stable while other
        // tests run in parallel.
        let _ = tracing::subscriber::set_global_default(Recorder(Arc::clone(&names)));
        tracing::callsite::rebuild_interest_cache();
        let payload = value(json!({"meta": {"title": "T"}, "data": [{"a": 1}]}));
        prepare_report(&payload, None).unwrap();
        assert!(names.lock().unwrap().iter().any(|name| name == "prepare_report"));
    }

    #[test]
    fn prepares_tabular_report() {
        let payload = value(json!({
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
        let prepared = prepare_report(&payload, None).unwrap();
        assert!(prepared.dataset.get("groups").is_some());
        assert!(prepared.layout.get("footnotes").is_some());
        assert_eq!(prepared.meta.title(), Some("Order"));
    }

    #[test]
    fn prepares_sections_and_toc() {
        let payload = value(json!({
            "meta": {"title": "Board Pack"},
            "sections": [
                {"type": "toc", "title": "Contents"},
                {"type": "text", "title": "Intro", "paragraphs": ["Hello."]},
                {"type": "kpi", "title": "Totals", "items": [{"label": "Orders", "value": 42}]}
            ]
        }));
        let prepared = prepare_report(&payload, None).unwrap();
        let sections = prepared.dataset.get("sections").and_then(Value::as_array).unwrap();
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[1].get("anchor").and_then(Value::as_str), Some("section-1"));
        let toc_items = sections[0].get("items").and_then(Value::as_array).unwrap();
        assert_eq!(toc_items.len(), 2);
        #[cfg(feature = "pdf")]
        {
            let titles = ReportService::toc_titles(&prepared);
            assert_eq!(titles.get("section-1").map(String::as_str), Some("Intro"));
            assert_eq!(titles.get("section-2").map(String::as_str), Some("Totals"));
        }
    }

    #[test]
    fn section_helpers_and_validation_edges() {
        let crosstab = value(json!({
            "row_field": {"footnote": {"mark": "*", "text": "Rows"}},
            "col_field": {"footnote": {"mark": "*", "text": "Duplicate"}},
            "measure_field": {"footnote": {"mark": "", "text": "Empty"}},
        }));
        assert_eq!(crosstab_footnotes(&crosstab), vec![("*".to_string(), "Rows".to_string())]);
        assert!(crosstab_footnotes(&Value::Null).is_empty());

        let items = vec![
            value(json!({"label": "A", "footnote": {"mark": "*", "text": "One"}})),
            value(json!({"label": "B", "footnote": {"mark": "*", "text": "Two"}})),
            value(json!({"label": "C"})),
        ];
        assert_eq!(item_footnotes(&items).len(), 1);

        #[cfg(feature = "pdf")]
        {
            assert_eq!(margin_value(None, "1in").unwrap(), "1in");
            assert_eq!(margin_value(Some(&Value::Int(2)), "1in").unwrap(), "2in");
            assert_eq!(margin_value(Some(&Value::UInt(3)), "1in").unwrap(), "3in");
            assert_eq!(margin_value(Some(&Value::Float(0.5)), "1in").unwrap(), "0.5in");
            assert!(margin_value(Some(&Value::Bool(true)), "1in").is_err());
            assert!(margin_value(Some(&Value::Int(-1)), "1in").is_err());
        }

        let meta = Meta::new();
        let body = value(json!({"type": "text", "title": "Body", "body": "Paragraph"}))
            .as_object()
            .unwrap()
            .clone();
        let (dataset, _) = prepare_sections(&[body], &meta).unwrap();
        assert!(dataset.get("sections").is_some());

        for section in [
            json!({"type": "text", "body": null}),
            json!({"type": "kpi", "items": [{"label": "A", "footnote": "Note"}]}),
            json!({"type": "image", "width": 120, "src": "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=="}),
        ] {
            let section = value(section).as_object().unwrap().clone();
            prepare_sections(&[section], &meta).unwrap();
        }

        #[cfg(feature = "pdf")]
        {
            let page = Meta::new().with_meta("page", Value::from_json(json!({"orientation": "diagonal"})));
            let error = ReportService::new().resolve_pdf_options(&page).unwrap_err();
            assert!(error.to_string().contains("orientation"), "{error}");

            let options = PdfOptions {
                backend: PdfBackend::ExternalWeasyPrint,
                display_header_footer: true,
                ..PdfOptions::default()
            };
            let service = ReportService {
                pdf_options: Some(options),
                ..ReportService::default()
            };
            assert!(!service.resolve_pdf_options(&Meta::new()).unwrap().display_header_footer);

            let options = PdfOptions {
                backend: PdfBackend::ExternalWeasyPrint,
                ..PdfOptions::default()
            };
            let service = ReportService {
                pdf_options: Some(options),
                ..ReportService::default()
            };
            let meta = Meta::new()
                .with_meta("printed_at", Value::String("2024-01-01 10:00".to_string()))
                .with_meta("locale", Value::String("en-US".to_string()));
            let resolved = service.resolve_pdf_options(&meta).unwrap();
            assert_eq!(resolved.weasyprint_footer_left.as_deref(), Some("Printed on 2024-01-01 10:00"));
            assert!(resolved.footer_template.is_none());
            assert!(!resolved.display_header_footer);

            let profile = PdfProfile::new().with_metadata(PdfMetadata::new().with_title("Override"));
            let error = ReportService::resolve_render_metadata(&profile, &resolved, &meta).unwrap_err();
            assert!(error.to_string().contains("metadata"), "{error}");
            let profile = PdfProfile::new().with_encryption(crate::pdf::PdfEncryption::new("user", "owner"));
            let error = ReportService::resolve_render_metadata(&profile, &resolved, &meta).unwrap_err();
            assert!(error.to_string().contains("encryption"), "{error}");
            let profile = PdfProfile::new().with_attachment(crate::pdf::PdfAttachment::new("a.txt", "text/plain", b"x".to_vec()));
            let error = ReportService::resolve_render_metadata(&profile, &resolved, &meta).unwrap_err();
            assert!(error.to_string().contains("attachments"), "{error}");
            let profile = PdfProfile::new();
            let metadata = ReportService::resolve_render_metadata(&profile, &resolved, &meta).unwrap();
            assert!(metadata.is_empty());
            assert!(ReportService::new().with_interactive(true).interactive);
        }

        #[cfg(feature = "pdf")]
        {
            let prepared = PreparedReport {
                dataset: value(json!({"sections": [
                    {"type": "text"},
                    {"type": "toc"},
                    {"type": "toc", "items": [{"anchor": "", "title": "T"}, {"anchor": "a", "title": ""}, {"anchor": "b", "title": "B"}]}
                ]})),
                layout: Value::Null,
                meta: Meta::new(),
            };
            let titles = ReportService::toc_titles(&prepared);
            assert_eq!(titles.get("b").map(String::as_str), Some("B"));
            assert_eq!(titles.len(), 1);
        }

        let invalid = [
            json!({"type": "text", "paragraphs": [1]}),
            json!({"type": "kpi", "items": [{"value": 1}]}),
            json!({"type": "kpi", "items": [1]}),
            json!({"type": "kpi", "items": [{"label": "A", "footnote": ""}]}),
            json!({"type": "image", "src": "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==", "alt": 1}),
            json!({"type": "unknown"}),
        ];
        for section in invalid {
            let section = value(section).as_object().unwrap().clone();
            assert!(prepare_sections(&[section], &meta).is_err());
        }
    }

    #[test]
    fn renders_html_through_service() {
        let payload = value(json!({"meta": {"title": "T"}, "data": [{"a": 1}]}));
        let html = ReportService::new().render_html(&payload).unwrap();
        assert!(html.contains("T"));
        assert!(html.contains("1"));
    }

    #[test]
    fn quotas_apply_in_prepare() {
        let payload = value(json!({"meta": {"title": "T", "limits": {"max_rows": 1}}, "data": [{"a": 1}, {"a": 2}]}));
        assert!(prepare_report(&payload, None).is_err());
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn resolves_pdf_page_options_from_meta() {
        let payload = value(json!({
            "meta": {
                "title": "T",
                "locale": "en-US",
                "printed_at": "2026-12-02 10:00",
                "page": {
                    "size": "Letter",
                    "orientation": "landscape",
                    "margins": {"top": "1cm", "bottom": ".5in", "left": "10mm", "right": "20px"}
                }
            },
            "data": [{"a": 1}]
        }));
        let prepared = prepare_report(&payload, None).unwrap();
        let options = ReportService::default().resolve_pdf_options(&prepared.meta).unwrap();
        assert_eq!(options.format, crate::pdf_backend::PageFormat::Letter);
        assert!(options.landscape);
        assert!(options.outline);
        assert_eq!(options.margin.top, "1cm");
        assert_eq!(options.margin.bottom, ".5in");
        assert_eq!(options.margin.left, "10mm");
        assert_eq!(options.margin.right, "20px");
        let footer = options.footer_template.unwrap();
        assert!(footer.contains("Printed on 2026-12-02 10:00"));
        assert!(footer.contains("Page"));
    }

    #[test]
    fn helpers_builders_and_section_errors() {
        let empty = IndexMap::new();
        assert_eq!(validate_section_source(&empty).unwrap(), "");
        let null = IndexMap::from([("source".to_string(), Value::Null)]);
        assert_eq!(validate_section_source(&null).unwrap(), "");
        let text = IndexMap::from([("source".to_string(), Value::String("x".into()))]);
        assert_eq!(validate_section_source(&text).unwrap(), "x");
        let bad = IndexMap::from([("source".to_string(), Value::Int(1))]);
        assert!(validate_section_source(&bad).is_err());

        let directory = tempfile::tempdir().unwrap();
        assert!(validate_template_dir(None).unwrap().is_none());
        assert_eq!(
            validate_template_dir(Some(directory.path())).unwrap().as_deref(),
            Some(directory.path())
        );
        assert!(validate_template_dir(Some(&directory.path().join("missing"))).is_err());

        let limits = Limits {
            max_rows: Some(2),
            max_bytes: Some(3),
        };
        let service = ReportService::new()
            .with_template_dir(directory.path())
            .with_template_name("custom.jinja")
            .with_inline_css(true)
            .with_limits(limits);
        assert_eq!(service.template_name, "custom.jinja");
        assert_eq!(service.template_dir.as_deref(), Some(directory.path()));
        assert!(service.inline_css);
        assert_eq!(service.limits, Some(limits));
        #[cfg(feature = "pdf")]
        {
            let service = service.with_pdf_options(PdfOptions::default());
            assert!(service.pdf_options.is_some());
        }

        assert_eq!(value_text(&Value::Null), "None");
        let meta = normalize_payload(&value(json!({"meta": {"title": "T"}, "data": []})), None)
            .unwrap()
            .meta;
        assert_eq!(meta_value(&meta).get("title").and_then(Value::as_str), Some("T"));
        let crosstab = build_crosstab(
            &[value(json!({"r": "a", "c": "b", "v": 1}))],
            &value(json!({"rows": "r", "columns": "c", "measure": "v"})),
        )
        .unwrap();
        assert!(crosstab_value(&crosstab).get("row_headers").is_some());

        for payload in [
            json!({"meta": {"title": "T"}, "sections": [{"type": "text", "paragraphs": "x"}]}),
            json!({"meta": {"title": "T"}, "sections": [{"type": "text", "paragraphs": [1]}]}),
            json!({"meta": {"title": "T"}, "sections": [{"type": "text", "body": 1}]}),
            json!({"meta": {"title": "T"}, "sections": [{"type": "kpi", "items": [{"value": 1}]}]}),
            json!({"meta": {"title": "T"}, "sections": [{"type": "kpi", "items": "x"}]}),
            json!({"meta": {"title": "T"}, "sections": [{"type": "table", "layout": 1, "data": []}]}),
            json!({"meta": {"title": "T"}, "sections": [{"type": "unknown"}]}),
            json!({"meta": {"title": "T"}, "sections": [{"type": "table", "source": 1, "data": []}]}),
        ] {
            assert!(
                prepare_report(&value(payload), Some(Limits::none())).is_err(),
                "accepted invalid section"
            );
        }

        let text_body = value(json!({
            "meta": {"title": "T"},
            "sections": [{"type": "text", "title": "Body", "body": "Plain body"}]
        }));
        let prepared = prepare_report(&text_body, Some(Limits::none())).unwrap();
        let sections = prepared.dataset.get("sections").and_then(Value::as_array).unwrap();
        let paragraphs = sections[0].get("paragraphs").and_then(Value::as_array).unwrap();
        assert_eq!(paragraphs[0].as_str(), Some("Plain body"));

        let empty_text = value(json!({
            "meta": {"title": "T"},
            "sections": [{"type": "table", "title": "Empty", "data": [], "empty_text": "No rows"}]
        }));
        let prepared = prepare_report(&empty_text, Some(Limits::none())).unwrap();
        let sections = prepared.dataset.get("sections").and_then(Value::as_array).unwrap();
        assert_eq!(sections[0].get("empty_text").and_then(Value::as_str), Some("No rows"));

        let with_source = value(json!({
            "meta": {"title": "T"},
            "sections": [{"type": "text", "title": "Body", "paragraphs": ["Hi"], "source": "ERP"}]
        }));
        let prepared = prepare_report(&with_source, Some(Limits::none())).unwrap();
        let sections = prepared.dataset.get("sections").and_then(Value::as_array).unwrap();
        assert_eq!(sections[0].get("source").and_then(Value::as_str), Some("ERP"));

        let notes = crosstab_footnotes(&value(json!({
            "row_field": {"footnote": {"mark": ""}},
            "col_field": {"footnote": {"text": "no mark"}},
            "measure_field": {"footnote": {"mark": "*", "text": "Measure"}}
        })));
        assert_eq!(notes, vec![("*".to_string(), "Measure".to_string())]);
        let notes = item_footnotes(&[
            value(json!({"footnote": {"mark": ""}})),
            value(json!({"footnote": {"text": "no mark"}})),
            value(json!({"footnote": {"mark": "#", "text": "Item"}})),
        ]);
        assert_eq!(notes, vec![("#".to_string(), "Item".to_string())]);
        let entry = validation_error_entry(&Error::layout_field("layout.x", "bad layout"));
        assert_eq!(entry.get("field").and_then(Value::as_str), Some("layout.x"));
        let entry = validation_error_entry(&Error::pdf_field("pdf", "bad pdf"));
        assert_eq!(entry.get("field").and_then(Value::as_str), Some("pdf"));
        assert!(error_field(&Error::message("plain")).is_none());
        #[cfg(feature = "pdf")]
        {
            assert_eq!(margin_value(Some(&Value::Null), "1in").unwrap(), "1in");
            assert_eq!(margin_value(Some(&Value::UInt(2)), "1in").unwrap(), "2in");
            let source = PreparedReport {
                dataset: value(json!({"sections": [
                    {"type": "chart", "title": "", "chart": {"title": "Spec title", "kind": "bar", "labels": ["A"], "values": [1]}},
                    {"type": "kpi", "items": [{"label": "A", "value": 1}]},
                    {"type": "table", "title": "T", "data": []}
                ]})),
                layout: Value::Null,
                meta: Meta::new(),
            };
            let titles = ReportService::toc_titles(&source);
            assert!(titles.is_empty());
        }
    }

    #[test]
    fn chart_sections_carry_an_accessible_svg() {
        let payload = value(json!({
            "meta": {"title": "T"},
            "sections": [{"type": "chart", "title": "Revenue < Q3", "chart": {"kind": "bar", "labels": ["A"], "values": [1]}}]
        }));
        let prepared = prepare_report(&payload, Some(Limits::none())).unwrap();
        let sections = prepared.dataset.get("sections").and_then(Value::as_array).unwrap();
        let svg = sections[0].get("svg").and_then(Value::as_str).unwrap();
        assert!(!svg.contains("<title>"), "{svg}");
        let accessible = sections[0].get("svg_accessible").and_then(Value::as_str).unwrap();
        assert!(accessible.contains("<title>Revenue &lt; Q3</title>"), "{accessible}");

        let payload = value(json!({
            "meta": {"title": "T"},
            "sections": [{"type": "chart", "chart": {"kind": "bar", "labels": ["A"], "values": [1]}}]
        }));
        let prepared = prepare_report(&payload, Some(Limits::none())).unwrap();
        let sections = prepared.dataset.get("sections").and_then(Value::as_array).unwrap();
        assert_eq!(
            sections[0].get("svg").and_then(Value::as_str),
            sections[0].get("svg_accessible").and_then(Value::as_str)
        );
    }

    #[cfg(feature = "pdf")]
    #[test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    fn service_pdf_paths_generate_real_pdfs() {
        let payload = value(json!({"meta": {"title": "Service PDF"}, "data": [{"a": 1}]}));
        let service = ReportService::new();
        let pdf = service.generate_pdf(&payload).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        let document = lopdf::Document::load_mem(&pdf).unwrap();
        let info_reference = document.trailer.get(b"Info").unwrap().as_reference().unwrap();
        let info = document.get_object(info_reference).unwrap().as_dict().unwrap();
        assert_eq!(
            String::from_utf8_lossy(info.get(b"Title").unwrap().as_str().unwrap()),
            "Service PDF"
        );

        let prepared = service.prepare(&payload).unwrap();
        let options = service.resolve_pdf_options(&prepared.meta).unwrap();
        let pdf = service.generate_pdf_prepared(&prepared, &options).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));

        let pdf = futures::executor::block_on(service.generate_pdf_async(&payload)).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        let pdf = futures::executor::block_on(service.generate_pdf_prepared_async(&prepared, &options)).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        crate::pdf_backend::shutdown_pdf_pool();
    }

    #[test]
    fn validate_project_summary_checks_template_and_limits() {
        let payload = value(json!({"meta":{"title":"T"},"layout":{"a":{"label":"A"}},"data":[{"a":1},{"a":2}]}));
        let limits = Limits {
            max_rows: Some(100),
            max_bytes: Some(4096),
        };
        let summary = validate_project_summary(&payload, Some(limits), "tabular.jinja", None)
            .unwrap()
            .to_json();
        assert_eq!(summary["valid"], true);
        assert_eq!(summary["title"], "T");
        assert_eq!(summary["limits"]["max_rows"], 100);
        assert_eq!(summary["limits"]["max_bytes"], 4096);
        assert_eq!(summary["template"]["name"], "tabular.jinja");
        assert_eq!(summary["template"]["valid"], true);
        assert!(summary["template"]["unknown_variables"].as_array().unwrap().is_empty());
        assert!(summary["errors"].as_array().unwrap().is_empty());

        let tightened = value(json!({
            "meta": {"title": "T", "limits": {"max_rows": 1}},
            "layout": {"a": {"label": "A"}},
            "data": [{"a": 1}]
        }));
        let summary = validate_project_summary(&tightened, None, "tabular.jinja", None).unwrap().to_json();
        assert_eq!(summary["valid"], true);
        assert_eq!(summary["limits"]["max_rows"], 1);

        let directory = tempfile::tempdir().unwrap();
        std::fs::write(
            directory.path().join("good.jinja"),
            "{{ dataset.groups | length }} {{ meta.title }}",
        )
        .unwrap();
        let summary = validate_project_summary(&payload, None, "good.jinja", Some(directory.path()))
            .unwrap()
            .to_json();
        assert_eq!(summary["valid"], true);
        assert_eq!(summary["template"]["name"], "good.jinja");

        std::fs::write(
            directory.path().join("components_test.jinja"),
            "{% from 'components.jinja' import cover %}{{ cover('Annual') }}",
        )
        .unwrap();
        let summary = validate_project_summary(&payload, None, "components_test.jinja", Some(directory.path()))
            .unwrap()
            .to_json();
        assert_eq!(summary["valid"], true, "{summary}");

        std::fs::write(directory.path().join("bad.jinja"), "{{ mystery }}{{ dataset.groups }}").unwrap();
        let summary = validate_project_summary(&payload, None, "bad.jinja", Some(directory.path()))
            .unwrap()
            .to_json();
        assert_eq!(summary["valid"], false);
        assert_eq!(summary["title"], "T");
        assert_eq!(summary["template"]["valid"], false);
        assert_eq!(summary["template"]["unknown_variables"][0], "mystery");
        assert_eq!(summary["errors"][0]["kind"], "template");
        assert_eq!(summary["errors"][0]["field"], "template.unknown_variables");
        assert!(summary["errors"][0]["message"].as_str().unwrap().contains("mystery"));

        std::fs::write(directory.path().join("broken.jinja"), "{% if %}").unwrap();
        let summary = validate_project_summary(&payload, None, "broken.jinja", Some(directory.path()))
            .unwrap()
            .to_json();
        assert_eq!(summary["valid"], false);
        assert_eq!(summary["template"]["valid"], false);
        assert_eq!(summary["errors"][0]["kind"], "template");
        assert_eq!(summary["errors"][0]["field"], "broken.jinja");

        let sections = value(json!({"meta":{"title":"S"},"sections":[{"type":"text","paragraphs":["Hi"]}]}));
        let summary = validate_project_summary(&sections, None, "tabular.jinja", None).unwrap().to_json();
        assert_eq!(summary["valid"], true);
        assert_eq!(summary["template"]["name"], "sections.jinja");

        let failed = validation_failure_report(
            Some(&payload),
            &Error::option_field("max_rows", "limit"),
            None,
            "bad.jinja",
            Some(directory.path()),
        )
        .to_json();
        assert_eq!(failed["valid"], false);
        assert_eq!(failed["title"], "T");
        assert_eq!(failed["errors"][0]["kind"], "option");
        assert_eq!(failed["errors"][0]["field"], "max_rows");
        assert_eq!(failed["template"]["unknown_variables"][0], "mystery");
        assert_eq!(failed["errors"].as_array().unwrap().len(), 2);
    }
}
