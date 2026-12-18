//! Inline media regressions: data-URI images, logos, watermarks and image sections.

use isis_report_lib::{generate_csv, render_html, Value};
use serde_json::json;

const PNG_1PX: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

fn render(payload: serde_json::Value) -> isis_report_lib::Result<String> {
    render_html(&Value::from_json(payload), None, "tabular.jinja", false, None)
}

#[test]
fn logo_and_watermark_render() {
    let html = render(json!({
        "meta": {
            "title": "T",
            "company": "ACME",
            "logo": PNG_1PX,
            "watermark": {"text": "DRAFT", "opacity": 0.1, "color": "#ff0000", "angle": -45, "size": 120}
        },
        "data": []
    }))
    .unwrap();
    assert!(html.contains(r#"class="brand-logo""#), "{html}");
    assert!(html.contains(r#"src="data:image/png;base64,"#), "{html}");
    assert!(html.contains("ACME"), "{html}");
    assert!(html.contains(r#"class="watermark""#), "{html}");
    assert!(html.contains("DRAFT"), "{html}");
    assert!(html.contains("--wm-color: #ff0000"), "{html}");
    assert!(html.contains("--wm-angle: -45.0deg"), "{html}");
}

#[test]
fn bad_logo_and_watermark_fail_closed() {
    let logo = render(json!({"meta": {"title": "T", "logo": "https://example.com/logo.png"}, "data": []})).unwrap_err();
    assert!(logo.to_string().contains("meta.logo"), "{logo}");
    match &logo {
        isis_report_lib::Error::Option(detail) => assert_eq!(detail.field.as_deref(), Some("meta.logo")),
        other => panic!("unexpected {other:?}"),
    }
    let watermark = render(json!({
        "meta": {"title": "T", "watermark": {"text": "X", "color": "red"}},
        "data": []
    }))
    .unwrap_err();
    assert!(watermark.to_string().contains("meta.watermark.color"), "{watermark}");
}

#[test]
fn image_section_renders_figure() {
    let html = render(json!({
        "meta": {"title": "T"},
        "sections": [{
            "type": "image",
            "title": "Logo",
            "src": PNG_1PX,
            "alt": "ACME logo",
            "caption": "Figure 1",
            "width": 120,
            "align": "right"
        }]
    }))
    .unwrap();
    assert!(html.contains("<figure"), "{html}");
    assert!(html.contains(r#"src="data:image/png;base64,"#), "{html}");
    assert!(html.contains(r#"alt="ACME logo""#), "{html}");
    assert!(html.contains(r#"width="120""#), "{html}");
    assert!(html.contains("text-align: end"), "{html}");
    assert!(html.contains("Figure 1"), "{html}");
}

#[test]
fn image_section_tolerates_null_alt_and_caption() {
    let html = render(json!({
        "meta": {"title": "T"},
        "sections": [{"type": "image", "src": PNG_1PX, "alt": null, "caption": null}]
    }))
    .unwrap();
    assert!(html.contains(r#"<figure class="report-image""#), "{html}");
    assert!(html.contains(r#"alt="""#), "{html}");
    assert!(!html.contains("<figcaption>"), "{html}");
}

#[test]
fn image_section_rejects_bad_values() {
    let cases = [
        (json!({"type": "image", "src": "file:///etc/passwd"}), "image section src"),
        (json!({"type": "image"}), "image section src"),
        (json!({"type": "image", "src": PNG_1PX, "align": "up"}), "image section align"),
        (json!({"type": "image", "src": PNG_1PX, "width": true}), "image section width"),
        (json!({"type": "image", "src": PNG_1PX, "alt": 1}), "image section alt"),
        (json!({"type": "image", "src": PNG_1PX, "caption": 1}), "image section caption"),
    ];
    for (section, expected) in cases {
        let error = render(json!({"meta": {"title": "T"}, "sections": [section]})).unwrap_err();
        assert!(error.to_string().contains(expected), "{expected}: {error}");
    }
}

#[test]
fn image_section_exports_as_a_note() {
    let payload = Value::from_json(json!({
        "meta": {"title": "T"},
        "sections": [{"type": "image", "title": "Logo", "src": PNG_1PX, "alt": "ACME logo"}]
    }));
    let text = generate_csv(&payload, ',', false, None).unwrap();
    assert!(text.contains("# table: Logo"), "{text}");
    assert!(text.contains("ACME logo"), "{text}");
}
