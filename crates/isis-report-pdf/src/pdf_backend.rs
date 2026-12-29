//! Chromium/CDP PDF backend for `isis-report-lib`.
//!
//! Chromium is reused through a small process-wide worker pool (one browser per
//! worker thread), so consecutive PDFs avoid a browser launch. Pages run with
//! JavaScript disabled, service workers bypassed and outbound http(s) blocked
//! unless `allowed_hosts` is set. PDF options map to CDP's `Page.printToPDF`.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

pub use crate::pdf::*;

use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::emulation::SetScriptExecutionDisabledParams;
use chromiumoxide::cdp::browser_protocol::fetch::{
    ContinueRequestParams, EnableParams as FetchEnableParams, EventRequestPaused, FailRequestParams, RequestPattern,
};
use chromiumoxide::cdp::browser_protocol::network::{BlockPattern, ErrorReason, SetBlockedUrLsParams, SetBypassServiceWorkerParams};
use chromiumoxide::cdp::browser_protocol::page::{CaptureScreenshotFormat, PrintToPdfParams};
use chromiumoxide::cdp::browser_protocol::tracing::{
    EndParams as TracingEndParams, EventDataCollected, EventTracingComplete, StartParams as TracingStartParams, StartTransferMode,
    TraceConfig, TraceConfigRecordMode,
};
use chromiumoxide::page::ScreenshotParams;
use chromiumoxide::Page;
use futures::StreamExt;
use lopdf::content::{Content, Operation};
use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::encryption::{EncryptionState, EncryptionVersion, Permissions as LopdfPermissions};
use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, oneshot};

mod inspect;
mod metadata;
mod pdfa;
mod pool;
mod render;
mod structure;
mod weasyprint;

#[cfg(feature = "fulgur")]
mod fulgur_backend;

pub use inspect::*;

#[cfg(feature = "fulgur")]
pub use fulgur_backend::FulgurRenderer;
use metadata::*;
use pdfa::*;
pub use pool::*;
pub use render::*;
use structure::*;
use weasyprint::*;

/// Render HTML to PDF with Chromium (CDP).
pub async fn render_html_to_pdf(html: &str, options: &PdfOptions) -> Result<Vec<u8>, PdfError> {
    options.validate()?;
    if options.backend == PdfBackend::ExternalWeasyPrint {
        return render_weasyprint(html, options).await;
    }
    let allowed_hosts = options.allowed_hosts.as_deref().map(validate_allowed_hosts).transpose()?;
    pool_render(html, options, allowed_hosts).await
}

/// Render HTML to PDF and apply document metadata/PDF-UA post-processing.
pub async fn render_html_to_pdf_with_metadata(
    html: &str,
    options: &PdfOptions,
    metadata: &PdfMetadata,
    pdf_ua: bool,
) -> Result<Vec<u8>, PdfError> {
    render_html_to_pdf_with_metadata_and_pdf_a(html, options, metadata, pdf_ua, None).await
}

/// Render HTML to PDF and apply document metadata, PDF/UA and PDF/A
/// post-processing.
pub async fn render_html_to_pdf_with_metadata_and_pdf_a(
    html: &str,
    options: &PdfOptions,
    metadata: &PdfMetadata,
    pdf_ua: bool,
    pdf_a: Option<PdfAConformance>,
) -> Result<Vec<u8>, PdfError> {
    render_html_to_pdf_with_metadata_and_attachments(html, options, metadata, pdf_ua, pdf_a, &[]).await
}

/// Render HTML to PDF and apply metadata, PDF/UA, PDF/A and attachments.
pub async fn render_html_to_pdf_with_metadata_and_attachments(
    html: &str,
    options: &PdfOptions,
    metadata: &PdfMetadata,
    pdf_ua: bool,
    pdf_a: Option<PdfAConformance>,
    attachments: &[PdfAttachment],
) -> Result<Vec<u8>, PdfError> {
    render_html_to_pdf_with_metadata_attachments_and_toc(html, options, metadata, pdf_ua, pdf_a, attachments, &BTreeMap::new(), None).await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn render_html_to_pdf_with_metadata_attachments_and_toc(
    html: &str,
    options: &PdfOptions,
    metadata: &PdfMetadata,
    pdf_ua: bool,
    pdf_a: Option<PdfAConformance>,
    attachments: &[PdfAttachment],
    toc_titles: &BTreeMap<String, String>,
    encryption: Option<&PdfEncryption>,
) -> Result<Vec<u8>, PdfError> {
    render_html_to_pdf_with_metadata_attachments_and_toc_ua2(
        html,
        options,
        metadata,
        pdf_ua,
        false,
        pdf_a,
        attachments,
        toc_titles,
        encryption,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn render_html_to_pdf_with_metadata_attachments_and_toc_ua2(
    html: &str,
    options: &PdfOptions,
    metadata: &PdfMetadata,
    pdf_ua: bool,
    pdf_ua2: bool,
    pdf_a: Option<PdfAConformance>,
    attachments: &[PdfAttachment],
    toc_titles: &BTreeMap<String, String>,
    encryption: Option<&PdfEncryption>,
) -> Result<Vec<u8>, PdfError> {
    let _caps = validate_pdf_request(options, metadata, pdf_ua, pdf_ua2, pdf_a, attachments, encryption)?;
    let ua = pdf_ua || pdf_ua2;
    let level_a = pdf_a.is_some_and(PdfAConformance::is_level_a);
    let tagged = tagged_for_profile(options, ua, level_a);
    let effective = effective_pdf_options(options, ua, level_a);
    let pdf = render_html_to_pdf(html, &effective).await?;
    apply_pdf_metadata_with_toc_ua2(pdf, metadata, pdf_ua, pdf_ua2, tagged, pdf_a, attachments, toc_titles, encryption)
}

pub(super) fn tagged_for_profile(options: &PdfOptions, ua: bool, level_a: bool) -> bool {
    options.tagged || options.outline || ua || level_a
}

#[allow(clippy::too_many_arguments)]
pub(super) fn post_process_pdf_request(
    pdf: Vec<u8>,
    options: &PdfOptions,
    metadata: &PdfMetadata,
    pdf_ua: bool,
    pdf_ua2: bool,
    pdf_a: Option<PdfAConformance>,
    attachments: &[PdfAttachment],
    toc_titles: &BTreeMap<String, String>,
    encryption: Option<&PdfEncryption>,
) -> Result<Vec<u8>, PdfError> {
    let ua = pdf_ua || pdf_ua2;
    let level_a = pdf_a.is_some_and(PdfAConformance::is_level_a);
    let tagged = tagged_for_profile(options, ua, level_a);
    apply_pdf_metadata_with_toc_ua2(pdf, metadata, pdf_ua, pdf_ua2, tagged, pdf_a, attachments, toc_titles, encryption)
}

/// Adjust the caller options for the requested conformance profile.
///
/// PDF/UA always needs a tagged PDF. Chromium's generated header/footer is
/// not part of the tagged structure, so it is disabled for PDF/UA.
pub(super) fn effective_pdf_options(options: &PdfOptions, pdf_ua: bool, level_a: bool) -> PdfOptions {
    let mut effective = options.clone();
    if pdf_ua || level_a {
        effective.tagged = true;
    }
    if pdf_ua {
        effective.display_header_footer = false;
    }
    effective
}

pub(super) const FULGUR_CAPABILITIES: PdfBackendCapabilities = PdfBackendCapabilities {
    name: "Fulgur",
    pdf_ua: true,
    pdf_a: true,
    attachments: false,
    encryption: false,
    metadata: true,
    page_ranges: false,
    scale: false,
    timeout: false,
    debug_dir: false,
    header_footer_templates: false,
    display_header_footer: false,
    allowed_hosts: false,
    prefer_css_page_size: false,
    print_background_control: false,
};
pub(super) const WEASYPRINT_CAPABILITIES: PdfBackendCapabilities = PdfBackend::ExternalWeasyPrint.capabilities();

pub(super) fn backend_capabilities(backend: PdfBackend) -> PdfBackendCapabilities {
    backend.capabilities()
}

pub(super) fn validate_pdf_request(
    options: &PdfOptions,
    metadata: &PdfMetadata,
    pdf_ua: bool,
    pdf_ua2: bool,
    pdf_a: Option<PdfAConformance>,
    attachments: &[PdfAttachment],
    encryption: Option<&PdfEncryption>,
) -> Result<PdfBackendCapabilities, PdfError> {
    let caps = backend_capabilities(options.backend);
    validate_pdf_request_for_caps(caps, options, metadata, pdf_ua, pdf_ua2, pdf_a, attachments, encryption)?;
    Ok(caps)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn validate_pdf_request_for_caps(
    caps: PdfBackendCapabilities,
    options: &PdfOptions,
    metadata: &PdfMetadata,
    pdf_ua: bool,
    pdf_ua2: bool,
    pdf_a: Option<PdfAConformance>,
    attachments: &[PdfAttachment],
    encryption: Option<&PdfEncryption>,
) -> Result<(), PdfError> {
    let ua = pdf_ua || pdf_ua2;

    if ua && !caps.pdf_ua {
        return Err(PdfError::Message(format!(
            "PDF/UA requires the Chromium backend; {0} does not emit tagged PDF",
            caps.name
        )));
    }
    if pdf_a.is_some() && !caps.pdf_a {
        return Err(PdfError::Message(format!(
            "PDF/A requires the Chromium backend; {0} output is not post-processed for PDF/A",
            caps.name
        )));
    }
    if !attachments.is_empty() && !caps.attachments {
        return Err(PdfError::Message(format!("{} backend does not support PDF attachments", caps.name)));
    }
    if encryption.is_some() && !caps.encryption {
        return Err(PdfError::Message(format!("{} backend does not support PDF encryption", caps.name)));
    }
    if !metadata.is_empty() && !caps.metadata {
        return Err(PdfError::Message(format!(
            "{} backend does not support PDF metadata overrides",
            caps.name
        )));
    }
    if options.page_ranges.is_some() && !caps.page_ranges {
        return Err(PdfError::Message(format!("{} backend does not support page_ranges", caps.name)));
    }
    if options.scale.is_some() && !caps.scale {
        return Err(PdfError::Message(format!("{} backend does not support scale", caps.name)));
    }
    if options.timeout_ms.is_some() && !caps.timeout {
        return Err(PdfError::Message(format!("{} backend does not support timeout", caps.name)));
    }
    if options.debug_dir.is_some() && !caps.debug_dir {
        return Err(PdfError::Message(format!("{} backend does not support debug_dir", caps.name)));
    }
    if (options.header_template.is_some() || options.footer_template.is_some()) && !caps.header_footer_templates {
        return Err(PdfError::Message(format!(
            "{} backend does not support header_template/footer_template",
            caps.name
        )));
    }
    if options.display_header_footer && !caps.display_header_footer {
        return Err(PdfError::Message(format!(
            "{} backend does not support Playwright header/footer templates",
            caps.name
        )));
    }
    if options.allowed_hosts.as_ref().is_some_and(|hosts| !hosts.is_empty()) && !caps.allowed_hosts {
        return Err(PdfError::Message(format!("{} backend does not support allowed_hosts", caps.name)));
    }
    if options.prefer_css_page_size && !caps.prefer_css_page_size {
        return Err(PdfError::Message(format!(
            "{} backend does not support prefer_css_page_size",
            caps.name
        )));
    }
    if !options.print_background && !caps.print_background_control {
        return Err(PdfError::Message(format!(
            "{} backend does not support print_background=False",
            caps.name
        )));
    }
    // existing profile rules (shared)
    if !pdf_ua2 && pdf_ua && pdf_a.is_some_and(|pdf_a| pdf_a.part() == 4) {
        return Err(PdfError::Message(
            "PDF/A-4 uses PDF 2.0 and cannot be combined with PDF/UA-1; use PDF/UA-2".to_string(),
        ));
    }
    if pdf_ua2 && pdf_a.is_some_and(|pdf_a| pdf_a.part() != 4) {
        return Err(PdfError::Message(
            "PDF/UA-2 requires PDF 2.0; combine it with PDF/A-4 or no PDF/A profile".to_string(),
        ));
    }
    if !pdf_ua2 && pdf_ua && pdf_a.is_some_and(|pdf_a| pdf_a.part() == 1) {
        return Err(PdfError::Message(
            "PDF/A-1 uses PDF 1.4 and cannot be combined with PDF/UA-1".to_string(),
        ));
    }
    if ua && encryption.is_some() {
        return Err(PdfError::Message("PDF/UA output cannot be encrypted in this release".to_string()));
    }
    if let Some(encryption) = encryption {
        validate_encryption(encryption, pdf_a)?;
    }
    validate_attachments(attachments, pdf_a)?;
    Ok(())
}

/// The built-in Chromium/CDP renderer.
#[derive(Debug, Clone, Copy, Default)]
pub struct ChromiumRenderer;

impl PdfRenderer for ChromiumRenderer {
    fn render_async<'a>(&'a self, request: PdfRenderRequest<'a>) -> PdfRenderFuture<'a> {
        Box::pin(render_html_to_pdf_with_metadata_attachments_and_toc_ua2(
            request.html,
            request.options,
            request.metadata,
            request.pdf_ua,
            request.pdf_ua2,
            request.pdf_a,
            request.attachments,
            request.toc,
            request.encryption,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use isis_report_core::meta::Meta;
    use isis_report_lib::Value;

    #[test]
    fn option_builders_apply_values() {
        let margins = Margins::default()
            .with_top("1in")
            .with_bottom("2in")
            .with_left("3in")
            .with_right("4in");
        assert_eq!(margins.top, "1in");
        assert_eq!(margins.bottom, "2in");
        assert_eq!(margins.left, "3in");
        assert_eq!(margins.right, "4in");

        let all = Margins::all("5mm");
        assert_eq!(all.top, "5mm");
        assert_eq!(all.bottom, "5mm");
        assert_eq!(all.left, "5mm");
        assert_eq!(all.right, "5mm");

        let options = PdfOptions::default()
            .with_backend(PdfBackend::Chromium)
            .with_format(PageFormat::Letter)
            .with_landscape(true)
            .with_display_header_footer(false)
            .with_header_template("<header></header>")
            .with_footer_template("<footer></footer>")
            .with_margin(all)
            .with_print_background(false)
            .with_scale(0.8)
            .with_page_ranges("1-3")
            .with_size("8.5in", "11in")
            .with_timeout_ms(1234)
            .with_outline(true)
            .with_tagged(true)
            .with_prefer_css_page_size(true)
            .with_allowed_hosts(["example.com", "cdn.example.com"])
            .with_debug_dir("target/pdf-debug");
        assert_eq!(options.backend, PdfBackend::Chromium);
        assert_eq!(options.format, PageFormat::Letter);
        assert!(options.landscape);
        assert!(!options.display_header_footer);
        assert_eq!(options.header_template.as_deref(), Some("<header></header>"));
        assert_eq!(options.footer_template.as_deref(), Some("<footer></footer>"));
        assert_eq!(options.margin.top, "5mm");
        assert!(!options.print_background);
        assert_eq!(options.scale, Some(0.8));
        assert_eq!(options.page_ranges.as_deref(), Some("1-3"));
        assert_eq!(options.width.as_deref(), Some("8.5in"));
        assert_eq!(options.height.as_deref(), Some("11in"));
        assert_eq!(options.timeout_ms, Some(1234));
        assert!(options.outline);
        assert!(options.tagged);
        assert!(options.prefer_css_page_size);
        assert_eq!(
            options.allowed_hosts.as_deref(),
            Some(["example.com".to_string(), "cdn.example.com".to_string()].as_slice())
        );
        assert_eq!(options.debug_dir.as_deref(), Some(std::path::Path::new("target/pdf-debug")));
    }

    struct PoolCleanup;

    impl Drop for PoolCleanup {
        fn drop(&mut self) {
            shutdown_pdf_pool();
        }
    }

    /// Closes the pool owned by the `isis-report-lib` dependency instance,
    /// which is separate from this crate's instance when it is a dev-dependency.
    struct LibPoolCleanup;

    impl Drop for LibPoolCleanup {
        fn drop(&mut self) {
            isis_report_lib::shutdown_pdf_pool();
        }
    }

    struct EnvGuard {
        key: &'static str,
        previous: Option<std::ffi::OsString>,
    }

    impl EnvGuard {
        fn set(key: &'static str, value: &str) -> Self {
            let previous = std::env::var_os(key);
            std::env::set_var(key, value);
            Self { key, previous }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            match self.previous.take() {
                Some(value) => std::env::set_var(self.key, value),
                None => std::env::remove_var(self.key),
            }
        }
    }

    fn profile_dirs_for_current_process() -> Vec<PathBuf> {
        let prefix = format!("isis-report-chromium-{}-", std::process::id());
        let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
            return Vec::new();
        };
        entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with(&prefix))
            })
            .collect()
    }

    fn page_size(bytes: &[u8]) -> (f32, f32) {
        let document = lopdf::Document::load_mem(bytes).unwrap();
        let page_id = *document.get_pages().values().next().unwrap();
        let page = document.get_object(page_id).unwrap().as_dict().unwrap();
        let media_box = page.get(b"MediaBox").unwrap().as_array().unwrap();
        (media_box[2].as_float().unwrap(), media_box[3].as_float().unwrap())
    }

    #[test]
    fn css_lengths() {
        assert!((css_inches(".15in").unwrap() - 0.15).abs() < 1e-9);
        assert!((css_inches("1cm").unwrap() - 1.0 / 2.54).abs() < 1e-9);
        assert!((css_inches("96px").unwrap() - 1.0).abs() < 1e-9);
        assert_eq!(css_inches("2em"), None);
        assert_eq!(css_inches(""), None);
    }

    #[test]
    fn default_footer_is_localized() {
        assert!(default_footer(Some("2024-01-01 10:00"), "pt-BR").contains("Impresso em"));
        assert!(default_footer(Some("2024-01-01 10:00"), "en-US").contains("Printed on"));
        assert!(default_footer(None, "en-US").contains("pageNumber"));
    }

    #[test]
    fn page_formats_parse() {
        assert_eq!("A4".parse::<PageFormat>().unwrap(), PageFormat::A4);
        assert_eq!("letter".parse::<PageFormat>().unwrap(), PageFormat::Letter);
        assert!("A9".parse::<PageFormat>().is_err());
    }

    #[test]
    fn backend_capability_matrix_rejects_unsupported_requests() {
        let metadata = PdfMetadata::new().with_title("T");
        let options = PdfOptions::default();
        let no_attachments: &[PdfAttachment] = &[];
        let no_encryption: Option<&PdfEncryption> = None;

        // Chromium supports the main conformance features.
        validate_pdf_request_for_caps(
            PdfBackend::Chromium.capabilities(),
            &options,
            &metadata,
            true,
            false,
            Some(PdfAConformance::A2b),
            no_attachments,
            no_encryption,
        )
        .unwrap();
        validate_pdf_request_for_caps(
            PdfBackend::Chromium.capabilities(),
            &options,
            &metadata,
            false,
            true,
            Some(PdfAConformance::A4),
            no_attachments,
            no_encryption,
        )
        .unwrap();

        // Fulgur supports UA/PDF-A post-processing but not attachments/encryption/runtime controls.
        let fulgur_options = PdfOptions::default().with_display_header_footer(false);
        validate_pdf_request_for_caps(
            FULGUR_CAPABILITIES,
            &fulgur_options,
            &metadata,
            true,
            false,
            Some(PdfAConformance::A2b),
            no_attachments,
            no_encryption,
        )
        .unwrap();
        let err = validate_pdf_request_for_caps(
            FULGUR_CAPABILITIES,
            &PdfOptions {
                debug_dir: Some("x".into()),
                ..options.clone()
            },
            &PdfMetadata::default(),
            false,
            false,
            None,
            no_attachments,
            no_encryption,
        )
        .unwrap_err();
        assert!(err.to_string().contains("debug_dir"), "{err}");
        let err = validate_pdf_request_for_caps(
            FULGUR_CAPABILITIES,
            &options,
            &PdfMetadata::default(),
            false,
            false,
            None,
            &[PdfAttachment::new("a.txt", "text/plain", b"x".to_vec())],
            no_encryption,
        )
        .unwrap_err();
        assert!(err.to_string().contains("attachments"), "{err}");
        let err = validate_pdf_request_for_caps(
            FULGUR_CAPABILITIES,
            &options,
            &PdfMetadata::default(),
            false,
            false,
            None,
            no_attachments,
            Some(&PdfEncryption::new("u", "o")),
        )
        .unwrap_err();
        assert!(err.to_string().contains("encryption"), "{err}");

        // WeasyPrint is most restricted.
        let err = validate_pdf_request_for_caps(
            PdfBackend::ExternalWeasyPrint.capabilities(),
            &options,
            &PdfMetadata::default(),
            true,
            false,
            None,
            no_attachments,
            no_encryption,
        )
        .unwrap_err();
        assert!(err.to_string().contains("PDF/UA requires the Chromium backend"), "{err}");
        let err = validate_pdf_request_for_caps(
            PdfBackend::ExternalWeasyPrint.capabilities(),
            &options,
            &PdfMetadata::default(),
            false,
            false,
            Some(PdfAConformance::A2b),
            no_attachments,
            no_encryption,
        )
        .unwrap_err();
        assert!(err.to_string().contains("PDF/A requires the Chromium backend"), "{err}");
    }

    #[test]
    fn validates_options() {
        let mut options = PdfOptions {
            width: Some("8.5in".to_string()),
            ..PdfOptions::default()
        };
        assert!(options.validate().is_err());
        options.height = Some("11in".to_string());
        assert!(options.validate().is_ok());
        options.scale = Some(3.0);
        assert!(options.validate().is_err());
        options.scale = Some(1.0);
        options.page_ranges = Some(" ".to_string());
        assert!(options.validate().is_err());
        options.page_ranges = None;
        options.margin.top = "-1in".to_string();
        assert!(options.validate().is_err());
    }

    #[test]
    fn page_formats_and_css_lengths() {
        let cases = [
            (PageFormat::A0, (33.11, 46.81)),
            (PageFormat::A1, (23.39, 33.11)),
            (PageFormat::A2, (16.54, 23.39)),
            (PageFormat::A3, (11.69, 16.54)),
            (PageFormat::A4, (8.27, 11.69)),
            (PageFormat::A5, (5.83, 8.27)),
            (PageFormat::A6, (4.13, 5.83)),
            (PageFormat::Letter, (8.5, 11.0)),
            (PageFormat::Legal, (8.5, 14.0)),
            (PageFormat::Tabloid, (11.0, 17.0)),
            (PageFormat::Ledger, (17.0, 11.0)),
        ];
        for (format, expected) in cases {
            assert_eq!(format.inches(), Some(expected), "{format:?}");
        }
        assert_eq!(
            PageFormat::Custom {
                width: "1in".to_string(),
                height: "2in".to_string()
            }
            .inches(),
            Some((1.0, 2.0))
        );
        assert!(PageFormat::Custom {
            width: "bad".to_string(),
            height: "2in".to_string()
        }
        .inches()
        .is_none());

        assert!((css_inches("1in").unwrap() - 1.0).abs() < 1e-9);
        assert!((css_inches("2.54cm").unwrap() - 1.0).abs() < 1e-9);
        assert!((css_inches("25.4mm").unwrap() - 1.0).abs() < 1e-9);
        assert!((css_inches("72pt").unwrap() - 1.0).abs() < 1e-9);
        assert!((css_inches("6pc").unwrap() - 1.0).abs() < 1e-9);
        assert!((css_inches("96px").unwrap() - 1.0).abs() < 1e-9);
        assert!((css_inches("96").unwrap() - 1.0).abs() < 1e-9);
        assert!(css_inches("").is_none());
        assert!(css_inches("bad").is_none());
    }

    #[test]
    fn validates_custom_sizes_timeouts_scales_and_margins() {
        let mut options = PdfOptions {
            width: Some("8in".to_string()),
            ..PdfOptions::default()
        };
        assert!(options.validate().is_err());
        options.width = Some("bad".to_string());
        options.height = Some("11in".to_string());
        assert!(options.validate().is_err());
        options.width = None;
        options.height = None;
        options.format = PageFormat::Custom {
            width: "0in".to_string(),
            height: "1in".to_string(),
        };
        assert!(options.validate().is_err());
        options.format = PageFormat::Custom {
            width: "1in".to_string(),
            height: "2in".to_string(),
        };
        assert!(options.validate().is_ok());
        options.timeout_ms = Some(0);
        assert!(options.validate().is_err());
        options.timeout_ms = None;
        options.scale = Some(0.05);
        assert!(options.validate().is_err());
        options.scale = Some(1.0);
        options.margin.bottom = " ".to_string();
        assert!(options.validate().is_err());
        options.margin.bottom = "0in".to_string();
        options.debug_dir = Some(std::path::PathBuf::new());
        assert!(options.validate().is_err());
    }

    #[test]
    fn resolves_pdf_metadata_and_ua_defaults() {
        let meta = Meta::new()
            .with_title("T")
            .with_company("ACME")
            .with_subtitle("S")
            .with_author("A")
            .with_subject("Sub")
            .with_keywords("one,two")
            .with_locale("pt-BR");
        let profile = PdfProfile::default();
        assert!(!profile.pdf_ua);
        assert!(profile.metadata.is_none());
        let resolved = profile.resolved_metadata(&meta);
        assert_eq!(resolved.title.as_deref(), Some("T"));
        assert_eq!(resolved.author.as_deref(), Some("A"));
        assert_eq!(resolved.subject.as_deref(), Some("Sub"));
        assert_eq!(resolved.keywords.as_deref(), Some("one,two"));
        assert_eq!(resolved.language.as_deref(), Some("pt-BR"));

        let fallback = Meta::new().with_title("T").with_company("ACME").with_subtitle("S");
        let resolved = profile.resolved_metadata(&fallback);
        assert_eq!(resolved.author.as_deref(), Some("ACME"));
        assert_eq!(resolved.subject.as_deref(), Some("S"));

        let profile = PdfProfile {
            pdf_ua: true,
            pdf_ua2: false,
            pdf_a: None,
            attachments: Vec::new(),
            encryption: None,
            metadata: Some(PdfMetadata {
                title: Some("Override".to_string()),
                creator: Some("Custom".to_string()),
                language: Some("en-US".to_string()),
                ..PdfMetadata::default()
            }),
        };
        assert!(profile.pdf_ua);
        let resolved = profile.resolved_metadata(&meta);
        assert_eq!(resolved.title.as_deref(), Some("Override"));
        assert_eq!(resolved.author.as_deref(), Some("A"));
        assert_eq!(resolved.subject.as_deref(), Some("Sub"));
        assert_eq!(resolved.keywords.as_deref(), Some("one,two"));
        assert_eq!(resolved.creator.as_deref(), Some("Custom"));
        assert_eq!(resolved.language.as_deref(), Some("en-US"));
    }

    fn minimal_pdf() -> Vec<u8> {
        let mut document = Document::with_version("1.7");
        let pages_id = document.new_object_id();
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![Object::Integer(0), Object::Integer(0), Object::Integer(200), Object::Integer(200)],
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![Object::Reference(page_id)],
                "Count" => 1,
            }),
        );
        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        document.trailer.set("Root", catalog_id);
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        bytes
    }

    fn pdf_with_fonts() -> Vec<u8> {
        let mut document = Document::with_version("1.7");
        let pages_id = document.new_object_id();
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![Object::Integer(0), Object::Integer(0), Object::Integer(200), Object::Integer(200)],
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![Object::Reference(page_id)],
                "Count" => 1,
            }),
        );

        let embedded_file = document.add_object(Stream::new(dictionary! {}, vec![0u8; 8]));
        let embedded_descriptor = document.add_object(dictionary! {
            "Type" => "FontDescriptor",
            "FontName" => "Embedded",
            "FontFile2" => Object::Reference(embedded_file),
        });
        document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "TrueType",
            "BaseFont" => "Embedded",
            "FontDescriptor" => Object::Reference(embedded_descriptor),
        });
        document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let type1_file = document.add_object(Stream::new(dictionary! {}, vec![2u8; 8]));
        let type1_descriptor = document.add_object(dictionary! {
            "Type" => "FontDescriptor",
            "FontName" => "Type1Embedded",
            "FontFile" => Object::Reference(type1_file),
        });
        document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Type1Embedded",
            "FontDescriptor" => Object::Reference(type1_descriptor),
        });
        document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type3",
            "BaseFont" => "Type3Embedded",
        });

        let cid_file = document.add_object(Stream::new(dictionary! {}, vec![1u8; 8]));
        let cid_descriptor = document.add_object(dictionary! {
            "Type" => "FontDescriptor",
            "FontName" => "CIDEmbedded",
            "FontFile3" => Object::Reference(cid_file),
        });
        let cid_font = document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "CIDFontType2",
            "BaseFont" => "CIDEmbedded",
            "FontDescriptor" => Object::Reference(cid_descriptor),
        });
        document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type0",
            "BaseFont" => "CIDEmbedded",
            "DescendantFonts" => vec![Object::Reference(cid_font)],
        });

        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        document.trailer.set("Root", catalog_id);
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn audits_embedded_fonts_and_missing_files() {
        let audit = audit_pdf_fonts(&pdf_with_fonts()).unwrap();
        assert_eq!(audit.fonts.len(), 5);
        let embedded = audit.fonts.iter().find(|font| font.name == "Embedded").unwrap();
        assert!(embedded.embedded);
        assert_eq!(embedded.font_file.as_deref(), Some("FontFile2"));
        let type1 = audit.fonts.iter().find(|font| font.name == "Type1Embedded").unwrap();
        assert!(type1.embedded);
        assert_eq!(type1.font_file.as_deref(), Some("FontFile"));
        let type3 = audit.fonts.iter().find(|font| font.name == "Type3Embedded").unwrap();
        assert!(type3.embedded);
        assert_eq!(type3.font_file, None);
        let standard = audit.fonts.iter().find(|font| font.name == "Helvetica").unwrap();
        assert!(!standard.embedded);
        assert_eq!(standard.font_file, None);
        let type0 = audit.fonts.iter().find(|font| font.subtype.as_deref() == Some("Type0")).unwrap();
        assert!(type0.embedded);
        assert_eq!(type0.font_file.as_deref(), Some("FontFile3"));
        assert_eq!(audit.missing_embeddings().count(), 1);
        assert!(!audit.all_embedded());

        assert!(audit_pdf_fonts(b"not a pdf").is_err());

        let mut document = Document::load_mem(&pdf_with_fonts()).unwrap();
        apply_encryption(&mut document, &PdfEncryption::new("user", "owner")).unwrap();
        let mut encrypted = Vec::new();
        document.save_to(&mut encrypted).unwrap();
        assert!(audit_pdf_fonts(&encrypted).is_err());
        assert!(audit_pdf_fonts_with_password(&encrypted, Some("wrong")).is_err());
        let encrypted_audit = audit_pdf_fonts_with_password(&encrypted, Some("user")).unwrap();
        assert_eq!(encrypted_audit.fonts.len(), 5);
        assert_eq!(encrypted_audit.missing_embeddings().count(), 1);
    }

    fn xmp_stream(document: &Document) -> String {
        let catalog = document.catalog().unwrap();
        let reference = catalog.get(b"Metadata").unwrap().as_reference().unwrap();
        let stream = document.get_object(reference).unwrap().as_stream().unwrap();
        String::from_utf8(stream.content.clone()).unwrap()
    }

    #[test]
    fn pdf_metadata_builder_and_serde() {
        let metadata = PdfMetadata::new()
            .with_title("T")
            .with_author("A")
            .with_subject("S")
            .with_keywords("one,two")
            .with_creator("C")
            .with_language("pt-BR");
        assert!(!metadata.is_empty());
        assert!(PdfMetadata::default().is_empty());
        let json = serde_json::to_string(&metadata).unwrap();
        let parsed: PdfMetadata = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, metadata);
        let profile: PdfProfile = serde_json::from_str(r#"{"pdf_ua":true}"#).unwrap();
        assert!(profile.pdf_ua);
        assert!(profile.pdf_a.is_none());
        assert!(profile.metadata.is_none());
        assert_eq!(serde_json::to_string(&PdfAConformance::A1a).unwrap(), "\"1a\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A1b).unwrap(), "\"1b\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A2a).unwrap(), "\"2a\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A2b).unwrap(), "\"2b\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A2u).unwrap(), "\"2u\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A3a).unwrap(), "\"3a\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A3u).unwrap(), "\"3u\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A3b).unwrap(), "\"3b\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A4).unwrap(), "\"4\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A4e).unwrap(), "\"4e\"");
        assert_eq!(serde_json::to_string(&PdfAConformance::A4f).unwrap(), "\"4f\"");
        let profile: PdfProfile = serde_json::from_str(r#"{"pdf_a":"3b"}"#).unwrap();
        assert_eq!(profile.pdf_a, Some(PdfAConformance::A3b));
        let profile: PdfProfile = serde_json::from_str(r#"{"pdf_a":"4f"}"#).unwrap();
        assert_eq!(profile.pdf_a, Some(PdfAConformance::A4f));
        assert_eq!(PdfAConformance::A1b.part(), 1);
        assert_eq!(PdfAConformance::A1b.conformance(), "B");
        assert!(PdfAConformance::A1a.is_level_a());
        assert!(PdfAConformance::A2a.is_level_a());
        assert!(PdfAConformance::A3a.is_level_a());
        assert!(!PdfAConformance::A2b.is_level_a());
        assert!(!PdfAConformance::A2u.is_level_a());
        assert_eq!(PdfAConformance::A2u.conformance(), "U");
        assert_eq!(PdfAConformance::A3b.conformance(), "B");
        assert_eq!(PdfAConformance::A4.part(), 4);
        assert_eq!(PdfAConformance::A4.conformance(), "");
        assert_eq!(PdfAConformance::A4e.part(), 4);
        assert_eq!(PdfAConformance::A4e.conformance(), "E");
        assert_eq!(PdfAConformance::A4f.part(), 4);
        assert_eq!(PdfAConformance::A4f.conformance(), "F");
    }

    #[test]
    fn writes_pdf_info_xmp_and_ua_catalog_entries() {
        let metadata = PdfMetadata::new()
            .with_title("Q4 & <2026>")
            .with_author("ACME")
            .with_subject("Results")
            .with_keywords("finance, q4")
            .with_creator("isis-report-cli")
            .with_language("pt-BR");
        let output = apply_pdf_metadata(minimal_pdf(), &metadata, true, true, None, &[]).unwrap();
        let document = Document::load_mem(&output).unwrap();
        let catalog = document.catalog().unwrap();
        assert_eq!(catalog.get(b"Lang").unwrap().as_str().unwrap(), b"pt-BR");
        assert!(catalog
            .get(b"MarkInfo")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Marked")
            .unwrap()
            .as_bool()
            .unwrap());
        assert!(catalog
            .get(b"ViewerPreferences")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"DisplayDocTitle")
            .unwrap()
            .as_bool()
            .unwrap());

        let xmp = xmp_stream(&document);
        assert!(xmp.contains("<pdfuaid:part>1</pdfuaid:part>"));
        assert!(xmp.contains("Q4 &amp; &lt;2026&gt;"));
        assert!(xmp.contains("<dc:language><rdf:Bag><rdf:li>pt-BR</rdf:li></rdf:Bag></dc:language>"));
        assert!(xmp.contains("<pdf:Producer>isis-report-lib "));

        let info_reference = document.trailer.get(b"Info").unwrap().as_reference().unwrap();
        let info = document.get_object(info_reference).unwrap().as_dict().unwrap();
        assert_eq!(
            String::from_utf8_lossy(info.get(b"Title").unwrap().as_str().unwrap()),
            "Q4 & <2026>"
        );
        assert_eq!(String::from_utf8_lossy(info.get(b"Author").unwrap().as_str().unwrap()), "ACME");
        assert_eq!(String::from_utf8_lossy(info.get(b"Subject").unwrap().as_str().unwrap()), "Results");
        assert_eq!(
            String::from_utf8_lossy(info.get(b"Keywords").unwrap().as_str().unwrap()),
            "finance, q4"
        );
        assert_eq!(
            String::from_utf8_lossy(info.get(b"Creator").unwrap().as_str().unwrap()),
            "isis-report-cli"
        );
        assert!(info.has(b"CreationDate"));
        assert!(info.has(b"ModDate"));
    }

    #[test]
    fn pdf_ua_marker_and_marked_flag_are_optional() {
        let metadata = PdfMetadata::new().with_title("T");
        let output = apply_pdf_metadata(minimal_pdf(), &metadata, false, false, None, &[]).unwrap();
        let document = Document::load_mem(&output).unwrap();
        let catalog = document.catalog().unwrap();
        assert!(!catalog.has(b"MarkInfo"));
        assert!(!xmp_stream(&document).contains("pdfuaid:part"));

        let source = minimal_pdf();
        let output = apply_pdf_metadata(source.clone(), &PdfMetadata::default(), false, false, None, &[]).unwrap();
        assert_eq!(output, source);

        let output = apply_pdf_metadata(source, &PdfMetadata::default(), true, true, None, &[]).unwrap();
        let document = Document::load_mem(&output).unwrap();
        let info_reference = document.trailer.get(b"Info").unwrap().as_reference().unwrap();
        let info = document.get_object(info_reference).unwrap().as_dict().unwrap();
        assert_eq!(
            String::from_utf8_lossy(info.get(b"Title").unwrap().as_str().unwrap()),
            "Isis Report"
        );
        assert!(
            xmp_stream(&document).contains("<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">Isis Report</rdf:li></rdf:Alt></dc:title>")
        );
    }

    #[test]
    fn attachment_model_and_serde() {
        let attachment = PdfAttachment::new("data.csv", "text/csv", b"a,b\n1,2\n".to_vec())
            .with_description("Source data")
            .with_relationship(PdfAttachmentRelationship::Data);
        let json = serde_json::to_string(&attachment).unwrap();
        assert!(json.contains("\"data\":\""));
        let parsed: PdfAttachment = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, attachment);
        let profile: PdfProfile = serde_json::from_str(&format!(r#"{{"attachments":[{json}]}}"#)).unwrap();
        assert_eq!(profile.attachments, vec![attachment]);
    }

    #[test]
    fn attachment_relationships_and_batch_builder() {
        let variants = [
            (PdfAttachmentRelationship::Unspecified, "Unspecified"),
            (PdfAttachmentRelationship::Data, "Data"),
            (PdfAttachmentRelationship::Source, "Source"),
            (PdfAttachmentRelationship::Alternative, "Alternative"),
            (PdfAttachmentRelationship::Supplement, "Supplement"),
            (PdfAttachmentRelationship::EncryptedPayload, "EncryptedPayload"),
            (PdfAttachmentRelationship::FormData, "FormData"),
            (PdfAttachmentRelationship::Schema, "Schema"),
        ];
        for (relationship, expected) in variants {
            assert_eq!(relationship.pdf_name(), expected);
        }
        let profile = PdfProfile::new().with_attachments([
            PdfAttachment::new("a.txt", "text/plain", b"a".to_vec()),
            PdfAttachment::new("b.txt", "text/plain", b"b".to_vec()),
        ]);
        assert_eq!(profile.attachments.len(), 2);
    }

    #[test]
    fn font_helpers_cover_variants() {
        let mut document = Document::with_version("1.5");
        let stream_id = document.add_object(Stream::new(dictionary! {}, b"font".to_vec()));
        let descriptor_id = document.add_object(dictionary! {
            "FontFile2" => Object::Reference(stream_id),
        });
        let descriptor = dictionary! {
            "FontFile2" => Object::Reference(stream_id),
        };
        assert_eq!(font_file_key(&document, &descriptor).as_deref(), Some("FontFile2"));
        assert_eq!(font_file_key(&document, &dictionary! {}), None);
        assert!(resolves_to_stream(&document, &Object::Reference(stream_id)));
        assert!(resolves_to_stream(
            &document,
            &Object::Stream(Stream::new(dictionary! {}, Vec::new()))
        ));
        assert!(!resolves_to_stream(&document, &Object::Integer(1)));
        assert!(resolve_dictionary(&document, &Object::Dictionary(dictionary! { "A" => 1 })).is_some());
        assert!(resolve_dictionary(&document, &Object::Reference(descriptor_id)).is_some());
        assert!(resolve_dictionary(&document, &Object::Integer(1)).is_none());
        assert_eq!(
            font_name(&dictionary! { "BaseFont" => Object::string_literal("Name") }).as_deref(),
            Some("Name")
        );
        assert_eq!(font_name(&dictionary! { "BaseFont" => 1 }), None);
        assert_eq!(font_name(&dictionary! {}), None);
    }

    #[test]
    fn audits_type0_descendant_fonts() {
        let mut document = Document::with_version("1.5");
        let stream_id = document.add_object(Stream::new(dictionary! {}, b"font".to_vec()));
        let descriptor_id = document.add_object(dictionary! {
            "FontFile3" => Object::Reference(stream_id),
        });
        let descendant_id = document.add_object(dictionary! {
            "BaseFont" => Object::string_literal("Descendant"),
            "FontDescriptor" => Object::Reference(descriptor_id),
        });
        let font = dictionary! {
            "Type" => "Font",
            "Subtype" => "Type0",
            "DescendantFonts" => vec![Object::Reference(descendant_id)],
        };
        let (name, file) = audit_type0_font(&document, &font);
        assert_eq!(name, "Descendant");
        assert_eq!(file.as_deref(), Some("FontFile3"));

        let parent_descriptor_id = document.add_object(dictionary! {
            "FontFile" => Object::Reference(stream_id),
        });
        let font = dictionary! {
            "Type" => "Font",
            "Subtype" => "Type0",
            "BaseFont" => Object::Name(b"Parent".to_vec()),
            "FontDescriptor" => Object::Reference(parent_descriptor_id),
            "DescendantFonts" => vec![Object::Integer(1)],
        };
        let (name, file) = audit_type0_font(&document, &font);
        assert_eq!(name, "Parent");
        assert_eq!(file.as_deref(), Some("FontFile"));
    }

    #[cfg(feature = "weasyprint-cli")]
    #[test]
    #[ignore = "installs a fake weasyprint executable and runs the external shim"]
    fn weasyprint_backend_runs_the_external_command() {
        // The fake executable is a shell script, so the test only runs on Unix;
        // it is compiled everywhere to keep the test counts stable.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            // The test changes the process PATH, so it only runs on request.
            if std::env::var_os("ISIS_REPORT_WEASYPRINT_TEST").is_none() {
                return;
            }
            let directory = tempfile::tempdir().unwrap();
            let script = directory.path().join("weasyprint");
            std::fs::write(&script, "#!/bin/sh\nout=\"$4\"\nprintf '%%PDF-1.4\\n%%%%EOF\\n' > \"$out\"\n").unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            let previous = std::env::var_os("PATH").unwrap_or_default();
            let mut paths = vec![directory.path().to_path_buf()];
            paths.extend(std::env::split_paths(&previous));
            std::env::set_var("PATH", std::env::join_paths(paths).unwrap());

            let options = PdfOptions {
                backend: PdfBackend::ExternalWeasyPrint,
                display_header_footer: false,
                ..PdfOptions::default()
            };
            let result = futures::executor::block_on(render_weasyprint("<html><body><p>Hi</p></body></html>", &options));
            std::env::set_var("PATH", previous);
            let pdf = result.unwrap();
            assert!(pdf.starts_with(b"%PDF-"), "{pdf:?}");
        }
    }

    #[test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    fn debug_dir_rejects_an_empty_path() {
        let options = PdfOptions {
            debug_dir: Some(PathBuf::new()),
            ..PdfOptions::default()
        };
        let error = futures::executor::block_on(render_html_to_pdf("<html></html>", &options)).unwrap_err();
        assert!(error.to_string().contains("non-empty"), "{error}");
    }

    #[test]
    fn print_params_cover_overrides_and_invalid_sizes() {
        let options = PdfOptions {
            page_ranges: Some("1-2".to_string()),
            scale: Some(1.5),
            header_template: Some("<span>H</span>".to_string()),
            footer_template: Some("<span>F</span>".to_string()),
            ..PdfOptions::default()
        };
        let _ = print_params(&options);
        let options = PdfOptions {
            width: Some("bad".to_string()),
            height: Some("2in".to_string()),
            ..PdfOptions::default()
        };
        let _ = print_params(&options);
        let options = PdfOptions {
            width: Some("8in".to_string()),
            height: Some("6in".to_string()),
            ..PdfOptions::default()
        };
        let _ = print_params(&options);
    }

    #[test]
    fn catalog_dictionary_fallbacks() {
        let document = Document::load_mem(&minimal_pdf()).unwrap();
        let mut catalog = document.catalog().unwrap().clone();
        catalog.set("Bad", Object::Integer(1));
        assert!(existing_dictionary(&document, &catalog, b"Bad").is_empty());
        assert!(existing_dictionary(&document, &catalog, b"Missing").is_empty());
    }

    #[test]
    fn pool_worker_count_falls_back_for_invalid_env() {
        let _guard = EnvGuard::set("ISIS_REPORT_PDF_WORKERS", "0");
        assert!(pool_worker_count() >= 1);
    }

    #[test]
    fn attachment_structure_for_pdfa3_and_plain_pdf() {
        let attachment = PdfAttachment::new("data.csv", "text/csv", b"a,b\n1,2\n".to_vec())
            .with_description("Source data")
            .with_relationship(PdfAttachmentRelationship::Data);
        for pdf_a in [None, Some(PdfAConformance::A3b)] {
            let output = apply_pdf_metadata(
                minimal_pdf(),
                &PdfMetadata::new().with_title("T"),
                false,
                false,
                pdf_a,
                std::slice::from_ref(&attachment),
            )
            .unwrap();
            let document = Document::load_mem(&output).unwrap();
            let catalog = document.catalog().unwrap();
            let names = catalog.get(b"Names").unwrap().as_dict().unwrap();
            let embedded = names.get(b"EmbeddedFiles").unwrap().as_dict().unwrap();
            let entries = embedded.get(b"Names").unwrap().as_array().unwrap();
            assert_eq!(entries.len(), 2);
            assert_eq!(String::from_utf8_lossy(entries[0].as_str().unwrap()), "data.csv");
            let filespec_id = entries[1].as_reference().unwrap();
            let filespec = document.get_object(filespec_id).unwrap().as_dict().unwrap();
            assert_eq!(String::from_utf8_lossy(filespec.get(b"F").unwrap().as_str().unwrap()), "data.csv");
            assert_eq!(String::from_utf8_lossy(filespec.get(b"UF").unwrap().as_str().unwrap()), "data.csv");
            assert_eq!(filespec.get(b"AFRelationship").unwrap().as_name().unwrap(), b"Data");
            assert_eq!(
                String::from_utf8_lossy(filespec.get(b"Desc").unwrap().as_str().unwrap()),
                "Source data"
            );
            let ef = filespec.get(b"EF").unwrap().as_dict().unwrap();
            let stream_id = ef.get(b"F").unwrap().as_reference().unwrap();
            let stream = document.get_object(stream_id).unwrap().as_stream().unwrap();
            assert_eq!(stream.content, b"a,b\n1,2\n");
            assert_eq!(stream.dict.get(b"Type").unwrap().as_name().unwrap(), b"EmbeddedFile");
            assert_eq!(stream.dict.get(b"Subtype").unwrap().as_name().unwrap(), b"text/csv");
            let associated = catalog.get(b"AF").unwrap().as_array().unwrap();
            assert_eq!(associated, &vec![Object::Reference(filespec_id)]);
            let xmp = xmp_stream(&document);
            if pdf_a.is_some() {
                assert!(xmp.contains("<pdfaid:part>3</pdfaid:part>"));
            } else {
                assert!(!xmp.contains("pdfaid:part"));
            }
        }
    }

    #[test]
    fn attachment_reader_round_trips_writer_output() {
        let attachment = PdfAttachment::new("data.csv", "text/csv", b"a,b\n1,2\n".to_vec())
            .with_description("Source data")
            .with_relationship(PdfAttachmentRelationship::Data);
        let output = apply_pdf_metadata(
            minimal_pdf(),
            &PdfMetadata::new().with_title("T"),
            false,
            false,
            Some(PdfAConformance::A3b),
            &[attachment],
        )
        .unwrap();
        let listed = crate::list_pdf_attachments(&output).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "data.csv");
        assert_eq!(listed[0].mime_type, "text/csv");
        assert_eq!(listed[0].size, 8);
        assert_eq!(listed[0].description.as_deref(), Some("Source data"));
        assert_eq!(listed[0].relationship, PdfAttachmentRelationship::Data);
        assert_eq!(crate::extract_pdf_attachment(&output, "data.csv").unwrap(), b"a,b\n1,2\n");
    }

    #[tokio::test]
    async fn pdfa2_rejects_attachments() {
        let attachment = PdfAttachment::new("a.txt", "text/plain", b"x".to_vec());
        let error = render_html_to_pdf_with_metadata_and_attachments(
            "<html></html>",
            &PdfOptions::default(),
            &PdfMetadata::new().with_title("T"),
            false,
            Some(PdfAConformance::A2b),
            &[attachment],
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("does not allow embedded files"), "{error}");
    }

    #[test]
    fn pdf_ua_forces_tagging_and_disables_header_footer() {
        let options = PdfOptions::default();
        assert!(options.display_header_footer);
        assert!(!options.tagged);
        let effective = effective_pdf_options(&options, true, false);
        assert!(effective.tagged);
        assert!(!effective.display_header_footer);
        let plain = effective_pdf_options(&options, false, false);
        assert!(plain.display_header_footer);
        assert!(!plain.tagged);
    }

    #[test]
    fn marks_untagged_page_content_as_artifacts() {
        let mut document = Document::with_version("1.5");
        let pages_id = document.new_object_id();
        let content_id = document.add_object(Stream::new(dictionary! {}, b"q 1 1 1 rg 0 0 10 10 re f Q".to_vec()));
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
            "Contents" => content_id,
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
            }),
        );
        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        document.trailer.set("Root", catalog_id);

        mark_untagged_content_as_artifacts(&mut document).unwrap();
        let first = document.get_page_content(page_id);
        let text = String::from_utf8_lossy(&first);
        assert!(text.contains("/Artifact BMC"), "{text}");
        assert!(text.trim_end().ends_with("EMC"), "{text}");

        mark_untagged_content_as_artifacts(&mut document).unwrap();
        assert_eq!(document.get_page_content(page_id), first);
    }

    #[test]
    fn link_annotations_receive_real_contents() {
        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        let page_id = *document.get_pages().values().next().unwrap();
        let rect = || vec![Object::Integer(0), Object::Integer(0), Object::Integer(10), Object::Integer(10)];
        let named_id = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => rect(),
            "Dest" => Object::Name(b"section-1".to_vec()),
        });
        let string_id = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => rect(),
            "Dest" => Object::string_literal("section-2"),
        });
        let unicode_id = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => rect(),
            "Dest" => Object::Name(b"section-3".to_vec()),
        });
        let uri_id = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => rect(),
            "A" => Object::Dictionary(dictionary! {
                "S" => "URI",
                "URI" => Object::string_literal("https://example.com/report"),
            }),
        });
        let unmatched_id = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => rect(),
            "Dest" => Object::Name(b"missing".to_vec()),
        });
        let existing_id = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => rect(),
            "Dest" => Object::Name(b"section-1".to_vec()),
            "Contents" => Object::string_literal("Keep"),
        });
        let page = document.get_object_mut(page_id).unwrap().as_dict_mut().unwrap();
        page.set(
            "Annots",
            Object::Array(vec![
                Object::Reference(named_id),
                Object::Reference(string_id),
                Object::Reference(unicode_id),
                Object::Reference(uri_id),
                Object::Reference(unmatched_id),
                Object::Reference(existing_id),
            ]),
        );

        let titles = BTreeMap::from([
            ("section-1".to_string(), "Intro".to_string()),
            ("section-2".to_string(), "Methods".to_string()),
            ("section-3".to_string(), "Introdução".to_string()),
        ]);
        apply_link_contents(&mut document, &titles);

        let contents = |id| {
            document
                .get_dictionary(id)
                .unwrap()
                .get(b"Contents")
                .unwrap()
                .as_str()
                .unwrap()
                .to_vec()
        };
        assert_eq!(contents(named_id), b"Intro");
        assert_eq!(contents(string_id), b"Methods");
        let unicode = contents(unicode_id);
        assert_eq!(&unicode[..2], &[0xFE, 0xFF]);
        let units: Vec<u16> = unicode[2..]
            .chunks(2)
            .map(|chunk| u16::from_be_bytes([chunk[0], chunk[1]]))
            .collect();
        assert_eq!(String::from_utf16(&units).unwrap(), "Introdução");
        assert_eq!(contents(uri_id), b"https://example.com/report");
        assert!(document.get_dictionary(unmatched_id).unwrap().get(b"Contents").is_err());
        assert_eq!(contents(existing_id), b"Keep");
    }

    #[test]
    fn wraps_untagged_operations_as_artifacts() {
        let operations = vec![
            Operation::new("q", Vec::new()),
            Operation::new(
                "BDC",
                vec![Object::Name(b"NonStruct".to_vec()), Object::Dictionary(dictionary! { "MCID" => 0 })],
            ),
            Operation::new("Tj", vec![Object::string_literal("x")]),
            Operation::new("EMC", Vec::new()),
            Operation::new(
                "re",
                vec![Object::Integer(0), Object::Integer(0), Object::Integer(10), Object::Integer(10)],
            ),
            Operation::new("f", Vec::new()),
            Operation::new("Q", Vec::new()),
            Operation::new("EMC", Vec::new()),
        ];
        let wrapped = wrap_untagged_operations(operations);
        let operators: Vec<&str> = wrapped.iter().map(|operation| operation.operator.as_str()).collect();
        assert_eq!(operators, ["BMC", "q", "EMC", "BDC", "Tj", "EMC", "BMC", "re", "f", "Q", "EMC"]);
        assert_eq!(wrapped[0].operands, vec![Object::Name(b"Artifact".to_vec())]);
    }

    #[test]
    fn attachment_validation_rejects_bad_names() {
        assert!(validate_attachments(&[], Some(PdfAConformance::A1b)).is_ok());
        assert!(validate_attachments(&[], Some(PdfAConformance::A2a)).is_ok());
        assert!(validate_attachments(&[], Some(PdfAConformance::A2b)).is_ok());
        assert!(validate_attachments(&[], Some(PdfAConformance::A4)).is_ok());
        assert!(validate_attachments(&[], Some(PdfAConformance::A4f)).is_err());
        let attachment = PdfAttachment::new("a.txt", "text/plain", b"x".to_vec());
        assert!(validate_attachments(std::slice::from_ref(&attachment), Some(PdfAConformance::A4f)).is_ok());
        assert!(validate_attachments(std::slice::from_ref(&attachment), Some(PdfAConformance::A4e)).is_ok());
        assert!(validate_attachments(std::slice::from_ref(&attachment), Some(PdfAConformance::A3a)).is_ok());
        assert!(validate_attachments(std::slice::from_ref(&attachment), Some(PdfAConformance::A3u)).is_ok());
        assert!(validate_attachments(std::slice::from_ref(&attachment), Some(PdfAConformance::A2a)).is_err());
        assert!(validate_attachments(std::slice::from_ref(&attachment), Some(PdfAConformance::A2u)).is_err());
        assert!(validate_attachments(&[attachment], Some(PdfAConformance::A4)).is_err());
        assert!(validate_attachments(&[], None).is_ok());
        let empty = PdfAttachment::new(" ", "text/plain", Vec::new());
        assert!(validate_attachments(&[empty], Some(PdfAConformance::A3b)).is_err());
        let first = PdfAttachment::new("same.txt", "text/plain", Vec::new());
        let second = PdfAttachment::new("same.txt", "text/plain", Vec::new());
        assert!(validate_attachments(&[first, second], Some(PdfAConformance::A3b)).is_err());
        let missing_mime = PdfAttachment::new("a.txt", "", Vec::new());
        assert!(validate_attachments(&[missing_mime], None).is_err());
        let nul = PdfAttachment::new("a\0b.txt", "text/plain", Vec::new());
        assert!(validate_attachments(&[nul], None).is_err());
    }

    #[test]
    fn cid_sets_cover_width_and_used_cids() {
        let widths = Object::Array(vec![
            Object::Integer(3),
            Object::Array(vec![Object::Integer(500), Object::Integer(600)]),
            Object::Integer(10),
            Object::Integer(12),
            Object::Integer(500),
        ]);
        let cids = width_cids(&widths);
        assert!(cids.contains(&3) && cids.contains(&4) && cids.contains(&10) && cids.contains(&12));
        let bytes = cid_set_bytes(&cids);
        assert_eq!(bytes[0] & 0b0001_1000, 0b0001_1000);
        assert_eq!(cid_set_bytes(&HashSet::new()), vec![0]);
        assert_eq!(width_cids(&Object::Null), HashSet::new());
    }

    #[tokio::test]
    async fn pdf_ua1_rejects_pdfa1() {
        for level in [PdfAConformance::A1a, PdfAConformance::A1b] {
            let error = render_html_to_pdf_with_metadata_and_pdf_a(
                "<html></html>",
                &PdfOptions::default(),
                &PdfMetadata::new().with_title("T"),
                true,
                Some(level),
            )
            .await
            .unwrap_err();
            assert!(error.to_string().contains("PDF/A-1"), "{error}");
        }
    }

    #[test]
    fn pdfa_profile_writes_output_intent_and_xmp() {
        let metadata = PdfMetadata::new().with_title("Archive").with_language("en-US");
        for (level, part, version, conformance) in [
            (PdfAConformance::A1a, "1", "1.4", "A"),
            (PdfAConformance::A1b, "1", "1.4", "B"),
            (PdfAConformance::A2a, "2", "1.7", "A"),
            (PdfAConformance::A2b, "2", "1.7", "B"),
            (PdfAConformance::A2u, "2", "1.7", "U"),
            (PdfAConformance::A3a, "3", "1.7", "A"),
            (PdfAConformance::A3b, "3", "1.7", "B"),
            (PdfAConformance::A3u, "3", "1.7", "U"),
        ] {
            assert_eq!(level.part().to_string(), part);
            let output = apply_pdf_metadata(minimal_pdf(), &metadata, false, false, Some(level), &[]).unwrap();
            let document = Document::load_mem(&output).unwrap();
            assert_eq!(document.version, version);
            let catalog = document.catalog().unwrap();
            assert!(!catalog.has(b"MarkInfo"));
            let intents = catalog.get(b"OutputIntents").unwrap().as_array().unwrap();
            assert_eq!(intents.len(), 1);
            let intent = match &intents[0] {
                Object::Reference(id) => document.get_object(*id).unwrap().as_dict().unwrap(),
                object => object.as_dict().unwrap(),
            };
            assert_eq!(intent.get(b"S").unwrap().as_name().unwrap(), b"GTS_PDFA1");
            let profile_id = intent.get(b"DestOutputProfile").unwrap().as_reference().unwrap();
            let profile = document.get_object(profile_id).unwrap().as_stream().unwrap();
            assert_eq!(profile.dict.get(b"N").unwrap().as_i64().unwrap(), 3);
            assert_eq!(profile.content.len(), SRGB_ICC.len());
            let xmp = xmp_stream(&document);
            assert!(xmp.contains(&format!("<pdfaid:part>{part}</pdfaid:part>")));
            assert!(xmp.contains(&format!("<pdfaid:conformance>{conformance}</pdfaid:conformance>")));
            assert!(!xmp.contains("pdfuaid:part"));
        }

        let output = apply_pdf_metadata(minimal_pdf(), &metadata, true, true, Some(PdfAConformance::A2b), &[]).unwrap();
        let document = Document::load_mem(&output).unwrap();
        let xmp = xmp_stream(&document);
        assert!(xmp.contains("<pdfaid:part>2</pdfaid:part>"));
        assert!(xmp.contains("<pdfuaid:part>1</pdfuaid:part>"));
        assert!(xmp.contains("<pdfaExtension:schemas>"));
        assert!(xmp.contains("<pdfaSchema:prefix>pdfuaid</pdfaSchema:prefix>"));
    }

    #[test]
    fn pdfa4f_writes_pdf2_metadata_and_requires_attachments() {
        assert!(validate_attachments(&[], Some(PdfAConformance::A4f)).is_err());
        let metadata = PdfMetadata::new().with_title("Archive").with_language("en-US");
        let attachment = PdfAttachment::new("a.txt", "text/plain", b"x".to_vec());
        let output = apply_pdf_metadata(minimal_pdf(), &metadata, false, false, Some(PdfAConformance::A4f), &[attachment]).unwrap();
        let document = Document::load_mem(&output).unwrap();
        assert_eq!(document.version, "2.0");
        assert!(!document.trailer.has(b"Info"));
        let catalog = document.catalog().unwrap();
        assert!(catalog.get(b"Names").unwrap().as_dict().unwrap().has(b"EmbeddedFiles"));
        let xmp = xmp_stream(&document);
        assert!(xmp.contains("<pdfaid:part>4</pdfaid:part>"));
        assert!(xmp.contains("<pdfaid:conformance>F</pdfaid:conformance>"));
        assert!(xmp.contains("<pdfaid:rev>2020</pdfaid:rev>"));
    }

    #[test]
    fn factur_x_embeds_the_invoice_and_declares_it_in_xmp() {
        let profile = PdfProfile::new().with_factur_x(FacturX::new("<rsm:CrossIndustryInvoice/>"));
        assert_eq!(profile.pdf_a, Some(PdfAConformance::A3b));
        assert!(profile.metadata.as_ref().unwrap().factur_x.is_some());

        let invoice = FacturX::new("<rsm:CrossIndustryInvoice></rsm:CrossIndustryInvoice>").with_level(FacturXLevel::Minimum);
        let metadata = PdfMetadata::new().with_title("Invoice").with_factur_x(invoice);
        let output = apply_pdf_metadata(minimal_pdf(), &metadata, false, false, Some(PdfAConformance::A3b), &[]).unwrap();
        let document = Document::load_mem(&output).unwrap();
        let catalog = document.catalog().unwrap();
        assert!(catalog.get(b"Names").unwrap().as_dict().unwrap().has(b"EmbeddedFiles"));
        let associated = catalog.get(b"AF").unwrap().as_array().unwrap();
        assert_eq!(associated.len(), 1);
        let filespec = match &associated[0] {
            Object::Reference(id) => document.get_object(*id).unwrap().as_dict().unwrap(),
            object => object.as_dict().unwrap(),
        };
        assert_eq!(filespec.get(b"F").unwrap().as_str().unwrap(), b"factur-x.xml");
        assert_eq!(filespec.get(b"AFRelationship").unwrap().as_name().unwrap(), b"Data");
        let xmp = xmp_stream(&document);
        assert!(xmp.contains("<fx:DocumentType>INVOICE</fx:DocumentType>"));
        assert!(xmp.contains("<fx:ConformanceLevel>MINIMUM</fx:ConformanceLevel>"));
        assert!(xmp.contains("<pdfaSchema:prefix>fx</pdfaSchema:prefix>"));

        let error = apply_pdf_metadata(minimal_pdf(), &metadata, false, false, Some(PdfAConformance::A2b), &[]).unwrap_err();
        assert!(error.to_string().contains("PDF/A-3b"), "{error}");
    }

    #[test]
    fn pdf_ua2_xmp_markers() {
        let metadata = PdfMetadata::new().with_title("T").with_language("en-US");
        let xmp = xmp_metadata(&metadata, false, true, None);
        assert!(xmp.contains("<pdfuaid:part>2</pdfuaid:part>"));
        assert!(xmp.contains("<pdfuaid:rev>2024</pdfuaid:rev>"));
        assert!(!xmp.contains("<pdfuaid:part>1</pdfuaid:part>"));
        let xmp = xmp_metadata(&metadata, true, false, None);
        assert!(xmp.contains("<pdfuaid:part>1</pdfuaid:part>"));
        assert!(!xmp.contains("pdfuaid:rev"));
        let xmp = xmp_metadata(&metadata, true, true, Some(PdfAConformance::A4));
        assert!(xmp.contains("<pdfuaid:part>2</pdfuaid:part>"));
        assert!(xmp.contains("<pdfaid:part>4</pdfaid:part>"));
        assert!(xmp.contains("<pdfaExtension:schemas>"));
    }

    #[test]
    fn prepares_a_minimal_structure_tree_for_pdf_ua2() {
        let mut document = Document::with_version("1.7");
        let pages_id = document.new_object_id();
        let content = Content {
            operations: vec![
                Operation::new(
                    "BDC",
                    vec![Object::Name(b"P".to_vec()), Object::Dictionary(dictionary! { "MCID" => 0 })],
                ),
                Operation::new("Tj", vec![Object::string_literal("hello")]),
                Operation::new("EMC", Vec::new()),
            ],
        }
        .encode()
        .unwrap();
        let content_id = document.add_object(Stream::new(dictionary! {}, content));
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
            "Contents" => Object::Reference(content_id),
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![Object::Reference(page_id)],
                "Count" => 1,
            }),
        );
        let paragraph_id = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "P",
            "Pg" => Object::Reference(page_id),
            "K" => 0,
        });
        let wrapper_id = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "NonStruct",
            "K" => vec![Object::Reference(paragraph_id)],
        });
        let list_item = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "LI",
            "K" => 2,
        });
        let figure = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Figure",
            "K" => 3,
        });
        let document_id = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Document",
            "K" => vec![Object::Reference(wrapper_id), Object::Integer(1), Object::Reference(list_item), Object::Reference(figure)],
        });
        let struct_root_id = document.add_object(dictionary! {
            "Type" => "StructTreeRoot",
            "K" => Object::Reference(document_id),
        });
        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
            "StructTreeRoot" => Object::Reference(struct_root_id),
        });
        document.trailer.set("Root", catalog_id);

        prepare_pdf_ua2(&mut document).unwrap();

        assert_eq!(document.version, "2.0");
        let root = document.get_dictionary(struct_root_id).unwrap();
        assert!(root.has(b"Namespaces"));
        let document_element = document.get_dictionary(document_id).unwrap();
        assert!(document_element.has(b"NS"));
        let children = structure_k(&document, document_id);
        assert_eq!(children.len(), 4, "{children:?}");
        let wrapper = children[1].as_reference().unwrap();
        assert_eq!(structure_kind(&document, wrapper).as_deref(), Some(b"P".as_slice()));
        let list_item_children = structure_k(&document, list_item);
        let body = list_item_children[0].as_reference().unwrap();
        assert_eq!(structure_kind(&document, body).as_deref(), Some(b"LBody".as_slice()));
        let figure = document.get_dictionary(figure).unwrap();
        assert_eq!(figure.get(b"Alt").unwrap().as_str().unwrap(), b"Figure");
        let mut remaining = Vec::new();
        collect_structure_kinds(&document, document_id, &mut remaining, 0);
        assert!(!remaining.contains(&b"NonStruct".to_vec()), "{remaining:?}");
    }

    fn collect_structure_kinds(document: &Document, id: ObjectId, kinds: &mut Vec<Vec<u8>>, depth: usize) {
        if depth > 64 {
            return;
        }
        if let Some(kind) = structure_kind(document, id) {
            kinds.push(kind);
        }
        for child in structure_k(document, id) {
            if let Ok(child) = child.as_reference() {
                collect_structure_kinds(document, child, kinds, depth + 1);
            }
        }
    }

    #[test]
    fn repairs_table_content_and_pads_rows_for_pdf_ua2() {
        let mut document = Document::with_version("1.7");
        let pages_id = document.new_object_id();
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![Object::Reference(page_id)],
                "Count" => 1,
            }),
        );
        let first_cell = document.add_object(dictionary! { "Type" => "StructElem", "S" => "TD", "K" => 0 });
        let second_cell = document.add_object(dictionary! { "Type" => "StructElem", "S" => "TD", "K" => 1 });
        let row = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "TR",
            "K" => vec![Object::Reference(first_cell), Object::Reference(second_cell)],
        });
        let sparse_row = document.add_object(dictionary! { "Type" => "StructElem", "S" => "TR", "K" => 2 });
        let table = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Table",
            "K" => vec![Object::Reference(row), Object::Reference(sparse_row), Object::Integer(3)],
        });
        let document_id = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Document",
            "K" => Object::Reference(table),
        });
        let struct_root_id = document.add_object(dictionary! {
            "Type" => "StructTreeRoot",
            "K" => Object::Reference(document_id),
        });
        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
            "StructTreeRoot" => Object::Reference(struct_root_id),
        });
        document.trailer.set("Root", catalog_id);

        prepare_pdf_ua2(&mut document).unwrap();

        let mut rows = Vec::new();
        collect_table_rows(&document, table, &mut rows, 0);
        assert_eq!(rows.len(), 3, "{rows:?}");
        let widths: Vec<usize> = rows.iter().map(|row| table_cells(&document, *row).len()).collect();
        assert_eq!(widths, vec![2, 2, 2], "{widths:?}");
    }

    #[test]
    fn ua2_helper_edges() {
        assert_eq!(object_number(&Object::Integer(3)), Some(3.0));
        assert_eq!(object_number(&Object::Real(1.5)), Some(1.5));
        assert_eq!(object_number(&Object::Null), None);
        assert_eq!(
            destination_y(&[Object::Integer(1), Object::Name(b"FitH".to_vec()), Object::Integer(10)]),
            Some(10.0)
        );
        assert_eq!(
            destination_y(&[
                Object::Integer(1),
                Object::Name(b"XYZ".to_vec()),
                Object::Null,
                Object::Integer(20),
                Object::Null
            ]),
            Some(20.0)
        );
        assert_eq!(destination_y(&[Object::Integer(1)]), None);

        assert!(is_content_item(&Object::Integer(1)));
        assert!(is_content_item(&Object::Dictionary(dictionary! { "Type" => "MCR" })));
        assert!(is_content_item(&Object::Dictionary(dictionary! { "MCID" => 1 })));
        assert!(!is_content_item(&Object::Null));

        let node = dictionary! { "Names" => vec![Object::string_literal("a"), Object::Integer(1)] };
        assert_eq!(lookup_name_tree(&Document::new(), &node, b"a", 0), Some(Object::Integer(1)));
        assert_eq!(lookup_name_tree(&Document::new(), &node, b"b", 0), None);
        assert_eq!(lookup_name_tree(&Document::new(), &node, b"a", MAX_STRUCTURE_DEPTH + 1), None);

        let mut empty = Document::with_version("1.7");
        assert!(prepare_pdf_ua2(&mut empty).is_err());
        let struct_root = empty.add_object(dictionary! { "Type" => "StructTreeRoot" });
        let catalog = empty.add_object(dictionary! {
            "Type" => "Catalog",
            "StructTreeRoot" => Object::Reference(struct_root),
        });
        empty.trailer.set("Root", catalog);
        assert!(prepare_pdf_ua2(&mut empty).is_err());
    }

    #[test]
    fn ua2_converts_named_tree_outline_and_action_destinations() {
        let mut document = Document::with_version("1.4");
        let pages_id = document.new_object_id();
        let content = Content {
            operations: vec![
                Operation::new("BT", Vec::new()),
                Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), Object::Integer(12)]),
                Operation::new("Tm", vec![1.into(), 0.into(), 0.into(), 1.into(), 0.into(), Object::Integer(40)]),
                Operation::new(
                    "BDC",
                    vec![Object::Name(b"P".to_vec()), Object::Dictionary(dictionary! { "MCID" => 0 })],
                ),
                Operation::new("Tj", vec![Object::string_literal("hello")]),
                Operation::new("EMC", Vec::new()),
                Operation::new("ET", Vec::new()),
            ],
        }
        .encode()
        .unwrap();
        let content_id = document.add_object(Stream::new(dictionary! {}, content));
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
            "Contents" => Object::Reference(content_id),
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![Object::Reference(page_id)],
                "Count" => 1,
            }),
        );
        let paragraph = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "P",
            "Pg" => Object::Reference(page_id),
            "K" => Object::Dictionary(dictionary! {
                "Type" => "MCR",
                "MCID" => 0,
                "Pg" => Object::Reference(page_id),
            }),
        });
        let document_element = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Document",
            "K" => Object::Reference(paragraph),
        });
        let struct_root = document.add_object(dictionary! {
            "Type" => "StructTreeRoot",
            "K" => Object::Reference(document_element),
        });
        let second_outline = document.add_object(dictionary! {
            "Title" => Object::string_literal("Second"),
            "A" => Object::Dictionary(dictionary! {
                "S" => "GoTo",
                "D" => Object::Array(vec![
                    Object::Reference(page_id),
                    Object::Name(b"FitH".to_vec()),
                    Object::Integer(30),
                ]),
            }),
        });
        let first_outline = document.add_object(dictionary! {
            "Title" => Object::string_literal("First"),
            "SE" => Object::Reference(document_element),
            "Dest" => Object::Array(vec![
                Object::Reference(page_id),
                Object::Name(b"XYZ".to_vec()),
                Object::Integer(0),
                Object::Integer(45),
                Object::Integer(0),
            ]),
            "Next" => Object::Reference(second_outline),
        });
        let outlines = document.add_object(dictionary! {
            "Type" => "Outlines",
            "First" => Object::Reference(first_outline),
        });
        let named = document.add_object(dictionary! {
            "Names" => vec![
                Object::string_literal("target"),
                Object::Array(vec![Object::Reference(page_id), Object::Name(b"Fit".to_vec())]),
            ],
        });
        let catalog = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
            "StructTreeRoot" => Object::Reference(struct_root),
            "Outlines" => Object::Reference(outlines),
            "Names" => Object::Dictionary(dictionary! {
                "Dests" => Object::Dictionary(dictionary! { "Kids" => vec![Object::Reference(named)] }),
            }),
        });
        document.trailer.set("Root", catalog);

        apply_structure_destinations(&mut document).unwrap();

        let first = document.get_dictionary(first_outline).unwrap();
        assert_eq!(
            first.get(b"Dest").unwrap().as_array().unwrap()[0].as_reference().ok(),
            Some(document_element)
        );
        let second = document.get_dictionary(second_outline).unwrap();
        let action = second.get(b"A").unwrap().as_dict().unwrap();
        assert_eq!(
            action.get(b"D").unwrap().as_array().unwrap()[0].as_reference().ok(),
            Some(paragraph)
        );
        let named_dest = named_destination(&document, b"target").unwrap();
        assert!(structure_destination(
            &document,
            &named_dest,
            &DestinationMap {
                page_first: HashMap::from([(page_id, paragraph)]),
                mcid_elements: HashMap::new(),
                mcid_positions: HashMap::new(),
                fallback: document_element,
            }
        )
        .is_some());
    }

    #[test]
    fn ua2_repairs_lists_tables_and_caption_order() {
        let mut document = Document::with_version("1.7");
        let pages_id = document.new_object_id();
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![Object::Reference(page_id)],
                "Count" => 1,
            }),
        );

        let mut colspan_attributes = lopdf::Dictionary::new();
        colspan_attributes.set("O", Object::Name(b"Table".to_vec()));
        colspan_attributes.set("ColSpan", Object::Integer(2));
        let wide_cell = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "TD",
            "A" => Object::Dictionary(colspan_attributes.clone()),
            "K" => Object::Array(Vec::new()),
        });
        let referenced_attributes = document.add_object(Object::Dictionary(colspan_attributes));
        let referenced_cell = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "TD",
            "A" => Object::Reference(referenced_attributes),
            "K" => Object::Array(Vec::new()),
        });
        let layout_attributes = document.add_object(dictionary! { "O" => "Layout", "ColSpan" => 3 });
        let layout_cell = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "TD",
            "A" => Object::Reference(layout_attributes),
            "K" => Object::Array(Vec::new()),
        });
        assert_eq!(table_cell_colspan(&document, wide_cell), 2);
        assert_eq!(table_cell_colspan(&document, referenced_cell), 2);
        assert_eq!(table_cell_colspan(&document, layout_cell), 1);

        let header_row = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "TR",
            "K" => vec![Object::Reference(wide_cell)],
        });
        let caption = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Caption",
            "K" => Object::Array(Vec::new()),
        });
        let mut rowspan_attributes = lopdf::Dictionary::new();
        rowspan_attributes.set("O", Object::Name(b"Table".to_vec()));
        rowspan_attributes.set("RowSpan", Object::Integer(2));
        let tall_cell = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "TD",
            "A" => Object::Array(vec![Object::Dictionary(rowspan_attributes)]),
            "K" => Object::Array(Vec::new()),
        });
        let second_cell = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "TD",
            "K" => Object::Array(Vec::new()),
        });
        let tall_row = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "TR",
            "K" => vec![Object::Reference(tall_cell), Object::Reference(second_cell)],
        });
        let after_rowspan_cell = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "TD",
            "K" => Object::Array(Vec::new()),
        });
        let after_rowspan_row = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "TR",
            "K" => Object::Reference(after_rowspan_cell),
        });
        let short_cell = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "TD",
            "K" => Object::Array(Vec::new()),
        });
        let short_row = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "TR",
            "K" => Object::Reference(short_cell),
        });
        let table = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Table",
            "K" => vec![
                Object::Reference(header_row),
                Object::Reference(caption),
                Object::Reference(tall_row),
                Object::Reference(after_rowspan_row),
                Object::Reference(short_row),
            ],
        });
        assert_eq!(table_cell_rowspan(&document, tall_cell), 2);
        let rows = vec![header_row, tall_row, after_rowspan_row, short_row];
        let (widths, widest) = table_grid_widths(&document, &rows);
        assert_eq!(widths, vec![2, 2, 2, 1]);
        assert_eq!(widest, 2);

        let label = document.add_object(dictionary! { "Type" => "StructElem", "S" => "Lbl" });
        let paragraph = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "P",
            "K" => 0,
        });
        let nested_list = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "L",
            "K" => Object::Array(Vec::new()),
        });
        let list_item = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "LI",
            "K" => vec![
                Object::Reference(label),
                Object::Reference(paragraph),
                Object::Reference(nested_list),
            ],
        });
        let content_item = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "LI",
            "K" => 1,
        });
        let list = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "L",
            "K" => vec![Object::Reference(list_item), Object::Reference(content_item)],
        });
        let table_head = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "THead",
            "K" => 2,
        });
        let document_element = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Document",
            "K" => vec![
                Object::Reference(table),
                Object::Reference(list),
                Object::Reference(table_head),
            ],
        });
        let struct_root = document.add_object(dictionary! {
            "Type" => "StructTreeRoot",
            "K" => Object::Reference(document_element),
        });
        let catalog = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
            "StructTreeRoot" => Object::Reference(struct_root),
        });
        document.trailer.set("Root", catalog);

        prepare_pdf_ua2(&mut document).unwrap();

        let table_children = structure_k(&document, table);
        let first = table_children[0].as_reference().unwrap();
        assert_eq!(structure_kind(&document, first).as_deref(), Some(b"Caption".as_slice()));
        assert_eq!(table_cells(&document, after_rowspan_row).len(), 1);
        let padded_cells = table_cells(&document, short_row);
        assert_eq!(padded_cells.len(), 2, "{padded_cells:?}");
        let (widths, widest) = table_grid_widths(&document, &rows);
        assert_eq!(widths, vec![2, 2, 2, 2]);
        assert_eq!(widest, 2);

        let list_item_children = structure_k(&document, list_item);
        assert_eq!(list_item_children.len(), 2, "{list_item_children:?}");
        let first_kind = structure_kind(&document, list_item_children[0].as_reference().unwrap());
        assert_eq!(first_kind.as_deref(), Some(b"Lbl".as_slice()));
        let body = list_item_children[1].as_reference().unwrap();
        assert_eq!(structure_kind(&document, body).as_deref(), Some(b"LBody".as_slice()));
        let body_children = structure_k(&document, body);
        let body_kinds: Vec<Vec<u8>> = body_children
            .iter()
            .map(|item| structure_kind(&document, item.as_reference().unwrap()).unwrap())
            .collect();
        assert_eq!(body_kinds, vec![b"P".to_vec(), b"L".to_vec()]);
        assert_eq!(
            document.get_dictionary(paragraph).unwrap().get(b"P").unwrap().as_reference().ok(),
            Some(body)
        );

        let content_item_children = structure_k(&document, content_item);
        assert_eq!(content_item_children.len(), 1);
        let content_body = content_item_children[0].as_reference().unwrap();
        assert_eq!(structure_kind(&document, content_body).as_deref(), Some(b"LBody".as_slice()));
        assert_eq!(structure_k(&document, content_body), vec![Object::Integer(1)]);

        let head_children = structure_k(&document, table_head);
        assert_eq!(head_children.len(), 1);
        let head_row = head_children[0].as_reference().unwrap();
        assert_eq!(structure_kind(&document, head_row).as_deref(), Some(b"TR".as_slice()));
        let head_row_children = structure_k(&document, head_row);
        assert_eq!(head_row_children.len(), 1);
        let head_cell = head_row_children[0].as_reference().unwrap();
        assert_eq!(structure_kind(&document, head_cell).as_deref(), Some(b"TD".as_slice()));
    }

    #[test]
    fn page_text_positions_apply_graphics_and_text_matrices() {
        let mut document = Document::with_version("1.7");
        let pages_id = document.new_object_id();
        let operations = vec![
            Operation::new("q", Vec::new()),
            Operation::new("cm", vec![Object::Integer(1)]),
            Operation::new("cm", vec![0.5.into(), 0.into(), 0.into(), 0.5.into(), 10.into(), 20.into()]),
            Operation::new("BDC", vec![Object::Name(b"P".to_vec()), dictionary! { "MCID" => 0 }.into()]),
            Operation::new("BT", Vec::new()),
            Operation::new("Tm", vec![1.into(), 0.into(), 0.into(), 1.into(), 0.into(), Object::Integer(100)]),
            Operation::new("Tj", vec![Object::string_literal("a")]),
            Operation::new("Td", vec![Object::Integer(0), Object::Integer(-10)]),
            Operation::new("Tj", vec![Object::string_literal("b")]),
            Operation::new("TD", vec![Object::Integer(0), Object::Integer(-10)]),
            Operation::new("Tj", vec![Object::string_literal("c")]),
            Operation::new("T*", Vec::new()),
            Operation::new("Tj", vec![Object::string_literal("d")]),
            Operation::new("TL", vec![Object::Integer(4)]),
            Operation::new("'", vec![Object::string_literal("e")]),
            Operation::new("\"", vec![Object::Integer(0), Object::Integer(0), Object::string_literal("f")]),
            Operation::new("ET", Vec::new()),
            Operation::new("EMC", Vec::new()),
            Operation::new("BDC", vec![Object::Name(b"P".to_vec()), dictionary! { "MCID" => 1 }.into()]),
            Operation::new("BT", Vec::new()),
            Operation::new("Tm", vec![1.into(), 0.into(), 0.into(), 1.into(), 0.into(), Object::Integer(50)]),
            Operation::new("Tj", vec![Object::string_literal("x")]),
            Operation::new("ET", Vec::new()),
            Operation::new("EMC", Vec::new()),
            Operation::new("Q", Vec::new()),
            Operation::new("BDC", vec![Object::Name(b"P".to_vec()), dictionary! { "MCID" => 2 }.into()]),
            Operation::new("BT", Vec::new()),
            Operation::new("Tm", vec![1.into(), 0.into(), 0.into(), 1.into(), 0.into(), Object::Integer(30)]),
            Operation::new("Tj", vec![Object::string_literal("y")]),
            Operation::new("ET", Vec::new()),
            Operation::new("EMC", Vec::new()),
        ];
        let content = Content { operations }.encode().unwrap();
        let content_id = document.add_object(Stream::new(dictionary! {}, content));
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 200.into()],
            "Contents" => Object::Reference(content_id),
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![Object::Reference(page_id)],
                "Count" => 1,
            }),
        );

        let mut positions = page_text_positions(&document, page_id);
        positions.sort_by_key(|(mcid, _)| *mcid);
        let expected = [(0, 51.0), (1, 45.0), (2, 30.0)];
        assert_eq!(positions.len(), expected.len(), "{positions:?}");
        for ((mcid, y), (expected_mcid, expected_y)) in positions.into_iter().zip(expected) {
            assert_eq!(mcid, expected_mcid);
            assert!((y - expected_y).abs() < 1e-6, "{y} != {expected_y}");
        }
    }

    #[test]
    fn pdfa_helpers_cover_cid_sets_and_validation_edges() {
        use std::collections::HashSet;

        assert_eq!(cid_set_bytes(&HashSet::new()), vec![0]);
        let cids: HashSet<u16> = HashSet::from([0, 9, 17]);
        let bytes = cid_set_bytes(&cids);
        assert_eq!(bytes.len(), 3);
        assert_eq!(bytes[0], 1 << 7);
        assert_eq!(bytes[1], 1 << 6);
        assert_eq!(bytes[2], 1 << 6);

        let widths = Object::Array(vec![
            Object::Integer(1),
            Object::Array(vec![Object::Integer(500), Object::Integer(500)]),
            Object::Integer(5),
            Object::Integer(6),
            Object::Name(b"bad".to_vec()),
            Object::Integer(10),
        ]);
        let cids = width_cids(&widths);
        assert!(cids.contains(&1) && cids.contains(&2) && cids.contains(&5) && cids.contains(&6));
        assert!(width_cids(&Object::Integer(1)).is_empty());

        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        document.add_object(dictionary! {
            "BM" => Object::Array(vec![Object::Name(b"Normal".to_vec()), Object::Name(b"Compatible".to_vec())])
        });
        assert!(validate_pdf_a1_features(&document).is_ok());
        let mut bad = Document::load_mem(&minimal_pdf()).unwrap();
        bad.add_object(dictionary! { "BM" => Object::Array(vec![Object::Name(b"Screen".to_vec())]) });
        assert!(validate_pdf_a1_features(&bad).is_err());
        let mut named_ca = Document::load_mem(&minimal_pdf()).unwrap();
        named_ca.add_object(dictionary! { "CA" => Object::Name(b"One".to_vec()) });
        assert!(validate_pdf_a1_features(&named_ca).is_ok());
        let mut jpx = Document::load_mem(&minimal_pdf()).unwrap();
        jpx.add_object(Stream::new(dictionary! { "Filter" => "JPXDecode" }, Vec::new()));
        assert!(validate_pdf_a1_features(&jpx).is_err());

        let mut document = Document::with_version("1.4");
        let pages_id = document.new_object_id();
        let content = Content {
            operations: vec![
                Operation::new("BT", Vec::new()),
                Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), Object::Integer(12)]),
                Operation::new("Tj", vec![Object::String(vec![0, 1], lopdf::StringFormat::Literal)]),
                Operation::new(
                    "TJ",
                    vec![Object::Array(vec![Object::String(vec![0, 5], lopdf::StringFormat::Literal)])],
                ),
                Operation::new("ET", Vec::new()),
            ],
        }
        .encode()
        .unwrap();
        let content_id = document.add_object(Stream::new(dictionary! {}, content));
        let descriptor = document.add_object(dictionary! { "Type" => "FontDescriptor" });
        let descendant = document.add_object(dictionary! {
            "Type" => "Font",
            "FontDescriptor" => Object::Reference(descriptor),
            "W" => Object::Array(vec![Object::Integer(9), Object::Integer(10)]),
        });
        let font_id = document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type0",
            "DescendantFonts" => vec![Object::Reference(descendant)],
        });
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
            "Resources" => Object::Dictionary(dictionary! {
                "Font" => Object::Dictionary(dictionary! { "F1" => Object::Reference(font_id) })
            }),
            "Contents" => Object::Reference(content_id),
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![Object::Reference(page_id)],
                "Count" => 1,
            }),
        );
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        document.trailer.set("Root", catalog);
        add_cid_sets(&mut document).unwrap();
        assert!(document.get_dictionary(descriptor).unwrap().has(b"CIDSet"));
        let mut empty = Document::with_version("1.4");
        assert!(add_cid_sets(&mut empty).is_ok());
    }

    #[test]
    fn rejects_transparency_and_jpx_for_pdfa1() {
        let document = Document::load_mem(&minimal_pdf()).unwrap();
        assert!(validate_pdf_a1_features(&document).is_ok());

        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        document.add_object(dictionary! { "Type" => "ExtGState", "ca" => Object::Real(0.5) });
        let error = validate_pdf_a1_features(&document).unwrap_err();
        assert!(error.to_string().contains("transparency"), "{error}");

        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        document.add_object(dictionary! { "Type" => "ExtGState", "CA" => Object::Integer(1) });
        assert!(validate_pdf_a1_features(&document).is_ok());

        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        document.add_object(dictionary! { "Type" => "ExtGState", "BM" => Object::Name(b"Multiply".to_vec()) });
        assert!(validate_pdf_a1_features(&document).is_err());

        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        document.add_object(dictionary! { "SMask" => Object::Name(b"None".to_vec()) });
        assert!(validate_pdf_a1_features(&document).is_ok());
        document.add_object(dictionary! { "SMask" => Object::Integer(1) });
        assert!(validate_pdf_a1_features(&document).is_err());

        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        document.add_object(dictionary! {
            "Group" => Object::Dictionary(dictionary! { "S" => "Transparency", "CS" => "DeviceRGB" })
        });
        assert!(validate_pdf_a1_features(&document).is_err());

        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        document.add_object(Stream::new(
            dictionary! { "Filter" => Object::Array(vec![Object::Name(b"JPXDecode".to_vec())]) },
            Vec::new(),
        ));
        let error = validate_pdf_a1_features(&document).unwrap_err();
        assert!(error.to_string().contains("JPEG 2000"), "{error}");

        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        document.add_object(dictionary! { "Type" => "ExtGState", "ca" => Object::Real(0.5) });
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        let error = apply_pdf_metadata(bytes, &PdfMetadata::default(), false, false, Some(PdfAConformance::A1b), &[]).unwrap_err();
        assert!(error.to_string().contains("transparency"), "{error}");
    }

    #[test]
    fn pdfa4_base_and_e_write_pdf2_metadata() {
        let metadata = PdfMetadata::new().with_title("Archive").with_language("en-US");
        let output = apply_pdf_metadata(minimal_pdf(), &metadata, false, false, Some(PdfAConformance::A4), &[]).unwrap();
        let document = Document::load_mem(&output).unwrap();
        assert_eq!(document.version, "2.0");
        assert!(!document.trailer.has(b"Info"));
        let xmp = xmp_stream(&document);
        assert!(xmp.contains("<pdfaid:part>4</pdfaid:part>"));
        assert!(!xmp.contains("pdfaid:conformance"));
        assert!(xmp.contains("<pdfaid:rev>2020</pdfaid:rev>"));

        let attachment = PdfAttachment::new("a.txt", "text/plain", b"x".to_vec());
        let output = apply_pdf_metadata(minimal_pdf(), &metadata, false, false, Some(PdfAConformance::A4e), &[attachment]).unwrap();
        let document = Document::load_mem(&output).unwrap();
        assert_eq!(document.version, "2.0");
        let xmp = xmp_stream(&document);
        assert!(xmp.contains("<pdfaid:part>4</pdfaid:part>"));
        assert!(xmp.contains("<pdfaid:conformance>E</pdfaid:conformance>"));
    }

    #[tokio::test]
    async fn pdfa4f_rejects_pdf_ua() {
        let attachment = PdfAttachment::new("a.txt", "text/plain", b"x".to_vec());
        let error = render_html_to_pdf_with_metadata_and_attachments(
            "<html></html>",
            &PdfOptions::default(),
            &PdfMetadata::new().with_title("T"),
            true,
            Some(PdfAConformance::A4f),
            &[attachment],
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("PDF/UA-1"), "{error}");
    }

    #[test]
    fn rejects_pdf_ua_with_encryption() {
        let encryption = PdfEncryption::new("user", "owner");
        let error = apply_pdf_metadata_with_toc(
            minimal_pdf(),
            &PdfMetadata::default(),
            true,
            false,
            None,
            &[],
            &BTreeMap::new(),
            Some(&encryption),
        )
        .unwrap_err();
        assert!(error.to_string().contains("PDF/UA"), "{error}");
    }

    #[test]
    fn high_quality_print_permission_can_be_revoked() {
        let bits = to_lopdf_permissions(PdfPermissions::all().with_high_quality_print(false));
        assert!(!bits.contains(LopdfPermissions::PRINTABLE_IN_HIGH_QUALITY));
        let bits = to_lopdf_permissions(PdfPermissions::all().with_print(false));
        assert!(!bits.contains(LopdfPermissions::PRINTABLE));
    }

    #[test]
    fn encryption_builders_and_validation() {
        let permissions = PdfPermissions::none()
            .with_print(true)
            .with_high_quality_print(true)
            .with_copy(false)
            .with_modify(false)
            .with_annotate(false)
            .with_fill_forms(false)
            .with_assemble(false);
        assert!(permissions.print);
        assert!(permissions.print_high_quality);
        assert!(!permissions.copy);
        assert!(!permissions.modify);

        let encryption = PdfEncryption::new("user-secret", "owner-secret").with_permissions(permissions);
        let debug = format!("{encryption:?}");
        assert!(!debug.contains("user-secret"), "{debug}");
        assert!(!debug.contains("owner-secret"), "{debug}");
        assert!(debug.contains("***"));

        let profile = PdfProfile::new().with_encryption(encryption.clone());
        assert_eq!(profile.encryption.as_ref(), Some(&encryption));
        assert!(profile.without_encryption().encryption.is_none());

        assert!(validate_encryption(&PdfEncryption::new("", ""), None).is_err());
        assert!(validate_encryption(&PdfEncryption::new("user", ""), None).is_ok());
        assert!(validate_encryption(&PdfEncryption::new("", "owner"), None).is_ok());
        assert!(validate_encryption(&PdfEncryption::new("x".repeat(128), "owner"), None).is_err());
        assert!(validate_encryption(&PdfEncryption::new("user\0name", "owner"), None).is_err());
        assert!(validate_encryption(&PdfEncryption::new("user", "owner"), Some(PdfAConformance::A3b)).is_err());
    }

    #[test]
    fn applies_aes256_encryption_and_permissions() {
        let permissions = PdfPermissions::all().with_copy(false).with_modify(false);
        let encryption = PdfEncryption::new("user", "owner").with_permissions(permissions);
        let output = apply_pdf_metadata_with_toc(
            minimal_pdf(),
            &PdfMetadata::new().with_title("Secret"),
            false,
            false,
            None,
            &[],
            &BTreeMap::new(),
            Some(&encryption),
        )
        .unwrap();
        let document = Document::load_mem(&output).unwrap();
        assert!(document.is_encrypted());
        let state = EncryptionState::decode(&document, "user").unwrap();
        assert_eq!(state.version(), 5);
        assert_eq!(state.revision(), 6);
        assert!(!state.permissions().contains(LopdfPermissions::COPYABLE));
        assert!(!state.permissions().contains(LopdfPermissions::MODIFIABLE));
        assert!(state.permissions().contains(LopdfPermissions::PRINTABLE));
        assert!(state.permissions().contains(LopdfPermissions::COPYABLE_FOR_ACCESSIBILITY));
        let decrypted = Document::load_mem_with_options(&output, lopdf::LoadOptions::with_password("user")).unwrap();
        assert!(decrypted.catalog().is_ok());
        let owner = Document::load_mem_with_options(&output, lopdf::LoadOptions::with_password("owner")).unwrap();
        assert!(owner.catalog().is_ok());
        assert!(Document::load_mem_with_options(&output, lopdf::LoadOptions::with_password("wrong")).is_err());

        let output = apply_pdf_metadata_with_toc(
            minimal_pdf(),
            &PdfMetadata::new().with_title("Secret"),
            false,
            false,
            None,
            &[],
            &BTreeMap::new(),
            Some(&PdfEncryption::new("user", "owner")),
        )
        .unwrap();
        assert!(Document::load_mem_with_options(&output, lopdf::LoadOptions::with_password("owner")).is_ok());
    }

    #[test]
    fn inspects_security_metadata_and_signs_encrypted_pdfs() {
        let plain = inspect_pdf_security(&minimal_pdf(), None).unwrap();
        assert!(!plain.encrypted);
        assert_eq!(plain.permissions, PdfPermissions::all());
        assert_eq!(plain.permission_names(), "all");
        assert!(inspect_pdf_security(&minimal_pdf(), Some("ignored")).unwrap().permissions == PdfPermissions::all());

        let permissions = PdfPermissions::none().with_print(true).with_copy(false);
        let encryption = PdfEncryption::new("user", "owner").with_permissions(permissions);
        let output = apply_pdf_metadata_with_toc(
            minimal_pdf(),
            &PdfMetadata::new().with_title("Secret"),
            false,
            false,
            None,
            &[],
            &BTreeMap::new(),
            Some(&encryption),
        )
        .unwrap();

        let error = inspect_pdf_security(&output, None).unwrap_err();
        assert!(error.to_string().contains("require a password"), "{error}");
        let error = inspect_pdf_security(&output, Some("wrong")).unwrap_err();
        assert!(error.to_string().contains("invalid"), "{error}");
        let info = inspect_pdf_security(&output, Some("user")).unwrap();
        assert!(info.encrypted);
        assert_eq!(info.version, 5);
        assert_eq!(info.revision, 6);
        assert!(info.key_length.is_some());
        assert!(info.encrypt_metadata);
        assert!(info.permissions.print);
        assert!(!info.permissions.copy);
        assert_eq!(info.permission_names(), "print");
        let json = serde_json::to_string(&info).unwrap();
        assert!(json.contains("\"encrypted\":true"));
        assert_eq!(permissions_text(PdfPermissions::none()), "none");
        assert_eq!(permissions_text(PdfPermissions::all()), "all");
        assert_eq!(inspect_pdf_security(&output, Some("owner")).unwrap().permissions, info.permissions);

        let key = isis_report_lib::generate_hmac_key(32).unwrap();
        let signed = isis_report_lib::sign_pdf(&output, &key, isis_report_lib::SignatureAlg::HmacSha256, None, None).unwrap();
        let verified = isis_report_lib::verify_pdf(
            &signed,
            isis_report_lib::KeyMaterial::Single(&key),
            isis_report_lib::SignatureAlg::HmacSha256,
        );
        assert!(verified.valid, "{}", verified.reason);
        let decrypted = Document::load_mem_with_options(&signed, lopdf::LoadOptions::with_password("user")).unwrap();
        assert!(decrypted.catalog().is_ok());
    }

    #[test]
    fn encryption_is_rejected_for_pdfa() {
        let encryption = PdfEncryption::new("user", "owner");
        let error = apply_pdf_metadata_with_toc(
            minimal_pdf(),
            &PdfMetadata::new().with_title("Archive"),
            false,
            false,
            Some(PdfAConformance::A3b),
            &[],
            &BTreeMap::new(),
            Some(&encryption),
        )
        .unwrap_err();
        assert!(error.to_string().contains("PDF/A"), "{error}");
    }

    #[tokio::test]
    async fn pdf_ua_rejects_encryption() {
        let encryption = PdfEncryption::new("user", "owner");
        let error = render_html_to_pdf_with_metadata_attachments_and_toc(
            "<html></html>",
            &PdfOptions::default(),
            &PdfMetadata::new().with_title("T"),
            true,
            None,
            &[],
            &BTreeMap::new(),
            Some(&encryption),
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("encrypted"), "{error}");
    }

    #[tokio::test]
    async fn pdf_ua2_rejects_pdfa2_and_encryption() {
        let error = render_html_to_pdf_with_metadata_attachments_and_toc_ua2(
            "<html></html>",
            &PdfOptions::default(),
            &PdfMetadata::new().with_title("T"),
            false,
            true,
            Some(PdfAConformance::A2b),
            &[],
            &BTreeMap::new(),
            None,
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("PDF 2.0"), "{error}");

        let encryption = PdfEncryption::new("user", "owner");
        let error = render_html_to_pdf_with_metadata_attachments_and_toc_ua2(
            "<html></html>",
            &PdfOptions::default(),
            &PdfMetadata::new().with_title("T"),
            false,
            true,
            None,
            &[],
            &BTreeMap::new(),
            Some(&encryption),
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("encrypted"), "{error}");
    }

    #[tokio::test]
    async fn pdf_ua_rejects_the_weasyprint_backend() {
        let options = PdfOptions {
            backend: PdfBackend::ExternalWeasyPrint,
            ..PdfOptions::default()
        };
        let error = render_html_to_pdf_with_metadata("<html></html>", &options, &PdfMetadata::new().with_title("T"), true)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("Chromium"), "{error}");
    }

    #[tokio::test]
    async fn pdfa_rejects_the_weasyprint_backend() {
        let options = PdfOptions {
            backend: PdfBackend::ExternalWeasyPrint,
            ..PdfOptions::default()
        };
        let error = render_html_to_pdf_with_metadata_and_pdf_a(
            "<html></html>",
            &options,
            &PdfMetadata::new().with_title("T"),
            false,
            Some(PdfAConformance::A2b),
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("Chromium"), "{error}");
    }

    #[test]
    fn pdf_post_processing_preserves_existing_catalog_dictionaries() {
        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        let mark_info_id = document.add_object(dictionary! {
            "Marked" => false,
            "Suspects" => true,
        });
        let catalog = document.catalog_mut().unwrap();
        catalog.set("MarkInfo", Object::Reference(mark_info_id));
        catalog.set(
            "ViewerPreferences",
            Object::Dictionary(dictionary! {
                "HideToolbar" => true,
            }),
        );
        let mut source = Vec::new();
        document.save_to(&mut source).unwrap();

        let output = apply_pdf_metadata(source, &PdfMetadata::new().with_title("T"), true, true, None, &[]).unwrap();
        let document = Document::load_mem(&output).unwrap();
        let catalog = document.catalog().unwrap();
        let mark_info = catalog.get(b"MarkInfo").unwrap().as_dict().unwrap();
        assert!(mark_info.get(b"Marked").unwrap().as_bool().unwrap());
        assert!(mark_info.get(b"Suspects").unwrap().as_bool().unwrap());
        let viewer = catalog.get(b"ViewerPreferences").unwrap().as_dict().unwrap();
        assert!(viewer.get(b"DisplayDocTitle").unwrap().as_bool().unwrap());
        assert!(viewer.get(b"HideToolbar").unwrap().as_bool().unwrap());
    }

    #[test]
    #[ignore = "requires Chromium and VERAPDF pointing to the veraPDF executable"]
    fn verapdf_accepts_pdf_ua_output() {
        let Some(binary) = std::env::var_os("VERAPDF") else {
            eprintln!("VERAPDF is not set; install veraPDF and set VERAPDF to its executable to run this test.");
            return;
        };
        let _cleanup = PoolCleanup;
        let metadata = PdfMetadata::new().with_title("PDF/UA validation").with_language("en-US");
        let html = r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>PDF/UA validation</title></head>
<body><h1>Report</h1>
<table><caption>Totals</caption>
<thead><tr><th scope="col">Item</th><th scope="col">Total</th></tr></thead>
<tbody><tr><td>Pen</td><td>10</td></tr></tbody></table>
</body></html>"#;
        let pdf = futures::executor::block_on(render_html_to_pdf_with_metadata(html, &PdfOptions::default(), &metadata, true)).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("report.pdf");
        std::fs::write(&path, &pdf).unwrap();
        let output = std::process::Command::new(binary)
            .arg("--flavour")
            .arg("ua1")
            .arg("--format")
            .arg("text")
            .arg(&path)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "veraPDF rejected the PDF:\n{stdout}\n{stderr}");
    }

    #[test]
    #[ignore = "requires Chromium and VERAPDF pointing to the veraPDF executable"]
    fn verapdf_accepts_pdf_ua2_output() {
        let Some(binary) = std::env::var_os("VERAPDF") else {
            eprintln!("VERAPDF is not set; install veraPDF and set VERAPDF to its executable to run this test.");
            return;
        };
        let _cleanup = PoolCleanup;
        let metadata = PdfMetadata::new().with_title("PDF/UA-2 validation").with_language("en-US");
        let html = r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>PDF/UA-2 validation</title></head>
<body><h1>Report</h1>
<table><caption>Totals</caption>
<thead><tr><th scope="col">Item</th><th scope="col">Total</th></tr></thead>
<tbody><tr><td>Pen</td><td>10</td></tr></tbody></table>
</body></html>"#;
        for (pdf_a, flavours) in [(None, vec!["ua2"]), (Some(PdfAConformance::A4e), vec!["ua2", "4e"])] {
            let pdf = futures::executor::block_on(render_html_to_pdf_with_metadata_attachments_and_toc_ua2(
                html,
                &PdfOptions::default(),
                &metadata,
                false,
                true,
                pdf_a,
                &[],
                &BTreeMap::new(),
                None,
            ))
            .unwrap();
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("report.pdf");
            std::fs::write(&path, &pdf).unwrap();
            for flavour in flavours {
                let output = std::process::Command::new(&binary)
                    .arg("--flavour")
                    .arg(flavour)
                    .arg("--format")
                    .arg("text")
                    .arg(&path)
                    .output()
                    .unwrap();
                let stdout = String::from_utf8_lossy(&output.stdout);
                let stderr = String::from_utf8_lossy(&output.stderr);
                assert!(output.status.success(), "veraPDF rejected {flavour} output:\n{stdout}\n{stderr}");
            }
        }
    }

    fn ua2_complex_payloads() -> Vec<(&'static str, serde_json::Value)> {
        let board: serde_json::Value = serde_json::from_str(include_str!("../../../demo/board_pack.json")).unwrap();
        let mut rtl = board.clone();
        rtl["meta"]["direction"] = serde_json::json!("rtl");
        rtl["meta"]["locale"] = serde_json::json!("he-IL");

        let rows: Vec<serde_json::Value> = (0..300)
            .map(|index| {
                let status = ["paid", "open", "review"][index % 3];
                serde_json::json!({
                    "order": index,
                    "customer": format!("Customer {}", index % 37),
                    "amount": ((index * 37) % 1000) as f64 + 0.5,
                    "status": status,
                })
            })
            .collect();
        let long = serde_json::json!({
            "meta": {"title": "Long Ledger", "locale": "en-US", "currency": "USD"},
            "layout": {
                "order": {"label": "Order", "format_mask": "int", "alignment": "right"},
                "customer": {"label": "Customer", "format_mask": "str"},
                "amount": {"label": "Amount", "format_mask": "currency", "alignment": "right", "aggregate": "sum"},
                "status": {"label": "Status", "format_mask": "str"}
            },
            "data": rows
        });

        let png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
        let media = serde_json::json!({
            "meta": {"title": "Media Pack", "locale": "en-US", "logo": png, "watermark": "DRAFT"},
            "sections": [
                {"type": "toc", "title": "Contents"},
                {"type": "image", "title": "Logo", "src": png, "alt": "ACME logo", "caption": "Logo", "width": 120},
                {"type": "table", "title": "Figures", "layout": {
                    "name": {"label": "Name", "format_mask": "str"},
                    "value": {"label": "Value", "format_mask": "float", "alignment": "right"}
                }, "data": [{"name": "A", "value": 1.5}, {"name": "B", "value": 2.5}]}
            ]
        });
        let notes = serde_json::json!({
            "meta": {"title": "Notes", "locale": "en-US"},
            "layout": {
                "item": {"label": "Item", "format_mask": "str", "footnote": "Shared note"},
                "value": {"label": "Value", "format_mask": "float", "alignment": "right",
                          "cell_rules": [{"lt": 0, "color": "#C00000", "bold": true}]}
            },
            "data": [{"item": "A", "value": -1.0}, {"item": "B", "value": 2.0}]
        });

        let ptbr = serde_json::json!({
            "meta": {
                "title": "Relatório Mensal de Vendas",
                "sub_title": "Região Sul — resultado consolidado",
                "company": "ACME Brasil",
                "locale": "pt-BR",
                "currency": "BRL",
                "source_note": "Dados ilustrativos para validação de acessibilidade.",
                "watermark": "CONFIDENCIAL"
            },
            "sections": [
                {"type": "toc", "title": "Sumário"},
                {"type": "text", "title": "Destaques", "paragraphs": [
                    "A receita cresceu 12% no mês, puxada por São Paulo e Curitiba.",
                    "A inadimplência caiu para 1,8%."
                ]},
                {"type": "kpi", "title": "Indicadores", "items": [
                    {"label": "Receita", "value": 1250000.0, "format_mask": "currency"},
                    {"label": "Pedidos", "value": 342, "format_mask": "int"},
                    {"label": "Inadimplência", "value": 0.018, "format_mask": "percent"}
                ]},
                {"type": "table", "title": "Vendas por produto", "layout": {
                    "produto": {"label": "Produto", "format_mask": "str", "alignment": "left"},
                    "unidades": {"label": "Unidades", "format_mask": "int", "alignment": "right", "aggregate": "sum"},
                    "receita": {"label": "Receita", "format_mask": "currency", "alignment": "right", "aggregate": "sum"},
                    "margem": {"label": "Margem", "format_mask": "percent", "alignment": "right", "aggregate": "avg"}
                }, "data": [
                    {"produto": "Análise", "unidades": 120, "receita": 450000.0, "margem": 0.31},
                    {"produto": "Consultoria", "unidades": 80, "receita": 520000.0, "margem": 0.28},
                    {"produto": "Suporte", "unidades": 142, "receita": 280000.0, "margem": 0.25}
                ]},
                {"type": "chart", "title": "Receita por mês", "chart": {
                    "kind": "bar",
                    "labels": ["Jan", "Fev", "Mar", "Abr"],
                    "values": [900000, 980000, 1100000, 1250000],
                    "color": "#0A2F46"
                }},
                {"type": "text", "title": "Observações", "paragraphs": [
                    "Valores preliminares.",
                    "Revisar antes da publicação."
                ]}
            ]
        });

        let wide_rows: Vec<serde_json::Value> = (0..40)
            .map(|index| {
                serde_json::json!({
                    "id": index + 1,
                    "name": format!("Item {}", index + 1),
                    "c1": index as f64 * 1.1,
                    "c2": index as f64 * 1.2,
                    "c3": index as f64 * 1.3,
                    "c4": index as f64 * 1.4,
                    "c5": index as f64 * 5.0,
                    "c6": index as f64 * 4.8,
                    "c7": 0.04,
                    "status": if index % 2 == 0 { "ok" } else { "review" }
                })
            })
            .collect();
        let wide = serde_json::json!({
            "meta": {"title": "Wide Matrix", "locale": "en-US"},
            "layout": {
                "id": {"label": "ID", "format_mask": "int"},
                "name": {"label": "Name", "format_mask": "str"},
                "c1": {"label": "Q1", "format_mask": "float", "alignment": "right"},
                "c2": {"label": "Q2", "format_mask": "float", "alignment": "right"},
                "c3": {"label": "Q3", "format_mask": "float", "alignment": "right"},
                "c4": {"label": "Q4", "format_mask": "float", "alignment": "right"},
                "c5": {"label": "YTD", "format_mask": "float", "alignment": "right"},
                "c6": {"label": "Budget", "format_mask": "float", "alignment": "right"},
                "c7": {"label": "Var", "format_mask": "percent", "alignment": "right"},
                "status": {"label": "Status", "format_mask": "str"}
            },
            "data": wide_rows
        });

        vec![
            ("board", board),
            ("rtl", rtl),
            ("long", long),
            ("media", media),
            ("notes", notes),
            ("ptbr", ptbr),
            ("wide", wide),
        ]
    }

    #[test]
    #[ignore = "requires Chromium and VERAPDF pointing to the veraPDF executable"]
    fn verapdf_accepts_pdf_ua2_complex_corpus() {
        let Some(binary) = std::env::var_os("VERAPDF") else {
            eprintln!("VERAPDF is not set; install veraPDF and set VERAPDF to its executable to run this test.");
            return;
        };
        let _cleanup = PoolCleanup;
        for (name, payload) in ua2_complex_payloads() {
            let report = isis_report_lib::Report::from_value(isis_report_lib::Value::from_json(payload)).unwrap();
            let profile = isis_report_lib::PdfProfile::new().with_pdf_ua2(true);
            let pdf = report
                .export_pdf_with_profile(&Default::default(), &Default::default(), &profile)
                .unwrap();
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join(format!("{name}.pdf"));
            std::fs::write(&path, &pdf).unwrap();
            let output = std::process::Command::new(&binary)
                .args(["--flavour", "ua2", "--format", "text"])
                .arg(&path)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                output.status.success(),
                "veraPDF rejected the {name} corpus document:\n{stdout}\n{stderr}"
            );
        }
    }

    #[test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    fn pdf_ua2_generated_destinations_target_structure() {
        let _cleanup = PoolCleanup;
        let board: serde_json::Value = serde_json::from_str(include_str!("../../../demo/board_pack.json")).unwrap();
        let report = isis_report_lib::Report::from_value(isis_report_lib::Value::from_json(board)).unwrap();
        let pdf = report
            .export_pdf_with_profile(
                &Default::default(),
                &isis_report_lib::PdfOptions::default().with_outline(true),
                &isis_report_lib::PdfProfile::new().with_pdf_ua2(true),
            )
            .unwrap();
        let document = Document::load_mem(&pdf).unwrap();
        let outlines = document.catalog().unwrap().get(b"Outlines").unwrap().as_reference().unwrap();
        let first_item = document
            .get_dictionary(outlines)
            .unwrap()
            .get(b"First")
            .unwrap()
            .as_reference()
            .unwrap();
        let destination = document.get_dictionary(first_item).unwrap().get(b"Dest").unwrap();
        let outline_target = destination.as_array().unwrap()[0].as_reference().unwrap();
        assert_eq!(structure_kind(&document, outline_target), Some(b"H1".to_vec()));

        let mut targets = HashSet::new();
        let mut kinds = HashSet::new();
        for page_id in document.get_pages().into_values() {
            let annots = document
                .get_dictionary(page_id)
                .ok()
                .and_then(|page| page.get(b"Annots").ok())
                .and_then(|object| object.as_array().ok())
                .cloned()
                .unwrap_or_default();
            for annot in annots {
                let Ok(annot_id) = annot.as_reference() else {
                    continue;
                };
                let Some(dictionary) = document.get_dictionary(annot_id).ok() else {
                    continue;
                };
                if dictionary.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Link") {
                    continue;
                }
                let Some(destination) = dictionary.get(b"Dest").ok().and_then(|object| object.as_array().ok()) else {
                    continue;
                };
                let target = destination[0].as_reference().unwrap();
                let kind = structure_kind(&document, target).unwrap();
                assert_ne!(kind, b"Figure".to_vec(), "link {:?} -> {:?}", dictionary.get(b"Contents"), target);
                kinds.insert(kind);
                targets.insert(target);
            }
        }
        assert!(targets.len() >= 2, "expected distinct TOC targets, got {targets:?}");
        assert!(
            kinds.iter().any(|kind| kind.starts_with(b"H")),
            "expected heading targets, got {kinds:?}"
        );
    }

    #[test]
    #[ignore = "requires Chromium and VERAPDF pointing to the veraPDF executable"]
    fn verapdf_accepts_pdf_ua2_edge_corpus() {
        let Some(binary) = std::env::var_os("VERAPDF") else {
            eprintln!("VERAPDF is not set; install veraPDF and set VERAPDF to its executable to run this test.");
            return;
        };
        let _cleanup = PoolCleanup;
        let metadata = PdfMetadata::new().with_title("PDF/UA-2 edges").with_language("en-US");
        let html = r##"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>PDF/UA-2 edges</title></head>
<body>
<h1>Report</h1>
<nav><ul><li><a href="#merged">Merged cells</a></li><li><a href="#nested">Nested lists</a></li></ul></nav>
<h2 id="merged">Merged cells</h2>
<table><caption>Spans</caption>
<thead>
<tr><th colspan="2" scope="colgroup">Group</th><th scope="col">C</th></tr>
<tr><th scope="col">A</th><th scope="col">B</th><th scope="col">C</th></tr>
</thead>
<tbody>
<tr><th scope="row">Row 1</th><td>1</td><td>2</td></tr>
<tr><td colspan="2">Wide</td><td>3</td></tr>
<tr><td>4</td><td colspan="2">Wide 2</td></tr>
<tr><td rowspan="2">Tall</td><td>x</td><td>y</td></tr>
<tr><td>z</td><td>w</td></tr>
</tbody>
<tfoot><tr><td colspan="2">Total</td><td>10</td></tr></tfoot>
</table>
<h2 id="nested">Nested lists</h2>
<ul><li>Outer<ul><li>Inner one</li><li>Inner two</li></ul></li><li>Second</li></ul>
<ol><li><p>Paragraph inside item</p></li><li>Plain</li></ol>
<figure><img alt="Sample chart" src="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==" /><figcaption>Sample chart</figcaption></figure>
<p>See <a href="https://example.com/report">the source report</a> for details.</p>
</body></html>"##;
        let html_pdf = futures::executor::block_on(render_html_to_pdf_with_metadata_attachments_and_toc_ua2(
            html,
            &PdfOptions::default(),
            &metadata,
            false,
            true,
            None,
            &[],
            &BTreeMap::new(),
            None,
        ))
        .unwrap();

        let payload = serde_json::json!({
            "meta": {"title": "Spanner report", "locale": "en-US"},
            "sections": [{
                "type": "table",
                "title": "Sales",
                "layout": {
                    "company": {"label": "Company", "format_mask": "str"},
                    "items": {
                        "qty": {"label": "Qty", "format_mask": "int", "spanner": "Amounts"},
                        "price": {"label": "Price", "format_mask": "float", "spanner": "Amounts"},
                        "status": {"label": "Status", "format_mask": "str"}
                    }
                },
                "data": [{"company": "ACME", "items": [{"qty": 1, "price": 2.5, "status": "ok"}]}]
            }]
        });
        let report = isis_report_lib::Report::from_value(isis_report_lib::Value::from_json(payload)).unwrap();
        let spanner_pdf = report
            .export_pdf_with_profile(
                &Default::default(),
                &Default::default(),
                &isis_report_lib::PdfProfile::new().with_pdf_ua2(true),
            )
            .unwrap();

        for (name, pdf) in [("html_edges", html_pdf), ("spanner_report", spanner_pdf)] {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join(format!("{name}.pdf"));
            std::fs::write(&path, &pdf).unwrap();
            let output = std::process::Command::new(&binary)
                .args(["--flavour", "ua2", "--format", "text"])
                .arg(&path)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                output.status.success(),
                "veraPDF rejected the {name} edge document:\n{stdout}\n{stderr}"
            );
        }
    }

    #[test]
    #[ignore = "requires VERAPDF and UA2_CORPUS_DIR pointing to a folder of PDFs"]
    fn verapdf_accepts_real_pdf_corpus() {
        let Some(binary) = std::env::var_os("VERAPDF") else {
            eprintln!("VERAPDF is not set; install veraPDF and set VERAPDF to its executable to run this test.");
            return;
        };
        let Some(corpus_dir) = std::env::var_os("UA2_CORPUS_DIR") else {
            eprintln!(
                "UA2_CORPUS_DIR is not set; point it to a folder of real PDFs to validate (optional UA2_CORPUS_FLAVOUR, default ua2)."
            );
            return;
        };
        let flavour = std::env::var("UA2_CORPUS_FLAVOUR").unwrap_or_else(|_| "ua2".to_string());
        let mut pdfs = Vec::new();
        let mut stack = vec![std::path::PathBuf::from(corpus_dir)];
        while let Some(dir) = stack.pop() {
            let entries = std::fs::read_dir(&dir).unwrap_or_else(|error| panic!("cannot read corpus directory {}: {error}", dir.display()));
            for entry in entries {
                let entry = entry.unwrap();
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
                {
                    pdfs.push(path);
                }
            }
        }
        pdfs.sort();
        assert!(!pdfs.is_empty(), "no PDF files found under UA2_CORPUS_DIR");
        let mut failures = Vec::new();
        for path in &pdfs {
            let output = std::process::Command::new(&binary)
                .args(["--flavour", &flavour, "--format", "text"])
                .arg(path)
                .output()
                .unwrap_or_else(|error| panic!("cannot run VERAPDF for {}: {error}", path.display()));
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            if !output.status.success() {
                failures.push(format!("{}\n{stdout}\n{stderr}", path.display()));
            }
        }
        assert!(
            failures.is_empty(),
            "veraPDF ({flavour}) rejected {} of {} real corpus PDF(s):\n\n{}",
            failures.len(),
            pdfs.len(),
            failures.join("\n---\n")
        );
        eprintln!("veraPDF ({flavour}) accepted {} real corpus PDF(s)", pdfs.len());
    }

    #[test]
    #[ignore = "requires Chromium and VERAPDF pointing to the veraPDF executable"]
    fn verapdf_accepts_pdfa_output() {
        let Some(binary) = std::env::var_os("VERAPDF") else {
            eprintln!("VERAPDF is not set; install veraPDF and set VERAPDF to its executable to run this test.");
            eprintln!(
                "Docker alternative: docker run --rm -v \"$PWD/target:/data\" verapdf/cli --flavour 2b --format text /data/report.pdf"
            );
            return;
        };
        let _cleanup = PoolCleanup;
        let metadata = PdfMetadata::new().with_title("PDF/A validation").with_language("en-US");
        let html = r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>PDF/A validation</title></head>
<body><h1>Report</h1>
<table><caption>Totals</caption>
<thead><tr><th scope="col">Item</th><th scope="col">Total</th></tr></thead>
<tbody><tr><td>Pen</td><td>10</td></tr></tbody></table>
</body></html>"#;
        for (level, flavour) in [
            (PdfAConformance::A1a, "1a"),
            (PdfAConformance::A1b, "1b"),
            (PdfAConformance::A2b, "2b"),
            (PdfAConformance::A2u, "2u"),
            (PdfAConformance::A3b, "3b"),
            (PdfAConformance::A3u, "3u"),
            (PdfAConformance::A4, "4"),
            (PdfAConformance::A4e, "4e"),
            (PdfAConformance::A4f, "4f"),
        ] {
            let attachments = if matches!(level, PdfAConformance::A3b | PdfAConformance::A4f) {
                vec![PdfAttachment::new("data.csv", "text/csv", b"a,b\n1,2\n".to_vec())]
            } else {
                Vec::new()
            };
            let pdf = futures::executor::block_on(render_html_to_pdf_with_metadata_and_attachments(
                html,
                &PdfOptions::default(),
                &metadata,
                false,
                Some(level),
                &attachments,
            ))
            .unwrap();
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("report.pdf");
            std::fs::write(&path, &pdf).unwrap();
            let output = std::process::Command::new(&binary)
                .arg("--flavour")
                .arg(flavour)
                .arg("--format")
                .arg("text")
                .arg(&path)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "veraPDF rejected PDF/A-{flavour}:\n{stdout}\n{stderr}");
        }
    }

    #[test]
    #[ignore = "requires Chromium and VERAPDF pointing to the veraPDF executable"]
    fn verapdf_accepts_pdfa_level_a_output() {
        let Some(binary) = std::env::var_os("VERAPDF") else {
            eprintln!("VERAPDF is not set; install veraPDF and set VERAPDF to its executable to run this test.");
            return;
        };
        let _cleanup = PoolCleanup;
        let report = isis_report_lib::Report::from_json(serde_json::json!({
            "meta": {"title": "PDF/A level A", "locale": "en-US"},
            "layout": {
                "name": {"label": "Name", "format_mask": "str"},
                "total": {"label": "Total", "format_mask": "currency", "alignment": "right", "aggregate": "sum"}
            },
            "data": [{"name": "Pen", "total": 10.0}, {"name": "Pencil", "total": 2.5}]
        }))
        .unwrap();
        for (level, flavour) in [
            (isis_report_lib::PdfAConformance::A2a, "2a"),
            (isis_report_lib::PdfAConformance::A3a, "3a"),
        ] {
            let profile = isis_report_lib::PdfProfile::new().with_pdf_a(level);
            let pdf = report
                .export_pdf_with_profile(&Default::default(), &Default::default(), &profile)
                .unwrap();
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("report.pdf");
            std::fs::write(&path, &pdf).unwrap();
            let output = std::process::Command::new(&binary)
                .arg("--flavour")
                .arg(flavour)
                .arg("--format")
                .arg("text")
                .arg(&path)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "veraPDF rejected PDF/A-{flavour}:\n{stdout}\n{stderr}");
        }
    }

    #[test]
    #[ignore = "requires Chromium and VERAPDF pointing to the veraPDF executable"]
    fn verapdf_accepts_combined_pdfa_ua_output() {
        let Some(binary) = std::env::var_os("VERAPDF") else {
            eprintln!("VERAPDF is not set; install veraPDF and set VERAPDF to its executable to run this test.");
            return;
        };
        let _cleanup = PoolCleanup;
        let metadata = PdfMetadata::new().with_title("PDF/A + PDF/UA").with_language("en-US");
        let html = r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>PDF/A + PDF/UA</title></head>
<body><h1>Report</h1>
<table><caption>Totals</caption>
<thead><tr><th scope="col">Item</th><th scope="col">Total</th></tr></thead>
<tbody><tr><td>Pen</td><td>10</td></tr></tbody></table>
</body></html>"#;
        let attachment = PdfAttachment::new("data.csv", "text/csv", b"a,b\n1,2\n".to_vec());
        let pdf = futures::executor::block_on(render_html_to_pdf_with_metadata_and_attachments(
            html,
            &PdfOptions::default(),
            &metadata,
            true,
            Some(PdfAConformance::A3b),
            &[attachment],
        ))
        .unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("report.pdf");
        std::fs::write(&path, &pdf).unwrap();
        for flavour in ["3b", "ua1"] {
            let output = std::process::Command::new(&binary)
                .arg("--flavour")
                .arg(flavour)
                .arg("--format")
                .arg("text")
                .arg(&path)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "veraPDF rejected {flavour}:\n{stdout}\n{stderr}");
        }
    }

    #[test]
    fn debug_artifact_size_limits() {
        let directory = tempfile::tempdir().unwrap();
        let oversized = vec![0u8; DEBUG_MAX_BYTES as usize + 1];
        assert!(write_debug_png(directory.path(), &oversized).is_err());
        assert!(write_debug_trace(directory.path(), &oversized).is_err());
    }

    #[cfg(feature = "weasyprint-cli")]
    #[test]
    fn temp_workspace_creates_and_removes() {
        let workspace = TempWorkspace::new().unwrap();
        let path = workspace.path().to_path_buf();
        assert!(path.exists());
        drop(workspace);
        assert!(!path.exists());
    }

    #[test]
    fn debug_directory_helper_rejects_empty_paths_and_files() {
        let error = ensure_debug_directory(Path::new("")).unwrap_err();
        assert!(error.to_string().contains("non-empty"), "{error}");
        let directory = tempfile::tempdir().unwrap();
        assert!(ensure_debug_directory(directory.path()).is_ok());
        let file = directory.path().join("not-a-directory");
        std::fs::write(&file, b"x").unwrap();
        let error = ensure_debug_directory(&file).unwrap_err();
        assert!(error.to_string().contains("not a directory"), "{error}");
    }

    #[test]
    fn debug_dir_validation_and_size_limit() {
        let options = PdfOptions {
            debug_dir: Some(std::path::PathBuf::new()),
            ..PdfOptions::default()
        };
        assert!(options.validate().is_err());

        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("not-a-directory");
        std::fs::write(&file, b"x").unwrap();
        assert!(write_debug_html(&file, "<html></html>").is_err());

        let oversized = "x".repeat(DEBUG_MAX_BYTES as usize + 1);
        assert!(write_debug_html(directory.path(), &oversized).is_err());

        write_debug_html(directory.path(), "<html>ok</html>").unwrap();
        assert!(directory.path().join("report.html").exists());
    }

    #[test]
    fn debug_cleanup_removes_only_known_artifacts() {
        let directory = tempfile::tempdir().unwrap();
        for name in ["report.html", "report.png", "trace.json"] {
            std::fs::write(directory.path().join(name), b"x").unwrap();
        }
        std::fs::write(directory.path().join("keep.txt"), b"keep").unwrap();
        cleanup_debug_artifacts(directory.path());
        for name in ["report.html", "report.png", "trace.json"] {
            assert!(!directory.path().join(name).exists(), "{name} was not removed");
        }
        assert!(directory.path().join("keep.txt").exists());
    }

    #[test]
    fn shutdown_without_pool_is_noop() {
        shutdown_pdf_pool();
        let stats = pdf_pool_stats();
        assert_eq!(stats.workers, 0);
        assert_eq!(stats.active_workers, 0);
        assert_eq!(stats.in_flight, 0);
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn pool_reuses_the_browser() {
        let _cleanup = PoolCleanup;
        shutdown_pdf_pool();
        let options = PdfOptions::default();
        render_html_to_pdf("<html><body><p>first</p></body></html>", &options)
            .await
            .unwrap();
        let launches = BROWSER_LAUNCHES.load(Ordering::SeqCst);
        assert!(launches >= 1);
        render_html_to_pdf("<html><body><p>second</p></body></html>", &options)
            .await
            .unwrap();
        assert_eq!(BROWSER_LAUNCHES.load(Ordering::SeqCst), launches);
        let stats = pdf_pool_stats();
        assert!(stats.workers >= 1, "{stats:?}");
        assert!(stats.renders >= 2, "{stats:?}");
        assert_eq!(stats.in_flight, 0, "{stats:?}");
        shutdown_pdf_pool();
        assert_eq!(pdf_pool_stats().workers, 0);
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn pool_handles_concurrent_renders() {
        let _cleanup = PoolCleanup;
        let options = PdfOptions::default();
        let (first, second) = tokio::join!(
            render_html_to_pdf("<html><body><p>A</p></body></html>", &options),
            render_html_to_pdf("<html><body><p>B</p></body></html>", &options)
        );
        assert!(first.unwrap().starts_with(b"%PDF-"));
        assert!(second.unwrap().starts_with(b"%PDF-"));
    }

    #[test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    fn generate_many_uses_the_pool() {
        let _cleanup = LibPoolCleanup;
        let payloads = vec![
            Value::from_json(serde_json::json!({"meta": {"title": "One"}, "data": [{"a": 1}]})),
            Value::from_json(serde_json::json!({"meta": {"title": "Two"}, "data": [{"a": 2}]})),
        ];
        let pdfs = isis_report_lib::generate_many(&payloads, 2, None).unwrap();
        assert_eq!(pdfs.len(), 2);
        assert!(pdfs.iter().all(|pdf| pdf.starts_with(b"%PDF-")));
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn pool_closes_idle_browsers() {
        let _cleanup = PoolCleanup;
        shutdown_pdf_pool();
        let _idle = EnvGuard::set("ISIS_REPORT_PDF_IDLE_SECS", "1");
        let options = PdfOptions::default();
        render_html_to_pdf("<html><body><p>idle</p></body></html>", &options).await.unwrap();
        let launches = pdf_pool_stats().browser_launches;
        tokio::time::sleep(Duration::from_millis(1600)).await;
        let stats = pdf_pool_stats();
        assert!(stats.idle_closes >= 1, "{stats:?}");
        assert_eq!(stats.in_flight, 0);
        render_html_to_pdf("<html><body><p>after idle</p></body></html>", &options)
            .await
            .unwrap();
        assert!(pdf_pool_stats().browser_launches > launches, "{:?}", pdf_pool_stats());
    }

    #[test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    fn pool_handles_a_batch_under_concurrency() {
        let _cleanup = LibPoolCleanup;
        isis_report_lib::shutdown_pdf_pool();
        let before = isis_report_lib::pdf_pool_stats();
        let payloads: Vec<Value> = (0..12)
            .map(|index| {
                Value::from_json(serde_json::json!({
                    "meta": {"title": format!("Batch {index}"), "locale": "en-US"},
                    "layout": {"name": {"label": "Name", "format_mask": "str"}},
                    "data": [{"name": format!("Item {index}")}]
                }))
            })
            .collect();
        let pdfs = isis_report_lib::generate_many(&payloads, 4, None).unwrap();
        assert_eq!(pdfs.len(), 12);
        assert!(pdfs.iter().all(|pdf| pdf.starts_with(b"%PDF-")));
        let stats = isis_report_lib::pdf_pool_stats();
        assert_eq!(stats.renders - before.renders, 12, "{stats:?}");
        assert_eq!(stats.in_flight, 0, "{stats:?}");
        assert!(stats.browser_launches - before.browser_launches <= stats.workers, "{stats:?}");
    }

    #[test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    fn pool_respects_the_configured_worker_limit() {
        let _cleanup = LibPoolCleanup;
        isis_report_lib::shutdown_pdf_pool();
        let _workers = EnvGuard::set("ISIS_REPORT_PDF_WORKERS", "1");
        let before = isis_report_lib::pdf_pool_stats();
        let payloads: Vec<Value> = (0..2)
            .map(|index| {
                Value::from_json(serde_json::json!({
                    "meta": {"title": format!("Limited {index}")},
                    "data": [{"a": index}]
                }))
            })
            .collect();
        let pdfs = isis_report_lib::generate_many(&payloads, 2, None).unwrap();
        assert_eq!(pdfs.len(), 2);
        assert!(pdfs.iter().all(|pdf| pdf.starts_with(b"%PDF-")));
        let stats = isis_report_lib::pdf_pool_stats();
        assert_eq!(stats.workers, 1, "{stats:?}");
        assert_eq!(stats.renders - before.renders, 2, "{stats:?}");
        assert!(stats.browser_launches - before.browser_launches <= 1, "{stats:?}");
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn pool_isolates_page_options() {
        let _cleanup = PoolCleanup;
        shutdown_pdf_pool();
        let html = "<html><body><p>format</p></body></html>";
        let a4 = PdfOptions::default();
        let letter = PdfOptions {
            format: PageFormat::Letter,
            ..PdfOptions::default()
        };
        let landscape = PdfOptions {
            landscape: true,
            ..PdfOptions::default()
        };
        let (a4, letter, landscape) = tokio::join!(
            render_html_to_pdf(html, &a4),
            render_html_to_pdf(html, &letter),
            render_html_to_pdf(html, &landscape)
        );
        let (a4_w, a4_h) = page_size(&a4.unwrap());
        let (letter_w, letter_h) = page_size(&letter.unwrap());
        let (landscape_w, landscape_h) = page_size(&landscape.unwrap());
        assert!((a4_w - 595.0).abs() < 3.0 && (a4_h - 842.0).abs() < 3.0, "{a4_w}x{a4_h}");
        assert!(
            (letter_w - 612.0).abs() < 3.0 && (letter_h - 792.0).abs() < 3.0,
            "{letter_w}x{letter_h}"
        );
        assert!(
            (landscape_w - 842.0).abs() < 3.0 && (landscape_h - 595.0).abs() < 3.0,
            "{landscape_w}x{landscape_h}"
        );
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn pool_recovers_after_a_timeout() {
        let _cleanup = PoolCleanup;
        shutdown_pdf_pool();
        let timeout = PdfOptions {
            timeout_ms: Some(1),
            ..PdfOptions::default()
        };
        let error = render_html_to_pdf("<html><body><p>timeout</p></body></html>", &timeout)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("timed out"), "{error}");
        let launches = pdf_pool_stats().browser_launches;
        let pdf = render_html_to_pdf("<html><body><p>after timeout</p></body></html>", &PdfOptions::default())
            .await
            .unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        let stats = pdf_pool_stats();
        assert!(stats.browser_launches <= launches + 1, "{stats:?}");
        assert_eq!(stats.in_flight, 0, "{stats:?}");
    }

    #[tokio::test]
    async fn profile_directories_are_removed() {
        let path = create_profile_dir().unwrap();
        std::fs::write(path.join("artifact"), b"x").unwrap();
        remove_profile(path.clone()).await;
        assert!(!path.exists());
        assert!(!profile_dirs_for_current_process().contains(&path));
    }

    #[test]
    fn outbound_policy_is_fail_closed() {
        let hosts = validate_allowed_hosts(&["Example.COM.".to_string()]).unwrap();
        assert_eq!(hosts, vec!["example.com".to_string()]);
        assert!(is_host_allowed("https://example.com/a.png", Some(&hosts)));
        assert!(!is_host_allowed("https://evil.example.com/a.png", Some(&hosts)));
        assert!(!is_host_allowed("http://example.com/a.png", None));
        assert!(is_host_allowed("data:image/png;base64,AA==", None));
        assert!(is_host_allowed("mailto:user@example.com", None));
        assert!(!is_host_allowed("not a url", None));
        assert!(validate_allowed_hosts(&["https://example.com".to_string()]).is_err());
        assert!(validate_allowed_hosts(&["*.example.com".to_string()]).is_err());
        for invalid in [
            "",
            "   ",
            ".example.com",
            "example.com/path",
            "example.com:443",
            "user@example.com",
            "example.com?query",
            "example.com#fragment",
            "exa mple.com",
        ] {
            assert!(validate_allowed_hosts(&[invalid.to_string()]).is_err(), "{invalid}");
        }
    }

    #[cfg(all(feature = "weasyprint-cli", unix))]
    fn fake_weasyprint_command(directory: &Path, behavior: &str) -> tokio::process::Command {
        use std::os::unix::fs::PermissionsExt;

        let script = directory.join("weasyprint");
        let body = match behavior {
            "write" => "#!/bin/sh\nprintf '%%PDF-1.4\\n%%%%EOF\\n' > \"$4\"\n",
            "fail" => "#!/bin/sh\nexit 7\n",
            _ => "#!/bin/sh\nexit 0\n",
        };
        std::fs::write(&script, body).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        tokio::process::Command::new(script)
    }

    #[cfg(all(feature = "weasyprint-cli", windows))]
    fn fake_weasyprint_command(directory: &Path, behavior: &str) -> tokio::process::Command {
        let script = directory.join("weasyprint.cmd");
        let body = match behavior {
            "write" => {
                std::fs::write(directory.join("template.pdf"), b"%PDF-1.4\n%%EOF\n").unwrap();
                "@echo off\r\ncopy /Y \"%~dp0template.pdf\" \"%~4\" >nul\r\n"
            }
            "fail" => "@echo off\r\nexit /b 7\r\n",
            _ => "@echo off\r\nexit /b 0\r\n",
        };
        std::fs::write(&script, body).unwrap();
        let mut command = tokio::process::Command::new("cmd");
        command.arg("/C").arg(script);
        command
    }

    #[cfg(all(feature = "weasyprint-cli", any(unix, windows)))]
    #[tokio::test]
    async fn weasyprint_command_helper_covers_success_failure_and_missing_output() {
        let options = PdfOptions {
            backend: PdfBackend::ExternalWeasyPrint,
            display_header_footer: false,
            ..PdfOptions::default()
        };
        let directory = tempfile::tempdir().unwrap();
        let mut command = fake_weasyprint_command(directory.path(), "write");
        let pdf = run_weasyprint_command(&mut command, "<html><body><p>Hi</p></body></html>", &options)
            .await
            .unwrap();
        assert!(pdf.starts_with(b"%PDF-"), "{pdf:?}");

        let directory = tempfile::tempdir().unwrap();
        let mut command = fake_weasyprint_command(directory.path(), "fail");
        let error = run_weasyprint_command(&mut command, "<html></html>", &options).await.unwrap_err();
        assert!(error.to_string().contains("weasyprint exited with status"), "{error}");

        let directory = tempfile::tempdir().unwrap();
        let mut command = fake_weasyprint_command(directory.path(), "empty");
        let error = run_weasyprint_command(&mut command, "<html></html>", &options).await.unwrap_err();
        assert!(error.to_string().contains("Cannot read the WeasyPrint PDF"), "{error}");

        let mut command = tokio::process::Command::new("__missing_weasyprint_for_tests__");
        let error = run_weasyprint_command(&mut command, "<html></html>", &options).await.unwrap_err();
        assert!(error.to_string().contains("Cannot run weasyprint"), "{error}");
    }

    #[cfg(feature = "weasyprint-cli")]
    #[tokio::test]
    async fn weasyprint_rejections_are_fail_closed() {
        let base = PdfOptions {
            backend: PdfBackend::ExternalWeasyPrint,
            display_header_footer: false,
            ..PdfOptions::default()
        };
        let cases: Vec<(PdfOptions, &str, &str)> = vec![
            (base.clone(), "<html dir=\"rtl\"></html>", "right-to-left"),
            (
                PdfOptions {
                    allowed_hosts: Some(vec!["example.com".to_string()]),
                    ..base.clone()
                },
                "<html></html>",
                "allowed_hosts",
            ),
            (
                PdfOptions {
                    debug_dir: Some(std::env::temp_dir()),
                    ..base.clone()
                },
                "<html></html>",
                "debug_dir",
            ),
            (
                PdfOptions {
                    page_ranges: Some("1-2".to_string()),
                    ..base.clone()
                },
                "<html></html>",
                "page_ranges",
            ),
            (
                PdfOptions {
                    scale: Some(0.5),
                    ..base.clone()
                },
                "<html></html>",
                "scale",
            ),
            (
                PdfOptions {
                    timeout_ms: Some(1000),
                    ..base.clone()
                },
                "<html></html>",
                "timeout",
            ),
            (
                PdfOptions {
                    header_template: Some("header".to_string()),
                    ..base.clone()
                },
                "<html></html>",
                "header_template",
            ),
            (
                PdfOptions {
                    footer_template: Some("footer".to_string()),
                    ..base.clone()
                },
                "<html></html>",
                "footer_template",
            ),
            (
                PdfOptions {
                    display_header_footer: true,
                    ..base.clone()
                },
                "<html></html>",
                "Playwright header/footer",
            ),
            (
                PdfOptions {
                    prefer_css_page_size: true,
                    ..base.clone()
                },
                "<html></html>",
                "prefer_css_page_size",
            ),
            (
                PdfOptions {
                    print_background: false,
                    ..base.clone()
                },
                "<html></html>",
                "print_background",
            ),
            (
                PdfOptions {
                    width: Some("8in".to_string()),
                    ..base.clone()
                },
                "<html></html>",
                "width and height",
            ),
            (base.clone(), "<img src=\"https://example.com/x.png\">", "external resources"),
        ];
        for (options, html, expected) in cases {
            let error = render_weasyprint(html, &options).await.unwrap_err();
            assert!(error.to_string().contains(expected), "{expected}: {error}");
        }
    }

    #[test]
    fn weasyprint_page_css_matches_reference_structure() {
        let margin = Margins {
            top: "1in".to_string(),
            right: "2in".to_string(),
            ..Margins::default()
        };
        let options = PdfOptions {
            backend: PdfBackend::ExternalWeasyPrint,
            format: PageFormat::Letter,
            landscape: true,
            margin,
            outline: false,
            ..PdfOptions::default()
        }
        .with_weasyprint_footer_left("Printed on X");
        let css = weasyprint_page_css(&options);
        assert!(css.contains("size: Letter landscape"), "{css}");
        assert!(css.contains("margin: 1in 2in .4in .15in"), "{css}");
        assert!(
            css.contains("@bottom-center { content: \"Page \" counter(page) \" of \" counter(pages)"),
            "{css}"
        );
        assert!(css.contains("@bottom-left { content: \"Printed on X\""), "{css}");
        assert!(css.contains("@bottom-right { content: \"powered by\";"), "{css}");
        assert!(css.contains("data:image/svg+xml"), "{css}");
        assert!(css.contains("background-size: 28px 28px"), "{css}");
        assert!(css.contains("hr.divider"), "{css}");
        assert!(css.contains("bookmark-level: none"), "{css}");
        assert!(css.contains("font-size: 10px"), "{css}");
        assert!(css.contains("vertical-align: top"), "{css}");
        assert!(css.contains("padding-left: 0.25in"), "{css}");
        assert!(css.contains("padding-right: 52px"), "{css}");

        let options = PdfOptions {
            width: Some("8in".to_string()),
            height: Some("11in".to_string()),
            margin: Margins::all("1in"),
            outline: true,
            ..PdfOptions::default()
        };
        let css = weasyprint_page_css(&options);
        assert!(css.contains("size: 8in 11in"), "{css}");
        assert!(css.contains("margin: 1in 1in 1in 1in"), "{css}");
        assert!(!css.contains("bookmark-level: none"), "{css}");
        assert!(!css.contains("@bottom-left"), "{css}");

        for (format, name) in [
            (PageFormat::A0, "A0"),
            (PageFormat::A1, "A1"),
            (PageFormat::A2, "A2"),
            (PageFormat::A3, "A3"),
            (PageFormat::A4, "A4"),
            (PageFormat::A5, "A5"),
            (PageFormat::A6, "A6"),
            (PageFormat::Legal, "Legal"),
            (PageFormat::Tabloid, "Tabloid"),
            (PageFormat::Ledger, "Ledger"),
        ] {
            let options = PdfOptions {
                format,
                ..PdfOptions::default()
            };
            assert!(weasyprint_page_css(&options).contains(&format!("size: {name}")), "{name}");
        }
        let custom = PdfOptions {
            format: PageFormat::Custom {
                width: "8in".to_string(),
                height: "10in".to_string(),
            },
            ..PdfOptions::default()
        };
        assert!(weasyprint_page_css(&custom).contains("size: 8in 10in"));
        assert!(page_css_format(&PageFormat::Custom {
            width: "1in".to_string(),
            height: "1in".to_string()
        })
        .is_none());
    }

    #[tokio::test]
    async fn weasyprint_profile_features_are_rejected_before_rendering() {
        let options = PdfOptions {
            backend: PdfBackend::ExternalWeasyPrint,
            display_header_footer: false,
            ..PdfOptions::default()
        };
        let metadata = PdfMetadata::new().with_title("T");
        let error = render_html_to_pdf_with_metadata_attachments_and_toc_ua2(
            "<html></html>",
            &options,
            &metadata,
            false,
            false,
            None,
            &[],
            &BTreeMap::new(),
            None,
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("metadata"), "{error}");

        let attachment = PdfAttachment::new("a.txt", "text/plain", b"x".to_vec());
        let error = render_html_to_pdf_with_metadata_attachments_and_toc_ua2(
            "<html></html>",
            &options,
            &PdfMetadata::default(),
            false,
            false,
            None,
            &[attachment],
            &BTreeMap::new(),
            None,
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("attachments"), "{error}");

        let encryption = PdfEncryption::new("user", "owner");
        let error = render_html_to_pdf_with_metadata_attachments_and_toc_ua2(
            "<html></html>",
            &options,
            &PdfMetadata::default(),
            false,
            false,
            None,
            &[],
            &BTreeMap::new(),
            Some(&encryption),
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("encryption"), "{error}");

        let error = render_html_to_pdf("<html dir=\"rtl\"></html>", &options).await.unwrap_err();
        assert!(error.to_string().contains("right-to-left"), "{error}");
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn cross_platform_smoke() {
        let _cleanup = PoolCleanup;
        shutdown_pdf_pool();
        let options = PdfOptions {
            format: PageFormat::Letter,
            ..PdfOptions::default()
        };
        let pdf = render_html_to_pdf("<!doctype html><html><body><h1>Cross-platform PDF</h1></body></html>", &options)
            .await
            .unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(pdf.len() > 1000);
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn renders_a_real_pdf() {
        let _cleanup = PoolCleanup;
        shutdown_pdf_pool();
        let options = PdfOptions::default();
        let pdf = render_html_to_pdf("<!doctype html><html><body><h1>Hello PDF</h1></body></html>", &options)
            .await
            .unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(pdf.len() > 1000);
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn pdf_page_format_is_applied() {
        let _cleanup = PoolCleanup;
        shutdown_pdf_pool();
        let options = PdfOptions {
            format: PageFormat::Letter,
            ..PdfOptions::default()
        };
        let pdf = render_html_to_pdf("<html><body><p>Letter</p></body></html>", &options)
            .await
            .unwrap();
        let document = lopdf::Document::load_mem(&pdf).unwrap();
        let pages = document.get_pages();
        assert_eq!(pages.len(), 1);
        let page_id = *pages.values().next().unwrap();
        let page = document.get_object(page_id).unwrap().as_dict().unwrap();
        let media_box = page.get(b"MediaBox").unwrap().as_array().unwrap();
        let width = media_box[2].as_float().unwrap();
        let height = media_box[3].as_float().unwrap();
        assert!((width - 612.0).abs() < 2.0, "width={width}");
        assert!((height - 792.0).abs() < 2.0, "height={height}");
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn debug_dir_writes_html_png_and_trace() {
        let _cleanup = PoolCleanup;
        let directory = tempfile::tempdir().unwrap();
        let options = PdfOptions {
            debug_dir: Some(directory.path().to_path_buf()),
            ..PdfOptions::default()
        };
        let pdf = render_html_to_pdf("<html><body><p>debug artifact</p></body></html>", &options)
            .await
            .unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        let html = std::fs::read_to_string(directory.path().join("report.html")).unwrap();
        assert!(html.contains("debug artifact"));
        let png = std::fs::read(directory.path().join("report.png")).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        let trace = std::fs::read_to_string(directory.path().join("trace.json")).unwrap();
        assert!(trace.trim_start().starts_with('['));
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn debug_dir_is_cleaned_after_render_failure() {
        let _cleanup = PoolCleanup;
        let directory = tempfile::tempdir().unwrap();
        let options = PdfOptions {
            debug_dir: Some(directory.path().to_path_buf()),
            timeout_ms: Some(1),
            ..PdfOptions::default()
        };
        let error = render_html_to_pdf("<html><body><p>failure</p></body></html>", &options)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("timed out"), "{error}");
        for name in ["report.html", "report.png", "trace.json"] {
            assert!(!directory.path().join(name).exists(), "{name} was not cleaned up");
        }
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium/Chrome installation"]
    async fn network_allowlist_blocks_and_allows() {
        let _cleanup = PoolCleanup;
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicUsize, Ordering};

        fn start_server(hits: Arc<AtomicUsize>) -> (u16, std::thread::JoinHandle<()>) {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            listener.set_nonblocking(true).unwrap();
            let handle = std::thread::spawn(move || {
                let deadline = std::time::Instant::now() + Duration::from_secs(4);
                while std::time::Instant::now() < deadline {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            hits.fetch_add(1, Ordering::SeqCst);
                            let mut buffer = [0u8; 1024];
                            let _ = stream.read(&mut buffer);
                            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        Err(_) => break,
                    }
                }
            });
            (port, handle)
        }

        let blocked_hits = Arc::new(AtomicUsize::new(0));
        let (port, server) = start_server(Arc::clone(&blocked_hits));
        let html = format!("<!doctype html><html><body><img src=\"http://127.0.0.1:{port}/x.png\"></body></html>");
        render_html_to_pdf(&html, &PdfOptions::default()).await.unwrap();
        server.join().unwrap();
        assert_eq!(blocked_hits.load(Ordering::SeqCst), 0);

        let allowed_hits = Arc::new(AtomicUsize::new(0));
        let (port, server) = start_server(Arc::clone(&allowed_hits));
        let html = format!("<!doctype html><html><body><img src=\"http://127.0.0.1:{port}/x.png\"></body></html>");
        let options = PdfOptions {
            allowed_hosts: Some(vec!["127.0.0.1".to_string()]),
            ..PdfOptions::default()
        };
        render_html_to_pdf(&html, &options).await.unwrap();
        server.join().unwrap();
        assert!(allowed_hits.load(Ordering::SeqCst) > 0);
    }
    #[test]
    fn structure_inspection_handles_titles_alts_mcids_and_missing_roots() {
        assert!(inspect_pdf_structure(&minimal_pdf(), None).unwrap().as_array().unwrap().is_empty());
        let mut document = Document::with_version("1.7");
        let grandchild = document.add_object(dictionary! {
            "Type" => "StructElem", "S" => "Span", "K" => Object::Integer(7)
        });
        let child = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "P",
            "T" => Object::String(vec![0xFE, 0xFF, 0x00, 0x41], lopdf::StringFormat::Literal),
            "Alt" => Object::string_literal("alt text"),
            "ActualText" => Object::string_literal("actual"),
            "K" => Object::Array(vec![Object::Integer(0), Object::Reference(grandchild)]),
        });
        let nested = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Figure",
            "K" => Object::Dictionary(dictionary! { "Type" => "MCR", "MCID" => 1 }),
        });
        let root = document.add_object(dictionary! {
            "Type" => "StructTreeRoot",
            "K" => Object::Array(vec![
                Object::Reference(child),
                Object::Reference(nested),
                Object::Integer(2),
                Object::Reference(child),
            ]),
        });
        let catalog = document.add_object(dictionary! {
            "Type" => "Catalog",
            "StructTreeRoot" => Object::Reference(root),
        });
        document.trailer.set("Root", catalog);
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        let tree = inspect_pdf_structure(&bytes, None).unwrap();
        let items = tree.as_array().unwrap();
        assert_eq!(items.len(), 3, "{tree:?}");
        assert_eq!(items[0].get("role").and_then(Value::as_str), Some("P"));
        assert_eq!(items[0].get("title").and_then(Value::as_str), Some("A"));
        assert_eq!(items[0].get("alt").and_then(Value::as_str), Some("alt text"));
        assert_eq!(items[0].get("actual_text").and_then(Value::as_str), Some("actual"));
        let text = structure_text(&tree);
        assert!(text.contains("P \"A\" alt=\"alt text\""), "{text}");
        assert!(text.contains("MCID 7"), "{text}");
        assert!(text.contains("MCID 2"), "{text}");

        let mut invalid = Document::new();
        let catalog = invalid.add_object(dictionary! { "Type" => "Catalog", "StructTreeRoot" => 1 });
        invalid.trailer.set("Root", catalog);
        let mut bytes = Vec::new();
        invalid.save_to(&mut bytes).unwrap();
        assert!(inspect_pdf_structure(&bytes, None).is_err());
        assert_eq!(structure_text(&Value::Array(Vec::new())), "");
        assert_eq!(structure_text(&Value::Int(1)), "");
    }

    #[test]
    fn structure_inspection_reports_the_tree() {
        let pdf = std::fs::read("../../docs/assets/gallery/board_pack-ua.pdf").unwrap();
        let tree = inspect_pdf_structure(&pdf, None).unwrap();
        let items = tree.as_array().unwrap();
        assert!(!items.is_empty());
        assert_eq!(items[0].get("role").and_then(Value::as_str), Some("Document"));
        let text = structure_text(&tree);
        assert!(text.starts_with("Document"), "{text}");
        assert!(text.contains("MCID"), "{text}");
        assert!(inspect_pdf_structure(b"not a pdf", None).is_err());
    }

    #[test]
    fn structure_helpers_cover_links_and_destination_edges() {
        let mut document = Document::with_version("1.7");
        let referenced_dict = document.add_object(dictionary! { "R" => 1 });
        let referenced_int = document.add_object(Object::Integer(7));
        let catalog_dict = dictionary! {
            "Direct" => Object::Dictionary(dictionary! { "D" => 1 }),
            "Ref" => Object::Reference(referenced_dict),
            "Scalar" => Object::Integer(1),
        };
        assert_eq!(existing_dictionary(&document, &catalog_dict, b"Direct").len(), 1);
        assert_eq!(existing_dictionary(&document, &catalog_dict, b"Ref").len(), 1);
        assert!(existing_dictionary(&document, &catalog_dict, b"Scalar").is_empty());
        assert!(existing_dictionary(&document, &catalog_dict, b"Missing").is_empty());

        let nested = document.add_object(dictionary! {
            "Names" => vec![Object::string_literal("found"), Object::Integer(9)]
        });
        let node = dictionary! {
            "Names" => vec![Object::string_literal("odd")],
            "Kids" => vec![
                Object::Reference((9999, 0)),
                Object::Reference(referenced_int),
                Object::Reference(nested),
            ],
        };
        assert_eq!(lookup_name_tree(&document, &node, b"found", 0), Some(Object::Integer(9)));
        assert!(lookup_name_tree(&document, &node, b"nope", 0).is_none());

        let target_dest = Object::Array(vec![Object::Integer(1)]);
        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Dests" => Object::Dictionary(dictionary! { "target" => target_dest }),
        });
        document.trailer.set("Root", catalog_id);
        assert!(named_destination(&document, b"target").is_some());
        assert!(named_destination(&document, b"missing").is_none());
        assert_eq!(destination_array(&document, &Object::Name(b"target".to_vec())).unwrap().len(), 1);
        assert_eq!(
            destination_array(&document, &Object::String(b"target".to_vec(), lopdf::StringFormat::Literal))
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            destination_array(
                &document,
                &Object::Dictionary(dictionary! { "D" => Object::Array(vec![Object::Integer(2)]) })
            )
            .unwrap()
            .len(),
            1
        );
        let array_obj = document.add_object(Object::Array(vec![Object::Integer(3)]));
        assert_eq!(destination_array(&document, &Object::Reference(array_obj)).unwrap().len(), 1);
        let dict_obj = document.add_object(dictionary! { "D" => Object::Array(vec![Object::Integer(4)]) });
        assert_eq!(destination_array(&document, &Object::Reference(dict_obj)).unwrap().len(), 1);
        let int_obj = document.add_object(Object::Integer(5));
        assert!(destination_array(&document, &Object::Reference(int_obj)).is_none());
        assert!(destination_array(&document, &Object::Integer(5)).is_none());

        let page_id = document.add_object(dictionary! {});
        let pages_id = document.new_object_id();
        document
            .get_dictionary_mut(page_id)
            .unwrap()
            .set("Parent", Object::Reference(pages_id));
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![Object::Reference(page_id)],
                "Count" => 1,
            }),
        );
        document
            .get_dictionary_mut(catalog_id)
            .unwrap()
            .set("Pages", Object::Reference(pages_id));
        let link_dest = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Dest" => Object::Name(b"target".to_vec()),
        });
        let link_uri = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "A" => Object::Dictionary(dictionary! { "S" => "URI", "URI" => Object::string_literal("https://example.com") }),
        });
        let link_existing = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Contents" => Object::string_literal("keep"),
            "Dest" => Object::Name(b"target".to_vec()),
        });
        let widget = document.add_object(dictionary! { "Subtype" => "Widget" });
        let no_subtype = document.add_object(dictionary! { "Type" => "Annot" });
        let annots = Object::Array(vec![
            Object::Integer(1),
            Object::Reference((9999, 0)),
            Object::Reference(no_subtype),
            Object::Reference(widget),
            Object::Reference(link_dest),
            Object::Reference(link_uri),
            Object::Reference(link_existing),
        ]);
        document.get_dictionary_mut(page_id).unwrap().set("Annots", annots);
        let mut titles = BTreeMap::new();
        titles.insert("target".to_string(), "Título".to_string());
        apply_link_contents(&mut document, &titles);
        assert_eq!(
            document.get_dictionary(link_dest).unwrap().get(b"Contents").unwrap(),
            &pdf_text_string("Título")
        );
        assert_eq!(
            document
                .get_dictionary(link_uri)
                .unwrap()
                .get(b"Contents")
                .unwrap()
                .as_str()
                .unwrap(),
            b"https://example.com"
        );
        assert_eq!(
            document
                .get_dictionary(link_existing)
                .unwrap()
                .get(b"Contents")
                .unwrap()
                .as_str()
                .unwrap(),
            b"keep"
        );

        let map = DestinationMap {
            page_first: HashMap::from([(page_id, link_dest)]),
            mcid_elements: HashMap::from([((page_id, 0), link_dest), ((page_id, 1), link_uri)]),
            mcid_positions: HashMap::from([((page_id, 0), 10.0), ((page_id, 1), 20.0)]),
            fallback: widget,
        };
        let destination_at = |y: i64| {
            Object::Array(vec![
                Object::Reference(page_id),
                Object::Name(b"XYZ".to_vec()),
                Object::Integer(0),
                Object::Integer(y),
                Object::Integer(0),
            ])
        };
        // A destination y is the top of the target block: the nearest baseline at
        // or below it wins over a line that sits above the target.
        let converted = structure_destination(&document, &destination_at(19), &map).unwrap();
        assert_eq!(converted.as_array().unwrap()[0].as_reference().unwrap(), link_dest);
        let converted = structure_destination(&document, &destination_at(21), &map).unwrap();
        assert_eq!(converted.as_array().unwrap()[0].as_reference().unwrap(), link_uri);
        let preferred = structure_destination_with_preferred(&document, &destination_at(21), &map, Some(widget)).unwrap();
        assert_eq!(preferred.as_array().unwrap()[0].as_reference().unwrap(), widget);
        let fallback_dest = Object::Array(vec![Object::Reference(page_id), Object::Name(b"Fit".to_vec())]);
        assert_eq!(
            structure_destination(&document, &fallback_dest, &map).unwrap().as_array().unwrap()[0]
                .as_reference()
                .unwrap(),
            link_dest
        );
    }

    #[test]
    fn structure_helpers_cover_tables_outlines_figures_and_text_positions() {
        let mut document = Document::with_version("1.7");
        let cell = document.add_object(dictionary! { "Type" => "StructElem", "S" => "TD" });
        let row = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "TR",
            "K" => vec![Object::Reference(cell)],
        });
        let wide_cell = document.add_object(dictionary! { "Type" => "StructElem", "S" => "TD" });
        let wide_row = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "TR",
            "K" => vec![Object::Reference(cell), Object::Reference(wide_cell)],
        });
        let head = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "THead",
            "K" => vec![Object::Reference(row)],
        });
        let body = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "TBody",
            "K" => vec![Object::Reference(wide_row)],
        });
        let span = document.add_object(dictionary! { "Type" => "StructElem", "S" => "Span" });
        let table = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Table",
            "K" => vec![
                Object::Integer(1),
                Object::Reference(head),
                Object::Reference(body),
                Object::Reference(span),
            ],
        });
        let mut rows = Vec::new();
        collect_table_rows(&document, table, &mut rows, 0);
        assert_eq!(rows, vec![row, wide_row]);
        let mut ignored = Vec::new();
        collect_table_rows(&document, table, &mut ignored, 5);
        assert!(ignored.is_empty());

        let document_element = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Document",
            "K" => vec![Object::Reference(table)],
        });
        pad_table_rows(&mut document, document_element, &mut HashSet::new(), 0).unwrap();
        let row_items = structure_k(&document, row);
        assert_eq!(row_items.len(), 2);
        let new_cell = row_items[1].as_reference().unwrap();
        assert_eq!(structure_kind(&document, new_cell).as_deref(), Some(b"TD".as_slice()));

        let early_table = document.add_object(dictionary! { "Type" => "StructElem", "S" => "Table" });
        let mut visited = HashSet::new();
        assert!(flatten_non_struct(&mut document, early_table, &mut visited, MAX_STRUCTURE_DEPTH + 1).is_ok());
        assert!(visited.is_empty());
        assert!(repair_content_items(&mut document, early_table, &mut visited, MAX_STRUCTURE_DEPTH + 1).is_ok());
        assert!(pad_table_rows(&mut document, early_table, &mut visited, MAX_STRUCTURE_DEPTH + 1).is_ok());
        fix_parent_entries(&mut document, early_table, &mut visited, MAX_STRUCTURE_DEPTH + 1);
        visited.insert(early_table);
        assert!(flatten_non_struct(&mut document, early_table, &mut visited, 0).is_ok());

        let item2 = document.new_object_id();
        let item1 = document.new_object_id();
        document
            .objects
            .insert(item1, Object::Dictionary(dictionary! { "Next" => Object::Reference(item2) }));
        document
            .objects
            .insert(item2, Object::Dictionary(dictionary! { "Next" => Object::Reference(item1) }));
        let outlines = document.add_object(dictionary! { "First" => Object::Reference(item1) });
        let mut items = Vec::new();
        let mut visited = HashSet::new();
        collect_outline_items(&document, outlines, &mut items, &mut visited, 0);
        assert_eq!(items, vec![item1, item2]);
        let mut early_items = Vec::new();
        collect_outline_items(&document, outlines, &mut early_items, &mut HashSet::new(), MAX_STRUCTURE_DEPTH + 1);
        assert!(early_items.is_empty());

        let inherited = document.add_object(dictionary! { "Alt" => Object::string_literal("Inherited") });
        let figure = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Figure",
            "K" => vec![Object::Reference(inherited)],
        });
        let figure_with_alt = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Figure",
            "Alt" => Object::string_literal("Keep"),
        });
        let plain_figure = document.add_object(dictionary! { "Type" => "StructElem", "S" => "Figure" });
        let root_element = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Document",
            "K" => vec![
                Object::Reference(figure),
                Object::Reference(figure_with_alt),
                Object::Reference(plain_figure),
            ],
        });
        let mut visited = HashSet::new();
        ensure_figure_alt(&mut document, root_element, &mut visited, 0);
        assert_eq!(
            document.get_dictionary(figure).unwrap().get(b"Alt").unwrap().as_str().unwrap(),
            b"Inherited"
        );
        assert_eq!(
            document
                .get_dictionary(figure_with_alt)
                .unwrap()
                .get(b"Alt")
                .unwrap()
                .as_str()
                .unwrap(),
            b"Keep"
        );
        assert_eq!(
            document
                .get_dictionary(plain_figure)
                .unwrap()
                .get(b"Alt")
                .unwrap()
                .as_str()
                .unwrap(),
            b"Figure"
        );
        ensure_figure_alt(&mut document, root_element, &mut visited, MAX_STRUCTURE_DEPTH + 1);

        let content = Content {
            operations: vec![
                Operation::new("BDC", vec![Object::Name(b"P".to_vec()), dictionary! { "MCID" => 0 }.into()]),
                Operation::new("Tm", vec![1.into(), 0.into(), 0.into(), 1.into(), 0.into(), Object::Integer(100)]),
                Operation::new("Tj", vec![Object::string_literal("a")]),
                Operation::new("Td", vec![Object::Integer(0), Object::Integer(-20)]),
                Operation::new("Tj", vec![Object::string_literal("b")]),
                Operation::new("EMC", Vec::new()),
                Operation::new("BMC", vec![Object::Name(b"Artifact".to_vec())]),
                Operation::new("Tm", vec![1.into(), 0.into(), 0.into(), 1.into(), 0.into(), Object::Integer(10)]),
                Operation::new("Tj", vec![Object::string_literal("c")]),
                Operation::new("EMC", Vec::new()),
                Operation::new("BDC", vec![Object::Name(b"P".to_vec()), dictionary! { "MCID" => 1 }.into()]),
                Operation::new("Tm", vec![1.into(), 0.into(), 0.into(), 1.into(), 0.into(), Object::Integer(40)]),
                Operation::new("TJ", vec![Object::Array(vec![Object::string_literal("d")])]),
                Operation::new("EMC", Vec::new()),
            ],
        }
        .encode()
        .unwrap();
        let content_id = document.add_object(Stream::new(dictionary! {}, content));
        let pages_id = document.new_object_id();
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![Object::Integer(0), Object::Integer(0), Object::Integer(100), Object::Integer(100)],
            "Contents" => Object::Reference(content_id),
        });
        let invalid_content = document.add_object(Stream::new(dictionary! {}, vec![0xff]));
        let invalid_page = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => Object::Reference(invalid_content),
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![Object::Reference(page_id), Object::Reference(invalid_page)],
                "Count" => 2,
            }),
        );
        let mut positions = page_text_positions(&document, page_id);
        positions.sort_by_key(|(mcid, _)| *mcid);
        assert_eq!(positions, vec![(0, 80.0), (1, 40.0)]);
        assert!(page_text_positions(&document, invalid_page).is_empty());
    }

    #[test]
    fn structure_destinations_convert_link_annotations_and_edges() {
        let mut document = Document::with_version("1.7");
        let pages_id = document.new_object_id();
        let page_id = document.new_object_id();
        let link_dest = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Dest" => Object::Array(vec![
                Object::Reference(page_id),
                Object::Name(b"XYZ".to_vec()),
                Object::Integer(0),
                Object::Integer(20),
                Object::Integer(0),
            ]),
        });
        let link_action = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "A" => Object::Dictionary(dictionary! {
                "S" => "GoTo",
                "D" => Object::Array(vec![
                    Object::Reference(page_id),
                    Object::Name(b"FitH".to_vec()),
                    Object::Integer(10),
                ]),
            }),
        });
        let link_uri = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "A" => Object::Dictionary(dictionary! {
                "S" => "URI",
                "URI" => Object::string_literal("https://example.com"),
            }),
        });
        let widget = document.add_object(dictionary! { "Subtype" => "Widget" });
        let no_subtype = document.add_object(dictionary! { "Type" => "Annot" });
        document.objects.insert(
            page_id,
            Object::Dictionary(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![Object::Integer(0), Object::Integer(0), Object::Integer(100), Object::Integer(100)],
                "Annots" => vec![
                    Object::Integer(1),
                    Object::Reference((9999, 0)),
                    Object::Reference(no_subtype),
                    Object::Reference(widget),
                    Object::Reference(link_dest),
                    Object::Reference(link_action),
                    Object::Reference(link_uri),
                ],
            }),
        );
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![Object::Reference(page_id)],
                "Count" => 1,
            }),
        );
        let paragraph = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "P",
            "Pg" => Object::Reference(page_id),
            "K" => Object::Array(vec![Object::Dictionary(dictionary! { "Type" => "MCR", "MCID" => 0 })]),
        });
        let document_element = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "Document",
            "Pg" => Object::Reference(page_id),
            "K" => Object::Reference(paragraph),
        });
        let struct_root = document.add_object(dictionary! {
            "Type" => "StructTreeRoot",
            "K" => Object::Reference(document_element),
        });
        let catalog = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
            "StructTreeRoot" => Object::Reference(struct_root),
        });
        document.trailer.set("Root", catalog);

        apply_structure_destinations(&mut document).unwrap();
        let converted = document.get_dictionary(link_dest).unwrap().get(b"Dest").unwrap();
        assert!(converted.as_array().unwrap()[0].as_reference().is_ok());
        let action = document.get_dictionary(link_action).unwrap().get(b"A").unwrap().as_dict().unwrap();
        assert!(action.get(b"D").unwrap().as_array().unwrap()[0].as_reference().is_ok());
        let uri_action = document.get_dictionary(link_uri).unwrap().get(b"A").unwrap().as_dict().unwrap();
        assert_eq!(uri_action.get(b"S").unwrap().as_name().unwrap(), b"URI");
    }

    #[test]
    fn inspection_covers_encryption_deep_trees_and_missing_children() {
        assert!(inspect_pdf_security(b"not a pdf", None)
            .unwrap_err()
            .to_string()
            .contains("cannot parse the PDF"));
        assert!(inspect_pdf_structure(b"not a pdf", None).is_err());

        let mut document = Document::load_mem(&minimal_pdf()).unwrap();
        apply_encryption(&mut document, &PdfEncryption::new("user", "owner")).unwrap();
        let mut encrypted = Vec::new();
        document.save_to(&mut encrypted).unwrap();
        assert!(inspect_pdf_structure(&encrypted, Some("wrong")).is_err());
        assert_eq!(inspect_pdf_structure(&encrypted, Some("user")).unwrap(), Value::Array(Vec::new()));

        let mut deep = Document::with_version("1.7");
        let mut child = deep.add_object(dictionary! { "Type" => "StructElem", "S" => "P" });
        for _ in 0..260 {
            child = deep.add_object(dictionary! {
                "Type" => "StructElem",
                "S" => "P",
                "K" => Object::Reference(child),
            });
        }
        let root = deep.add_object(dictionary! { "Type" => "StructTreeRoot", "K" => Object::Reference(child) });
        let catalog = deep.add_object(dictionary! { "Type" => "Catalog", "StructTreeRoot" => Object::Reference(root) });
        deep.trailer.set("Root", catalog);
        let mut bytes = Vec::new();
        deep.save_to(&mut bytes).unwrap();
        assert!(inspect_pdf_structure(&bytes, None)
            .unwrap_err()
            .to_string()
            .contains("nested too deeply"));

        let mut document = Document::with_version("1.7");
        let integer_object = document.add_object(Object::Integer(5));
        let string_object = document.add_object(Object::String(vec![0xFE, 0xFF, 0x00], lopdf::StringFormat::Literal));
        let child = document.add_object(dictionary! {
            "Type" => "StructElem",
            "S" => "P",
            "K" => Object::Integer(3),
            "T" => Object::Integer(5),
        });
        let root = document.add_object(dictionary! {
            "Type" => "StructTreeRoot",
            "K" => Object::Array(vec![
                Object::Reference(child),
                Object::Reference((9999, 0)),
                Object::Reference(integer_object),
                Object::Reference(string_object),
                Object::String(vec![0xFE, 0xFF, 0x00, 0x41], lopdf::StringFormat::Literal),
                Object::Integer(4),
                Object::Name(b"junk".to_vec()),
                Object::Dictionary(dictionary! {
                    "S" => "BibEntry",
                    "T" => Object::String(vec![0xFE, 0xFF, 0x00], lopdf::StringFormat::Literal),
                }),
            ]),
        });
        let catalog = document.add_object(dictionary! {
            "Type" => "Catalog",
            "StructTreeRoot" => Object::Reference(root),
        });
        document.trailer.set("Root", catalog);
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        let tree = inspect_pdf_structure(&bytes, None).unwrap();
        let items = tree.as_array().unwrap();
        assert_eq!(items.len(), 4, "{tree:?}");
        assert_eq!(items[0].get("role").and_then(Value::as_str), Some("P"));
        assert!(items[0].get("title").is_none(), "{tree:?}");
        assert_eq!(items[3].get("title").and_then(Value::as_str), Some("\0"));

        let mut font_document = Document::with_version("1.7");
        let first = font_document.add_object(dictionary! { "BaseFont" => "FirstDescendant" });
        let stream = font_document.add_object(Stream::new(dictionary! {}, vec![1u8; 4]));
        let descriptor = font_document.add_object(dictionary! {
            "FontFile2" => Object::Reference(stream),
        });
        let second = font_document.add_object(dictionary! {
            "BaseFont" => "SecondDescendant",
            "FontDescriptor" => Object::Reference(descriptor),
        });
        let font = dictionary! {
            "Type" => "Font",
            "Subtype" => "Type0",
            "DescendantFonts" => vec![Object::Reference(first), Object::Reference(second)],
        };
        let (name, file) = audit_type0_font(&font_document, &font);
        assert_eq!(name, "FirstDescendant");
        assert_eq!(file.as_deref(), Some("FontFile2"));
    }
}
