//! Chromium/CDP rendering: browser pages, print parameters, allowed hosts and debug artifacts.

use super::*;

pub(super) const DEBUG_MAX_BYTES: u64 = 50 * 1024 * 1024;
pub(super) fn ensure_debug_directory(directory: &Path) -> Result<(), PdfError> {
    if directory.as_os_str().is_empty() {
        return Err(PdfError::Message("PDF debug directory must be a non-empty path".to_string()));
    }
    if directory.exists() && !directory.is_dir() {
        return Err(PdfError::Message(format!(
            "PDF debug directory is not a directory: {}",
            directory.display()
        )));
    }
    Ok(())
}

pub(super) struct DebugTrace {
    directory: PathBuf,
    events: Arc<Mutex<Vec<serde_json::Value>>>,
    data_task: tokio::task::JoinHandle<()>,
    complete_task: tokio::task::JoinHandle<()>,
    complete_rx: tokio::sync::oneshot::Receiver<()>,
}

impl DebugTrace {
    async fn start(browser: &Browser, directory: &Path, html: &str) -> Result<Self, PdfError> {
        ensure_debug_directory(directory)?;
        std::fs::create_dir_all(directory).map_err(|error| PdfError::Message(format!("Cannot create the debug directory: {error}")))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700));
        }
        write_debug_html(directory, html)?;

        let mut data_stream = browser.event_listener::<EventDataCollected>().await.map_err(|error| {
            cleanup_debug_artifacts(directory);
            PdfError::Message(format!("Cannot listen for trace data: {error}"))
        })?;
        let mut complete_stream = browser.event_listener::<EventTracingComplete>().await.map_err(|error| {
            cleanup_debug_artifacts(directory);
            PdfError::Message(format!("Cannot listen for trace completion: {error}"))
        })?;
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        let data_task = tokio::spawn(async move {
            while let Some(event) = data_stream.next().await {
                if let Ok(mut collected) = sink.lock() {
                    collected.extend(event.value.iter().cloned());
                }
            }
        });
        let (complete_tx, complete_rx) = tokio::sync::oneshot::channel();
        let complete_task = tokio::spawn(async move {
            if complete_stream.next().await.is_some() {
                let _ = complete_tx.send(());
            }
        });

        let trace_config = TraceConfig::builder()
            .record_mode(TraceConfigRecordMode::RecordAsMuchAsPossible)
            .trace_buffer_size_in_kb(50.0 * 1024.0)
            .included_categories([
                "devtools.timeline",
                "disabled-by-default-devtools.timeline",
                "blink.user_timing",
                "loading",
                "v8",
            ])
            .build();
        let start = TracingStartParams::builder()
            .transfer_mode(StartTransferMode::ReportEvents)
            .trace_config(trace_config)
            .build();
        if let Err(error) = browser.execute(start).await {
            data_task.abort();
            complete_task.abort();
            cleanup_debug_artifacts(directory);
            return Err(PdfError::Message(format!("Cannot start the CDP trace: {error}")));
        }

        Ok(Self {
            directory: directory.to_path_buf(),
            events,
            data_task,
            complete_task,
            complete_rx,
        })
    }

    async fn abort(self, browser: &Browser) {
        let _ = tokio::time::timeout(Duration::from_secs(5), browser.execute(TracingEndParams::default())).await;
        self.data_task.abort();
        self.complete_task.abort();
    }

    async fn finish(self, browser: &Browser) -> Result<(), PdfError> {
        let end = browser.execute(TracingEndParams::default()).await;
        let _ = tokio::time::timeout(Duration::from_secs(5), self.complete_rx).await;
        // Events are queued on the listener task; give it a moment to drain
        // the last dataCollected chunks before writing.
        tokio::time::sleep(Duration::from_millis(100)).await;
        self.data_task.abort();
        self.complete_task.abort();
        end.map_err(|error| PdfError::Message(format!("Cannot stop the CDP trace: {error}")))?;

        let events = self
            .events
            .lock()
            .map_err(|_| PdfError::Message("Trace data lock was poisoned".to_string()))?
            .clone();
        let bytes = serde_json::to_vec(&events).map_err(|error| PdfError::Message(format!("Cannot serialize the CDP trace: {error}")))?;
        write_debug_trace(&self.directory, &bytes)
    }
}

pub(super) async fn render_with_browser(
    browser: &Browser,
    html: &str,
    options: &PdfOptions,
    allowed_hosts: Option<&[String]>,
) -> Result<Vec<u8>, PdfError> {
    let trace = match options.debug_dir.as_deref() {
        Some(directory) => Some(DebugTrace::start(browser, directory, html).await?),
        None => None,
    };
    let result = render_page(browser, html, options, allowed_hosts).await;
    if let Some(trace) = trace {
        if result.is_ok() {
            if let Err(error) = trace.finish(browser).await {
                log::warn!("Cannot finish the PDF debug trace: {error}");
            }
        } else {
            trace.abort(browser).await;
            if let Some(directory) = options.debug_dir.as_deref() {
                cleanup_debug_artifacts(directory);
            }
        }
    }
    result
}

pub(super) async fn render_page(
    browser: &Browser,
    html: &str,
    options: &PdfOptions,
    allowed_hosts: Option<&[String]>,
) -> Result<Vec<u8>, PdfError> {
    let page = browser
        .new_page("about:blank")
        .await
        .map_err(|error| PdfError::Message(format!("Cannot open a Chromium page: {error}")))?;
    let operations = async {
        let guard_task = configure_page(&page, allowed_hosts).await?;
        page.set_content(html)
            .await
            .map_err(|error| PdfError::Message(format!("Cannot load the report HTML: {error}")))?;
        if let Some(debug_dir) = &options.debug_dir {
            write_debug_png(
                debug_dir,
                &page
                    .screenshot(
                        ScreenshotParams::builder()
                            .format(CaptureScreenshotFormat::Png)
                            .full_page(true)
                            .build(),
                    )
                    .await
                    .map_err(|error| PdfError::Message(format!("Cannot capture the debug PNG: {error}")))?,
            )?;
        }
        let params = print_params(options);
        let result = page
            .pdf(params)
            .await
            .map_err(|error| PdfError::Message(format!("Chromium printToPDF failed: {error}")));
        guard_task.abort();
        result
    };
    let result = match options.timeout_ms {
        Some(timeout_ms) => tokio::time::timeout(Duration::from_millis(timeout_ms), operations)
            .await
            .map_err(|_| PdfError::Message(format!("PDF generation timed out after {timeout_ms} ms")))?,
        None => operations.await,
    };
    let _ = page.close().await;
    result
}

pub(super) async fn configure_page(page: &Page, allowed_hosts: Option<&[String]>) -> Result<tokio::task::JoinHandle<()>, PdfError> {
    page.execute(SetScriptExecutionDisabledParams::new(true))
        .await
        .map_err(|error| PdfError::Message(format!("Cannot disable JavaScript: {error}")))?;
    page.execute(SetBypassServiceWorkerParams::new(true))
        .await
        .map_err(|error| PdfError::Message(format!("Cannot bypass service workers: {error}")))?;
    // Fetch does not see WebSockets; block those outright.
    page.execute(
        SetBlockedUrLsParams::builder()
            .url_patterns([BlockPattern::new("ws://*", true), BlockPattern::new("wss://*", true)])
            .build(),
    )
    .await
    .map_err(|error| PdfError::Message(format!("Cannot block WebSockets: {error}")))?;

    let mut intercept = page
        .event_listener::<EventRequestPaused>()
        .await
        .map_err(|error| PdfError::Message(format!("Cannot listen for network requests: {error}")))?;
    let guard_page = page.clone();
    let allowed = allowed_hosts.map(ToOwned::to_owned);
    let guard = tokio::spawn(async move {
        while let Some(event) = intercept.next().await {
            let url = event.request.url.clone();
            if is_host_allowed(&url, allowed.as_deref()) {
                let _ = guard_page.execute(ContinueRequestParams::new(event.request_id.clone())).await;
            } else {
                let host = url::Url::parse(&url)
                    .ok()
                    .and_then(|url| url.host_str().map(ToOwned::to_owned))
                    .unwrap_or_else(|| "?".to_string());
                log::warn!(
                    "Blocked outbound request to {} (not in allowed_hosts).",
                    crate::logging::log_value(&host)
                );
                if let Ok(params) = FailRequestParams::builder()
                    .request_id(event.request_id.clone())
                    .error_reason(ErrorReason::BlockedByClient)
                    .build()
                {
                    let _ = guard_page.execute(params).await;
                }
            }
        }
    });
    page.execute(
        FetchEnableParams::builder()
            .patterns([RequestPattern::builder().url_pattern("*").build()])
            .build(),
    )
    .await
    .map_err(|error| PdfError::Message(format!("Cannot enable network interception: {error}")))?;
    Ok(guard)
}

pub(super) fn print_params(options: &PdfOptions) -> PrintToPdfParams {
    let mut builder = PrintToPdfParams::builder()
        .landscape(options.landscape)
        .display_header_footer(options.display_header_footer)
        .print_background(options.print_background)
        .prefer_css_page_size(options.prefer_css_page_size)
        .generate_tagged_pdf(options.tagged || options.outline)
        .generate_document_outline(options.outline);
    if let Some(scale) = options.scale {
        builder = builder.scale(scale);
    }
    if let Some(page_ranges) = &options.page_ranges {
        builder = builder.page_ranges(page_ranges.clone());
    }
    let size = match (&options.width, &options.height) {
        (Some(width), Some(height)) => match (css_inches(width), css_inches(height)) {
            (Some(width), Some(height)) => Some((width, height)),
            _ => None,
        },
        _ => options.format.inches(),
    };
    if let Some((width, height)) = size {
        builder = builder.paper_width(width).paper_height(height);
    }
    if let Some(header) = &options.header_template {
        builder = builder.header_template(header.clone());
    }
    if let Some(footer) = &options.footer_template {
        builder = builder.footer_template(footer.clone());
    } else if options.display_header_footer {
        builder = builder.footer_template(default_footer(None, "pt-BR"));
    }
    builder = builder
        .margin_top(margin_inches(&options.margin.top).unwrap_or(0.15))
        .margin_bottom(margin_inches(&options.margin.bottom).unwrap_or(0.4))
        .margin_left(margin_inches(&options.margin.left).unwrap_or(0.15))
        .margin_right(margin_inches(&options.margin.right).unwrap_or(0.15));
    builder.build()
}

/// Validate and normalize an outbound host allow-list (bare hostnames only).
pub fn validate_allowed_hosts(hosts: &[String]) -> Result<Vec<String>, PdfError> {
    let mut cleaned = Vec::with_capacity(hosts.len());
    for entry in hosts {
        let host = entry.trim().to_lowercase();
        let host = host.trim_end_matches('.');
        if host.is_empty()
            || host.starts_with('.')
            || host.contains('*')
            || host.contains('/')
            || host.contains(':')
            || host.contains('@')
            || host.contains('?')
            || host.contains('#')
            || host.chars().any(char::is_whitespace)
        {
            return Err(PdfError::Message(format!(
                "Invalid allowed_hosts entry (bare hostname, no scheme/port/path/wildcard): {entry:?}"
            )));
        }
        cleaned.push(host.to_string());
    }
    Ok(cleaned)
}

/// Pure network policy predicate: only http(s) is gated; other schemes pass.
pub fn is_host_allowed(url: &str, allowed_hosts: Option<&[String]>) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return true;
    }
    let Some(allowed_hosts) = allowed_hosts else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host = host.to_lowercase();
    let host = host.trim_end_matches('.');
    !host.is_empty()
        && allowed_hosts
            .iter()
            .any(|allowed| allowed.trim().trim_end_matches('.').eq_ignore_ascii_case(host))
}

pub(super) fn cleanup_debug_artifacts(directory: &Path) {
    for name in ["report.html", "report.png", "trace.json"] {
        let _ = std::fs::remove_file(directory.join(name));
    }
}

pub(super) fn write_debug_html(directory: &std::path::Path, html: &str) -> Result<(), PdfError> {
    std::fs::create_dir_all(directory).map_err(|error| PdfError::Message(format!("Cannot create the debug directory: {error}")))?;
    if html.len() as u64 > DEBUG_MAX_BYTES {
        return Err(PdfError::Message(format!(
            "PDF debug HTML artifact exceeds {DEBUG_MAX_BYTES} bytes"
        )));
    }
    std::fs::write(directory.join("report.html"), html).map_err(|error| PdfError::Message(format!("Cannot write the debug HTML: {error}")))
}

pub(super) fn write_debug_png(directory: &std::path::Path, png: &[u8]) -> Result<(), PdfError> {
    if png.len() as u64 > DEBUG_MAX_BYTES {
        return Err(PdfError::Message(format!("PDF debug PNG artifact exceeds {DEBUG_MAX_BYTES} bytes")));
    }
    std::fs::write(directory.join("report.png"), png).map_err(|error| PdfError::Message(format!("Cannot write the debug PNG: {error}")))
}

pub(super) fn write_debug_trace(directory: &std::path::Path, trace: &[u8]) -> Result<(), PdfError> {
    if trace.len() as u64 > DEBUG_MAX_BYTES {
        return Err(PdfError::Message(format!(
            "PDF debug trace artifact exceeds {DEBUG_MAX_BYTES} bytes"
        )));
    }
    std::fs::write(directory.join("trace.json"), trace).map_err(|error| PdfError::Message(format!("Cannot write the debug trace: {error}")))
}
