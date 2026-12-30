//! Jinja-compatible HTML rendering with bundled templates.
//!
//! `minijinja` provides the template language (macros, inheritance, imports
//! and autoescape). A custom `template_dir` is layered over the bundled
//! templates, so it can override `tabular.jinja` or add a new template.
//!
//! Report data is untrusted: templates render with HTML autoescape and the
//! only raw markup is the pre-built, escaped SVG returned by `fmt` for the
//! `sparkline` mask.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use minijinja::value::{Kwargs, Rest, Serde, Value as MjValue};
use minijinja::{AutoEscape, Environment, TemplateSource};
use regex::Regex;

use crate::error::{Error, Result};
use crate::formatting::{cell_style, format_value, part_style};
use crate::value::Value;

const BASE: &str = include_str!("../templates/base.jinja");
const TABULAR: &str = include_str!("../templates/tabular.jinja");
const SECTIONS: &str = include_str!("../templates/sections.jinja");
const TABULAR_SECTIONS: &str = include_str!("../templates/tabular_sections.jinja");
const INTERACTIVE: &str = include_str!("../templates/interactive.jinja");
const COMPONENTS: &str = include_str!("../templates/components.jinja");

static BUNDLED: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    let mut templates = HashMap::new();
    templates.insert("base.jinja", BASE);
    templates.insert("tabular.jinja", TABULAR);
    templates.insert("sections.jinja", SECTIONS);
    templates.insert("tabular_sections.jinja", TABULAR_SECTIONS);
    templates.insert("interactive.jinja", INTERACTIVE);
    templates.insert("components.jinja", COMPONENTS);
    templates
});

static ROOT_BLOCK_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r":root\s*\{([^}]*)\}").expect("valid root regex"));
static ROOT_VAR_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"--([\w-]+)\s*:\s*([^;]+);").expect("valid root var regex"));
static VAR_USE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"var\(\s*--([\w-]+)\s*(?:,\s*([^)]*))?\)").expect("valid var use regex"));
static LINK_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<link\b[^>]*>").expect("valid link regex"));

/// Map physical `left`/`right` alignment to logical `start`/`end`.
pub fn text_align(value: Option<&str>) -> String {
    match value {
        Some("left") => "start".to_string(),
        Some("right") => "end".to_string(),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

fn from_mj(value: &MjValue) -> Value {
    if value.is_undefined() || value.is_none() {
        return Value::Null;
    }
    match serde_json::to_value(value) {
        Ok(json) => Value::from_json(json),
        Err(_) => Value::String(value.to_string()),
    }
}

fn to_mj(value: &Value) -> MjValue {
    MjValue::from(Serde(value))
}

fn template_error(name: &str, error: minijinja::Error) -> Error {
    Error::template_field(
        name,
        format!("Template {name:?} uses blocked constructs or invalid template: {error}"),
    )
}

fn safe_join(base: &Path, name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.starts_with('/') || name.starts_with('\\') {
        return None;
    }
    let mut path = base.to_path_buf();
    for component in Path::new(name).components() {
        match component {
            Component::Normal(component) => path.push(component),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if path.is_file() {
        Some(path)
    } else {
        None
    }
}

fn build_env(template_dir: Option<&Path>, meta: &Value) -> Result<Environment<'static>> {
    if let Some(template_dir) = template_dir {
        if !template_dir.is_dir() {
            return Err(Error::TemplateDirNotFound(template_dir.to_path_buf()));
        }
    }
    let custom_dir = template_dir.map(Path::to_path_buf);
    let mut env = Environment::new();
    env.set_auto_escape_callback(|_| AutoEscape::Html);
    env.set_loader(move |name| {
        if let Some(dir) = &custom_dir {
            if let Some(path) = safe_join(dir, name) {
                let source = std::fs::read_to_string(&path).map_err(|error| {
                    minijinja::Error::new(
                        minijinja::ErrorKind::InvalidOperation,
                        format!("cannot read template {name:?}: {error}"),
                    )
                })?;
                return Ok(Some(TemplateSource::new(source)));
            }
        }
        Ok(BUNDLED.get(name).map(|source| TemplateSource::new(*source)))
    });

    let locale = meta.get("locale").and_then(Value::as_str).unwrap_or("pt-BR").to_string();
    let currency = meta.get("currency").and_then(Value::as_str).map(str::to_string);
    env.add_function(
        "fmt",
        move |value: MjValue, mask: Option<String>, kwargs: Kwargs| -> std::result::Result<MjValue, minijinja::Error> {
            let field = kwargs.get::<Option<MjValue>>("field")?.map(|field| from_mj(&field));
            let value = from_mj(&value);
            let mask = mask.unwrap_or_else(|| "str".to_string());
            let text = format_value(&value, &mask, &locale, currency.as_deref(), field.as_ref())
                .map_err(|error| minijinja::Error::new(minijinja::ErrorKind::InvalidOperation, error.to_string()))?;
            let markdown = field.as_ref().and_then(|field| field.get("markdown")).and_then(Value::as_bool) == Some(true);
            let text = if markdown { crate::formatting::markdown_html(&text) } else { text };
            Ok(if mask == "sparkline" || markdown {
                MjValue::from_safe_string(text)
            } else {
                MjValue::from(text)
            })
        },
    );
    env.add_function(
        "cellstyle",
        |value: MjValue, field: MjValue| -> std::result::Result<String, minijinja::Error> {
            if field.is_undefined() || field.is_none() {
                return Ok(String::new());
            }
            let value = from_mj(&value);
            let field = from_mj(&field);
            cell_style(&value, &field).map_err(|error| minijinja::Error::new(minijinja::ErrorKind::InvalidOperation, error.to_string()))
        },
    );
    env.add_function("text_align", |value: Option<String>| -> String { text_align(value.as_deref()) });
    let styles = meta.get("style").cloned();
    env.add_function("partstyle", move |location: String| -> String {
        part_style(styles.as_ref(), &location)
    });
    env.add_function("rowstyle", |row: MjValue, rules: MjValue| -> String {
        let row = from_mj(&row);
        match from_mj(&rules) {
            Value::Array(rules) => crate::formatting::row_style(&row, &rules),
            _ => String::new(),
        }
    });
    env.add_function(
        "zip",
        |values: Rest<MjValue>| -> std::result::Result<Vec<Vec<MjValue>>, minijinja::Error> {
            let mut sequences: Vec<Vec<MjValue>> = Vec::new();
            for value in values.iter() {
                let mut items = Vec::new();
                for item in value.try_iter()? {
                    items.push(item);
                }
                sequences.push(items);
            }
            let length = sequences.iter().map(Vec::len).min().unwrap_or(0);
            let mut out = Vec::with_capacity(length);
            for index in 0..length {
                out.push(sequences.iter().map(|sequence| sequence[index].clone()).collect());
            }
            Ok(out)
        },
    );
    Ok(env)
}

/// Render the report HTML.
pub fn render_report_html(
    dataset: &Value,
    layout: &Value,
    meta: &Value,
    template_name: &str,
    template_dir: Option<&Path>,
    inline_css: bool,
) -> Result<String> {
    render_report_html_with_accessibility(dataset, layout, meta, template_name, template_dir, inline_css, false, false)
}

/// Render report HTML with optional accessible table/title semantics.
///
/// The default HTML output stays byte-compatible with the Python reference;
/// PDF/UA generation opts into captions and explicit table header scopes.
#[allow(clippy::too_many_arguments)] // one flag per output mode keeps the call sites explicit
pub(crate) fn render_report_html_with_accessibility(
    dataset: &Value,
    layout: &Value,
    meta: &Value,
    template_name: &str,
    template_dir: Option<&Path>,
    inline_css: bool,
    accessible: bool,
    interactive: bool,
) -> Result<String> {
    let env = build_env(template_dir, meta)?;
    let template = env
        .get_template(template_name)
        .map_err(|error| template_error(template_name, error))?;
    let context = minijinja::context! {
        dataset => to_mj(dataset),
        layout => to_mj(layout),
        meta => to_mj(meta),
        accessible => accessible,
        interactive => interactive,
    };
    let html = template.render(context).map_err(|error| template_error(template_name, error))?;
    if inline_css {
        inline_css_document(&html)
    } else {
        Ok(html)
    }
}

/// Variables the renderer provides to every template.
pub const TEMPLATE_CONTEXT: &[&str] = &["dataset", "layout", "meta", "accessible", "interactive"];

/// Names the renderer registers as template functions.
const TEMPLATE_FUNCTIONS: &[&str] = &["fmt", "cellstyle", "text_align", "partstyle", "rowstyle", "zip"];

/// Result of [`lint_template`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct TemplateLint {
    /// Every variable the template reads.
    pub variables: Vec<String>,
    /// Variables whose first segment the rendering context does not provide.
    pub unknown_variables: Vec<String>,
}

/// Lint a template: resolve it with the renderer environment and report the
/// variables it reads that the rendering context does not provide.
///
/// Syntax and resolution errors return the same [`Error`] as rendering.
pub fn lint_template(template_name: &str, template_dir: Option<&Path>, meta: &Value) -> Result<TemplateLint> {
    let env = build_env(template_dir, meta)?;
    let template = env
        .get_template(template_name)
        .map_err(|error| template_error(template_name, error))?;
    let mut variables: Vec<String> = template.undeclared_variables(true).into_iter().collect();
    variables.sort();
    let unknown_variables = variables
        .iter()
        .filter(|name| {
            let root = name.split('.').next().unwrap_or(name);
            !TEMPLATE_CONTEXT.contains(&root) && !TEMPLATE_FUNCTIONS.contains(&root)
        })
        .cloned()
        .collect();
    Ok(TemplateLint {
        variables,
        unknown_variables,
    })
}

/// Resolve `var(--name[, fallback])` from the document's `:root` values.
pub fn resolve_css_vars(html: &str) -> String {
    let mut variables: HashMap<String, String> = HashMap::new();
    for block in ROOT_BLOCK_RE.captures_iter(html) {
        let Some(body) = block.get(1) else {
            continue;
        };
        for variable in ROOT_VAR_RE.captures_iter(body.as_str()) {
            let Some(name) = variable.get(1) else {
                continue;
            };
            let Some(value) = variable.get(2) else {
                continue;
            };
            variables.insert(name.as_str().to_string(), value.as_str().trim().to_string());
        }
    }
    VAR_USE_RE
        .replace_all(html, |captures: &regex::Captures<'_>| {
            let name = captures.get(1).map(|m| m.as_str()).unwrap_or_default();
            if let Some(value) = variables.get(name) {
                return value.clone();
            }
            captures
                .get(2)
                .map(|fallback| fallback.as_str().trim().to_string())
                .unwrap_or_else(|| captures.get(0).map(|m| m.as_str()).unwrap_or_default().to_string())
        })
        .to_string()
}

/// Inline the document stylesheet (email clients).
pub fn inline_css_document(html: &str) -> Result<String> {
    let without_links = LINK_RE.replace_all(html, "").to_string();
    let resolved = resolve_css_vars(&without_links);
    #[cfg(feature = "email")]
    {
        css_inline::inline(&resolved).map_err(|error| Error::message(format!("Inline CSS failed: {error}")))
    }
    #[cfg(not(feature = "email"))]
    {
        let _ = resolved;
        Err(Error::FeatureDisabled("Inline CSS requires the 'email' feature (css-inline)"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn value(value: serde_json::Value) -> Value {
        Value::from_json(value)
    }

    #[test]
    fn renders_simple_tabular_html() {
        let dataset = value(json!({
            "groups": [{"fields": {"company": "ACME"}, "details": {"orders": {"rows": [{"order": 750, "total": 4000}]}}}],
            "summary": null
        }));
        let layout = value(json!({
            "groups": {
                "header": [{"name": "company", "label": "Company", "format_mask": "str", "alignment": "left"}],
                "details": {"orders": [{"name": "order", "label": "Code", "format_mask": "int", "alignment": "right"}, {"name": "total", "label": "Total", "format_mask": "float", "alignment": "right"}]}
            }
        }));
        let meta =
            value(json!({"title": "Order", "sub_title": "2024", "mode": "exact", "direction": "ltr", "printed_at": "2024-01-01 10:00"}));
        let html = render_report_html(&dataset, &layout, &meta, "tabular.jinja", None, false).unwrap();
        assert!(html.contains("Order"));
        assert!(html.contains("ACME"));
        assert!(html.contains("750"));
        assert!(html.contains("4.000,00"));
    }

    #[test]
    fn renders_accessible_titles_captions_and_table_headers() {
        let dataset = value(json!({
            "groups": [{"fields": {"company": "ACME"}, "details": {"orders": {"rows": [{"order": 750, "total": 4000}]}}}],
            "summary": null
        }));
        let layout = value(json!({
            "groups": {
                "header": [{"name": "company", "label": "Company", "format_mask": "str", "alignment": "left"}],
                "details": {"orders": [{"name": "order", "label": "Code", "format_mask": "int", "alignment": "right"}]}
            }
        }));
        let meta = value(json!({"title": "Order <Q4>", "locale": "pt-BR", "direction": "rtl"}));
        let html = render_report_html_with_accessibility(&dataset, &layout, &meta, "tabular.jinja", None, false, true, false).unwrap();
        assert!(html.contains("<html lang=\"pt-BR\" dir=\"rtl\">"));
        assert!(html.contains("<title>Order &lt;Q4&gt;</title>"));
        assert!(html.contains("<caption>Order &lt;Q4&gt;</caption>"));
        assert!(html.contains("<th scope=\"col\""));

        let meta = value(json!({"locale": "en-US"}));
        let html = render_report_html_with_accessibility(&dataset, &layout, &meta, "tabular.jinja", None, false, true, false).unwrap();
        assert!(html.contains("<title>Isis Report</title>"));

        let meta = value(json!({"title": "Order <Q4>", "locale": "pt-BR", "direction": "rtl"}));
        let html = render_report_html(&dataset, &layout, &meta, "tabular.jinja", None, false).unwrap();
        assert!(html.contains("<title>Order &lt;Q4&gt;</title>"));
        assert!(!html.contains("<caption>"));
        // Header scopes are valid HTML in every mode, matching the Python reference.
        assert!(html.contains("scope=\"col\""));
    }

    #[test]
    fn renders_markdown_cells_and_hides_missing_fields() {
        let markdown_payload = value(json!({
            "meta": {"title": "T"},
            "layout": {"v": {"label": "V", "markdown": true}},
            "data": [{"v": "**bold** <script>alert</script>"}]
        }));
        let html = crate::api::render_html(&markdown_payload, None, "tabular.jinja", false, None).unwrap();
        assert!(html.contains("<strong>bold</strong> &lt;script&gt;alert&lt;/script&gt;"), "{html}");
        assert!(!html.contains("<script>alert"), "{html}");
        let csv = crate::api::generate_csv(&markdown_payload, ',', false, None).unwrap();
        assert!(csv.contains("**bold**"), "{csv}");

        let hide_payload = value(json!({
            "meta": {"title": "T"},
            "layout": {
                "orders": {
                    "order": {"label": "Order"},
                    "customer": {"label": "Customer", "hide_if_missing": true},
                    "city": {"label": "City"},
                    "items": {"qty": {"label": "Qty"}}
                }
            },
            "data": [{"orders": [{"order": 1, "city": "Recife", "items": [{"qty": 2}]}]}]
        }));
        let html = crate::api::render_html(&hide_payload, None, "tabular.jinja", false, None).unwrap();
        assert!(!html.contains("Customer"), "{html}");
        assert!(html.contains("City") && html.contains("Recife"), "{html}");

        let invalid = value(json!({
            "meta": {"title": "T"},
            "layout": {"v": {"label": "V", "markdown": "yes"}},
            "data": [{"v": 1}]
        }));
        assert!(crate::api::render_html(&invalid, None, "tabular.jinja", false, None).is_err());
        let invalid_hide = value(json!({
            "meta": {"title": "T"},
            "layout": {"v": {"label": "V", "hide_if_missing": "yes"}},
            "data": [{"v": 1}]
        }));
        assert!(crate::api::render_html(&invalid_hide, None, "tabular.jinja", false, None).is_err());
    }

    #[test]
    fn renders_accessible_logo_toc_and_chart() {
        let dataset = value(json!({
            "sections": [
                {"type": "toc", "items": [{"anchor": "s1", "title": "Intro"}]},
                {
                    "type": "chart",
                    "title": "Trend",
                    "svg": "<svg><rect/></svg>",
                    "svg_accessible": "<svg><title>Trend</title><rect/></svg>"
                }
            ]
        }));
        let layout = value(json!({}));
        let meta = value(json!({"title": "Report", "locale": "en-US"}));
        let html = render_report_html_with_accessibility(&dataset, &layout, &meta, "sections.jinja", None, false, true, false).unwrap();
        assert!(html.contains("role=\"img\" aria-label=\"isis-report-lib logo\""), "{html}");
        assert!(html.contains("<p><a href=\"#s1\">Intro</a></p>"), "{html}");
        assert!(html.contains("<svg><title>Trend</title><rect/></svg>"), "{html}");

        let html = render_report_html(&dataset, &layout, &meta, "sections.jinja", None, false).unwrap();
        assert!(!html.contains("aria-label=\"Isis Report\""), "{html}");
        assert!(!html.contains("<p><a href=\"#s1\">Intro</a></p>"), "{html}");
        assert!(html.contains("<li><a href=\"#s1\">Intro</a></li>"), "{html}");
        assert!(html.contains("<svg><rect/></svg>"), "{html}");
        assert!(!html.contains("<title>Trend</title>"), "{html}");
    }

    #[test]
    fn renders_crosstab_caption_and_headers() {
        let dataset = value(json!({
            "sections": [{
                "type": "crosstab",
                "title": "Sales by region",
                "crosstab": {
                    "has_data": true,
                    "row_label": "Region",
                    "row_field": {},
                    "col_field": {"format_mask": "str"},
                    "col_headers": ["North"],
                    "row_headers": ["Pen"],
                    "cells": [[1]],
                    "row_totals": [1],
                    "col_totals": [1],
                    "grand_total": 1,
                    "totals": true,
                    "total_label": "Total",
                    "measure_field": {"format_mask": "int"},
                    "mask": "int"
                }
            }]
        }));
        let layout = value(json!({}));
        let meta = value(json!({"title": "Sales", "locale": "en-US"}));
        let html = render_report_html_with_accessibility(&dataset, &layout, &meta, "sections.jinja", None, false, true, false).unwrap();
        assert!(html.contains("<caption>Sales by region</caption>"));
        assert!(html.contains("<th scope=\"col\""));
    }

    #[test]
    fn resolves_css_variables_and_strips_links() {
        let html = r#"<html><head><link rel="stylesheet" href="http://x/y.css"><style>:root { --brand-color: #123456; }</style></head><body style="color: var(--brand-color, red)"></body></html>"#;
        let resolved = resolve_css_vars(html);
        assert!(resolved.contains("#123456"));
        assert!(!resolved.contains("red"));
    }

    #[test]
    fn missing_template_dir_fails() {
        let dataset = value(json!({"groups": []}));
        let layout = value(json!({"groups": {"header": []}}));
        let meta = value(json!({"title": "T"}));
        let error = render_report_html(&dataset, &layout, &meta, "tabular.jinja", Some(Path::new("does-not-exist")), false).unwrap_err();
        assert!(error.to_string().contains("Template directory not found"));
    }

    #[test]
    fn custom_template_dir_layers_over_bundled() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("custom.jinja"), "<html><body>CUSTOM:{{ meta.title }}</body></html>").unwrap();
        let dataset = value(json!({"groups": []}));
        let layout = value(json!({"groups": {"header": []}}));
        let meta = value(json!({"title": "Hi"}));
        let html = render_report_html(&dataset, &layout, &meta, "custom.jinja", Some(dir.path()), false).unwrap();
        assert!(html.contains("CUSTOM:Hi"));
    }

    #[test]
    fn meta_style_reaches_html_and_rejects_invalid_styles() {
        let payload = value(json!({
            "meta": {
                "title": "T",
                "style": {
                    "header": {"background": "#123456", "color": "#ffffff", "bold": false},
                    "title": {"color": "#0A2F46", "italic": true},
                    "summary": {"background": "#f5f5f5"}
                }
            },
            "layout": {"v": {"label": "V", "format_mask": "int", "aggregate": "sum"}},
            "data": [{"v": 1}]
        }));
        let html = crate::api::render_html(&payload, None, "tabular.jinja", false, None).unwrap();
        assert!(html.contains(".report thead th { color:#ffffff;background:#123456 }"), "{html}");
        assert!(html.contains(".header-table h2 { color:#0a2f46;font-style:italic }"), "{html}");
        assert!(html.contains(".summary { background:#f5f5f5 }"), "{html}");

        let invalid = [
            (json!({"title": "T", "style": {"body": {}}}), "meta.style"),
            (json!({"title": "T", "style": {"header": {"shadow": true}}}), "meta.style.header"),
            (
                json!({"title": "T", "style": {"header": {"color": "red"}}}),
                "meta.style.header.color",
            ),
            (json!({"title": "T", "style": {"title": {"bold": "yes"}}}), "meta.style.title.bold"),
            (json!({"title": "T", "style": "bad"}), "meta.style"),
        ];
        for (meta, expected) in invalid {
            let payload = value(json!({"meta": meta, "layout": {"a": {"label": "A"}}, "data": [{"a": 1}]}));
            let error = crate::api::render_html(&payload, None, "tabular.jinja", false, None).unwrap_err();
            assert!(error.to_string().contains(expected), "{expected}: {error}");
        }
    }

    #[test]
    fn component_library_macros_render() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("components_test.jinja"),
            "{% from 'components.jinja' import cover, signature_block, disclaimer, kpi_grid %}\
             {{ cover('Annual', subtitle='2026', company='ACME', lines=[('Period', 'FY26')]) }}\
             {{ kpi_grid([{'label': 'Total', 'value': 1234.5, 'format_mask': 'float'}, {'label': 'Name', 'value': 'Pen'}], fmt) }}\
             {{ signature_block('Gil', role='CFO', date='2026-12-17') }}\
             {{ disclaimer('Not financial advice.') }}",
        )
        .unwrap();
        let dataset = value(json!({"groups": []}));
        let layout = value(json!({"groups": {"header": []}}));
        let meta = value(json!({"title": "T", "locale": "en-US"}));
        let html = render_report_html(&dataset, &layout, &meta, "components_test.jinja", Some(dir.path()), false).unwrap();
        assert!(html.contains("Annual") && html.contains("FY26"), "{html}");
        assert!(html.contains("1,234.50"), "{html}");
        assert!(html.contains("Pen"), "{html}");
        assert!(html.contains("Gil") && html.contains("CFO"), "{html}");
        assert!(html.contains("Not financial advice."), "{html}");

        std::fs::write(
            dir.path().join("components_escape.jinja"),
            "{% from 'components.jinja' import cover, disclaimer %}\
             {{ cover('<b>Annual</b>', company='ACME & Co') }}\
             {{ disclaimer('<script>x</script>') }}",
        )
        .unwrap();
        let html = render_report_html(&dataset, &layout, &meta, "components_escape.jinja", Some(dir.path()), false).unwrap();
        assert!(html.contains("&lt;b&gt;Annual&lt;"), "{html}");
        assert!(html.contains("ACME &amp; Co"), "{html}");
        assert!(html.contains("&lt;script&gt;x&lt;"), "{html}");
        assert!(!html.contains("<script>"), "{html}");
    }

    #[test]
    fn escapes_untrusted_values() {
        let payload = value(json!({
            "meta": {"title": "<b>T</b>"},
            "data": [{"a": "<script>alert(1)</script><img src=x onerror=alert(2)>"}]
        }));
        let html = crate::api::render_html(&payload, None, "tabular.jinja", false, None).unwrap();
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(!html.contains("<img src=x"));
        assert!(html.contains("&lt;script&gt;"));
        assert!(html.contains("&lt;img"));
    }

    #[test]
    fn text_align_and_template_read_errors() {
        assert_eq!(text_align(None), "");
        assert_eq!(text_align(Some("center")), "center");
        assert!(safe_join(Path::new("."), "missing.jinja").is_none());
        assert!(safe_join(Path::new("."), "").is_none());
        assert!(safe_join(Path::new("."), "/abs.jinja").is_none());
        assert!(safe_join(Path::new("."), "../escape.jinja").is_none());

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("custom.jinja"), "<html></html>").unwrap();
        assert!(safe_join(dir.path(), "./custom.jinja").is_some());
        std::fs::write(dir.path().join("bad.jinja"), [0xff, 0xfe, 0x00]).unwrap();
        let dataset = value(json!({"groups": []}));
        let layout = value(json!({"groups": {"header": []}}));
        let meta = value(json!({"title": "T"}));
        let error = render_report_html(&dataset, &layout, &meta, "bad.jinja", Some(dir.path()), false).unwrap_err();
        assert!(error.to_string().contains("cannot read template"), "{error}");

        std::fs::write(dir.path().join("cell.jinja"), "{{ cellstyle(1, none) }}").unwrap();
        let html = render_report_html(&dataset, &layout, &meta, "cell.jinja", Some(dir.path()), false).unwrap();
        assert_eq!(html, "");
    }

    #[test]
    fn template_injection_is_blocked() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("evil.jinja"),
            "{{ ().__class__.__bases__ }}|{{ [].__class__ }}|{{ meta.title }}",
        )
        .unwrap();
        let payload = value(json!({"meta": {"title": "T"}, "data": []}));
        let error = crate::api::render_html(&payload, Some(dir.path()), "evil.jinja", false, None).unwrap_err();
        assert!(error.to_string().contains("blocked"), "{error}");
    }

    #[test]
    fn column_widths_render_a_colgroup() {
        let payload = value(json!({
            "meta": {"title": "T", "locale": "en-US"},
            "layout": {
                "company": {"label": "Company", "format_mask": "str"},
                "orders": {
                    "name": {"label": "Name", "format_mask": "str", "width": "12ch"},
                    "total": {"label": "Total", "format_mask": "int"}
                }
            },
            "data": [{"company": "ACME", "orders": [{"name": "Pen", "total": 1}]}]
        }));
        let html = crate::api::render_html(&payload, None, "tabular.jinja", false, None).unwrap();
        assert!(html.contains("<colgroup>"), "{html}");
        assert!(html.contains("<col style=\"width: 12ch\"/>"), "{html}");

        #[cfg(feature = "pdf")]
        {
            let payload = value(json!({"meta": {}, "layout": {"a": {"label": "A", "width": 0}}, "data": [{"a": 1}]}));
            let error = crate::api::generate_pdf(&payload, None).unwrap_err();
            assert!(error.to_string().contains("width"), "{error}");
        }
    }

    #[test]
    fn page_break_option_renders_a_break() {
        let payload = value(json!({
            "meta": {"title": "T", "locale": "en-US"},
            "layout": {"company": {"label": "Company", "format_mask": "str"}, "$page_break": "before"},
            "data": [{"company": "ACME"}, {"company": "Beta"}]
        }));
        let html = crate::api::render_html(&payload, None, "tabular.jinja", false, None).unwrap();
        assert_eq!(html.matches("break-before: page").count(), 1, "{html}");
    }

    #[test]
    fn detail_title_renders_a_caption() {
        let payload = value(json!({
            "meta": {"title": "T", "locale": "en-US"},
            "layout": {
                "company": {"label": "Company", "format_mask": "str"},
                "orders": {"$title": "Open orders", "code": {"label": "Code", "format_mask": "int"}}
            },
            "data": [{"company": "ACME", "orders": [{"code": 1}]}]
        }));
        let html = crate::api::render_html(&payload, None, "tabular.jinja", false, None).unwrap();
        assert!(html.contains("<caption>Open orders</caption>"), "{html}");
    }

    #[test]
    fn html_sections_are_sanitized() {
        let payload = value(json!({
            "meta": {"title": "T", "locale": "en-US"},
            "sections": [{"type": "html", "title": "Notice", "html": "<p>Hello</p><script>alert(1)</script>"}]
        }));
        let html = crate::api::render_html(&payload, None, "sections.jinja", false, None).unwrap();
        assert!(html.contains("<div class=\"html-section\"><p>Hello</p></div>"), "{html}");
        assert!(!html.contains("script"), "{html}");

        let payload = value(json!({"meta": {}, "sections": [{"type": "html"}]}));
        let error = crate::api::render_html(&payload, None, "sections.jinja", false, None).unwrap_err();
        assert!(error.to_string().contains("html section"), "{error}");
    }

    #[test]
    fn lint_reports_variables_and_syntax_errors() {
        let meta = value(json!({"title": "T", "locale": "en-US"}));
        let lint = lint_template("tabular.jinja", None, &meta).unwrap();
        assert!(lint.unknown_variables.is_empty(), "{:?}", lint.unknown_variables);
        assert!(lint.variables.iter().any(|name| name.starts_with("dataset")));

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("mystery.jinja"), "{{ mystery }}{{ dataset.groups }}").unwrap();
        let lint = lint_template("mystery.jinja", Some(dir.path()), &meta).unwrap();
        assert_eq!(lint.unknown_variables, vec!["mystery".to_string()]);

        std::fs::write(dir.path().join("broken.jinja"), "{% if %}").unwrap();
        assert!(lint_template("broken.jinja", Some(dir.path()), &meta).is_err());
    }
    #[test]
    fn spanners_render_a_header_row() {
        let payload = value(json!({
            "meta": {"title": "T", "locale": "en-US"},
            "layout": {
                "company": {"label": "Company"},
                "orders": {
                    "a": {"label": "A", "spanner": "Group"},
                    "b": {"label": "B", "spanner": "Group"}
                }
            },
            "data": [{"company": "ACME", "orders": [{"a": 1, "b": 2}]}]
        }));
        let html = crate::api::render_html(&payload, None, "tabular.jinja", false, None).unwrap();
        assert!(html.contains("<tr class=\"spanners\">"), "{html}");
        assert!(html.contains("scope=\"colgroup\""), "{html}");
    }
    #[test]
    fn interactive_mode_includes_the_filter_script() {
        let payload = value(json!({
            "meta": {"title": "T", "locale": "en-US"},
            "layout": {"a": {"label": "A"}},
            "data": [{"a": 1}]
        }));
        let plain = crate::api::render_html(&payload, None, "tabular.jinja", false, None).unwrap();
        assert!(!plain.contains("table-filter"));
        let report = crate::Report::from_value(payload).unwrap();
        let interactive = report.render_html(&crate::RenderOptions::default().with_interactive(true)).unwrap();
        assert!(interactive.contains("table-filter"), "expected the filter script");
    }
    #[cfg(feature = "pdf")]
    #[test]
    fn page_option_errors_carry_the_field() {
        let payload = value(json!({"meta": {"title": "T", "page": {"size": "huge"}}, "data": []}));
        let error = crate::api::generate_pdf(&payload, None).unwrap_err();
        match error {
            crate::Error::Option(detail) => assert_eq!(detail.field.as_deref(), Some("meta.page.size")),
            other => panic!("unexpected {other:?}"),
        }
    }
    #[test]
    fn themes_override_the_brand_tokens() {
        let payload = value(json!({
            "meta": {"title": "T", "locale": "en-US", "theme": "forest"},
            "layout": {"a": {"label": "A"}},
            "data": [{"a": 1}]
        }));
        let html = crate::api::render_html(&payload, None, "tabular.jinja", false, None).unwrap();
        assert!(html.contains("--brand-color: #1b7a3d;"), "{html}");
        assert!(html.contains("--light-strips: #eef5ef;"), "{html}");

        let payload = value(json!({"meta": {"title": "T", "theme": {"brand_color": "#ABCDEF"}}, "data": []}));
        let html = crate::api::render_html(&payload, None, "tabular.jinja", false, None).unwrap();
        assert!(html.contains("--brand-color: #abcdef;"), "{html}");
        assert!(html.contains("--light-strips: #f2f2f2;"), "{html}");

        let payload = value(json!({"meta": {"title": "T", "theme": "ocean"}, "data": []}));
        let html = crate::api::render_html(&payload, None, "tabular.jinja", false, None).unwrap();
        assert!(html.contains("--brand-color: #0b5c8a;"), "{html}");

        let payload = value(json!({"meta": {"title": "T", "theme": "mono", "accent_color": "#123456"}, "data": []}));
        let html = crate::api::render_html(&payload, None, "tabular.jinja", false, None).unwrap();
        assert!(html.contains("--brand-color: #123456;"), "{html}");

        let payload = value(json!({"meta": {"title": "T", "theme": "unknown"}, "data": []}));
        assert!(crate::api::render_html(&payload, None, "tabular.jinja", false, None).is_err());
    }
    #[test]
    fn row_rules_style_the_detail_rows() {
        let payload = value(json!({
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
        let html = crate::api::render_html(&payload, None, "tabular.jinja", false, None).unwrap();
        assert_eq!(html.matches("background:#abcdef").count(), 1, "{html}");
    }
    #[test]
    fn tooltips_render_title_attributes() {
        let payload = value(json!({
            "meta": {"title": "T", "locale": "en-US"},
            "layout": {
                "company": {"label": "Company"},
                "orders": {
                    "total": {"label": "Total", "tooltip_field": "hint"},
                    "note": {"label": "Note", "tooltip": "Static hint"},
                    "hint": {"label": "Hint", "visible": false}
                }
            },
            "data": [{"company": "ACME", "orders": [{"total": 1, "note": "x", "hint": "Dynamic hint"}]}]
        }));
        let html = crate::api::render_html(&payload, None, "tabular.jinja", false, None).unwrap();
        assert!(html.contains("title=\"Dynamic hint\""), "{html}");
        assert!(html.contains("title=\"Static hint\""), "{html}");
    }

    #[test]
    fn generated_html_is_structurally_accessible() {
        let payload = value(json!({
            "meta": {
                "title": "A11y",
                "sub_title": "Check",
                "locale": "en-US",
                "company": "ACME",
                "logo": "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
            },
            "sections": [
                {"type": "text", "title": "Intro", "paragraphs": ["Hello."]},
                {
                    "type": "table",
                    "title": "Sales",
                    "layout": {
                        "company": {"label": "Company"},
                        "items": {
                            "qty": {"label": "Qty", "format_mask": "int", "spanner": "Amounts"},
                            "price": {"label": "Price", "format_mask": "float", "spanner": "Amounts"},
                            "status": {"label": "Status"}
                        }
                    },
                    "data": [{"company": "ACME", "items": [{"qty": 1, "price": 2.5, "status": "ok"}]}]
                },
                {"type": "chart", "title": "Trend", "chart": {"kind": "bar", "labels": ["Jan", "Feb"], "values": [10, 20]}},
                {"type": "chart", "title": "Share", "chart": {"kind": "pie", "labels": ["A", "B"], "values": [1, 2]}},
                {"type": "kpi", "title": "Totals", "items": [{"label": "Orders", "value": 42}]}
            ]
        }));
        let html = crate::api::render_html(&payload, None, "tabular.jinja", false, None).unwrap();
        assert!(html.contains("<html lang=\"en-US\" dir=\"ltr\">"), "{html}");
        assert!(html.contains("<title>A11y</title>"), "{html}");
        assert_eq!(html.matches("<main").count(), 1);

        let tags = |name: &str| -> Vec<String> {
            let pattern = Regex::new(&format!(r"<{name}\b[^>]*>")).unwrap();
            pattern.find_iter(&html).map(|found| found.as_str().to_string()).collect()
        };
        let svgs = tags("svg");
        assert!(!svgs.is_empty(), "{html}");
        for tag in &svgs {
            assert!(tag.contains("aria-label="), "{tag}");
        }
        let headers = tags("th");
        assert!(!headers.is_empty());
        for tag in &headers {
            assert!(tag.contains("scope=") || tag.contains("aria-hidden=\"true\""), "{tag}");
        }
        let images = tags("img");
        assert!(!images.is_empty(), "{html}");
        for tag in &images {
            assert!(tag.contains("alt="), "{tag}");
        }
        assert!(html.contains("<th colspan=\"2\" scope=\"colgroup\">Amounts</th>"), "{html}");
        assert!(html.contains("<th aria-hidden=\"true\"></th>"), "{html}");

        let levels: Vec<usize> = Regex::new(r"<h([1-6])\b")
            .unwrap()
            .captures_iter(&html)
            .map(|capture| capture[1].parse().unwrap())
            .collect();
        assert!(!levels.is_empty());
        let mut previous = 0;
        for level in levels {
            assert!(level <= previous + 1, "heading level skipped: {level} after {previous}");
            previous = level;
        }
    }

    #[test]
    fn base_palette_meets_wcag_aa() {
        fn luminance(color: &str) -> f64 {
            let hex = color.trim_start_matches('#');
            let expanded: String = if hex.len() == 3 {
                hex.chars().flat_map(|ch| [ch, ch]).collect()
            } else {
                hex.to_string()
            };
            let channels: Vec<f64> = (0..3)
                .map(|index| {
                    let value = u8::from_str_radix(&expanded[index * 2..index * 2 + 2], 16).unwrap() as f64 / 255.0;
                    if value <= 0.03928 {
                        value / 12.92
                    } else {
                        ((value + 0.055) / 1.055).powf(2.4)
                    }
                })
                .collect();
            0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2]
        }

        fn contrast(foreground: &str, background: &str) -> f64 {
            let first = luminance(foreground);
            let second = luminance(background);
            let (lighter, darker) = if first >= second { (first, second) } else { (second, first) };
            (lighter + 0.05) / (darker + 0.05)
        }

        let pairs = [
            ("body text", "#3b4151", "#ffffff"),
            ("body text on strips", "#3b4151", "#f2f2f2"),
            ("notes", "#646c79", "#ffffff"),
            ("notes on strips", "#646c79", "#f2f2f2"),
            ("table header", "#f1f1f1", "#0A2F46"),
            ("summary text", "#3b4151", "#dce7ee"),
            ("group header", "#3b4151", "#f1f1f1"),
        ];
        for (label, foreground, background) in pairs {
            let ratio = contrast(foreground, background);
            assert!(ratio >= 4.5, "{label}: {foreground} on {background} = {ratio:.2}");
        }
        for color in ["#3b4151", "#646c79", "#f2f2f2", "#f1f1f1", "#0A2F46", "#dce7ee"] {
            assert!(BASE.contains(color), "base.jinja is missing palette color {color}");
        }
    }
}
