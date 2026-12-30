//! Payload preparation: sections, charts, footnotes and layout.

use indexmap::IndexMap;

use crate::charts::build_chart;
use crate::crosstab::build_crosstab;
use crate::error::{Error, Result};
use crate::formatting::normalize_footnote;
use crate::layout::{assign_report_footnotes, build_report, collect_footnotes, infer_layout, is_template_format, template_header_layout};
use crate::media::normalize_image_src;
use crate::payload::{normalize_payload, Limits, Meta, Payload};
use crate::value::Value;

use super::PreparedReport;

fn footnotes_value(footnotes: &[(String, String)]) -> Value {
    Value::Array(
        footnotes
            .iter()
            .map(|(mark, text)| Value::Array(vec![Value::String(mark.clone()), Value::String(text.clone())]))
            .collect(),
    )
}

pub(super) fn section_source(section: &IndexMap<String, Value>) -> Result<String> {
    match section.get("source") {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(source)) if source.is_empty() => Ok(String::new()),
        Some(Value::String(source)) => Ok(source.clone()),
        Some(_) => Err(Error::option_field("sections.source", "Invalid section source (must be a string)")),
    }
}

pub(super) fn crosstab_footnotes(crosstab: &Value) -> Vec<(String, String)> {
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

pub(super) fn item_footnotes(items: &[Value]) -> Vec<(String, String)> {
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

pub(super) fn margin_value(value: Option<&Value>, default: &str) -> Result<String> {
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

pub(super) fn prepare_sections(sections: &[IndexMap<String, Value>], _meta: &Meta) -> Result<(Value, Value)> {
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
                let (dataset, layout) = if let Some(group_by) = section.get("group_by") {
                    crate::payload::validate_group_by_value(group_by, "sections.table.group_by")?;
                    if layout_raw.is_empty() {
                        return Err(Error::option_field(
                            "sections.table.group_by",
                            "Invalid group_by (requires an explicit layout)",
                        ));
                    }
                    let names: Vec<String> = group_by
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|item| item.as_str().map(str::to_string))
                        .collect();
                    let (grouped_data, grouped_layout) = apply_group_by_flat(&data, &layout_raw, &names)?;
                    build_report(&grouped_data, &grouped_layout)?
                } else {
                    build_report(&data, &layout_raw)?
                };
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
    let group_by = payload.group_by.as_deref();
    let (mut dataset, mut layout) = if let Some(layout_raw) = layout_raw {
        if let Some(group_by) = group_by {
            let (grouped_data, grouped_layout) = apply_group_by_flat(data, layout_raw, group_by)?;
            build_report(&grouped_data, &grouped_layout)?
        } else {
            build_report(data, layout_raw)?
        }
    } else if group_by.is_some() {
        return Err(Error::option_field("group_by", "Invalid group_by (requires an explicit layout)"));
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

fn apply_group_by_flat(
    data: &[Value],
    layout_raw: &IndexMap<String, Value>,
    group_by: &[String],
) -> Result<(Vec<Value>, IndexMap<String, Value>)> {
    if group_by.is_empty() {
        return Err(Error::option_field("group_by", "Invalid group_by (must not be empty)"));
    }
    let mut seen = std::collections::HashSet::new();
    for field in group_by {
        if !layout_raw.contains_key(field) {
            return Err(Error::option_field(
                "group_by",
                format!("Unknown group_by field {field:?} (not present in layout)"),
            ));
        }
        if !seen.insert(field.clone()) {
            return Err(Error::option_field("group_by", format!("Duplicate group_by field {field:?}")));
        }
    }
    let mut options = IndexMap::new();
    let mut detail_layout = IndexMap::new();
    for (key, value) in layout_raw {
        if key.starts_with('$') {
            options.insert(key.clone(), value.clone());
        } else if !group_by.iter().any(|f| f == key) {
            detail_layout.insert(key.clone(), value.clone());
        }
    }
    if detail_layout.is_empty() {
        return Err(Error::option_field(
            "group_by",
            "Invalid group_by (at least one non-group detail field is required)",
        ));
    }

    fn group_rows(rows: &[Value], group_by: &[String], level: usize) -> Result<Vec<Value>> {
        let field = &group_by[level];
        let mut buckets: IndexMap<String, (Value, Vec<IndexMap<String, Value>>)> = IndexMap::new();
        let mut order: Vec<String> = Vec::new();
        for row in rows {
            let Some(row_obj) = row.as_object() else {
                return Err(Error::option_field("data", "Invalid data record (must be an object)"));
            };
            let key_value = row_obj.get(field).cloned().unwrap_or(Value::Null);
            let bucket_key = crate::pyops::py_repr(&key_value);
            if !buckets.contains_key(&bucket_key) {
                order.push(bucket_key.clone());
                buckets.insert(bucket_key.clone(), (key_value, Vec::new()));
            }
            let mut rest = row_obj.clone();
            rest.shift_remove(field);
            buckets.get_mut(&bucket_key).unwrap().1.push(rest);
        }
        let mut out = Vec::new();
        for key in order {
            let (key_value, items) = buckets.shift_remove(&key).unwrap();
            let mut row = IndexMap::new();
            row.insert(field.clone(), key_value);
            if level + 1 < group_by.len() {
                let nested_rows: Vec<Value> = items.into_iter().map(Value::Object).collect();
                row.insert("detail".to_string(), Value::Array(group_rows(&nested_rows, group_by, level + 1)?));
            } else {
                row.insert("detail".to_string(), Value::Array(items.into_iter().map(Value::Object).collect()));
            }
            out.push(Value::Object(row));
        }
        Ok(out)
    }

    fn build_group_layout(
        layout_raw: &IndexMap<String, Value>,
        group_by: &[String],
        level: usize,
        detail_layout: &IndexMap<String, Value>,
        options: &IndexMap<String, Value>,
    ) -> IndexMap<String, Value> {
        let field = &group_by[level];
        let mut layout = IndexMap::new();
        if level == 0 {
            for (k, v) in options {
                layout.insert(k.clone(), v.clone());
            }
        }
        if let Some(def) = layout_raw.get(field) {
            layout.insert(field.clone(), def.clone());
        }
        if level + 1 < group_by.len() {
            layout.insert(
                "detail".to_string(),
                Value::Object(build_group_layout(layout_raw, group_by, level + 1, detail_layout, options)),
            );
        } else {
            layout.insert("detail".to_string(), Value::Object(detail_layout.clone()));
        }
        layout
    }

    let grouped_data = group_rows(data, group_by, 0)?;
    let grouped_layout = build_group_layout(layout_raw, group_by, 0, &detail_layout, &options);
    Ok((grouped_data, grouped_layout))
}

fn svg_with_title(svg: &str, title: &str) -> String {
    let escaped = title.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    svg.replacen('>', &format!("><title>{escaped}</title>"), 1)
}
