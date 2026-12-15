//! Experimental pure-Rust HTML to PDF backend (fulgur + Blitz + Krilla).
//!
//! This is the spike described in the book: it covers HTML/CSS rendering and
//! page setup, but not the PDF conformance post-processing (PDF/A, PDF/UA-2,
//! attachments or encryption), which still runs on Chromium output.

use super::*;

/// Pure-Rust renderer backed by [fulgur](https://crates.io/crates/fulgur).
#[derive(Debug, Clone, Copy, Default)]
pub struct FulgurRenderer;

impl PdfRenderer for FulgurRenderer {
    fn render_async<'a>(&'a self, request: PdfRenderRequest<'a>) -> PdfRenderFuture<'a> {
        Box::pin(async move { render_fulgur(request) })
    }
}

fn unsupported(what: &str) -> PdfError {
    PdfError::Message(format!("fulgur backend does not support {what}; use the Chromium backend"))
}

fn page_size(options: &PdfOptions) -> fulgur::PageSize {
    match &options.format {
        PageFormat::A3 => fulgur::PageSize::A3,
        PageFormat::A4 => fulgur::PageSize::A4,
        PageFormat::A5 => fulgur::PageSize::A5,
        PageFormat::Letter => fulgur::PageSize::LETTER,
        PageFormat::Legal => fulgur::PageSize::LEGAL,
        PageFormat::Ledger => fulgur::PageSize::LEDGER,
        other => {
            let (width, height) = other.inches().unwrap_or((8.27, 11.69));
            fulgur::PageSize {
                width: (width * 72.0) as f32,
                height: (height * 72.0) as f32,
            }
        }
    }
}

fn margin_points(margin: &str) -> f32 {
    (margin_inches(margin).unwrap_or(0.0) * 72.0) as f32
}

fn render_fulgur(request: PdfRenderRequest<'_>) -> Result<Vec<u8>, PdfError> {
    let options = request.options;
    if request.pdf_a.is_some() {
        return Err(unsupported("PDF/A"));
    }
    if request.pdf_ua2 {
        return Err(unsupported("PDF/UA-2"));
    }
    if !request.attachments.is_empty() {
        return Err(unsupported("attachments"));
    }
    if request.encryption.is_some() {
        return Err(unsupported("encryption"));
    }
    if options.allowed_hosts.as_ref().is_some_and(|hosts| !hosts.is_empty()) {
        return Err(unsupported("allowed_hosts (it is offline by design)"));
    }
    if options.page_ranges.is_some() || options.scale.is_some() || options.timeout_ms.is_some() {
        return Err(unsupported("page_ranges, scale or timeout"));
    }
    if options.debug_dir.is_some() {
        return Err(unsupported("debug_dir"));
    }
    if options.header_template.is_some() || options.footer_template.is_some() {
        return Err(unsupported("header_template/footer_template"));
    }

    let metadata = request.metadata;
    let mut builder = fulgur::Engine::builder()
        .page_size(page_size(options))
        .margin(fulgur::Margin {
            top: margin_points(&options.margin.top),
            right: margin_points(&options.margin.right),
            bottom: margin_points(&options.margin.bottom),
            left: margin_points(&options.margin.left),
        })
        .landscape(options.landscape)
        .bookmarks(options.outline)
        .tagged(request.pdf_ua || options.tagged)
        .pdf_ua(request.pdf_ua);
    if let Some(title) = &metadata.title {
        builder = builder.title(title.clone());
    }
    if let Some(author) = &metadata.author {
        builder = builder.author(author.clone());
    }
    if let Some(language) = &metadata.language {
        builder = builder.lang(language.clone());
    }
    if let Some(subject) = &metadata.subject {
        builder = builder.description(subject.clone());
    }
    if let Some(keywords) = &metadata.keywords {
        builder = builder.keywords(
            keywords
                .split(',')
                .map(str::trim)
                .filter(|keyword| !keyword.is_empty())
                .map(str::to_string),
        );
    }
    if let Some(creator) = &metadata.creator {
        builder = builder.creator(creator.clone());
    }

    builder
        .build()
        .render(request.html)
        .map_err(|error| PdfError::Message(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(request: PdfRenderRequest<'_>) -> Result<Vec<u8>, PdfError> {
        futures::executor::block_on(FulgurRenderer.render_async(request))
    }

    #[test]
    fn renders_a_simple_document() {
        let options = PdfOptions::default();
        let metadata = PdfMetadata::default();
        let toc = BTreeMap::new();
        let request = PdfRenderRequest {
            html: "<h1>Hello</h1><p>World</p>",
            options: &options,
            metadata: &metadata,
            pdf_ua: false,
            pdf_ua2: false,
            pdf_a: None,
            attachments: &[],
            toc: &toc,
            encryption: None,
        };
        let pdf = render(request).unwrap();
        assert!(pdf.starts_with(b"%PDF-"), "expected a PDF, got {:?}", &pdf[..pdf.len().min(8)]);
    }

    #[test]
    fn rejects_the_conformance_profiles() {
        let options = PdfOptions::default();
        let metadata = PdfMetadata::default();
        let toc = BTreeMap::new();
        let request = PdfRenderRequest {
            html: "<p>x</p>",
            options: &options,
            metadata: &metadata,
            pdf_ua: false,
            pdf_ua2: false,
            pdf_a: Some(PdfAConformance::A1b),
            attachments: &[],
            toc: &toc,
            encryption: None,
        };
        let error = render(request).unwrap_err();
        assert!(error.to_string().contains("PDF/A"), "{error}");
    }
}
