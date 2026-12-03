//! Public API aliases and from-TOON entry points.

use isis_report_lib::{
    agenerate_csv, arender_html, arender_text, generate_csv_from_toon, render_html_from_toon, render_text_from_toon, Value,
};
use serde_json::json;

const TOON: &str = "meta:\n  title: T\ndata[1]:\n  - a: 1";

fn payload() -> Value {
    Value::from_json(json!({
        "meta": {"title": "T", "locale": "en-US"},
        "layout": {"a": {"label": "A", "format_mask": "int"}},
        "data": [{"a": 1}]
    }))
}

#[test]
fn sync_aliases_match_the_canonical_entry_points() {
    let payload = payload();
    assert!(agenerate_csv(&payload, ',', false, None).unwrap().contains("A"));
    #[cfg(feature = "xlsx")]
    {
        use isis_report_lib::agenerate_xlsx;
        assert!(agenerate_xlsx(&payload, None).unwrap().starts_with(b"PK"));
    }
    assert!(arender_html(&payload, None, "tabular.jinja", false, None).unwrap().contains("A"));
    assert!(arender_text(&payload, true, None).unwrap().contains("A"));

    assert!(generate_csv_from_toon(TOON, ',', false, None).unwrap().contains("1"));
    #[cfg(feature = "xlsx")]
    {
        use isis_report_lib::generate_xlsx_from_toon;
        assert!(generate_xlsx_from_toon(TOON, None).unwrap().starts_with(b"PK"));
    }
    assert!(render_html_from_toon(TOON, None, "tabular.jinja", false, None)
        .unwrap()
        .contains("T"));
    assert!(render_text_from_toon(TOON, true, None).unwrap().contains("1"));
}

#[cfg(feature = "pdf")]
#[test]
fn async_non_pdf_aliases_match() {
    use futures::executor::block_on;
    use isis_report_lib::{
        agenerate_csv_from_toon, arender_html_from_toon, arender_text_from_toon, generate_csv_async, render_html_async, render_text_async,
    };

    let payload = payload();
    assert!(block_on(generate_csv_async(&payload, ',', false, None)).unwrap().contains("A"));
    #[cfg(feature = "xlsx")]
    assert!(block_on(isis_report_lib::generate_xlsx_async(&payload, None))
        .unwrap()
        .starts_with(b"PK"));
    assert!(block_on(render_html_async(&payload, None, "tabular.jinja", false, None))
        .unwrap()
        .contains("A"));
    assert!(block_on(render_text_async(&payload, true, None)).unwrap().contains("A"));

    assert!(block_on(agenerate_csv_from_toon(TOON, ',', false, None)).unwrap().contains("1"));
    #[cfg(feature = "xlsx")]
    assert!(block_on(isis_report_lib::agenerate_xlsx_from_toon(TOON, None))
        .unwrap()
        .starts_with(b"PK"));
    assert!(block_on(arender_html_from_toon(TOON, None, "tabular.jinja", false, None))
        .unwrap()
        .contains("T"));
    assert!(block_on(arender_text_from_toon(TOON, true, None)).unwrap().contains("1"));
}

#[cfg(feature = "pdf")]
#[test]
fn pdf_batch_rejects_zero_concurrency() {
    let payload = payload();
    assert!(isis_report_lib::generate_many(std::slice::from_ref(&payload), 0, None).is_err());
    assert!(futures::executor::block_on(isis_report_lib::agenerate_many(&[payload], 0, None)).is_err());
}

#[cfg(feature = "pdf")]
#[test]
#[ignore = "requires a local Chromium/Chrome installation"]
fn pdf_aliases_render() {
    use isis_report_lib::{
        agenerate_pdf, generate_many, generate_many_with, generate_pdf, generate_pdf_from_toon, generate_pdf_from_toon_with,
        generate_pdf_with, PdfOptions,
    };
    use std::sync::Arc;

    struct Cleanup;
    impl Drop for Cleanup {
        fn drop(&mut self) {
            isis_report_lib::shutdown_pdf_pool();
        }
    }
    let _cleanup = Cleanup;

    let payload = payload();
    let options = PdfOptions::default();
    assert!(generate_pdf(&payload, None).unwrap().starts_with(b"%PDF-"));
    assert!(generate_pdf_with(&payload, &options, None, "tabular.jinja", None)
        .unwrap()
        .starts_with(b"%PDF-"));
    assert!(generate_pdf_from_toon(TOON, None).unwrap().starts_with(b"%PDF-"));
    assert!(generate_pdf_from_toon_with(TOON, &options, None, "tabular.jinja", None)
        .unwrap()
        .starts_with(b"%PDF-"));
    assert!(agenerate_pdf(&payload, None).unwrap().starts_with(b"%PDF-"));

    let payloads = Arc::new(vec![payload.clone(), payload]);
    assert_eq!(generate_many(&payloads, 2, None).unwrap().len(), 2);
    assert_eq!(
        generate_many_with(&payloads, &options, 2, None, "tabular.jinja", None)
            .unwrap()
            .len(),
        2
    );
}

#[cfg(feature = "pdf")]
#[tokio::test]
#[ignore = "requires a local Chromium/Chrome installation"]
async fn async_pdf_aliases_render() {
    use isis_report_lib::{agenerate_many, agenerate_pdf_from_toon, generate_pdf_async, generate_pdf_with_async, PdfOptions};

    struct Cleanup;
    impl Drop for Cleanup {
        fn drop(&mut self) {
            isis_report_lib::shutdown_pdf_pool();
        }
    }
    let _cleanup = Cleanup;

    let payload = payload();
    let options = PdfOptions::default();
    assert!(generate_pdf_async(&payload, None).await.unwrap().starts_with(b"%PDF-"));
    assert!(generate_pdf_with_async(&payload, &options, None, "tabular.jinja", None)
        .await
        .unwrap()
        .starts_with(b"%PDF-"));
    assert!(agenerate_pdf_from_toon(TOON, None).await.unwrap().starts_with(b"%PDF-"));
    assert_eq!(agenerate_many(&[payload], 1, None).await.unwrap().len(), 1);
}
