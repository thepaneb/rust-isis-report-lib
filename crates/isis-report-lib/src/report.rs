//! Typed report builder and one-shot render/export entry points.
//!
//! [`Report`] owns a validated payload and the prepared dataset, layout and
//! metadata produced by the same pipeline used by the free functions and by
//! [`ReportService`]. The builder is additive sugar: it
//! does not change payload validation, formatting or export semantics.
//!
//! ```
//! use isis_report_lib::{CsvOptions, RenderOptions, Report};
//! use serde_json::json;
//!
//! let report = Report::builder()
//!     .title("Sales")
//!     .locale("en-US")
//!     .layout(json!({
//!         "product": {"label": "Product", "format_mask": "str"},
//!         "total": {"label": "Total", "format_mask": "currency"}
//!     }))
//!     .data(json!([{"product": "Pen", "total": 12.5}]))
//!     .build()?;
//!
//! let html = report.render_html(&RenderOptions::default())?;
//! let csv = report.export_csv(CsvOptions::default())?;
//! assert!(html.contains("Sales"));
//! assert!(csv.contains("Pen"));
//! # Ok::<(), isis_report_lib::Error>(())
//! ```

use std::borrow::Cow;
use std::io::Write;

use indexmap::IndexMap;

use crate::error::{Error, Result};
#[cfg(feature = "xlsx")]
use crate::export::write_workbook_with_options;
use crate::export::{
    build_workbook_with_options, collect_tables, render_csv, render_json, render_jsonl, render_markdown, write_csv as write_csv_tables,
};
use crate::options::{CsvOptions, RenderOptions, TextOptions, XlsxOptions};
use crate::payload::{Limits, Meta};
use crate::service::{prepare_report, PreparedReport, ReportService};
use crate::text::{sanitize_text, wrap_report_text};
use crate::value::Value;

/// Builder for a validated [`Report`].
///
/// Metadata keys follow the payload schema (`title`, `sub_title`, `company`,
/// `locale`, `currency`, `direction`, ...). `layout`, `data` and `sections`
/// accept anything that converts into [`Value`], including
/// `serde_json::Value`, [`Value`] and index maps.
#[derive(Debug, Clone, Default)]
pub struct ReportBuilder {
    meta: IndexMap<String, Value>,
    layout: Option<Value>,
    data: Option<Value>,
    rows: Vec<Value>,
    sections: Option<Value>,
    extra_sections: Vec<Value>,
    limits: Option<Limits>,
}

fn extend_array(value: Option<Value>, extra: Vec<Value>, method: &str, key: &str) -> Result<Option<Value>> {
    if extra.is_empty() {
        return Ok(value);
    }
    match value {
        None => Ok(Some(Value::Array(extra))),
        Some(Value::Array(mut array)) => {
            array.extend(extra);
            Ok(Some(Value::Array(array)))
        }
        Some(_) => Err(Error::option_field(
            key,
            format!("{method}() requires the existing {key} value to be an array"),
        )),
    }
}

impl ReportBuilder {
    /// Start an empty builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the report title.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.meta.insert("title".to_string(), Value::String(title.into()));
        self
    }

    /// Set the report subtitle (payload key `sub_title`).
    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.meta.insert("sub_title".to_string(), Value::String(subtitle.into()));
        self
    }

    /// Set the company shown in the header.
    pub fn company(mut self, company: impl Into<String>) -> Self {
        self.meta.insert("company".to_string(), Value::String(company.into()));
        self
    }

    /// Set the document author metadata.
    pub fn author(mut self, author: impl Into<String>) -> Self {
        self.meta.insert("author".to_string(), Value::String(author.into()));
        self
    }

    /// Set the document subject metadata.
    pub fn subject(mut self, subject: impl Into<String>) -> Self {
        self.meta.insert("subject".to_string(), Value::String(subject.into()));
        self
    }

    /// Set the document keywords metadata.
    pub fn keywords(mut self, keywords: impl Into<String>) -> Self {
        self.meta.insert("keywords".to_string(), Value::String(keywords.into()));
        self
    }

    /// Set the BCP-47 locale used by formatting and localized labels.
    pub fn locale(mut self, locale: impl Into<String>) -> Self {
        self.meta.insert("locale".to_string(), Value::String(locale.into()));
        self
    }

    /// Set the default currency (ISO-4217 code).
    pub fn currency(mut self, currency: impl Into<String>) -> Self {
        self.meta.insert("currency".to_string(), Value::String(currency.into()));
        self
    }

    /// Set the text direction (`ltr` or `rtl`).
    pub fn direction(mut self, direction: impl Into<String>) -> Self {
        self.meta.insert("direction".to_string(), Value::String(direction.into()));
        self
    }

    /// Set any other metadata key accepted by the payload schema.
    pub fn meta(mut self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        self.meta.insert(key.into(), value.into());
        self
    }

    /// Replace the hierarchical layout.
    pub fn layout(mut self, layout: impl Into<Value>) -> Self {
        self.layout = Some(layout.into());
        self
    }

    /// Replace the report data array. Clears any rows queued with [`row`](Self::row).
    pub fn data(mut self, data: impl Into<Value>) -> Self {
        self.data = Some(data.into());
        self.rows.clear();
        self
    }

    /// Append one data row.
    ///
    /// When `data` was set to a non-array value, [`build`](Self::build) fails
    /// instead of silently wrapping it in an array.
    pub fn row(mut self, row: impl Into<Value>) -> Self {
        self.rows.push(row.into());
        self
    }

    /// Replace the data array from an iterator of rows.
    pub fn rows<I, T>(mut self, rows: I) -> Self
    where
        I: IntoIterator<Item = T>,
        T: Into<Value>,
    {
        self.data = Some(Value::Array(rows.into_iter().map(Into::into).collect()));
        self.rows.clear();
        self
    }

    /// Replace the composed `sections` array. Clears sections queued with
    /// [`section`](Self::section).
    pub fn sections(mut self, sections: impl Into<Value>) -> Self {
        self.sections = Some(sections.into());
        self.extra_sections.clear();
        self
    }

    /// Append one composed section.
    ///
    /// When `sections` was set to a non-array value, [`build`](Self::build)
    /// fails instead of silently wrapping it in an array.
    pub fn section(mut self, section: impl Into<Value>) -> Self {
        self.extra_sections.push(section.into());
        self
    }

    /// Apply operator quotas. Payload `meta.limits` can only tighten them.
    pub fn limits(mut self, limits: Limits) -> Self {
        self.limits = Some(limits);
        self
    }

    /// Validate the payload and build a [`Report`].
    ///
    /// Validation matches [`normalize_payload`](crate::normalize_payload):
    /// unknown keys, mistyped metadata and non-array `data`/`sections` fail
    /// here instead of at the first export.
    pub fn build(self) -> Result<Report> {
        let data = extend_array(self.data, self.rows, "row", "data")?;
        let sections = extend_array(self.sections, self.extra_sections, "section", "sections")?;
        let mut payload = IndexMap::new();
        if !self.meta.is_empty() {
            payload.insert("meta".to_string(), Value::Object(self.meta));
        }
        if let Some(layout) = self.layout {
            payload.insert("layout".to_string(), layout);
        }
        if let Some(data) = data {
            payload.insert("data".to_string(), data);
        }
        if let Some(sections) = sections {
            payload.insert("sections".to_string(), sections);
        }
        let payload = Value::Object(payload);
        let prepared = prepare_report(&payload, self.limits)?;
        Ok(Report {
            payload,
            prepared,
            limits: self.limits,
        })
    }
}

/// A validated report payload with its prepared dataset, layout and metadata.
///
/// Exports reuse the prepared report built by [`Report::builder`] or
/// [`Report::try_from`]. Options that carry explicit limits re-run the payload
/// checks with the tighter caps before exporting.
#[derive(Debug, Clone)]
pub struct Report {
    payload: Value,
    prepared: PreparedReport,
    limits: Option<Limits>,
}

impl Report {
    /// Start a builder.
    pub fn builder() -> ReportBuilder {
        ReportBuilder::new()
    }

    /// Validate an existing payload.
    pub fn from_value(payload: Value) -> Result<Self> {
        Self::try_from(payload)
    }

    /// Validate a JSON payload.
    pub fn from_json(payload: serde_json::Value) -> Result<Self> {
        Self::from_value(Value::from_json(payload))
    }

    /// Parse and validate a `.toon` payload.
    pub fn from_toon(text: &str) -> Result<Self> {
        Self::from_value(crate::toon::parse_toon(text)?)
    }

    /// Build a report from an iterator of rows, inferring the layout.
    pub fn from_rows<I, T>(rows: I) -> Result<Self>
    where
        I: IntoIterator<Item = T>,
        T: Into<Value>,
    {
        Self::builder().rows(rows).build()
    }

    /// The validated payload.
    pub fn payload(&self) -> &Value {
        &self.payload
    }

    /// The prepared dataset, layout and metadata.
    pub fn prepared(&self) -> &PreparedReport {
        &self.prepared
    }

    /// The normalized metadata (including generated defaults).
    pub fn meta(&self) -> &Meta {
        &self.prepared.meta
    }

    fn prepared_with(&self, limits: Option<Limits>) -> Result<Cow<'_, PreparedReport>> {
        let effective = limits.map(|extra| match self.limits {
            Some(base) => base.tightened_with(extra),
            None => extra,
        });
        match effective {
            Some(limits) => Ok(Cow::Owned(prepare_report(&self.payload, Some(limits))?)),
            None => Ok(Cow::Borrowed(&self.prepared)),
        }
    }

    /// Render the HTML output with explicit options.
    pub fn render_html(&self, options: &RenderOptions) -> Result<String> {
        let prepared = self.prepared_with(options.limits)?;
        let service = ReportService {
            template_dir: options.template_dir.clone(),
            template_name: options.template_name.clone(),
            inline_css: options.inline_css,
            interactive: options.interactive,
            limits: options.limits,
            #[cfg(feature = "pdf")]
            pdf_options: None,
        };
        service.render_prepared_html(&prepared)
    }

    /// Render the HTML output with default options.
    pub fn render_html_default(&self) -> Result<String> {
        self.render_html(&RenderOptions::default())
    }

    /// Write CSV to any writer.
    pub fn write_csv<W: Write>(&self, mut writer: W, options: CsvOptions) -> Result<()> {
        let prepared = self.prepared_with(options.limits)?;
        let meta = prepared.meta.to_value();
        let (tables, summaries) = collect_tables(&prepared.dataset, &prepared.layout, Some(&meta));
        if options.bom {
            writer
                .write_all(b"\xef\xbb\xbf")
                .map_err(|error| Error::message(format!("CSV write error: {error}")))?;
        }
        write_csv_tables(&tables, &summaries, Some(&meta), options.delimiter, writer)
    }

    /// Export CSV with explicit options.
    pub fn export_csv(&self, options: CsvOptions) -> Result<String> {
        let mut bytes = Vec::new();
        self.write_csv(&mut bytes, options)?;
        String::from_utf8(bytes).map_err(|error| Error::message(format!("CSV is not UTF-8: {error}")))
    }

    /// Export GitHub-flavored Markdown tables.
    pub fn export_markdown(&self) -> Result<String> {
        let meta = self.prepared.meta.to_value();
        let (tables, summaries) = collect_tables(&self.prepared.dataset, &self.prepared.layout, Some(&meta));
        render_markdown(&tables, &summaries, Some(&meta))
    }

    /// Export the tables and summary as a JSON document.
    pub fn export_json(&self) -> Result<String> {
        let meta = self.prepared.meta.to_value();
        let (tables, summaries) = collect_tables(&self.prepared.dataset, &self.prepared.layout, Some(&meta));
        render_json(&tables, &summaries, Some(&meta))
    }

    /// Export the tables and summary as JSON Lines.
    pub fn export_jsonl(&self) -> Result<String> {
        let meta = self.prepared.meta.to_value();
        let (tables, summaries) = collect_tables(&self.prepared.dataset, &self.prepared.layout, Some(&meta));
        render_jsonl(&tables, &summaries, Some(&meta))
    }

    /// Write the visible-only plain-text export to any writer.
    pub fn write_text<W: Write>(&self, mut writer: W, options: TextOptions) -> Result<()> {
        let prepared = self.prepared_with(options.limits)?;
        let meta = prepared.meta.to_value();
        let (tables, summaries) = collect_tables(&prepared.dataset, &prepared.layout, Some(&meta));
        let text = render_csv(&tables, &summaries, Some(&meta), ',')?;
        let text = if options.sanitize { sanitize_text(&text) } else { text };
        writer
            .write_all(wrap_report_text(&text).as_bytes())
            .map_err(|error| Error::message(format!("Text write error: {error}")))
    }

    /// Render the visible-only plain-text export with explicit options.
    pub fn export_text(&self, options: TextOptions) -> Result<String> {
        let mut bytes = Vec::new();
        self.write_text(&mut bytes, options)?;
        String::from_utf8(bytes).map_err(|error| Error::message(format!("Text is not UTF-8: {error}")))
    }

    /// Shortcut for [`export_text`](Self::export_text) with default options and
    /// an explicit sanitize flag.
    pub fn render_text(&self, sanitize: bool) -> Result<String> {
        self.export_text(TextOptions::default().with_sanitize(sanitize))
    }

    /// Write an `.xlsx` workbook to any writer. Requires the `xlsx` feature.
    #[cfg(feature = "xlsx")]
    pub fn write_xlsx<W: Write + Send>(&self, writer: W, options: XlsxOptions) -> Result<()> {
        let prepared = self.prepared_with(options.limits)?;
        let meta = prepared.meta.to_value();
        let (tables, summaries) = collect_tables(&prepared.dataset, &prepared.layout, Some(&meta));
        write_workbook_with_options(&tables, &summaries, Some(&meta), &options, writer)
    }

    /// Export an `.xlsx` workbook with explicit options.
    pub fn export_xlsx(&self, options: XlsxOptions) -> Result<Vec<u8>> {
        let prepared = self.prepared_with(options.limits)?;
        let meta = prepared.meta.to_value();
        let (tables, summaries) = collect_tables(&prepared.dataset, &prepared.layout, Some(&meta));
        build_workbook_with_options(&tables, &summaries, Some(&meta), &options)
    }

    /// Generate a PDF with default HTML render options. Requires the `pdf`
    /// feature and a Chromium/Chrome installation.
    #[cfg(feature = "pdf")]
    pub fn export_pdf(&self, options: &crate::pdf_backend::PdfOptions) -> Result<Vec<u8>> {
        self.export_pdf_with_profile(&RenderOptions::default(), options, &crate::pdf_backend::PdfProfile::default())
    }

    /// Generate a PDF with explicit HTML and PDF options.
    #[cfg(feature = "pdf")]
    pub fn export_pdf_with(&self, render: &RenderOptions, options: &crate::pdf_backend::PdfOptions) -> Result<Vec<u8>> {
        self.export_pdf_with_profile(render, options, &crate::pdf_backend::PdfProfile::default())
    }

    /// Generate a PDF with a PDF/UA and metadata profile.
    #[cfg(feature = "pdf")]
    pub fn export_pdf_with_profile(
        &self,
        render: &RenderOptions,
        options: &crate::pdf_backend::PdfOptions,
        profile: &crate::pdf_backend::PdfProfile,
    ) -> Result<Vec<u8>> {
        let prepared = self.prepared_with(render.limits)?;
        let service = ReportService {
            template_dir: render.template_dir.clone(),
            template_name: render.template_name.clone(),
            inline_css: render.inline_css,
            interactive: render.interactive,
            limits: render.limits,
            pdf_options: Some(options.clone()),
        };
        service.generate_pdf_prepared_with_profile(&prepared, options, profile)
    }

    /// Generate a PDF asynchronously with default HTML render options.
    #[cfg(feature = "pdf")]
    pub async fn export_pdf_async(&self, options: &crate::pdf_backend::PdfOptions) -> Result<Vec<u8>> {
        self.export_pdf_with_profile_async(&RenderOptions::default(), options, &crate::pdf_backend::PdfProfile::default())
            .await
    }

    /// Generate a PDF asynchronously with explicit HTML and PDF options.
    #[cfg(feature = "pdf")]
    pub async fn export_pdf_with_async(&self, render: &RenderOptions, options: &crate::pdf_backend::PdfOptions) -> Result<Vec<u8>> {
        self.export_pdf_with_profile_async(render, options, &crate::pdf_backend::PdfProfile::default())
            .await
    }

    /// Generate a PDF asynchronously with a PDF/UA and metadata profile.
    #[cfg(feature = "pdf")]
    pub async fn export_pdf_with_profile_async(
        &self,
        render: &RenderOptions,
        options: &crate::pdf_backend::PdfOptions,
        profile: &crate::pdf_backend::PdfProfile,
    ) -> Result<Vec<u8>> {
        let prepared = self.prepared_with(render.limits)?;
        let service = ReportService {
            template_dir: render.template_dir.clone(),
            template_name: render.template_name.clone(),
            inline_css: render.inline_css,
            interactive: render.interactive,
            limits: render.limits,
            pdf_options: Some(options.clone()),
        };
        service.generate_pdf_prepared_with_profile_async(&prepared, options, profile).await
    }
}

impl TryFrom<Value> for Report {
    type Error = crate::error::Error;

    fn try_from(payload: Value) -> Result<Self> {
        let prepared = prepare_report(&payload, None)?;
        Ok(Self {
            payload,
            prepared,
            limits: None,
        })
    }
}

impl TryFrom<serde_json::Value> for Report {
    type Error = crate::error::Error;

    fn try_from(payload: serde_json::Value) -> Result<Self> {
        Self::from_json(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::payload::Meta;
    use serde_json::json;

    fn sample() -> ReportBuilder {
        Report::builder()
            .title("Sales")
            .subtitle("Quarterly")
            .company("ACME")
            .author("Author")
            .subject("Subject")
            .keywords("one,two")
            .locale("en-US")
            .currency("USD")
            .layout(json!({
                "product": {"label": "Product", "format_mask": "str"},
                "total": {"label": "Total", "format_mask": "currency"}
            }))
    }

    #[test]
    fn builder_sets_metadata_and_validates() {
        let report = sample().data(json!([{"product": "Pen", "total": 12.5}])).build().unwrap();

        assert_eq!(report.meta().title(), Some("Sales"));
        assert_eq!(report.meta().sub_title(), Some("Quarterly"));
        assert_eq!(report.meta().company(), Some("ACME"));
        assert_eq!(report.meta().author(), Some("Author"));
        assert_eq!(report.meta().subject(), Some("Subject"));
        assert_eq!(report.meta().keywords(), Some("one,two"));
        assert_eq!(report.meta().locale(), "en-US");
        assert_eq!(report.meta().currency(), Some("USD"));
        assert_eq!(report.meta().direction(), "ltr");
        assert_eq!(
            report.payload().get("meta").and_then(|m| m.get("title")).and_then(Value::as_str),
            Some("Sales")
        );
        assert!(report.prepared().dataset.get("groups").is_some());
    }

    #[test]
    fn builder_direction_and_limit_merge() {
        let report = Report::builder()
            .title("T")
            .direction("rtl")
            .data(json!([{"a": 1}]))
            .build()
            .unwrap();
        assert_eq!(report.meta().direction(), "rtl");

        let report = Report::builder()
            .limits(Limits::none().with_max_rows(2))
            .data(json!([{"a": 1}]))
            .build()
            .unwrap();
        let tight = CsvOptions::new().with_limits(Limits::none().with_max_rows(0));
        assert!(report.export_csv(tight).is_err());
    }

    #[test]
    fn builder_rejects_invalid_payloads() {
        assert!(Report::builder().layout(json!("not-an-object")).build().is_err());
        assert!(Report::builder().data(json!({"not": "an array"})).build().is_err());
        assert!(Report::builder().sections(json!("not-an-array")).build().is_err());
        assert!(Report::builder().meta("bogus", 1).build().is_err());
        assert!(Report::builder()
            .limits(Limits::new(Some(1), None))
            .data(json!([{"a": 1}, {"a": 2}]))
            .build()
            .is_err());
    }

    #[test]
    fn rows_and_sections_append() {
        let report = Report::builder()
            .title("Rows")
            .row(json!({"a": 1}))
            .row(json!({"a": 2}))
            .build()
            .unwrap();
        assert_eq!(
            report.prepared().dataset.get("groups").and_then(Value::as_array).map(Vec::len),
            Some(2)
        );

        let report = Report::builder().data(json!([{"b": 0}])).row(json!({"a": 1})).build().unwrap();
        assert_eq!(
            report.prepared().dataset.get("groups").and_then(Value::as_array).map(Vec::len),
            Some(2)
        );

        let error = Report::builder()
            .data(json!({"template": "summary"}))
            .row(json!({"a": 1}))
            .build()
            .unwrap_err();
        assert!(error.to_string().contains("row() requires"));

        let rows = vec![json!({"a": 1}), json!({"a": 2})];
        let report = Report::from_rows(rows).unwrap();
        assert_eq!(report.meta().title(), None);

        // `data()` replaces rows queued earlier.
        let report = Report::builder().row(json!({"a": 1})).data(json!([{"b": 2}])).build().unwrap();
        assert_eq!(
            report.prepared().dataset.get("groups").and_then(Value::as_array).map(Vec::len),
            Some(1)
        );

        let section = json!({"type": "table", "data": [{"a": 1}]});
        let report = Report::builder()
            .sections(json!([section.clone()]))
            .section(json!({"type": "table", "data": [{"a": 2}]}))
            .build()
            .unwrap();
        assert_eq!(
            report.prepared().dataset.get("sections").and_then(Value::as_array).map(Vec::len),
            Some(2)
        );

        let error = Report::builder()
            .sections(json!({"type": "text", "paragraphs": ["x"]}))
            .section(section)
            .build()
            .unwrap_err();
        assert!(error.to_string().contains("section() requires"));
    }

    #[test]
    fn render_and_export_paths() {
        let report = sample().data(json!([{"product": "Pen", "total": 12.5}])).build().unwrap();

        let html = report.render_html_default().unwrap();
        assert!(html.contains("Sales"));
        assert!(html.contains("Pen"));

        #[cfg(feature = "email")]
        {
            let html = report.render_html(&RenderOptions::default().with_inline_css(true)).unwrap();
            assert!(html.contains("<style") || html.contains("style="));
        }
        #[cfg(not(feature = "email"))]
        {
            let error = report.render_html(&RenderOptions::default().with_inline_css(true)).unwrap_err();
            assert!(error.to_string().contains("email"));
        }

        let csv = report.export_csv(CsvOptions::default()).unwrap();
        assert!(csv.contains("Pen"));
        let csv = report.export_csv(CsvOptions::new().with_delimiter(';').with_bom(true)).unwrap();
        assert!(csv.starts_with('\u{feff}'));
        assert!(csv.contains(';'));

        let text = report.render_text(true).unwrap();
        assert!(text.contains("Pen"));
        assert!(report.render_text(false).unwrap().contains("Pen"));
        let text = report.export_text(TextOptions::new().with_sanitize(false)).unwrap();
        assert!(text.contains("Pen"));
    }

    #[test]
    fn markdown_and_json_exports_match_free_functions() {
        let report = sample()
            .data(json!([{"product": "Pen", "total": 12.5}, {"product": "Pencil", "total": 3.0}]))
            .build()
            .unwrap();
        let payload = report.payload();
        assert_eq!(report.export_markdown().unwrap(), crate::generate_markdown(payload, None).unwrap());
        assert_eq!(report.export_json().unwrap(), crate::generate_json(payload, None).unwrap());
        assert_eq!(report.export_jsonl().unwrap(), crate::generate_jsonl(payload, None).unwrap());
    }

    #[test]
    fn writer_methods_match_export_methods() {
        let report = sample().data(json!([{"product": "Pen", "total": 12.5}])).build().unwrap();

        let expected = report.export_csv(CsvOptions::default()).unwrap();
        let mut bytes = Vec::new();
        report.write_csv(&mut bytes, CsvOptions::default()).unwrap();
        assert_eq!(String::from_utf8(bytes).unwrap(), expected);

        let options = CsvOptions::new().with_delimiter(';').with_bom(true);
        let expected = report.export_csv(options.clone()).unwrap();
        let mut bytes = Vec::new();
        report.write_csv(&mut bytes, options).unwrap();
        assert_eq!(String::from_utf8(bytes).unwrap(), expected);

        let expected = report.export_text(TextOptions::default()).unwrap();
        let mut bytes = Vec::new();
        report.write_text(&mut bytes, TextOptions::default()).unwrap();
        assert_eq!(String::from_utf8(bytes).unwrap(), expected);

        #[cfg(feature = "xlsx")]
        {
            let options = XlsxOptions::new().with_reproducible(true);
            let expected = report.export_xlsx(options.clone()).unwrap();
            let mut bytes = Vec::new();
            report.write_xlsx(&mut bytes, options).unwrap();
            assert!(expected.starts_with(b"PK"));
            assert!(bytes.starts_with(b"PK"));
            assert_eq!(bytes, expected);
        }
    }

    #[test]
    fn export_options_tighten_limits() {
        let report = sample()
            .data(json!([{"product": "Pen", "total": 12.5}, {"product": "Pencil", "total": 3.0}]))
            .build()
            .unwrap();

        let csv = CsvOptions::new().with_limits(Limits::new(Some(1), None));
        assert!(report.export_csv(csv).is_err());
        assert!(report
            .export_xlsx(XlsxOptions::new().with_limits(Limits::new(Some(1), None)))
            .is_err());

        let render = RenderOptions::new().with_limits(Limits::new(Some(1), None));
        assert!(report.render_html(&render).is_err());
        assert!(report.render_html(&RenderOptions::default()).is_ok());
        assert!(report
            .export_text(TextOptions::new().with_limits(Limits::new(Some(1), None)))
            .is_err());
    }

    #[cfg(feature = "xlsx")]
    #[test]
    fn exports_xlsx_bytes() {
        let report = sample().data(json!([{"product": "Pen", "total": 12.5}])).build().unwrap();
        let bytes = report.export_xlsx(XlsxOptions::default()).unwrap();
        assert!(bytes.starts_with(b"PK"));
    }

    #[test]
    fn parses_json_value_and_toon() {
        let report = Report::from_json(json!({
            "meta": {"title": "JSON"},
            "data": [{"a": 1}]
        }))
        .unwrap();
        assert_eq!(report.meta().title(), Some("JSON"));

        let report = Report::from_value(Value::from_json(json!({
            "meta": {"title": "Value"},
            "data": [{"a": 1}]
        })))
        .unwrap();
        assert_eq!(report.meta().title(), Some("Value"));

        let report = Report::from_toon("meta:\n  title: TOON\ndata[1]{a}:\n  1").unwrap();
        assert_eq!(report.meta().title(), Some("TOON"));

        assert!(Report::try_from(Value::from_json(json!({"bogus": true}))).is_err());
        assert!(Report::try_from(json!({"bogus": true})).is_err());
        assert!(Report::from_toon("meta: [").is_err());

        let text = include_str!("../examples/sales_order.toon");
        let report = Report::from_toon(text).unwrap();
        assert!(report.meta().title().is_some());
    }

    #[test]
    fn meta_chainable_setters() {
        let meta = Meta::new()
            .with_title("T")
            .with_subtitle("S")
            .with_company("C")
            .with_author("A")
            .with_subject("Sub")
            .with_keywords("k1,k2")
            .with_locale("pt-BR")
            .with_currency("BRL")
            .with_direction("rtl")
            .with_accent_color("#123456")
            .with_source_note("Source")
            .with_meta("mode", "summary");
        assert_eq!(meta.title(), Some("T"));
        assert_eq!(meta.sub_title(), Some("S"));
        assert_eq!(meta.company(), Some("C"));
        assert_eq!(meta.author(), Some("A"));
        assert_eq!(meta.subject(), Some("Sub"));
        assert_eq!(meta.keywords(), Some("k1,k2"));
        assert_eq!(meta.locale(), "pt-BR");
        assert_eq!(meta.currency(), Some("BRL"));
        assert_eq!(meta.direction(), "rtl");
        assert_eq!(meta.accent_color(), Some("#123456"));
        assert_eq!(meta.source_note(), Some("Source"));
        assert_eq!(meta.mode(), Some("summary"));
    }

    #[cfg(feature = "pdf")]
    #[test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    fn exports_real_pdfs() {
        let report = sample().data(json!([{"product": "Pen", "total": 12.5}])).build().unwrap();
        let options = crate::pdf_backend::PdfOptions::default();

        let pdf = report.export_pdf(&options).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        let document = lopdf::Document::load_mem(&pdf).unwrap();
        let catalog = document.catalog().unwrap();
        assert_eq!(catalog.get(b"Lang").unwrap().as_str().unwrap(), b"en-US");
        let info_reference = document.trailer.get(b"Info").unwrap().as_reference().unwrap();
        let info = document.get_object(info_reference).unwrap().as_dict().unwrap();
        assert_eq!(String::from_utf8_lossy(info.get(b"Title").unwrap().as_str().unwrap()), "Sales");
        assert_eq!(String::from_utf8_lossy(info.get(b"Author").unwrap().as_str().unwrap()), "Author");
        assert_eq!(String::from_utf8_lossy(info.get(b"Subject").unwrap().as_str().unwrap()), "Subject");
        assert_eq!(String::from_utf8_lossy(info.get(b"Keywords").unwrap().as_str().unwrap()), "one,two");
        let audit = crate::pdf_backend::audit_pdf_fonts(&pdf).unwrap();
        assert!(audit.all_embedded(), "missing font files: {audit:?}");

        let pdf = report
            .export_pdf_with(&RenderOptions::default().with_template_name("tabular.jinja"), &options)
            .unwrap();
        assert!(pdf.starts_with(b"%PDF-"));

        let pdf = futures::executor::block_on(report.export_pdf_async(&options)).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));

        let profile = crate::pdf_backend::PdfProfile::new()
            .with_pdf_ua(true)
            .with_pdf_a(crate::pdf_backend::PdfAConformance::A3b)
            .with_attachment(crate::pdf_backend::PdfAttachment::new(
                "data.csv",
                "text/csv",
                b"a,b\n1,2\n".to_vec(),
            ))
            .with_metadata(crate::pdf_backend::PdfMetadata::new().with_author("Override"));
        let pdf = futures::executor::block_on(report.export_pdf_with_profile_async(&RenderOptions::default(), &options, &profile)).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        let document = lopdf::Document::load_mem(&pdf).unwrap();
        let catalog = document.catalog().unwrap();
        assert!(catalog.has(b"StructTreeRoot"));
        assert!(catalog
            .get(b"MarkInfo")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Marked")
            .unwrap()
            .as_bool()
            .unwrap());
        let metadata_reference = catalog.get(b"Metadata").unwrap().as_reference().unwrap();
        let stream = document.get_object(metadata_reference).unwrap().as_stream().unwrap();
        let xmp = String::from_utf8(stream.content.clone()).unwrap();
        assert!(xmp.contains("<pdfuaid:part>1</pdfuaid:part>"));
        assert!(xmp.contains("<pdfaid:part>3</pdfaid:part>"));
        assert!(xmp.contains("<pdfaid:conformance>B</pdfaid:conformance>"));
        assert!(xmp.contains("<pdfaSchema:prefix>pdfuaid</pdfaSchema:prefix>"));
        assert_eq!(document.version, "1.7");
        let names = catalog.get(b"Names").unwrap().as_dict().unwrap();
        assert!(names.get(b"EmbeddedFiles").is_ok());
        assert_eq!(catalog.get(b"AF").unwrap().as_array().unwrap().len(), 1);
        let intents = catalog.get(b"OutputIntents").unwrap().as_array().unwrap();
        assert_eq!(intents.len(), 1);
        let intent = match &intents[0] {
            lopdf::Object::Reference(id) => document.get_object(*id).unwrap().as_dict().unwrap(),
            object => object.as_dict().unwrap(),
        };
        assert_eq!(intent.get(b"S").unwrap().as_name().unwrap(), b"GTS_PDFA1");
        assert!(intent.get(b"DestOutputProfile").unwrap().as_reference().is_ok());
        let info_reference = document.trailer.get(b"Info").unwrap().as_reference().unwrap();
        let info = document.get_object(info_reference).unwrap().as_dict().unwrap();
        assert_eq!(String::from_utf8_lossy(info.get(b"Author").unwrap().as_str().unwrap()), "Override");
        crate::pdf_backend::shutdown_pdf_pool();
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn async_export_rejects_weasyprint_rtl_without_a_browser() {
        let report = Report::builder()
            .title("RTL")
            .direction("rtl")
            .data(json!([{"a": 1}]))
            .build()
            .unwrap();
        let options = crate::pdf_backend::PdfOptions::default()
            .with_backend(crate::pdf_backend::PdfBackend::ExternalWeasyPrint)
            .with_display_header_footer(false);
        let error = futures::executor::block_on(report.export_pdf_with_async(&RenderOptions::default(), &options)).unwrap_err();
        assert!(error.to_string().contains("right-to-left"), "{error}");
    }

    #[cfg(feature = "pdf")]
    #[test]
    #[ignore = "requires Chromium; veraPDF runs when VERAPDF is set"]
    fn pdf_ua_toc_links_have_contents() {
        let report = Report::builder()
            .title("TOC")
            .locale("en-US")
            .sections(json!([
                {"type": "toc", "title": "Contents"},
                {"type": "text", "title": "Intro", "paragraphs": ["Hello."]},
                {"type": "kpi", "title": "Totals", "items": [{"label": "Orders", "value": 42}]}
            ]))
            .build()
            .unwrap();
        let profile = crate::pdf_backend::PdfProfile::new().with_pdf_ua(true);
        let pdf = report
            .export_pdf_with_profile(&RenderOptions::default(), &crate::pdf_backend::PdfOptions::default(), &profile)
            .unwrap();
        let document = lopdf::Document::load_mem(&pdf).unwrap();
        let mut links = 0;
        for page_id in document.get_pages().values() {
            let page = document.get_dictionary(*page_id).unwrap();
            let Some(annots) = page.get(b"Annots").ok().and_then(|object| object.as_array().ok()) else {
                continue;
            };
            for annot in annots {
                let annot = document.get_dictionary(annot.as_reference().unwrap()).unwrap();
                if annot.get(b"Subtype").and_then(lopdf::Object::as_name).ok() == Some(b"Link") {
                    links += 1;
                    let contents = annot.get(b"Contents").unwrap().as_str().unwrap();
                    assert!(!contents.is_empty(), "link annotation has empty /Contents");
                }
            }
        }
        assert!(links >= 2, "expected TOC links, found {links}");
        if let Some(binary) = std::env::var_os("VERAPDF") {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("toc.pdf");
            std::fs::write(&path, &pdf).unwrap();
            let output = std::process::Command::new(binary)
                .arg("--flavour")
                .arg("ua1")
                .arg("--format")
                .arg("text")
                .arg(&path)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "veraPDF rejected UA1:\n{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        crate::pdf_backend::shutdown_pdf_pool();
    }

    #[test]
    fn group_by_groups_flat_rows() {
        let report = Report::from_value(Value::from_json(json!({
            "meta": {"title": "T"},
            "layout": {
                "region": {"label": "Region", "format_mask": "str"},
                "customer": {"label": "Customer", "format_mask": "str"},
                "amount": {"label": "Amount", "format_mask": "int"}
            },
            "group_by": ["region"],
            "data": [
                {"region": "S", "customer": "A", "amount": 1},
                {"region": "S", "customer": "B", "amount": 2},
                {"region": "N", "customer": "C", "amount": 3}
            ]
        })))
        .unwrap();
        let groups = report.prepared.dataset.get("groups").and_then(Value::as_array).unwrap();
        assert_eq!(groups.len(), 2);
    }

    #[test]
    fn group_by_multi_level() {
        let report = Report::from_value(Value::from_json(json!({
            "meta": {"title": "T"},
            "layout": {
                "region": {"label": "Region", "format_mask": "str"},
                "year": {"label": "Year", "format_mask": "int"},
                "amount": {"label": "Amount", "format_mask": "int"}
            },
            "group_by": ["region", "year"],
            "data": [
                {"region": "S", "year": 2024, "amount": 1},
                {"region": "S", "year": 2025, "amount": 2},
                {"region": "N", "year": 2024, "amount": 3}
            ]
        })))
        .unwrap();
        let groups = report.prepared.dataset.get("groups").and_then(Value::as_array).unwrap();
        assert_eq!(groups.len(), 2);
        let south_years = groups[0].get("groups").and_then(Value::as_array).unwrap();
        assert_eq!(south_years.len(), 2);
        let north_years = groups[1].get("groups").and_then(Value::as_array).unwrap();
        assert_eq!(north_years.len(), 1);
    }

    #[test]
    fn section_group_by_is_validated() {
        let payload = json!({
            "meta": {"title": "T"},
            "sections": [{
                "type": "table",
                "layout": {"region": {"label": "Region", "format_mask": "str"}, "amount": {"label": "Amount", "format_mask": "float"}},
                "group_by": ["region"],
                "data": [{"region": "S", "amount": 1.0}, {"region": "S", "amount": 2.0}]
            }]
        });
        let report = Report::from_value(Value::from_json(payload)).unwrap();
        let section = report.prepared.dataset.get("sections").and_then(Value::as_array).unwrap()[0]
            .as_object()
            .unwrap();
        let groups = section
            .get("dataset")
            .and_then(|v| v.get("groups"))
            .and_then(Value::as_array)
            .unwrap();
        assert_eq!(groups.len(), 1);

        let bad = json!({
            "meta": {"title": "T"},
            "sections": [{
                "type": "table",
                "layout": {"region": {"label": "Region", "format_mask": "str"}},
                "group_by": ["missing"],
                "data": [{"region": "S"}]
            }]
        });
        let error = Report::from_value(Value::from_json(bad)).unwrap_err();
        assert!(error.to_string().contains("Unknown group_by field"), "{error}");
    }
}
