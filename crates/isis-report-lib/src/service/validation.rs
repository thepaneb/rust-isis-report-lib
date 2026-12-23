use std::path::Path;

use indexmap::IndexMap;

use crate::error::{Error, Result};
use crate::payload::Limits;
use crate::value::Value;

use super::prepare_report;

pub(super) fn error_field(error: &Error) -> Option<&str> {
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

pub(super) fn validation_error_entry(error: &Error) -> Value {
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
