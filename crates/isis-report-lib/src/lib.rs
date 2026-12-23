//! `isis-report-lib` - tabular reports with hierarchical layouts.
//!
//! A Rust port of the Python library of the same name. The public surface is
//! intentionally close to the original: JSON-compatible payloads, `.toon`
//! input, hierarchical layouts, HTML/PDF/XLSX/CSV/text exports and a
//! tamper-evident signature seal.
//!
//! ## Quickstart
//!
//! ```
//! use isis_report_lib::{generate_csv, render_html, Value};
//! use serde_json::json;
//!
//! let payload = Value::from_json(json!({
//!     "meta": {"title": "Sales", "locale": "en-US"},
//!     "layout": {
//!         "name": {"label": "Name", "format_mask": "str"},
//!         "total": {"label": "Total", "format_mask": "currency"}
//!     },
//!     "data": [{"name": "Pen", "total": 12.5}]
//! }));
//!
//! let html = render_html(&payload, None, "tabular.jinja", false, None)?;
//! let csv = generate_csv(&payload, ',', false, None)?;
//! assert!(html.contains("Sales"));
//! assert!(csv.contains("Pen"));
//! # Ok::<(), isis_report_lib::Error>(())
//! ```
//!
//! Runnable examples live in `examples/`: `quickstart`, `inputs`, `xlsx`,
//! `signing` and `pdf_throughput`. The feature-gated APIs are documented under
//! their modules (`pdf_backend`, `inputs`, `signing` and `export`).
//!
//! ## Feature-gated input adapters
//!
//! `from_polars`, `from_duckdb` and `from_duckdb_connection` are compiled with
//! the `polars` and `duckdb` features. docs.rs does not build those features:
//! `libduckdb-sys` downloads a prebuilt DuckDB library at build time and the
//! docs.rs sandbox has no network, while Polars is kept out to keep the docs
//! build light. See the
//! [feature-gated input guide](https://github.com/thepaneb/rust-isis-report-lib/blob/main/docs/feature-gated-inputs.md)
//! for signatures and examples.
//!
//! For a validated report that can be rendered and exported repeatedly, start
//! with [`Report::builder`]. The free functions above remain available and
//! unchanged.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub(crate) mod api;
pub(crate) mod charts;
#[cfg(feature = "cli")]
pub mod cli;
#[cfg(feature = "barcode")]
pub(crate) mod codes;
pub(crate) mod crosstab;
pub(crate) mod error;
pub(crate) mod export;
pub(crate) mod formatting;
pub mod inputs;
pub(crate) mod layout;
#[cfg(feature = "mcp")]
mod mcp;
pub(crate) mod media;
pub(crate) mod options;
#[cfg(feature = "pades")]
pub mod pades;
pub(crate) mod payload;
#[cfg(feature = "pdf")]
pub use isis_report_pdf as pdf_backend;
#[cfg(feature = "pdf")]
pub(crate) use isis_report_pdf as pdf;
#[cfg(feature = "pdf")]
pub(crate) use isis_report_pdf as pdf_attachments;
#[cfg(feature = "python")]
pub mod python;
pub(crate) mod rendering;
pub(crate) mod report;
pub(crate) mod service;
pub mod signing;
pub(crate) mod skills;
pub(crate) mod tabular;
pub(crate) mod text;
mod themes;
pub(crate) mod toon;
#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
pub mod wasm;

pub use api::{
    agenerate_csv, agenerate_csv_from_toon, agenerate_many, agenerate_pdf, agenerate_pdf_from_toon, agenerate_xlsx,
    agenerate_xlsx_from_toon, arender_html, arender_html_from_toon, arender_text, arender_text_from_toon, generate_csv, generate_csv_async,
    generate_csv_from_toon, generate_json, generate_json_from_toon, generate_jsonl, generate_jsonl_from_toon, generate_many,
    generate_markdown, generate_markdown_from_toon, generate_parquet, generate_pdf, generate_pdf_from_toon, generate_xlsx,
    generate_xlsx_async, generate_xlsx_from_toon, generate_xlsx_from_toon_with_options, generate_xlsx_with_options, render_html,
    render_html_async, render_html_from_toon, render_text, render_text_async, render_text_from_toon, write_parquet,
};

#[cfg(feature = "pdf")]
pub use api::{
    agenerate_many_with, generate_many_async, generate_many_with, generate_pdf_async, generate_pdf_from_toon_with, generate_pdf_with,
    generate_pdf_with_async,
};
pub use charts::{
    bar_chart, box_plot_chart, build_chart, bullet_chart, funnel_chart, histogram_chart, line_chart, pie_chart, sparkline, treemap_chart,
};
#[cfg(feature = "barcode")]
pub use codes::qr_code;
pub use crosstab::{build_crosstab, Crosstab};
pub use error::{Error, Result};
pub use export::{
    build_workbook, build_workbook_with_options, collect_tables, render_csv, render_json, render_jsonl, render_markdown, write_csv,
    write_workbook, write_workbook_with_options, Column, SummaryRow, Table,
};
pub use formatting::{
    available_masks, cell_style, cell_style_dict, color_scale_fill, field_text, format_value, formatter_for, localized_label, match_rule,
    normalize_color_scale, normalize_column_width, normalize_footnote, normalize_locale, normalize_validation, part_style, register_mask,
    scale_fill, sparkline_text, CellStyle, ColorScale, Footnote, Formatter,
};
#[cfg(feature = "arrow")]
pub use inputs::from_arrow_batch;
#[cfg(feature = "duckdb")]
pub use inputs::from_duckdb_connection;
#[cfg(feature = "parquet")]
pub use inputs::from_parquet;
#[cfg(feature = "sqlite")]
pub use inputs::from_sqlite_connection;
pub use inputs::{
    from_csv, from_csv_reader, from_csv_reader_with_options, from_duckdb, from_json, from_json_reader, from_json_reader_with_options,
    from_json_str, from_json_value, from_jsonl, from_jsonl_reader, from_jsonl_reader_with_options, from_jsonl_str, from_markdown,
    from_markdown_reader, from_markdown_reader_with_options, from_markdown_str, from_polars, from_rows, from_sqlite, from_toon_reader,
    from_toon_reader_with_options, payload_schema, ReadOptions,
};
#[cfg(feature = "excel")]
pub use inputs::{from_excel, from_excel_reader, from_excel_reader_with_options, from_excel_with_options, ExcelOptions, ExcelSheet};
#[cfg(feature = "xml")]
pub use inputs::{
    from_xml, from_xml_reader, from_xml_reader_with_options, from_xml_str, from_xml_str_with_options, from_xml_with_options, XmlOptions,
};
pub use isis_report_core::logging::{log_value, log_value_with_limit, MAX_LOG_FIELD};
pub(crate) use isis_report_core::pyops;
pub(crate) use isis_report_core::value;
pub use isis_report_core::Value;
pub use layout::{
    aggregate_values, assign_report_footnotes, build_report, collect_footnotes, color_domain, convert_data, convert_layout, infer_layout,
    is_template_format, split_layout_node, template_header_layout, AGGREGATIONS,
};
#[cfg(feature = "mcp")]
pub use mcp::{handle, parse_payload, serve, PROTOCOL_VERSION};
pub use media::{normalize_image_src, normalize_watermark, Watermark};
pub use options::{CsvOptions, RenderOptions, TextOptions, XlsxOptions};
#[cfg(feature = "pades-timestamp")]
pub use pades::sign_pdf_pades_with_timestamp;
#[cfg(feature = "pades")]
pub use pades::{sign_pdf_pades, sign_pdf_pades_with_key};
pub use payload::{
    check_quotas, normalize_limits, normalize_payload, validate_payload_shape, Limits, Meta, Payload, DEFAULT_LIMITS, DEFAULT_MAX_BYTES,
    DEFAULT_MAX_ROWS,
};
#[cfg(feature = "pdf")]
pub use pdf::{PdfRenderFuture, PdfRenderRequest, PdfRenderer};
#[cfg(feature = "pdf")]
pub use pdf_attachments::{
    decrypt_pdf, extract_pdf_attachment, extract_pdf_attachment_with_password, list_pdf_attachments, list_pdf_attachments_with_password,
    PdfAttachmentInfo, PDF_ATTACHMENT_MAX_BYTES, PDF_ATTACHMENT_MAX_COUNT,
};
#[cfg(feature = "pdf")]
pub use pdf_backend::ChromiumRenderer;
#[cfg(feature = "fulgur")]
pub use pdf_backend::FulgurRenderer;
#[cfg(feature = "pdf")]
pub use pdf_backend::{
    audit_pdf_fonts, audit_pdf_fonts_with_password, default_footer, inspect_pdf_security, inspect_pdf_structure, is_host_allowed,
    pdf_pool_stats, shutdown_pdf_pool, structure_text, validate_allowed_hosts, FacturX, FacturXLevel, Margins, PageFormat, PdfAConformance,
    PdfAttachment, PdfAttachmentRelationship, PdfBackend, PdfBackendCapabilities, PdfEncryption, PdfError, PdfFontAudit, PdfFontInfo,
    PdfMetadata, PdfOptions, PdfPermissions, PdfPoolStats, PdfProfile, PdfSecurityInfo,
};
pub use rendering::{inline_css_document, lint_template, render_report_html, resolve_css_vars, TemplateLint, TEMPLATE_CONTEXT};
pub use report::{Report, ReportBuilder};
pub use service::{prepare_report, PreparedReport, ReportService, TabularReportService};
pub use signing::{
    generate_ed25519_keypair, generate_hmac_key, sign_pdf, verify_pdf, verify_pdf_with_key, KeyMaterial, SignatureAlg, SignatureInfo,
    HMAC_MIN_KEY_BYTES,
};
pub use skills::agent_skill;
pub use text::{sanitize_html, sanitize_text, wrap_report_text, FOOTER, PREAMBLE};
pub use themes::{normalize_theme, THEMES};
pub use toon::{parse_toon, ToonParser};
