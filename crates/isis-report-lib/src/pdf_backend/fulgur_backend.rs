//! Experimental pure-Rust HTML to PDF backend (fulgur + Blitz + Krilla).
//!
//! This is the spike described in the book: it covers HTML/CSS rendering and
//! page setup. PDF/UA-1 metadata/artifact post-processing is applied through the
//! shared lopdf pipeline; PDF/A, PDF/UA-2, attachments and encryption still
//! require the Chromium backend.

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
    let caps = super::FULGUR_CAPABILITIES;
    if !request.attachments.is_empty() && !caps.attachments {
        return Err(unsupported("attachments"));
    }
    if request.encryption.is_some() && !caps.encryption {
        return Err(unsupported("encryption"));
    }
    validate_attachments(&[], request.pdf_a)?;
    if options.allowed_hosts.as_ref().is_some_and(|hosts| !hosts.is_empty()) && !caps.allowed_hosts {
        return Err(unsupported("allowed_hosts (it is offline by design)"));
    }
    if (options.page_ranges.is_some() || options.scale.is_some() || options.timeout_ms.is_some())
        && (!caps.page_ranges || !caps.scale || !caps.timeout)
    {
        return Err(unsupported("page_ranges, scale or timeout"));
    }
    if options.debug_dir.is_some() && !caps.debug_dir {
        return Err(unsupported("debug_dir"));
    }
    if (options.header_template.is_some() || options.footer_template.is_some()) && !caps.header_footer_templates {
        return Err(unsupported("header_template/footer_template"));
    }
    let metadata = request.metadata;
    let tagged = options.tagged || options.outline || request.pdf_ua || request.pdf_ua2 || request.pdf_a.is_some();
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
        .tagged(tagged)
        // PDF/UA conformance is applied by the shared post-processing; fulgur's
        // own UA validator rejects some valid report structures (e.g. empty
        // optional headings) before we can normalize them.
        .pdf_ua(false);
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
                .map(str::to_owned),
        );
    }
    if let Some(creator) = &metadata.creator {
        builder = builder.creator(creator.clone());
    }

    let pdf = builder
        .build()
        .render(request.html)
        .map_err(|error| PdfError::Message(error.to_string()))?;
    apply_pdf_metadata_with_toc_ua2(
        pdf,
        metadata,
        request.pdf_ua,
        request.pdf_ua2,
        tagged,
        request.pdf_a,
        &[],
        request.toc,
        None,
    )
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
    fn pdf_ua_output_is_post_processed() {
        let options = PdfOptions::default();
        let metadata = PdfMetadata::new().with_title("Hello").with_language("en-US");
        let toc = BTreeMap::new();
        let request = PdfRenderRequest {
            html: "<h1>Hello</h1><p>World</p>",
            options: &options,
            metadata: &metadata,
            pdf_ua: true,
            pdf_ua2: false,
            pdf_a: None,
            attachments: &[],
            toc: &toc,
            encryption: None,
        };
        let pdf = render(request).unwrap();
        let doc = lopdf::Document::load_mem(&pdf).unwrap();
        let catalog = doc.catalog().unwrap();
        assert!(catalog.get(b"StructTreeRoot").is_ok());
        assert!(catalog.get(b"MarkInfo").is_ok());
        assert!(catalog.get(b"Lang").is_ok());
        for (_, page_id) in doc.get_pages() {
            let decoded = lopdf::content::Content::decode(&doc.get_page_content(page_id)).unwrap();
            let mut depth = 0i32;
            for op in &decoded.operations {
                match op.operator.as_str() {
                    "BDC" | "BMC" => depth += 1,
                    "EMC" => depth -= 1,
                    _ => assert!(depth > 0, "untagged operator {:?} on page {page_id:?}", op.operator),
                }
            }
        }
    }

    #[test]
    fn conformance_profiles_use_shared_post_processing() {
        let options = PdfOptions::default();
        let metadata = PdfMetadata::new().with_title("Hello").with_language("en-US");
        let toc = BTreeMap::new();
        let base = PdfRenderRequest {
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

        let pdf_a = render(PdfRenderRequest {
            pdf_a: Some(PdfAConformance::A2b),
            ..base
        })
        .unwrap();
        assert!(pdf_a.starts_with(b"%PDF-"));

        let ua2 = render(PdfRenderRequest { pdf_ua2: true, ..base }).unwrap();
        let doc = lopdf::Document::load_mem(&ua2).unwrap();
        assert_eq!(doc.version, "2.0");
    }

    #[test]
    fn maps_page_sizes_and_builder_metadata() {
        for format in [
            PageFormat::A0,
            PageFormat::A3,
            PageFormat::A4,
            PageFormat::A5,
            PageFormat::Letter,
            PageFormat::Legal,
            PageFormat::Ledger,
            PageFormat::Custom {
                width: "8in".to_string(),
                height: "10in".to_string(),
            },
            PageFormat::Custom {
                width: "bad".to_string(),
                height: "bad".to_string(),
            },
        ] {
            let options = PdfOptions {
                format,
                ..PdfOptions::default()
            };
            let size = page_size(&options);
            assert!(size.width > 0.0 && size.height > 0.0, "{size:?}");
        }
        assert_eq!(margin_points("1in"), 72.0);
        assert_eq!(margin_points("bad"), 0.0);

        let options = PdfOptions {
            format: PageFormat::Custom {
                width: "8in".to_string(),
                height: "10in".to_string(),
            },
            landscape: true,
            outline: true,
            tagged: true,
            margin: Margins {
                top: "0.5in".to_string(),
                right: "0.25in".to_string(),
                bottom: "0.75in".to_string(),
                left: "1in".to_string(),
            },
            ..PdfOptions::default()
        };
        let metadata = PdfMetadata::new()
            .with_title("Title")
            .with_author("Author")
            .with_language("en-US")
            .with_subject("Subject")
            .with_keywords(" one, two ,, three ")
            .with_creator("Creator");
        let toc = BTreeMap::new();
        let request = PdfRenderRequest {
            html: "<h1>Hello</h1>",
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
        assert!(pdf.starts_with(b"%PDF-"));
    }

    #[test]
    fn rejects_unsupported_render_options() {
        #[allow(clippy::too_many_arguments)]
        fn check(
            options: &PdfOptions,
            metadata: &PdfMetadata,
            toc: &BTreeMap<String, String>,
            pdf_ua2: bool,
            attachments: &[PdfAttachment],
            encryption: Option<&PdfEncryption>,
            expected: &str,
        ) {
            let request = PdfRenderRequest {
                html: "<p>x</p>",
                options,
                metadata,
                pdf_ua: false,
                pdf_ua2,
                pdf_a: None,
                attachments,
                toc,
                encryption,
            };
            let error = render(request).unwrap_err();
            assert!(error.to_string().contains(expected), "{expected}: {error}");
        }

        let metadata = PdfMetadata::default();
        let toc = BTreeMap::new();
        let base = PdfOptions::default();
        // PDF/UA-2 is now post-processed instead of rejected by the backend.
        let attachment = PdfAttachment::new("a.txt", "text/plain", b"x".to_vec());
        check(&base, &metadata, &toc, false, &[attachment], None, "attachments");
        let encryption = PdfEncryption::new("user", "owner");
        check(&base, &metadata, &toc, false, &[], Some(&encryption), "encryption");
        let hosts = PdfOptions {
            allowed_hosts: Some(vec!["example.com".to_string()]),
            ..PdfOptions::default()
        };
        check(&hosts, &metadata, &toc, false, &[], None, "allowed_hosts");
        let ranges = PdfOptions {
            page_ranges: Some("1-2".to_string()),
            ..PdfOptions::default()
        };
        check(&ranges, &metadata, &toc, false, &[], None, "page_ranges");
        let scale = PdfOptions {
            scale: Some(0.5),
            ..PdfOptions::default()
        };
        check(&scale, &metadata, &toc, false, &[], None, "scale");
        let timeout = PdfOptions {
            timeout_ms: Some(10),
            ..PdfOptions::default()
        };
        check(&timeout, &metadata, &toc, false, &[], None, "timeout");
        let debug = PdfOptions {
            debug_dir: Some(std::path::PathBuf::from("target/fulgur-debug")),
            ..PdfOptions::default()
        };
        check(&debug, &metadata, &toc, false, &[], None, "debug_dir");
        let header = PdfOptions {
            header_template: Some("<span>H</span>".to_string()),
            ..PdfOptions::default()
        };
        check(&header, &metadata, &toc, false, &[], None, "header_template");
        let footer = PdfOptions {
            footer_template: Some("<span>F</span>".to_string()),
            ..PdfOptions::default()
        };
        check(&footer, &metadata, &toc, false, &[], None, "footer_template");
    }
}
