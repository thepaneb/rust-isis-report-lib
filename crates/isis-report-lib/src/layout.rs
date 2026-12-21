//! Hierarchical layout and data conversion into the template-ready format.
//!
//! Mirrors the Python `layout.py`: fields with `label` are columns, objects
//! without `label` are nested groups, `$` keys are level options, flat child
//! lists become detail tables, and deeper nesting becomes nested sections.
//! Aggregates, filters, ordering, visibility, running balances, footnotes and
//! color scales are applied here.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;
use rust_decimal::Decimal;

use crate::error::{Error, Result};
use crate::formatting::{assign_footnote_mark, assign_footnote_marks, field_visible, format_field, match_rule, FootnoteState};
#[cfg(test)]
use crate::formatting::{normalize_color_scale, normalize_footnote, scale_fill};
use crate::payload::type_name;
use crate::pyops;
use crate::value::Value;

/// Aggregation names accepted in layouts and crosstabs.
pub const AGGREGATIONS: [&str; 7] = ["sum", "count", "avg", "min", "max", "median", "distinct"];

fn is_field_def(value: &Value) -> bool {
    value.as_object().is_some_and(|object| object.contains_key("label"))
}

fn is_group_node(value: &Value) -> bool {
    value.as_object().is_some_and(|object| !object.contains_key("label"))
}

/// Split a layout level into (field defs, child group nodes, `$` options).
pub fn split_layout_node(node: &IndexMap<String, Value>) -> (IndexMap<String, Value>, IndexMap<String, Value>, IndexMap<String, Value>) {
    let mut fields = IndexMap::new();
    let mut groups = IndexMap::new();
    let mut options = IndexMap::new();
    for (key, value) in node {
        if let Some(option) = key.strip_prefix('$') {
            options.insert(option.to_string(), value.clone());
        } else if is_field_def(value) {
            fields.insert(key.clone(), value.clone());
        } else if is_group_node(value) {
            groups.insert(key.clone(), value.clone());
        }
    }
    (fields, groups, options)
}

/// Evaluate a `$print_when`/`visible_when` condition against a row.
pub fn evaluate_condition(row: &Value, condition: &IndexMap<String, Value>) -> Result<bool> {
    let Some(field) = condition.get("field").and_then(Value::as_str) else {
        return Err(Error::option_field(
            "$print_when",
            format!("Condition needs a field name: {}", pyops::py_str(&Value::Object(condition.clone()))),
        ));
    };
    let value = row.get(field).unwrap_or(&Value::Null);
    match_rule(value, condition)
}

/// Keep rows matching the `$print_when` condition (all rows when absent).
pub fn filter_rows(rows: &[Value], print_when: Option<&Value>) -> Result<Vec<Value>> {
    let Some(print_when) = print_when.filter(|value| value.truthy()) else {
        return Ok(rows.to_vec());
    };
    let Some(condition) = print_when.as_object() else {
        return Err(Error::option_field(
            "$print_when",
            format!("Invalid $print_when condition: {}", pyops::py_str(print_when)),
        ));
    };
    if !condition.contains_key("field") {
        return Err(Error::option_field(
            "$print_when",
            format!("Invalid $print_when condition: {}", pyops::py_str(print_when)),
        ));
    }
    let mut out = Vec::new();
    for row in rows {
        if row.is_object() && evaluate_condition(row, condition)? {
            out.push(row.clone());
        }
    }
    Ok(out)
}

/// Sort rows per `$order_by`; nulls always sort last.
pub fn sort_rows(rows: &[Value], order_by: Option<&Value>) -> Result<Vec<Value>> {
    let Some(order_by) = order_by.filter(|value| value.truthy()) else {
        return Ok(rows.to_vec());
    };
    let specs: Vec<&Value> = match order_by {
        Value::Array(values) => values.iter().collect(),
        other => vec![other],
    };
    let mut result = rows.to_vec();
    for spec in specs.into_iter().rev() {
        let (field, direction) = match spec {
            Value::Object(object) => {
                let field = object.get("field").and_then(Value::as_str);
                let direction = object.get("direction").and_then(Value::as_str).unwrap_or("asc");
                (field, direction)
            }
            Value::String(text) => {
                if let Some(field) = text.strip_prefix('-') {
                    (Some(field), "desc")
                } else {
                    (Some(text.as_str()), "asc")
                }
            }
            _ => {
                return Err(Error::option_field(
                    "$order_by",
                    format!("Invalid $order_by spec: {}", pyops::py_str(spec)),
                ))
            }
        };
        let Some(field) = field else {
            return Err(Error::option_field(
                "$order_by",
                format!("Invalid $order_by spec (needs a field name): {}", pyops::py_str(spec)),
            ));
        };
        if !matches!(direction, "asc" | "desc") {
            return Err(Error::option_field("$order_by", format!("Invalid sort direction: {direction:?}")));
        }
        result.sort_by(|left, right| {
            let left = left.get(field).unwrap_or(&Value::Null);
            let right = right.get(field).unwrap_or(&Value::Null);
            pyops::sort_key(left).cmp(&pyops::sort_key(right))
        });
        if direction == "desc" {
            let mut non_null = Vec::new();
            let mut nulls = Vec::new();
            for row in result {
                if row.get(field).is_some_and(|value| !value.is_null()) {
                    non_null.push(row);
                } else {
                    nulls.push(row);
                }
            }
            non_null.reverse();
            non_null.extend(nulls);
            result = non_null;
        }
    }
    Ok(result)
}

fn child_records(record: &Value, key: &str) -> Result<Vec<Value>> {
    let value = record.get(key);
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(value) if value.is_object() || !value.is_array() => Err(Error::option_field(
            key,
            format!("Group field {key:?} must be a list of records, got {}", type_name(value)),
        )),
        Some(value) => Ok(value
            .as_array()
            .map(|rows| rows.iter().filter(|row| row.is_object()).cloned().collect())
            .unwrap_or_default()),
    }
}

fn field_visible_checked(field_def: &Value, rows: &[Value]) -> Result<bool> {
    field_visible(field_def, rows)
}

/// The exact decimal value of an `Int`/`UInt`/`Decimal`, or `None` for lossy types.
fn exact_number(value: &Value) -> Option<Decimal> {
    match value {
        Value::Int(number) => Some(Decimal::from(*number)),
        Value::UInt(number) => Some(Decimal::from(*number)),
        Value::Decimal(number) => Some(*number),
        _ => None,
    }
}

/// Exact decimal value for explicit `decimal: true` aggregates (accepts
/// floats and numeric strings through their Python string form).
fn decimal_from_value(value: &Value) -> Option<Decimal> {
    match value {
        Value::Int(number) => Some(Decimal::from(*number)),
        Value::UInt(number) => Some(Decimal::from(*number)),
        Value::Decimal(number) => Some(*number),
        Value::Float(number) => pyops::py_float_str(*number).parse::<Decimal>().ok(),
        Value::String(text) => text.trim().parse::<Decimal>().ok(),
        _ => None,
    }
}

/// Aggregate a field over sibling rows. Returns `""` when there is nothing to show.
pub fn aggregate_values(rows: &[Value], field: &str, func: &str) -> Result<Value> {
    aggregate_values_mode(rows, field, func, None)
}

fn aggregate_values_mode(rows: &[Value], field: &str, func: &str, decimal_mode: Option<bool>) -> Result<Value> {
    if !AGGREGATIONS.contains(&func) {
        return Err(Error::option_field(
            "aggregate",
            format!("Unknown aggregate: {func:?} (expected one of {AGGREGATIONS:?})"),
        ));
    }
    if func == "count" {
        return Ok(Value::UInt(rows.iter().filter(|row| row.is_object()).count() as u64));
    }
    if func == "distinct" {
        let mut seen = HashSet::new();
        for row in rows {
            let Some(object) = row.as_object() else {
                continue;
            };
            let Some(value) = object.get(field) else {
                continue;
            };
            if value.is_null() {
                continue;
            }
            if let Some(key) = pyops::distinct_key(value) {
                seen.insert(key);
            }
        }
        return Ok(Value::UInt(seen.len() as u64));
    }
    if func == "sum" || func == "avg" {
        if decimal_mode == Some(true) {
            let mut decimals = Vec::new();
            for row in rows {
                let Some(value) = row.as_object().and_then(|object| object.get(field)) else {
                    continue;
                };
                if let Some(number) = decimal_from_value(value) {
                    decimals.push(number);
                }
            }
            if decimals.is_empty() {
                return Ok(Value::String(String::new()));
            }
            let total: Decimal = decimals.iter().copied().sum();
            let value = if func == "sum" {
                total
            } else {
                total / Decimal::from(decimals.len())
            };
            return Ok(Value::Decimal(value));
        }
        if decimal_mode == Some(false) {
            let mut floats = Vec::new();
            for row in rows {
                let Some(value) = row.as_object().and_then(|object| object.get(field)) else {
                    continue;
                };
                if let Ok(number) = pyops::py_float(value) {
                    floats.push(number);
                }
            }
            if floats.is_empty() {
                return Ok(Value::String(String::new()));
            }
            let value = if func == "sum" {
                floats.iter().sum()
            } else {
                floats.iter().sum::<f64>() / floats.len() as f64
            };
            return Ok(Value::Float(value));
        }
    }
    let mut numbers = Vec::new();
    let mut exact = Vec::new();
    let mut all_exact = true;
    for row in rows {
        let Some(object) = row.as_object() else {
            continue;
        };
        let Some(value) = object.get(field) else {
            continue;
        };
        if let Ok(number) = pyops::py_float(value) {
            numbers.push(number);
            match exact_number(value) {
                Some(decimal) => exact.push(decimal),
                None => all_exact = false,
            }
        }
    }
    if numbers.is_empty() {
        return Ok(Value::String(String::new()));
    }
    if decimal_mode.is_none() && all_exact {
        // Int/UInt/Decimal inputs stay exact: no floating point rounding.
        let total: Decimal = exact.iter().copied().sum();
        let value = match func {
            "sum" => total,
            "avg" => total / Decimal::from(exact.len()),
            "min" => exact.iter().copied().reduce(Decimal::min).unwrap_or_default(),
            "max" => exact.iter().copied().reduce(Decimal::max).unwrap_or_default(),
            "median" => {
                let mut sorted = exact.clone();
                sorted.sort();
                let middle = sorted.len() / 2;
                match (sorted.get(middle), sorted.len() % 2) {
                    (Some(half), 0) => (sorted.get(middle - 1).copied().unwrap_or_default() + *half) / Decimal::from(2),
                    _ => *sorted.get(middle).unwrap_or(&Decimal::ZERO),
                }
            }
            _ => unreachable!("aggregate validated"),
        };
        return Ok(Value::Decimal(value));
    }
    let value = match func {
        "sum" => numbers.iter().sum(),
        "avg" => numbers.iter().sum::<f64>() / numbers.len() as f64,
        "min" => numbers.iter().copied().fold(f64::INFINITY, f64::min),
        "max" => numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        "median" => {
            let mut sorted = numbers.clone();
            sorted.sort_by(|left, right| left.partial_cmp(right).unwrap_or(Ordering::Equal));
            let middle = sorted.len() / 2;
            if sorted.len() % 2 == 0 {
                (sorted[middle - 1] + sorted[middle]) / 2.0
            } else {
                sorted[middle]
            }
        }
        _ => unreachable!("aggregate validated"),
    };
    Ok(Value::Float(value))
}

/// Min/max over numeric values (bools/strings skipped); `None` when empty.
pub fn color_domain(values: &[Value]) -> Option<(f64, f64)> {
    let mut numbers = Vec::new();
    for value in values {
        match value {
            Value::Int(value) => numbers.push(*value as f64),
            Value::UInt(value) => numbers.push(*value as f64),
            Value::Float(value) => numbers.push(*value),
            Value::Decimal(value) => numbers.push(value.to_string().parse::<f64>().unwrap_or_default()),
            _ => {}
        }
    }
    if numbers.is_empty() {
        None
    } else {
        Some((
            numbers.iter().copied().fold(f64::INFINITY, f64::min),
            numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        ))
    }
}

/// Mark consecutive columns sharing a `spanner` with its span count.
fn apply_spanner_spans(fields: &mut [Value]) {
    let mut index = 0;
    while index < fields.len() {
        let Some(spanner) = fields[index].get("spanner").and_then(Value::as_str).map(str::to_string) else {
            index += 1;
            continue;
        };
        let mut end = index;
        while end + 1 < fields.len() && fields[end + 1].get("spanner").and_then(Value::as_str) == Some(spanner.as_str()) {
            end += 1;
        }
        if let Some(field) = fields[index].as_object_mut() {
            field.insert("spanner_span".to_string(), Value::UInt((end - index + 1) as u64));
        }
        for field in fields.iter_mut().take(end + 1).skip(index + 1) {
            if let Some(field) = field.as_object_mut() {
                field.insert("spanner_continue".to_string(), Value::Bool(true));
            }
        }
        index = end + 1;
    }
}

fn apply_color_domains(fields: &mut [Value], rows: &[Value]) {
    for field in fields {
        let Some(object) = field.as_object() else {
            continue;
        };
        if !object.contains_key("color_scale") {
            continue;
        }
        let Some(name) = object.get("name").and_then(Value::as_str) else {
            continue;
        };
        let values: Vec<Value> = rows.iter().filter_map(|row| row.get(name).cloned()).collect();
        if let Some((low, high)) = color_domain(&values) {
            if let Some(object) = field.as_object_mut() {
                object.insert(
                    "color_domain".to_string(),
                    Value::Array(vec![Value::Float(low), Value::Float(high)]),
                );
            }
        }
    }
}

pub(crate) fn py_title(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut previous_cased = false;
    for ch in value.chars() {
        if ch.is_alphabetic() {
            if previous_cased {
                out.extend(ch.to_lowercase());
            } else {
                out.extend(ch.to_uppercase());
            }
            previous_cased = true;
        } else {
            out.push(ch);
            previous_cased = false;
        }
    }
    out
}

/// Legacy converter: hierarchical layout -> render-ready layout.
pub fn convert_layout(layout_raw: &IndexMap<String, Value>) -> Result<Value> {
    let mut header = Vec::new();
    let mut groups: Option<IndexMap<String, Value>> = None;
    for (key, value) in layout_raw {
        if is_field_def(value) {
            header.push(format_field(key, value.as_object().unwrap())?);
        } else if let Some(object) = value.as_object() {
            let mut field_header = Vec::new();
            let mut detail = Vec::new();
            for (sub_key, sub_value) in object {
                if is_field_def(sub_value) {
                    field_header.push(format_field(sub_key, sub_value.as_object().unwrap())?);
                } else if let Some(sub_object) = sub_value.as_object() {
                    for (inner_key, inner_value) in sub_object {
                        if is_field_def(inner_value) {
                            detail.push(format_field(inner_key, inner_value.as_object().unwrap())?);
                        }
                    }
                }
            }
            let groups = groups.get_or_insert_with(IndexMap::new);
            groups.insert("header".to_string(), Value::Array(field_header));
            if !detail.is_empty() {
                groups.insert("detail".to_string(), Value::Array(detail));
            }
        }
    }
    let mut result = IndexMap::new();
    result.insert("header".to_string(), Value::Array(header));
    if let Some(groups) = groups {
        result.insert("groups".to_string(), Value::Object(groups));
    }
    let mut root = IndexMap::new();
    root.insert("groups".to_string(), Value::Object(result));
    Ok(Value::Object(root))
}

/// True when data is already in template format (records with `fields`).
pub fn is_template_format(data: &[Value]) -> bool {
    data.first()
        .and_then(Value::as_object)
        .is_some_and(|object| object.contains_key("fields"))
}

/// Legacy converter: raw data + raw layout -> template `{"groups": [...]}`.
pub fn convert_data(data_raw: &[Value], layout_raw: &IndexMap<String, Value>) -> Result<Value> {
    if is_template_format(data_raw) {
        let mut root = IndexMap::new();
        root.insert("groups".to_string(), Value::Array(data_raw.to_vec()));
        return Ok(Value::Object(root));
    }
    let group_keys: IndexMap<String, Value> = layout_raw
        .iter()
        .filter(|(_, value)| is_group_node(value))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let mut items = Vec::new();
    for record in data_raw {
        let Some(record) = record.as_object() else {
            return Err(Error::option_field("data", "Invalid data record (must be an object)"));
        };
        let mut fields = IndexMap::new();
        let mut groups = Vec::new();
        for (key, value) in record {
            if let Some(sub_layout) = group_keys.get(key) {
                let sub_layout = sub_layout.as_object().expect("group object");
                let detail_key = sub_layout
                    .iter()
                    .find(|(_, value)| is_group_node(value))
                    .map(|(key, _)| key.clone());
                let Some(sub_items) = value.as_array() else {
                    return Err(Error::option_field(key, format!("Group field {key:?} must be a list of records")));
                };
                for sub_item in sub_items {
                    let Some(sub_item) = sub_item.as_object() else {
                        continue;
                    };
                    let mut sub_fields = IndexMap::new();
                    for sub_key in sub_layout.keys() {
                        if Some(sub_key) == detail_key.as_ref() {
                            continue;
                        }
                        if let Some(value) = sub_item.get(sub_key) {
                            sub_fields.insert(sub_key.clone(), value.clone());
                        }
                    }
                    let detail = detail_key
                        .as_ref()
                        .and_then(|key| sub_item.get(key))
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    let mut group_entry = IndexMap::new();
                    group_entry.insert("fields".to_string(), Value::Object(sub_fields));
                    if !detail.is_empty() {
                        group_entry.insert("detail".to_string(), Value::Array(detail));
                    }
                    groups.push(Value::Object(group_entry));
                }
            } else {
                fields.insert(key.clone(), value.clone());
            }
        }
        let mut item = IndexMap::new();
        item.insert("fields".to_string(), Value::Object(fields));
        if !groups.is_empty() {
            item.insert("groups".to_string(), Value::Array(groups));
        }
        items.push(Value::Object(item));
    }
    let mut root = IndexMap::new();
    root.insert("groups".to_string(), Value::Array(items));
    Ok(Value::Object(root))
}

/// Infer a simple (header-only) layout from the first data row.
pub fn infer_layout(data: &[Value]) -> Value {
    let sample = data.first().and_then(Value::as_object).cloned().unwrap_or_default();
    let mut header = Vec::new();
    for (key, value) in &sample {
        if value.is_array() {
            continue;
        }
        let (dtype, alignment) = match value {
            Value::Int(_) | Value::UInt(_) => ("int", "right"),
            Value::Float(_) | Value::Decimal(_) => ("float", "right"),
            _ => ("str", "left"),
        };
        let mut field = IndexMap::new();
        field.insert("name".to_string(), Value::String(key.clone()));
        field.insert("label".to_string(), Value::String(py_title(&key.replace('_', " "))));
        field.insert("format_mask".to_string(), Value::String(dtype.to_string()));
        field.insert("alignment".to_string(), Value::String(alignment.to_string()));
        header.push(Value::Object(field));
    }
    let mut groups = IndexMap::new();
    groups.insert("header".to_string(), Value::Array(header));
    let mut root = IndexMap::new();
    root.insert("groups".to_string(), Value::Object(groups));
    Value::Object(root)
}

/// Header-only layout for data already in template format.
pub fn template_header_layout(data: &[Value]) -> Result<Value> {
    let sample = data
        .first()
        .and_then(Value::as_object)
        .and_then(|object| object.get("fields"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut header = Vec::new();
    for key in sample.keys() {
        header.push(format_field(key, &IndexMap::new())?);
    }
    let mut groups = IndexMap::new();
    groups.insert("header".to_string(), Value::Array(header));
    let mut root = IndexMap::new();
    root.insert("groups".to_string(), Value::Object(groups));
    Ok(Value::Object(root))
}

/// Build (dataset, layout) with parameters applied.
pub fn build_report(data_raw: &[Value], layout_raw: &IndexMap<String, Value>) -> Result<(Value, Value)> {
    for (index, record) in data_raw.iter().enumerate() {
        if !record.is_object() {
            return Err(Error::option_field(
                format!("data.{index}"),
                format!("Invalid data record at index {index} (must be an object)"),
            ));
        }
    }
    let filtered = filter_rows(data_raw, layout_raw.get("$print_when"))?;
    let rows = sort_rows(&filtered, layout_raw.get("$order_by"))?;
    let mut items = Vec::with_capacity(rows.len());
    for record in &rows {
        items.push(convert_item(record, layout_raw)?);
    }
    let inner = build_layout(layout_raw, &rows)?;
    let (summary, summary_defs) = collect_summary(&rows, layout_raw)?;
    let mut dataset = IndexMap::new();
    dataset.insert("groups".to_string(), Value::Array(items));
    dataset.insert(
        "summary".to_string(),
        if summary.is_empty() { Value::Null } else { Value::Object(summary) },
    );
    let mut layout = IndexMap::new();
    layout.insert("groups".to_string(), inner);
    if !summary_defs.is_empty() {
        let mut summary_layout = Vec::new();
        for (field, definition) in summary_defs {
            summary_layout.push(format_field(&field, definition.as_object().expect("field object"))?);
        }
        layout.insert("summary".to_string(), Value::Array(summary_layout));
    }
    Ok((Value::Object(dataset), Value::Object(layout)))
}

fn meaningful(values: IndexMap<String, Value>) -> Option<IndexMap<String, Value>> {
    if values.is_empty() {
        return None;
    }
    if values
        .values()
        .any(|value| !value.is_null() && !matches!(value, Value::String(text) if text.is_empty()))
    {
        Some(values)
    } else {
        None
    }
}

fn has_nested_groups(node: &IndexMap<String, Value>) -> bool {
    node.iter().any(|(key, value)| !key.starts_with('$') && is_group_node(value))
}

fn collect_summary(rows: &[Value], node: &IndexMap<String, Value>) -> Result<(IndexMap<String, Value>, IndexMap<String, Value>)> {
    let (field_defs, group_nodes, _) = split_layout_node(node);
    let mut summary = IndexMap::new();
    let mut defs = IndexMap::new();
    for (field, definition) in &field_defs {
        let Some(func) = definition.get("aggregate").and_then(Value::as_str) else {
            continue;
        };
        let decimal_mode = definition.get("decimal").and_then(Value::as_bool);
        let value = aggregate_values_mode(rows, field, func, decimal_mode)?;
        if !value.is_null() && !matches!(&value, Value::String(text) if text.is_empty()) {
            summary.insert(field.clone(), value);
            defs.insert(field.clone(), definition.clone());
        }
    }
    for (group_key, sub) in &group_nodes {
        let mut kids = Vec::new();
        for row in rows {
            kids.extend(child_records(row, group_key)?);
        }
        let sub = sub.as_object().expect("group object");
        let (sub_summary, sub_defs) = collect_summary(&kids, sub)?;
        for (field, value) in sub_summary {
            if !summary.contains_key(&field) {
                if let Some(definition) = sub_defs.get(&field) {
                    summary.insert(field.clone(), value);
                    defs.insert(field, definition.clone());
                }
            }
        }
    }
    Ok((summary, defs))
}

fn visible_fields(field_defs: &IndexMap<String, Value>, rows: &[Value]) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for (name, definition) in field_defs {
        if field_visible_checked(definition, rows)? {
            out.push(name.clone());
        }
    }
    Ok(out)
}

fn convert_item(record: &Value, node: &IndexMap<String, Value>) -> Result<Value> {
    let (field_defs, group_nodes, _) = split_layout_node(node);
    let mut fields = IndexMap::new();
    for key in field_defs.keys() {
        if let Some(value) = record.get(key) {
            fields.insert(key.clone(), value.clone());
        }
    }
    let mut groups = Vec::new();
    let mut details = IndexMap::new();
    let mut footer_funcs: IndexMap<String, (String, Option<bool>)> = IndexMap::new();
    let mut footer_rows: IndexMap<String, Vec<Value>> = IndexMap::new();
    for (key, sub_node) in &group_nodes {
        let sub_node = sub_node.as_object().expect("group object");
        let mut children = child_records(record, key)?;
        children = filter_rows(&children, sub_node.get("$print_when"))?;
        children = sort_rows(&children, sub_node.get("$order_by"))?;
        let (sub_fields, _, _) = split_layout_node(sub_node);
        children = apply_running_balance(&children, &sub_fields)?;
        if has_nested_groups(sub_node) {
            for (field, definition) in &sub_fields {
                if definition.get("aggregate").is_some() && !footer_funcs.contains_key(field) {
                    if let Some(func) = definition.get("aggregate").and_then(Value::as_str) {
                        let decimal_mode = definition.get("decimal").and_then(Value::as_bool);
                        footer_funcs.insert(field.clone(), (func.to_string(), decimal_mode));
                        footer_rows.insert(field.clone(), children.clone());
                    }
                }
            }
            for child in &children {
                groups.push(convert_item(child, sub_node)?);
            }
        } else {
            let mut table = IndexMap::new();
            table.insert("rows".to_string(), Value::Array(children.clone()));
            let mut table_footer = IndexMap::new();
            for (field, definition) in &sub_fields {
                if let Some(func) = definition.get("aggregate").and_then(Value::as_str) {
                    let decimal_mode = definition.get("decimal").and_then(Value::as_bool);
                    table_footer.insert(field.clone(), aggregate_values_mode(&children, field, func, decimal_mode)?);
                }
            }
            if let Some(footer) = meaningful(table_footer) {
                table.insert("footer".to_string(), Value::Object(footer));
            }
            if let Some(empty_text) = sub_node.get("empty_text").and_then(Value::as_str) {
                if !empty_text.is_empty() {
                    table.insert("empty_text".to_string(), Value::String(empty_text.to_string()));
                }
            }
            if !children.is_empty() || table.contains_key("empty_text") {
                details.insert(key.clone(), Value::Object(table));
            }
        }
    }
    let mut item = IndexMap::new();
    item.insert("fields".to_string(), Value::Object(fields));
    if !groups.is_empty() {
        item.insert("groups".to_string(), Value::Array(groups));
    }
    if !details.is_empty() {
        item.insert("details".to_string(), Value::Object(details));
    }
    let mut computed_footer = IndexMap::new();
    for (field, (func, decimal_mode)) in &footer_funcs {
        if let Some(rows) = footer_rows.get(field) {
            computed_footer.insert(field.clone(), aggregate_values_mode(rows, field, func, *decimal_mode)?);
        }
    }
    if let Some(footer) = meaningful(computed_footer) {
        item.insert("footer".to_string(), Value::Object(footer));
    }
    Ok(Value::Object(item))
}

fn apply_running_balance(rows: &[Value], field_defs: &IndexMap<String, Value>) -> Result<Vec<Value>> {
    let mut specs: IndexMap<String, (String, Value, Option<bool>)> = IndexMap::new();
    for (key, definition) in field_defs {
        let Some(spec) = definition.get("running_balance") else {
            continue;
        };
        let decimal_mode = definition.get("decimal").and_then(Value::as_bool);
        match spec {
            Value::String(source) => {
                specs.insert(key.clone(), (source.clone(), Value::Int(0), decimal_mode));
            }
            Value::Object(object) if object.get("of").and_then(Value::as_str).is_some() => {
                let source = object.get("of").and_then(Value::as_str).unwrap_or_default().to_string();
                let start = object.get("start").cloned().unwrap_or(Value::Int(0));
                if pyops::py_float(&start).is_err() {
                    return Err(Error::option_field(
                        "$page_break",
                        format!("Invalid running_balance start for {key:?}: {}", pyops::py_str(spec)),
                    ));
                }
                specs.insert(key.clone(), (source, start, decimal_mode));
            }
            Value::Null => {}
            _ => {
                return Err(Error::option_field(
                    "$title",
                    format!("Invalid running_balance spec for {key:?}: {}", pyops::py_str(spec)),
                ))
            }
        }
    }
    if specs.is_empty() || rows.is_empty() {
        return Ok(rows.to_vec());
    }
    let mut exact_balances: HashMap<String, Decimal> = HashMap::new();
    let mut float_balances: HashMap<String, f64> = HashMap::new();
    let mut exact_modes: HashMap<String, bool> = HashMap::new();
    let mut decimal_modes: HashMap<String, Option<bool>> = HashMap::new();
    for (key, (source, start, decimal_mode)) in &specs {
        match decimal_mode {
            Some(true) => {
                exact_modes.insert(key.clone(), true);
                exact_balances.insert(key.clone(), decimal_from_value(start).unwrap_or_default());
            }
            Some(false) => {
                exact_modes.insert(key.clone(), false);
                float_balances.insert(key.clone(), pyops::py_float(start).unwrap_or(0.0));
            }
            None => {
                let exact = exact_number(start).filter(|_| {
                    rows.iter().all(|row| match row.get(source) {
                        Some(value) if value.truthy() => exact_number(value).is_some(),
                        _ => true,
                    })
                });
                match exact {
                    Some(start) => {
                        exact_modes.insert(key.clone(), true);
                        exact_balances.insert(key.clone(), start);
                    }
                    None => {
                        exact_modes.insert(key.clone(), false);
                        float_balances.insert(key.clone(), pyops::py_float(start).unwrap_or(0.0));
                    }
                }
            }
        }
        decimal_modes.insert(key.clone(), *decimal_mode);
    }
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let mut row = row.clone();
        if let Some(object) = row.as_object_mut() {
            for (key, (source, _, _)) in &specs {
                let delta = object.get(source).filter(|value| value.truthy());
                if exact_modes.get(key).copied().unwrap_or(false) {
                    let balance = exact_balances.entry(key.clone()).or_default();
                    let mode = decimal_modes.get(key).copied().flatten();
                    if mode == Some(true) {
                        *balance += delta.and_then(decimal_from_value).unwrap_or_default();
                    } else {
                        *balance += delta.and_then(exact_number).unwrap_or_default();
                    }
                    object.insert(key.clone(), Value::Decimal(*balance));
                } else {
                    let balance = float_balances.entry(key.clone()).or_default();
                    *balance += delta.and_then(|value| pyops::py_float(value).ok()).unwrap_or(0.0);
                    object.insert(key.clone(), Value::Float(*balance));
                }
            }
        }
        out.push(row);
    }
    Ok(out)
}

fn build_layout(node: &IndexMap<String, Value>, rows: &[Value]) -> Result<Value> {
    let (field_defs, group_nodes, options) = split_layout_node(node);
    let visible = visible_fields(&field_defs, rows)?;
    let mut header = Vec::new();
    for name in &visible {
        header.push(format_field(name, field_defs.get(name).and_then(Value::as_object).expect("field"))?);
    }
    apply_color_domains(&mut header, rows);
    apply_spanner_spans(&mut header);

    let mut child_rows: IndexMap<String, Vec<Value>> = IndexMap::new();
    for group_key in group_nodes.keys() {
        let mut kids = Vec::new();
        for row in rows {
            kids.extend(child_records(row, group_key)?);
        }
        child_rows.insert(group_key.clone(), kids);
    }

    let mut footer = Vec::new();
    let mut seen = HashSet::new();
    for (group_key, sub) in &group_nodes {
        let sub = sub.as_object().expect("group object");
        if !has_nested_groups(sub) {
            continue;
        }
        let (sub_fields, _, _) = split_layout_node(sub);
        let kids = child_rows.get(group_key).cloned().unwrap_or_default();
        for field in visible_fields(&sub_fields, &kids)? {
            if sub_fields.get(&field).and_then(|definition| definition.get("aggregate")).is_some() && seen.insert(field.clone()) {
                footer.push(format_field(
                    &field,
                    sub_fields.get(&field).and_then(Value::as_object).expect("field"),
                )?);
            }
        }
    }

    let nested_key = group_nodes
        .iter()
        .find(|(_, value)| has_nested_groups(value.as_object().expect("group object")))
        .map(|(key, _)| key.clone());
    let child_layout = match nested_key {
        Some(key) => {
            let sub = group_nodes.get(&key).and_then(Value::as_object).expect("group object");
            let kids = child_rows.get(&key).cloned().unwrap_or_default();
            Some(build_layout(sub, &kids)?)
        }
        None => None,
    };

    let mut details = IndexMap::new();
    let mut detail_titles = IndexMap::new();
    let mut row_rules = IndexMap::new();
    for (group_key, sub) in &group_nodes {
        let sub = sub.as_object().expect("group object");
        if has_nested_groups(sub) {
            continue;
        }
        let (sub_fields, _, sub_options) = split_layout_node(sub);
        if let Some(title) = sub_options.get("title") {
            let Some(title) = title.as_str().map(str::trim).filter(|title| !title.is_empty()) else {
                return Err(Error::option_field(
                    "$title",
                    format!(
                        "Invalid $title for detail list {group_key:?} (must be a non-empty string): {}",
                        pyops::py_str(title)
                    ),
                ));
            };
            detail_titles.insert(group_key.clone(), Value::String(title.to_string()));
        }
        if let Some(rules) = sub_options.get("row_rules") {
            let normalized = crate::formatting::normalize_row_rules(Some(rules), &format!("{group_key} row_rules"))?;
            if !normalized.is_empty() {
                row_rules.insert(group_key.clone(), Value::Array(normalized));
            }
        }
        let kids = child_rows.get(group_key).cloned().unwrap_or_default();
        let mut columns = Vec::new();
        for field in visible_fields(&sub_fields, &kids)? {
            columns.push(format_field(
                &field,
                sub_fields.get(&field).and_then(Value::as_object).expect("field"),
            )?);
        }
        apply_color_domains(&mut columns, &kids);
        apply_spanner_spans(&mut columns);
        details.insert(group_key.clone(), Value::Array(columns));
    }

    let mut fragment = IndexMap::new();
    fragment.insert("header".to_string(), Value::Array(header));
    if let Some(page_break) = options.get("page_break") {
        let value = match page_break.as_str() {
            Some(value @ ("before" | "after")) => value,
            _ => {
                return Err(Error::option_field(
                    "$page_break",
                    format!("Invalid $page_break (expected before|after): {}", pyops::py_str(page_break)),
                ))
            }
        };
        fragment.insert("page_break".to_string(), Value::String(value.to_string()));
    }
    if let Some(child_layout) = child_layout {
        fragment.insert("groups".to_string(), child_layout);
    }
    if !details.is_empty() {
        fragment.insert("details".to_string(), Value::Object(details));
    }
    if !detail_titles.is_empty() {
        fragment.insert("detail_titles".to_string(), Value::Object(detail_titles));
    }
    if !row_rules.is_empty() {
        fragment.insert("row_rules".to_string(), Value::Object(row_rules));
    }
    if !footer.is_empty() {
        fragment.insert("footer".to_string(), Value::Array(footer));
    }
    Ok(Value::Object(fragment))
}

fn take_footnotes(fields: Option<&Value>, found: &mut Vec<(String, String)>, seen: &mut HashSet<String>) {
    let Some(fields) = fields.and_then(Value::as_array) else {
        return;
    };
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
        found.push((
            mark.to_string(),
            note.get("text").and_then(Value::as_str).unwrap_or_default().to_string(),
        ));
    }
}

/// Collect `(mark, text)` footnotes from a normalized layout fragment.
pub fn collect_footnotes(fragment: &Value) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    fn visit(fragment: &Value, found: &mut Vec<(String, String)>, seen: &mut HashSet<String>) {
        let Some(object) = fragment.as_object() else {
            return;
        };
        take_footnotes(object.get("header"), found, seen);
        if let Some(details) = object.get("details").and_then(Value::as_object) {
            for fields in details.values() {
                take_footnotes(Some(fields), found, seen);
            }
        }
        if let Some(groups) = object.get("groups") {
            visit(groups, found, seen);
        }
        take_footnotes(object.get("footer"), found, seen);
    }
    if let Some(object) = fragment.as_object() {
        visit(object.get("groups").unwrap_or(fragment), &mut found, &mut seen);
        take_footnotes(object.get("summary"), &mut found, &mut seen);
    }
    found
}

/// Fill footnote marks across a prepared report (shared numbering, render order).
pub fn assign_report_footnotes(layout: &mut Value, sections: Option<&mut Vec<Value>>) -> Result<()> {
    let mut state = FootnoteState::default();
    fn visit(fragment: &mut Value, state: &mut FootnoteState) -> Result<()> {
        let Some(object) = fragment.as_object_mut() else {
            return Ok(());
        };
        if let Some(header) = object.get_mut("header").and_then(Value::as_array_mut) {
            assign_footnote_marks(header, state)?;
        }
        if let Some(details) = object.get_mut("details").and_then(Value::as_object_mut) {
            for fields in details.values_mut() {
                if let Some(fields) = fields.as_array_mut() {
                    assign_footnote_marks(fields, state)?;
                }
            }
        }
        if let Some(groups) = object.get_mut("groups") {
            visit(groups, state)?;
        }
        if let Some(footer) = object.get_mut("footer").and_then(Value::as_array_mut) {
            assign_footnote_marks(footer, state)?;
        }
        Ok(())
    }
    if layout.is_object() {
        if layout.get("groups").is_some() {
            if let Some(groups) = layout.get_mut("groups") {
                visit(groups, &mut state)?;
            }
        } else {
            visit(layout, &mut state)?;
        }
        if let Some(summary) = layout.get_mut("summary").and_then(Value::as_array_mut) {
            assign_footnote_marks(summary, &mut state)?;
        }
    }
    if let Some(sections) = sections {
        for section in sections {
            let Some(section) = section.as_object_mut() else {
                continue;
            };
            let section_type = section.get("type").and_then(Value::as_str).unwrap_or("table").to_string();
            match section_type.as_str() {
                "table" => {
                    if let Some(section_layout) = section.get_mut("layout") {
                        if section_layout.is_object() {
                            if section_layout.get("groups").is_some() {
                                if let Some(groups) = section_layout.get_mut("groups") {
                                    visit(groups, &mut state)?;
                                }
                            } else {
                                visit(section_layout, &mut state)?;
                            }
                            if let Some(summary) = section_layout.get_mut("summary").and_then(Value::as_array_mut) {
                                assign_footnote_marks(summary, &mut state)?;
                            }
                        }
                    }
                }
                "crosstab" => {
                    if let Some(crosstab) = section.get_mut("crosstab").and_then(Value::as_object_mut) {
                        for key in ["row_field", "col_field", "measure_field"] {
                            if let Some(field) = crosstab.get_mut(key) {
                                assign_footnote_mark(field, &mut state)?;
                            }
                        }
                    }
                }
                "kpi" => {
                    if let Some(items) = section.get_mut("items").and_then(Value::as_array_mut) {
                        assign_footnote_marks(items, &mut state)?;
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// Convenience exposed for export/diagnostics: normalize a color scale spec.
#[cfg(test)]
pub fn color_scale(spec: &Value, where_: &str) -> Result<Value> {
    Ok(normalize_color_scale(spec, where_)?.to_value())
}

/// Convenience exposed for diagnostics: normalize a footnote spec.
#[cfg(test)]
pub fn footnote(spec: &Value, where_: &str) -> Result<Value> {
    Ok(normalize_footnote(spec, where_)?.to_value())
}

/// Convenience: `scale_fill` re-export used by XLSX/HTML.
#[cfg(test)]
pub fn field_scale_fill(value: &Value, field: &Value) -> Option<String> {
    scale_fill(value, field)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn value(value: serde_json::Value) -> Value {
        Value::from_json(value)
    }

    #[test]
    fn page_break_option_reaches_the_layout() {
        let layout = value(json!({"company": {"label": "Company", "format_mask": "str"}, "$page_break": "before"}));
        let data = vec![value(json!({"company": "ACME"}))];
        let (_, built) = build_report(&data, layout.as_object().unwrap()).unwrap();
        assert_eq!(
            built
                .get("groups")
                .and_then(|groups| groups.get("page_break"))
                .and_then(Value::as_str),
            Some("before")
        );

        let layout = value(json!({"company": {"label": "Company"}, "$page_break": "sideways"}));
        assert!(build_report(&data, layout.as_object().unwrap()).is_err());
    }

    #[test]
    fn detail_title_reaches_the_layout() {
        let layout = value(json!({
            "company": {"label": "Company", "format_mask": "str"},
            "orders": {"$title": "Open orders", "code": {"label": "Code", "format_mask": "int"}}
        }));
        let data = vec![value(json!({"company": "ACME", "orders": [{"code": 1}]}))];
        let (_, built) = build_report(&data, layout.as_object().unwrap()).unwrap();
        let groups = built.get("groups").unwrap();
        assert!(groups.get("details").and_then(|details| details.get("orders")).is_some());
        assert_eq!(
            groups
                .get("detail_titles")
                .and_then(|titles| titles.get("orders"))
                .and_then(Value::as_str),
            Some("Open orders")
        );

        let layout = value(json!({"orders": {"$title": "", "code": {"label": "Code"}}}));
        assert!(build_report(&data, layout.as_object().unwrap()).is_err());
    }

    fn object(value: serde_json::Value) -> IndexMap<String, Value> {
        Value::from_json(value).as_object().unwrap().clone()
    }

    #[test]
    fn empty_layout() {
        assert_eq!(
            convert_layout(&IndexMap::new()).unwrap().to_json(),
            json!({"groups": {"header": []}})
        );
    }

    #[test]
    fn simple_layout_and_infer() {
        let layout = object(json!({
            "name": {"label": "Name", "format_mask": "str", "alignment": "left"},
            "age": {"label": "Age", "format_mask": "int", "alignment": "right"}
        }));
        let result = convert_layout(&layout).unwrap();
        assert_eq!(
            result
                .get("groups")
                .and_then(|groups| groups.get("header"))
                .and_then(Value::as_array)
                .map(|v| v.len()),
            Some(2)
        );
        let inferred = infer_layout(&[value(
            json!({"name": "John", "age": 30, "price": 9.9, "active": true, "items": [1]}),
        )]);
        let header = inferred
            .get("groups")
            .and_then(|groups| groups.get("header"))
            .and_then(Value::as_array)
            .unwrap();
        let masks: HashMap<&str, &str> = header
            .iter()
            .map(|field| {
                (
                    field.get("name").and_then(Value::as_str).unwrap(),
                    field.get("format_mask").and_then(Value::as_str).unwrap(),
                )
            })
            .collect();
        assert_eq!(masks.get("age"), Some(&"int"));
        assert_eq!(masks.get("price"), Some(&"float"));
        assert_eq!(masks.get("active"), Some(&"str"));
        assert!(!masks.contains_key("items"));
    }

    #[test]
    fn build_report_footers_and_summary() {
        let layout = object(json!({
            "company": {"label": "Company", "format_mask": "str", "alignment": "left"},
            "orders": {
                "order": {"label": "Code", "format_mask": "int", "alignment": "right"},
                "total": {"label": "Total", "format_mask": "float", "alignment": "right", "aggregate": "sum"},
                "items": {
                    "qty": {"label": "Qty", "format_mask": "int", "alignment": "right", "aggregate": "sum"},
                    "unit_price": {"label": "Unit", "format_mask": "float", "alignment": "right"}
                }
            }
        }));
        let data = vec![value(json!({
            "company": "ACME",
            "orders": [
                {"order": 1, "total": 4000, "items": [{"qty": 1, "unit_price": 1500}, {"qty": 2, "unit_price": 1250}]},
                {"order": 2, "total": 2000, "items": [{"qty": 4, "unit_price": 500}]}
            ]
        }))];
        let (dataset, layout) = build_report(&data, &layout).unwrap();
        let company = &dataset.get("groups").and_then(Value::as_array).unwrap()[0];
        assert_eq!(
            company.get("footer").and_then(|f| f.get("total")).and_then(Value::as_f64),
            Some(6000.0)
        );
        let first = &company.get("groups").and_then(Value::as_array).unwrap()[0];
        assert_eq!(
            first
                .get("details")
                .and_then(|d| d.get("items"))
                .and_then(|t| t.get("footer"))
                .and_then(|f| f.get("qty"))
                .and_then(Value::as_i64),
            Some(3)
        );
        assert_eq!(
            dataset.get("summary").and_then(|s| s.get("total")).and_then(Value::as_f64),
            Some(6000.0)
        );
        assert_eq!(dataset.get("summary").and_then(|s| s.get("qty")).and_then(Value::as_i64), Some(7));
        assert_eq!(layout.get("summary").and_then(Value::as_array).map(|v| v.len()), Some(2));
    }

    #[test]
    fn print_when_and_order_by() {
        let layout = object(json!({
            "company": {"label": "Company", "format_mask": "str", "alignment": "left"},
            "orders": {
                "order": {"label": "Code", "format_mask": "int", "alignment": "right"},
                "$print_when": {"field": "status", "not_equals": "cancelled"},
                "$order_by": "-order"
            }
        }));
        let data = vec![value(json!({
            "company": "ACME",
            "orders": [
                {"order": 1, "status": "paid"},
                {"order": 3, "status": "cancelled"},
                {"order": 2, "status": "paid"}
            ]
        }))];
        let (dataset, _) = build_report(&data, &layout).unwrap();
        let rows = dataset.get("groups").and_then(Value::as_array).unwrap()[0]
            .get("details")
            .and_then(|details| details.get("orders"))
            .and_then(|table| table.get("rows"))
            .and_then(Value::as_array)
            .unwrap();
        let orders: Vec<i64> = rows.iter().filter_map(|row| row.get("order").and_then(Value::as_i64)).collect();
        assert_eq!(orders, [2, 1]);
    }

    #[test]
    fn running_balance() {
        let rows = vec![
            value(json!({"amount": 100})),
            value(json!({"amount": -30})),
            value(json!({"amount": "x"})),
            value(json!({"other": 1})),
        ];
        let field_defs = object(json!({"balance": {"label": "Balance", "running_balance": "amount"}}));
        let result = apply_running_balance(&rows, &field_defs).unwrap();
        let balances: Vec<Option<f64>> = result.iter().map(|row| row.get("balance").and_then(Value::as_f64)).collect();
        assert_eq!(balances, [Some(100.0), Some(70.0), Some(70.0), Some(70.0)]);

        let field_defs = object(json!({"balance": {"label": "Balance", "running_balance": {"of": "amount", "start": 1000}}}));
        let result = apply_running_balance(&rows, &field_defs).unwrap();
        let balances: Vec<Option<f64>> = result.iter().map(|row| row.get("balance").and_then(Value::as_f64)).collect();
        assert_eq!(balances, [Some(1100.0), Some(1070.0), Some(1070.0), Some(1070.0)]);

        let field_defs = object(json!({"balance": {"running_balance": {"of": "amount", "start": "x"}}}));
        assert!(apply_running_balance(&rows, &field_defs).is_err());
        let field_defs = object(json!({"balance": {"running_balance": 5}}));
        assert!(apply_running_balance(&rows, &field_defs).is_err());

        let field = value(json!({"color_scale": {"min": "#000000", "max": "#ffffff"}, "color_domain": [0.0, 10.0]}));
        assert!(field_scale_fill(&Value::Int(10), &field).is_some());
        assert!(field_scale_fill(&Value::Int(0), &field).is_some());
        assert!(field_scale_fill(&Value::Int(5), &Value::Null).is_none());
    }

    #[test]
    fn aggregates_and_balances_keep_decimals_exact() {
        use rust_decimal::Decimal;

        let rows = vec![
            Value::Object(IndexMap::from([("v".to_string(), Value::Decimal(Decimal::new(1, 1)))])),
            Value::Object(IndexMap::from([("v".to_string(), Value::Decimal(Decimal::new(2, 1)))])),
        ];
        assert_eq!(aggregate_values(&rows, "v", "sum").unwrap(), Value::Decimal(Decimal::new(3, 1)));
        assert_eq!(aggregate_values(&rows, "v", "avg").unwrap(), Value::Decimal(Decimal::new(15, 2)));

        // A float input falls back to floating point.
        let floats = vec![value(json!({"v": 0.1})), value(json!({"v": 0.2}))];
        assert!(matches!(aggregate_values(&floats, "v", "sum").unwrap(), Value::Float(_)));

        let field_defs = object(json!({"balance": {"running_balance": "v"}}));
        let result = apply_running_balance(&rows, &field_defs).unwrap();
        assert_eq!(result[0].get("balance"), Some(&Value::Decimal(Decimal::new(1, 1))));
        assert_eq!(result[1].get("balance"), Some(&Value::Decimal(Decimal::new(3, 1))));
    }

    #[test]
    fn decimal_option_forces_exact_aggregates_and_balances() {
        let rows = vec![value(json!({"v": 0.1})), value(json!({"v": 0.2}))];
        assert!(matches!(
            aggregate_values_mode(&rows, "v", "sum", Some(false)).unwrap(),
            Value::Float(_)
        ));
        assert_eq!(
            aggregate_values_mode(&rows, "v", "sum", Some(true)).unwrap(),
            Value::Decimal(Decimal::new(3, 1))
        );
        assert_eq!(
            aggregate_values_mode(&rows, "v", "avg", Some(true)).unwrap(),
            Value::Decimal(Decimal::new(15, 2))
        );

        let layout = object(json!({"v": {"label": "V", "aggregate": "sum", "decimal": true}}));
        let (dataset, rendered_layout) = build_report(&rows, &layout).unwrap();
        let header = rendered_layout
            .get("groups")
            .and_then(|groups| groups.get("header"))
            .and_then(Value::as_array)
            .and_then(|header| header.first())
            .unwrap();
        assert_eq!(header.get("decimal").and_then(Value::as_bool), Some(true));
        assert_eq!(
            dataset.get("summary").and_then(|summary| summary.get("v")),
            Some(&Value::Decimal(Decimal::new(3, 1)))
        );

        let field_defs = object(json!({"balance": {"running_balance": {"of": "v", "start": 1}, "decimal": true}}));
        let balanced = apply_running_balance(&rows, &field_defs).unwrap();
        assert_eq!(balanced[0].get("balance"), Some(&Value::Decimal(Decimal::new(11, 1))));
        assert_eq!(balanced[1].get("balance"), Some(&Value::Decimal(Decimal::new(13, 1))));
        let float_defs = object(json!({"balance": {"running_balance": "v", "decimal": false}}));
        let balanced = apply_running_balance(&rows, &float_defs).unwrap();
        assert!(matches!(balanced[0].get("balance"), Some(Value::Float(_))));

        let invalid = object(json!({"v": {"label": "V", "aggregate": "sum", "decimal": "yes"}}));
        assert!(build_report(&rows, &invalid).unwrap_err().to_string().contains("decimal"));
    }

    #[test]
    fn aggregates_and_conditions() {
        let rows = vec![
            value(json!({"v": 10})),
            value(json!({"v": 20})),
            value(json!({"v": null})),
            value(json!({"x": 1})),
        ];
        assert_eq!(aggregate_values(&rows, "v", "sum").unwrap().as_f64(), Some(30.0));
        assert_eq!(aggregate_values(&rows, "v", "count").unwrap().as_i64(), Some(4));
        assert_eq!(aggregate_values(&rows, "v", "avg").unwrap().as_f64(), Some(15.0));
        assert_eq!(aggregate_values(&rows, "v", "median").unwrap().as_f64(), Some(15.0));
        assert_eq!(aggregate_values(&rows, "v", "distinct").unwrap(), Value::UInt(2));
        let condition = object(json!({"field": "v", "gt": 15}));
        assert!(evaluate_condition(&value(json!({"v": 20})), &condition).unwrap());
    }

    #[test]
    fn sort_filter_and_aggregate_edges() {
        let rows = vec![
            value(json!({"v": 2})),
            value(json!({"v": null})),
            value(json!({"v": 1})),
            value(json!({"x": 1})),
        ];
        let sorted = sort_rows(&rows, Some(&value(json!({"field": "v", "direction": "asc"})))).unwrap();
        assert_eq!(sorted[0].get("v"), Some(&Value::Int(1)));
        assert_eq!(sorted[1].get("v"), Some(&Value::Int(2)));
        assert!(sorted[2].get("v").is_none_or(Value::is_null));

        let desc = sort_rows(&rows, Some(&value(json!("-v")))).unwrap();
        assert_eq!(desc[0].get("v"), Some(&Value::Int(2)));
        assert_eq!(desc[1].get("v"), Some(&Value::Int(1)));

        let multi = value(json!([{"field": "v", "direction": "asc"}, {"field": "x", "direction": "desc"}]));
        assert_eq!(sort_rows(&rows, Some(&multi)).unwrap().len(), 4);
        assert!(sort_rows(&rows, Some(&value(json!(5)))).is_err());
        assert!(sort_rows(&rows, Some(&value(json!({"direction": "asc"})))).is_err());
        assert!(sort_rows(&rows, Some(&value(json!({"field": "v", "direction": "up"})))).is_err());
        assert_eq!(sort_rows(&rows, None).unwrap().len(), 4);

        assert!(filter_rows(&rows, Some(&value(json!(5)))).is_err());
        assert!(filter_rows(&rows, Some(&value(json!({"gt": 1})))).is_err());
        assert_eq!(filter_rows(&rows, None).unwrap().len(), 4);
        assert_eq!(filter_rows(&rows, Some(&value(json!({"field": "v", "gt": 1})))).unwrap().len(), 1);

        let numbers = vec![
            value(json!({"v": 3})),
            value(json!({"v": 1.5})),
            value(json!({"v": 2})),
            value(json!({"v": "x"})),
        ];
        assert_eq!(aggregate_values(&numbers, "v", "min").unwrap().as_f64(), Some(1.5));
        assert_eq!(aggregate_values(&numbers, "v", "max").unwrap().as_f64(), Some(3.0));
        assert_eq!(aggregate_values(&numbers, "v", "median").unwrap().as_f64(), Some(2.0));
        assert!(aggregate_values(&numbers, "v", "nope").is_err());
        assert_eq!(color_domain(&[Value::Int(1), Value::UInt(2), Value::Float(3.5)]), Some((1.0, 3.5)));
        assert_eq!(color_domain(&[Value::Null, Value::String("x".into())]), None);

        let scale = color_scale(&value(json!({"min": "#abc", "max": "#ffffff"})), "f").unwrap();
        assert_eq!(scale.get("min"), Some(&Value::String("#abc".into())));
        assert!(color_scale(&value(json!({"min": "#abc"})), "f").is_err());
        assert!(footnote(&value(json!("Note")), "f").is_ok());
    }

    #[test]
    fn nested_layout_and_invalid_data_paths() {
        let layout = object(json!({
            "company": {"label": "Company", "format_mask": "str", "alignment": "left"},
            "orders": {
                "order": {"label": "Order", "format_mask": "int", "alignment": "right"},
                "items": {"qty": {"label": "Qty", "format_mask": "int", "alignment": "right"}}
            }
        }));
        let converted = convert_layout(&layout).unwrap();
        let group = converted
            .get("groups")
            .and_then(|groups| groups.get("groups"))
            .and_then(|groups| groups.get("detail"))
            .and_then(Value::as_array)
            .unwrap();
        assert_eq!(group.len(), 1);

        assert!(build_report(&[value(json!(1))], &layout).is_err());
        let layout = object(json!({"orders": {"order": {"label": "Order", "format_mask": "int", "alignment": "right"}}}));
        assert!(build_report(&[value(json!({"orders": 1}))], &layout).is_err());
    }

    #[test]
    fn color_domains_and_condition_errors() {
        assert!(evaluate_condition(&value(json!({})), &object(json!({"gt": 1}))).is_err());
        let layout = object(json!({
            "amount": {
                "label": "Amount",
                "format_mask": "float",
                "alignment": "right",
                "color_scale": {"min": "#000000", "max": "#ffffff"}
            }
        }));
        let (_, layout_value) = build_report(&[value(json!({"amount": 1})), value(json!({"amount": 3}))], &layout).unwrap();
        let field = layout_value
            .get("groups")
            .and_then(|groups| groups.get("header"))
            .and_then(Value::as_array)
            .unwrap()[0]
            .clone();
        assert!(field.get("color_domain").is_some(), "{field:?}");
    }

    #[test]
    fn footnotes_assigned_in_render_order() {
        let mut layout = Value::Object(object(json!({
            "groups": {
                "header": [
                    {"name": "a", "label": "A", "footnote": {"mark": null, "text": "First"}},
                    {"name": "b", "label": "B", "footnote": {"mark": null, "text": "Second"}},
                    {"name": "c", "label": "C", "footnote": {"mark": null, "text": "First"}}
                ]
            }
        })));
        assign_report_footnotes(&mut layout, None).unwrap();
        let header = layout
            .get("groups")
            .and_then(|g| g.get("header"))
            .and_then(Value::as_array)
            .unwrap();
        let marks: Vec<&str> = header
            .iter()
            .map(|field| field.get("footnote").and_then(|n| n.get("mark")).and_then(Value::as_str).unwrap())
            .collect();
        assert_eq!(marks, ["*", "†", "*"]);
        let collected = collect_footnotes(&layout);
        assert_eq!(
            collected,
            vec![("*".to_string(), "First".to_string()), ("†".to_string(), "Second".to_string())]
        );
    }
    #[test]
    fn spanner_spans_are_marked() {
        let layout = value(json!({
            "a": {"label": "A", "spanner": "Group"},
            "b": {"label": "B", "spanner": "Group"},
            "c": {"label": "C"}
        }));
        let data = vec![value(json!({"a": 1, "b": 2, "c": 3}))];
        let (_, built) = build_report(&data, layout.as_object().unwrap()).unwrap();
        let header = built
            .get("groups")
            .and_then(|groups| groups.get("header"))
            .and_then(Value::as_array)
            .unwrap();
        assert_eq!(header[0].get("spanner_span"), Some(&Value::UInt(2)));
        assert_eq!(header[1].get("spanner_continue"), Some(&Value::Bool(true)));
        assert!(header[2].get("spanner_span").is_none());
    }

    #[test]
    fn ordering_aggregate_numeric_and_conversion_edges() {
        let rows = [
            value(json!({"v": 2})),
            value(json!({"v": 1})),
            value(json!({"v": null})),
            Value::Int(1),
        ];
        let sorted = sort_rows(&rows, Some(&value(json!("v")))).unwrap();
        assert_eq!(sorted[0].get("v"), Some(&Value::Int(1)));

        let even = [
            value(json!({"v": 1})),
            value(json!({"v": 2})),
            value(json!({"v": 3})),
            value(json!({"v": 4})),
        ];
        assert_eq!(aggregate_values(&even, "v", "median").unwrap().as_f64(), Some(2.5));
        let unsigned = [value(json!({"v": 1u64})), value(json!({"v": 2u64}))];
        assert_eq!(aggregate_values(&unsigned, "v", "sum").unwrap().as_f64(), Some(3.0));
        let decimals = [value(json!({"v": 1.5})), value(json!({"v": 2.5}))];
        assert_eq!(aggregate_values(&decimals, "v", "sum").unwrap().as_f64(), Some(4.0));
        let missing = [value(json!({"x": 1}))];
        assert_eq!(aggregate_values(&missing, "v", "sum").unwrap(), Value::String(String::new()));
        assert_eq!(aggregate_values(&missing, "v", "avg").unwrap(), Value::String(String::new()));
        let distinct = [
            value(json!({"v": null})),
            value(json!({"v": 1})),
            value(json!({"v": 1.0})),
            value(json!({"v": 2})),
            Value::Int(1),
        ];
        assert_eq!(aggregate_values(&distinct, "v", "distinct").unwrap(), Value::UInt(2));
        assert_eq!(color_domain(&[Value::Decimal(rust_decimal::Decimal::new(15, 1))]), Some((1.5, 1.5)));

        let layout = object(json!({
            "g": {"a": {"label": "A"}},
            "x": {"label": "X"}
        }));
        assert!(convert_data(&[value(json!(1))], &layout).is_err());
        assert!(convert_data(&[value(json!({"g": 1}))], &layout).is_err());
        assert!(convert_data(&[value(json!({"g": [{"a": 1}, 2], "x": 3}))], &layout).is_ok());

        let bad_balance = object(json!({
            "balance": {"label": "Balance", "format_mask": "float", "running_balance": {"of": "delta", "start": "bad"}}
        }));
        assert!(apply_running_balance(&[value(json!({"delta": 1}))], &bad_balance).is_err());
        let null_balance = object(json!({
            "balance": {"label": "Balance", "format_mask": "float", "running_balance": null}
        }));
        assert!(apply_running_balance(&[value(json!({"delta": 1}))], &null_balance).is_ok());
    }
}
