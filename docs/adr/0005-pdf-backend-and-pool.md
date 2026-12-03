# ADR 0005: PDF backend and Chromium worker pool

- Status: accepted
- Date: 2026-12-02

## Context

The Python backend uses Playwright to print HTML to PDF. Playwright is not a
Rust-native dependency; `chromiumoxide` exposes the same Chrome DevTools
Protocol over a Rust API. Launching a fresh browser per PDF is slow, but a
`Browser` is tied to the Tokio runtime that spawned its event handler, while the
sync and async APIs may run on different runtimes. Debug artifacts and
network isolation must work per render.

## Decision

- Use Chromium through `chromiumoxide` + Tokio (feature `pdf`).
- Keep a process-wide pool of workers. Each worker owns:
  - a dedicated OS thread;
  - a current-thread Tokio runtime;
  - one reused `Browser` and its CDP handler;
  - a unique Chromium `user-data-dir` profile.
- Dispatch jobs to the worker with the fewest in-flight requests. Jobs carry
  HTML, `PdfOptions` and validated `allowed_hosts`; replies use `oneshot`.
- Health-check the browser (`Browser.version`) before reuse; reset/relaunch when
  disconnected. Close browsers with a timeout and remove profiles with retries.
- Close idle browsers after `ISIS_REPORT_PDF_IDLE_SECS` (default 300 s, `0`
  disables); keep the worker threads alive. `pdf_pool_stats()` reports pool
  state, launches, renders and idle closes.
- Pages run with JavaScript disabled, service workers bypassed, WebSockets
  blocked and HTTP(S) denied unless `allowed_hosts` lists the host.
- `debug_dir` writes `report.html`, `report.png` and a real Chrome Trace Format
  `trace.json`. `DebugTrace` ends tracing on both success and failure.
- Keep a `weasyprint-cli` shim for environments without Chromium. It rejects
  RTL, `allowed_hosts`, `debug_dir`, page ranges/scale/timeout, header/footer
  templates and external resources.
- `shutdown_pdf_pool()` closes all browsers and joins workers; the CLI calls it
  automatically.

## Consequences

- Warm PDF renders avoid the Chromium launch cost; concurrent renders use
  independent workers and profiles.
- The pool is process-local; each process gets isolated profiles.
- Long-lived servers should call `shutdown_pdf_pool()` on shutdown.
- Real PDF tests require Chrome and are ignored by default; CI runs the full
  suite on Linux, Windows and macOS.

