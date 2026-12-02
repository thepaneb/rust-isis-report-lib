//! Email polish regressions: inlined CSS, locale metadata and color schemes.

#![cfg(feature = "email")]

use isis_report_lib::{render_html, resolve_css_vars, Value};
use serde_json::json;

fn render(payload: serde_json::Value, inline_css: bool) -> String {
    render_html(&Value::from_json(payload), None, "tabular.jinja", inline_css, None).unwrap()
}

#[test]
fn inline_css_resolves_variables_and_brand_color() {
    let html = render(json!({"meta": {"title": "T"}, "data": [{"a": 1}]}), true);
    assert!(!html.contains("var("), "{html}");
    assert!(html.contains("#0A2F46"), "{html}");
}

#[test]
fn inline_css_honors_accent_color() {
    let html = render(json!({"meta": {"title": "T", "accent_color": "#123456"}, "data": [{"a": 1}]}), true);
    assert!(!html.contains("var("), "{html}");
    assert!(html.contains("#123456"), "{html}");
}

#[test]
fn html_lang_comes_from_the_locale() {
    let pt = render(json!({"meta": {"title": "T", "locale": "pt-BR"}, "data": []}), false);
    assert!(pt.contains(r#"<html lang="pt-BR""#), "{pt}");
    let default = render(json!({"meta": {"title": "T"}, "data": []}), false);
    assert!(default.contains(r#"<html lang="en""#), "{default}");
    let inlined = render(json!({"meta": {"title": "T", "locale": "pt-BR"}, "data": []}), true);
    assert!(inlined.contains(r#"<html lang="pt-BR""#), "{inlined}");
}

#[test]
fn color_scheme_meta_is_light() {
    let html = render(json!({"meta": {"title": "T"}, "data": []}), true);
    assert!(html.contains(r#"name="color-scheme" content="light""#), "{html}");
}

#[test]
fn inline_css_strips_remote_stylesheets() {
    let document = concat!(
        "<html><head>",
        r#"<link rel="stylesheet" href="http://127.0.0.1:9/evil.css">"#,
        "<style>p{font-size:14px}</style></head><body><p>hi</p></body></html>"
    );
    let out = isis_report_lib::rendering::inline_css_document(document).unwrap();
    assert!(!out.contains("<link"), "{out}");
    assert!(out.contains("font-size: 14px") || out.contains("font-size:14px"), "{out}");
}

#[test]
fn resolve_css_vars_handles_fallbacks_and_later_roots() {
    assert_eq!(
        resolve_css_vars("<style>:root{--a: red;}</style><p>x</p>"),
        "<style>:root{--a: red;}</style><p>x</p>"
    );
    let resolved = resolve_css_vars(r#"<style>:root{--a: red;}</style><p style="color:var(--a)">x</p>"#);
    assert!(resolved.contains("color:red"), "{resolved}");
    let fallback = resolve_css_vars(r#"<p style="color:var(--missing, blue)">x</p>"#);
    assert!(fallback.contains("color:blue"), "{fallback}");
    let latest = resolve_css_vars("<style>:root{--a: red;}</style><style>:root{--a: green;}</style><p style=\"color:var(--a)\">");
    assert!(latest.contains("color:green"), "{latest}");
    let bare = resolve_css_vars(r#"<p style="color:var(--a)">x</p>"#);
    assert!(bare.contains("var(--a)"), "{bare}");
}
