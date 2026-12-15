//! External WeasyPrint shim.

use super::*;

#[cfg(feature = "weasyprint-cli")]
pub(super) struct TempWorkspace(PathBuf);

#[cfg(feature = "weasyprint-cli")]
impl TempWorkspace {
    pub(super) fn new() -> Result<Self, PdfError> {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default();
        let directory = std::env::temp_dir().join(format!("isis-report-{}-{unique}", std::process::id()));
        std::fs::create_dir_all(&directory).map_err(|error| PdfError::Message(format!("Cannot create a temporary directory: {error}")))?;
        Ok(Self(directory))
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(feature = "weasyprint-cli")]
impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) async fn render_weasyprint(html: &str, options: &PdfOptions) -> Result<Vec<u8>, PdfError> {
    #[cfg(not(feature = "weasyprint-cli"))]
    {
        let _ = (html, options);
        Err(PdfError::Message(
            "WeasyPrint backend requires the 'weasyprint-cli' feature and a weasyprint binary".to_string(),
        ))
    }
    #[cfg(feature = "weasyprint-cli")]
    {
        if html.to_lowercase().contains("dir=\"rtl\"") || html.to_lowercase().contains("dir='rtl'") {
            return Err(PdfError::Message(
                "WeasyPrint backend does not support right-to-left documents (meta.direction='rtl'); use the Chromium backend".to_string(),
            ));
        }
        if options.allowed_hosts.as_ref().is_some_and(|hosts| !hosts.is_empty()) {
            return Err(PdfError::Message(
                "WeasyPrint backend does not support allowed_hosts; external resources are blocked".to_string(),
            ));
        }
        if options.debug_dir.is_some() {
            return Err(PdfError::Message(
                "WeasyPrint backend does not support debug_dir (Playwright-specific artifacts)".to_string(),
            ));
        }
        if options.page_ranges.is_some() || options.scale.is_some() || options.timeout_ms.is_some() {
            return Err(PdfError::Message(
                "WeasyPrint backend does not support page_ranges, scale or timeout".to_string(),
            ));
        }
        if options.header_template.is_some() || options.footer_template.is_some() {
            return Err(PdfError::Message(
                "WeasyPrint backend does not support header_template/footer_template".to_string(),
            ));
        }
        if options.display_header_footer {
            return Err(PdfError::Message(
                "WeasyPrint backend does not support Playwright header/footer templates".to_string(),
            ));
        }
        if html.contains("http://") || html.contains("https://") {
            return Err(PdfError::Message(
                "WeasyPrint backend blocks external resources; use data URIs".to_string(),
            ));
        }
        let directory = TempWorkspace::new()?;
        let html_path = directory.path().join("report.html");
        let pdf_path = directory.path().join("report.pdf");
        std::fs::write(&html_path, html).map_err(|error| PdfError::Message(format!("Cannot write the temporary HTML: {error}")))?;
        let (width, height) = match (&options.width, &options.height) {
            (Some(width), Some(height)) => (width.clone(), height.clone()),
            _ => match &options.format {
                PageFormat::Custom { width, height } => (width.clone(), height.clone()),
                other => {
                    let (width, height) = other.inches().unwrap_or((8.27, 11.69));
                    (format!("{width}in"), format!("{height}in"))
                }
            },
        };
        let orientation = if options.landscape { " landscape" } else { "" };
        let margin = format!(
            "{} {} {} {}",
            options.margin.top, options.margin.right, options.margin.bottom, options.margin.left
        );
        let css = format!("@page {{ size: {width} {height}{orientation}; margin: {margin}; }}");
        let css_path = directory.path().join("page.css");
        std::fs::write(&css_path, css).map_err(|error| PdfError::Message(format!("Cannot write the temporary CSS: {error}")))?;
        let status = tokio::process::Command::new("weasyprint")
            .arg("-s")
            .arg(&css_path)
            .arg(&html_path)
            .arg(&pdf_path)
            .status()
            .await
            .map_err(|error| PdfError::Message(format!("Cannot run weasyprint: {error}")))?;
        if !status.success() {
            return Err(PdfError::Message(format!("weasyprint exited with status {status}")));
        }
        std::fs::read(&pdf_path).map_err(|error| PdfError::Message(format!("Cannot read the WeasyPrint PDF: {error}")))
    }
}
