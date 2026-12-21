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

pub(super) fn validate_weasyprint_options(options: &PdfOptions) -> Result<(), PdfError> {
    for (key, present) in [
        ("page_ranges", options.page_ranges.is_some()),
        ("scale", options.scale.is_some()),
        ("timeout", options.timeout_ms.is_some()),
    ] {
        if present {
            return Err(PdfError::Message(format!("WeasyPrint backend does not support PDF option {key:?}")));
        }
    }
    if options.display_header_footer {
        return Err(PdfError::Message(
            "WeasyPrint backend does not support Playwright header/footer templates".to_string(),
        ));
    }
    if options.header_template.is_some() || options.footer_template.is_some() {
        return Err(PdfError::Message(
            "WeasyPrint backend does not support header_template/footer_template".to_string(),
        ));
    }
    if options.prefer_css_page_size {
        return Err(PdfError::Message(
            "WeasyPrint backend does not support prefer_css_page_size".to_string(),
        ));
    }
    if !options.print_background {
        return Err(PdfError::Message(
            "WeasyPrint backend does not support print_background=False".to_string(),
        ));
    }
    if options.width.is_some() != options.height.is_some() {
        return Err(PdfError::Message("PDF width and height must be provided together".to_string()));
    }
    Ok(())
}

fn css_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn percent_encode_svg(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len() * 2);
    for byte in svg.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b'/') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub(super) fn page_css_format(format: &PageFormat) -> Option<&'static str> {
    match format {
        PageFormat::A0 => Some("A0"),
        PageFormat::A1 => Some("A1"),
        PageFormat::A2 => Some("A2"),
        PageFormat::A3 => Some("A3"),
        PageFormat::A4 => Some("A4"),
        PageFormat::A5 => Some("A5"),
        PageFormat::A6 => Some("A6"),
        PageFormat::Letter => Some("Letter"),
        PageFormat::Legal => Some("Legal"),
        PageFormat::Tabloid => Some("Tabloid"),
        PageFormat::Ledger => Some("Ledger"),
        PageFormat::Custom { .. } => None,
    }
}

/// Build the `@page` CSS and helper stylesheets for the WeasyPrint shim.
pub(super) fn weasyprint_page_css(options: &PdfOptions) -> String {
    let size = match (&options.width, &options.height) {
        (Some(width), Some(height)) => format!("{width} {height}"),
        _ => match &options.format {
            PageFormat::Custom { width, height } => format!("{width} {height}"),
            format => page_css_format(format).unwrap_or("A4").to_string(),
        },
    };
    let orientation = if options.landscape { " landscape" } else { "" };
    let margin = format!(
        "{} {} {} {}",
        options.margin.top, options.margin.right, options.margin.bottom, options.margin.left
    );
    let footer_style = "font-family: sans-serif; font-size: 10px; color: #6b7280; vertical-align: top;";
    let logo = percent_encode_svg(crate::pdf::FOOTER_LOGO);
    let mut css = format!(
        "@page {{ size: {size}{orientation}; margin: {margin}; @bottom-center {{ content: \"Page \" counter(page) \" of \" counter(pages); {footer_style} }} @bottom-right {{ content: \"powered by\"; background-image: url(\"data:image/svg+xml,{logo}\"); background-repeat: no-repeat; background-position: right 24px top; background-size: 28px 28px; padding-right: 52px; {footer_style} }}"
    );
    if let Some(left) = options.weasyprint_footer_left.as_deref().filter(|text| !text.is_empty()) {
        css.push_str(&format!(
            " @bottom-left {{ content: \"{}\"; padding-left: 0.25in; {footer_style} }}",
            css_string(left)
        ));
    }
    css.push_str(" }\n");
    css.push_str("hr.divider, hr.divider-table { border: 0; border-top: 1px solid #f1f1f1; }\n");
    if !options.outline {
        css.push_str("h1, h2, h3, h4, h5, h6 { bookmark-level: none; }\n");
    }
    css
}

pub(super) async fn render_weasyprint(html: &str, options: &PdfOptions) -> Result<Vec<u8>, PdfError> {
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
    validate_weasyprint_options(options)?;
    if html.to_lowercase().contains("dir=\"rtl\"") || html.to_lowercase().contains("dir='rtl'") {
        return Err(PdfError::Message(
            "WeasyPrint backend does not support right-to-left documents (meta.direction='rtl'); use the Chromium backend".to_string(),
        ));
    }
    if html.contains("http://") || html.contains("https://") {
        return Err(PdfError::Message(
            "WeasyPrint backend blocks external resources; use data URIs".to_string(),
        ));
    }
    #[cfg(not(feature = "weasyprint-cli"))]
    {
        Err(PdfError::Message(
            "WeasyPrint backend requires the 'weasyprint-cli' feature and a weasyprint binary".to_string(),
        ))
    }
    #[cfg(feature = "weasyprint-cli")]
    {
        let mut command = tokio::process::Command::new("weasyprint");
        run_weasyprint_command(&mut command, html, options).await
    }
}

#[cfg(feature = "weasyprint-cli")]
pub(super) async fn run_weasyprint_command(
    command: &mut tokio::process::Command,
    html: &str,
    options: &PdfOptions,
) -> Result<Vec<u8>, PdfError> {
    let directory = TempWorkspace::new()?;
    let html_path = directory.path().join("report.html");
    let pdf_path = directory.path().join("report.pdf");
    std::fs::write(&html_path, html).map_err(|error| PdfError::Message(format!("Cannot write the temporary HTML: {error}")))?;
    let css = weasyprint_page_css(options);
    let css_path = directory.path().join("page.css");
    std::fs::write(&css_path, css).map_err(|error| PdfError::Message(format!("Cannot write the temporary CSS: {error}")))?;
    let status = command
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
