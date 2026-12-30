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
    attachments: true,
    encryption: true,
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
mod tests;
