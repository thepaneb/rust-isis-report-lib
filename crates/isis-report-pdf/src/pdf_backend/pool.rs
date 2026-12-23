//! Process-wide Chromium worker pool and its metrics.

use super::*;

pub(super) const DEFAULT_MAX_POOL_WORKERS: usize = 4;
pub(super) const MAX_POOL_WORKERS: usize = 8;
pub(super) const DEFAULT_IDLE_SECS: u64 = 300;
pub(super) static BROWSER_LAUNCHES: AtomicUsize = AtomicUsize::new(0);
pub(super) static PDF_RENDERS: AtomicUsize = AtomicUsize::new(0);
pub(super) static PDF_IDLE_CLOSES: AtomicUsize = AtomicUsize::new(0);
pub(super) static PDF_POOL: LazyLock<Mutex<Option<Arc<PdfPool>>>> = LazyLock::new(|| Mutex::new(None));

pub(super) struct PoolJob {
    html: String,
    options: PdfOptions,
    allowed_hosts: Option<Vec<String>>,
    reply: oneshot::Sender<Result<Vec<u8>, PdfError>>,
}

pub(super) enum PoolMessage {
    Render(Box<PoolJob>),
    Shutdown,
}

pub(super) struct WorkerHandle {
    sender: mpsc::UnboundedSender<PoolMessage>,
    in_flight: Arc<AtomicUsize>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

pub(super) struct PdfPool {
    workers: Vec<WorkerHandle>,
}

pub(super) fn pool_worker_count() -> usize {
    std::env::var("ISIS_REPORT_PDF_WORKERS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|value| *value > 0)
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|value| value.get())
                .unwrap_or(1)
                .clamp(1, DEFAULT_MAX_POOL_WORKERS)
        })
        .min(MAX_POOL_WORKERS)
}

pub(super) fn pool_idle_timeout() -> Option<Duration> {
    let seconds = std::env::var("ISIS_REPORT_PDF_IDLE_SECS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(DEFAULT_IDLE_SECS);
    (seconds > 0).then(|| Duration::from_secs(seconds))
}

impl PdfPool {
    fn new() -> Result<Self, PdfError> {
        let count = pool_worker_count();
        let mut workers = Vec::with_capacity(count);
        for index in 0..count {
            workers.push(spawn_worker(index, pool_idle_timeout())?);
        }
        Ok(Self { workers })
    }

    fn pick(&self) -> &WorkerHandle {
        self.workers
            .iter()
            .min_by_key(|worker| worker.in_flight.load(Ordering::Relaxed))
            .expect("a PDF pool has at least one worker")
    }

    fn shutdown(&self) {
        for worker in &self.workers {
            let _ = worker.sender.send(PoolMessage::Shutdown);
        }
        for worker in &self.workers {
            if let Ok(mut guard) = worker.thread.lock() {
                if let Some(thread) = guard.take() {
                    let _ = thread.join();
                }
            }
        }
    }
}

impl Drop for PdfPool {
    fn drop(&mut self) {
        for worker in &self.workers {
            let _ = worker.sender.send(PoolMessage::Shutdown);
        }
    }
}

pub(super) fn spawn_worker(index: usize, idle: Option<Duration>) -> Result<WorkerHandle, PdfError> {
    let (sender, mut receiver) = mpsc::unbounded_channel::<PoolMessage>();
    let in_flight = Arc::new(AtomicUsize::new(0));
    let thread = std::thread::Builder::new()
        .name(format!("isis-report-pdf-{index}"))
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime,
                Err(error) => {
                    log::error!("Cannot start the PDF worker runtime: {error}");
                    return;
                }
            };
            runtime.block_on(async move {
                let mut state = WorkerState::default();
                loop {
                    let message = match idle {
                        Some(idle) => match tokio::time::timeout(idle, receiver.recv()).await {
                            Ok(Some(message)) => message,
                            Ok(None) => break,
                            Err(_) => {
                                PDF_IDLE_CLOSES.fetch_add(1, Ordering::Relaxed);
                                state.reset().await;
                                continue;
                            }
                        },
                        None => match receiver.recv().await {
                            Some(message) => message,
                            None => break,
                        },
                    };
                    match message {
                        PoolMessage::Render(job) => {
                            PDF_RENDERS.fetch_add(1, Ordering::Relaxed);
                            let job = *job;
                            let result = state.render(&job.html, &job.options, job.allowed_hosts.as_deref()).await;
                            let _ = job.reply.send(result);
                        }
                        PoolMessage::Shutdown => break,
                    }
                }
                state.reset().await;
            });
        })
        .map_err(|error| PdfError::Message(format!("Cannot spawn the PDF worker: {error}")))?;
    Ok(WorkerHandle {
        sender,
        in_flight,
        thread: Mutex::new(Some(thread)),
    })
}

pub(super) async fn remove_profile(path: PathBuf) {
    for _ in 0..50 {
        if std::fs::remove_dir_all(&path).is_ok() || !path.exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let _ = std::fs::remove_dir_all(path);
}

pub(super) fn create_profile_dir() -> Result<PathBuf, PdfError> {
    let base = std::env::temp_dir();
    for _ in 0..16 {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes).map_err(|error| PdfError::Message(format!("Cannot generate a Chromium profile name: {error}")))?;
        let path = base.join(format!(
            "isis-report-chromium-{}-{:016x}",
            std::process::id(),
            u64::from_le_bytes(bytes)
        ));
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(PdfError::Message(format!("Cannot create the Chromium profile directory: {error}"))),
        }
    }
    Err(PdfError::Message("Cannot create a unique Chromium profile directory".to_string()))
}

#[derive(Default)]
pub(super) struct WorkerState {
    browser: Option<Browser>,
    handler: Option<tokio::task::JoinHandle<()>>,
    profile: Option<PathBuf>,
}

impl WorkerState {
    async fn ensure_browser(&mut self) -> Result<(), PdfError> {
        let healthy = match self.browser.as_ref() {
            Some(browser) if !self.handler.as_ref().is_some_and(tokio::task::JoinHandle::is_finished) => browser.version().await.is_ok(),
            _ => false,
        };
        if healthy {
            return Ok(());
        }
        self.reset().await;
        let profile = create_profile_dir()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&profile, std::fs::Permissions::from_mode(0o700));
        }
        let config = match BrowserConfig::builder()
            .user_data_dir(&profile)
            .launch_timeout(Duration::from_secs(60))
            .build()
        {
            Ok(config) => config,
            Err(error) => {
                let _ = std::fs::remove_dir_all(&profile);
                return Err(PdfError::Message(format!("Cannot configure Chromium: {error}")));
            }
        };
        let (browser, mut handler) = match Browser::launch(config).await {
            Ok(launched) => launched,
            Err(error) => {
                let _ = std::fs::remove_dir_all(&profile);
                return Err(PdfError::Message(format!("Cannot launch Chromium: {error}")));
            }
        };
        BROWSER_LAUNCHES.fetch_add(1, Ordering::SeqCst);
        self.handler = Some(tokio::spawn(async move {
            while let Some(event) = handler.next().await {
                if event.is_err() {
                    break;
                }
            }
        }));
        self.browser = Some(browser);
        self.profile = Some(profile);
        Ok(())
    }

    async fn reset(&mut self) {
        if let Some(mut browser) = self.browser.take() {
            let _ = tokio::time::timeout(Duration::from_secs(5), browser.close()).await;
        }
        if let Some(handler) = self.handler.take() {
            handler.abort();
        }
        if let Some(profile) = self.profile.take() {
            remove_profile(profile).await;
        }
    }

    async fn render(&mut self, html: &str, options: &PdfOptions, allowed_hosts: Option<&[String]>) -> Result<Vec<u8>, PdfError> {
        self.ensure_browser().await?;
        let result = {
            let browser = self.browser.as_ref().expect("browser was just ensured");
            render_with_browser(browser, html, options, allowed_hosts).await
        };
        if result.is_err() {
            let healthy = match self.browser.as_ref() {
                Some(browser) => browser.version().await.is_ok(),
                None => false,
            };
            if !healthy {
                self.reset().await;
            }
        }
        result
    }
}

pub(super) fn pool_handle() -> Result<Arc<PdfPool>, PdfError> {
    let mut guard = PDF_POOL
        .lock()
        .map_err(|_| PdfError::Message("PDF pool lock was poisoned".to_string()))?;
    if guard.is_none() {
        *guard = Some(Arc::new(PdfPool::new()?));
    }
    guard
        .as_ref()
        .cloned()
        .ok_or_else(|| PdfError::Message("PDF pool is unavailable".to_string()))
}

pub(super) fn invalidate_pool(pool: &Arc<PdfPool>) {
    if let Ok(mut guard) = PDF_POOL.lock() {
        if guard.as_ref().is_some_and(|current| Arc::ptr_eq(current, pool)) {
            *guard = None;
        }
    }
}

/// Ask the shared Chromium workers to close their browsers.
///
/// Blocks until every worker has closed its browser and exited. Call this
/// before process shutdown if the process keeps other output pipes open.
pub fn shutdown_pdf_pool() {
    let pool = PDF_POOL.lock().ok().and_then(|mut guard| guard.take());
    if let Some(pool) = pool {
        pool.shutdown();
    }
}

/// Process-wide PDF pool metrics.
pub fn pdf_pool_stats() -> PdfPoolStats {
    let pool = PDF_POOL.lock().ok().and_then(|guard| guard.as_ref().cloned());
    let (workers, active_workers, in_flight) = match pool.as_ref() {
        Some(pool) => {
            let in_flight = pool.workers.iter().map(|worker| worker.in_flight.load(Ordering::Relaxed)).sum();
            let active_workers = pool
                .workers
                .iter()
                .filter(|worker| worker.in_flight.load(Ordering::Relaxed) > 0)
                .count();
            (pool.workers.len(), active_workers, in_flight)
        }
        None => (0, 0, 0),
    };
    PdfPoolStats {
        workers,
        active_workers,
        in_flight,
        browser_launches: BROWSER_LAUNCHES.load(Ordering::Relaxed),
        renders: PDF_RENDERS.load(Ordering::Relaxed),
        idle_closes: PDF_IDLE_CLOSES.load(Ordering::Relaxed),
    }
}

pub(super) struct InFlightGuard(Arc<AtomicUsize>);

impl InFlightGuard {
    fn new(counter: Arc<AtomicUsize>) -> Self {
        counter.fetch_add(1, Ordering::Relaxed);
        Self(counter)
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub(super) async fn pool_render(html: &str, options: &PdfOptions, allowed_hosts: Option<Vec<String>>) -> Result<Vec<u8>, PdfError> {
    let mut last_error = None;
    for attempt in 0..2 {
        let pool = pool_handle()?;
        let worker = pool.pick();
        let _guard = InFlightGuard::new(Arc::clone(&worker.in_flight));
        let (reply, response) = oneshot::channel();
        let message = PoolMessage::Render(Box::new(PoolJob {
            html: html.to_string(),
            options: options.clone(),
            allowed_hosts: allowed_hosts.clone(),
            reply,
        }));
        if worker.sender.send(message).is_err() {
            last_error = Some(PdfError::Message("PDF worker is not running".to_string()));
            invalidate_pool(&pool);
            if attempt == 0 {
                continue;
            }
            break;
        }
        match response.await {
            Ok(result) => return result,
            Err(_) => {
                last_error = Some(PdfError::Message("PDF worker dropped the request".to_string()));
                invalidate_pool(&pool);
                if attempt == 0 {
                    continue;
                }
            }
        }
    }
    Err(last_error.unwrap_or_else(|| PdfError::Message("PDF pool is unavailable".to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_workers(count: usize) -> (PdfPool, Vec<mpsc::UnboundedReceiver<PoolMessage>>) {
        let mut receivers = Vec::with_capacity(count);
        let mut workers = Vec::with_capacity(count);
        for _ in 0..count {
            let (sender, receiver) = mpsc::unbounded_channel();
            receivers.push(receiver);
            workers.push(WorkerHandle {
                sender,
                in_flight: Arc::new(AtomicUsize::new(0)),
                thread: Mutex::new(None),
            });
        }
        (PdfPool { workers }, receivers)
    }

    #[test]
    fn pick_chooses_the_least_busy_worker() {
        let (pool, _) = fake_workers(3);
        pool.workers[1].in_flight.store(5, Ordering::Relaxed);
        pool.workers[2].in_flight.store(2, Ordering::Relaxed);
        assert_eq!(pool.pick().in_flight.load(Ordering::Relaxed), 0);
        pool.workers[0].in_flight.store(6, Ordering::Relaxed);
        assert_eq!(pool.pick().in_flight.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn shutdown_and_drop_signal_every_worker() {
        let (pool, mut receivers) = fake_workers(2);
        pool.shutdown();
        for receiver in &mut receivers {
            assert!(matches!(receiver.try_recv(), Ok(PoolMessage::Shutdown)));
        }

        let (pool, mut receivers) = fake_workers(2);
        drop(pool);
        for receiver in &mut receivers {
            assert!(matches!(receiver.try_recv(), Ok(PoolMessage::Shutdown)));
        }
    }

    #[test]
    fn in_flight_guard_tracks_the_counter() {
        let counter = Arc::new(AtomicUsize::new(0));
        {
            let _guard = InFlightGuard::new(Arc::clone(&counter));
            assert_eq!(counter.load(Ordering::Relaxed), 1);
        }
        assert_eq!(counter.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn worker_threads_exit_on_closed_channels_and_timeouts() {
        let handle = spawn_worker(0, None).unwrap();
        let thread = handle.thread.lock().unwrap().take().unwrap();
        drop(handle);
        thread.join().unwrap();

        let handle = spawn_worker(1, Some(Duration::from_millis(15))).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let thread = handle.thread.lock().unwrap().take().unwrap();
        drop(handle);
        thread.join().unwrap();
    }

    #[test]
    fn shutdown_joins_started_workers_and_invalidate_handles_missing_pool() {
        let (sender, mut receiver) = mpsc::unbounded_channel::<PoolMessage>();
        let thread = std::thread::spawn(move || {
            while let Some(message) = futures::executor::block_on(receiver.recv()) {
                if matches!(message, PoolMessage::Shutdown) {
                    break;
                }
            }
        });
        let pool = PdfPool {
            workers: vec![WorkerHandle {
                sender,
                in_flight: Arc::new(AtomicUsize::new(0)),
                thread: Mutex::new(Some(thread)),
            }],
        };
        pool.shutdown();

        let (fake, _receivers) = fake_workers(1);
        let fake = Arc::new(fake);
        invalidate_pool(&fake);
        let profile = create_profile_dir().unwrap();
        assert!(profile.is_dir());
        std::fs::remove_dir_all(profile).unwrap();
    }
}
