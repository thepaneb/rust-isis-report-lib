# Spike: model-checking the PDF pool with loom

Status: evaluated, not adopted. The coordination logic is covered by
fake-worker unit tests instead.

## What the pool does

- A process-wide `LazyLock<Mutex<Option<Arc<PdfPool>>>>` that is created on
  demand, invalidated on a dropped request and taken on shutdown.
- One unbounded channel and one in-flight atomic counter per worker.
- `pick` sends work to the least busy worker; `pool_render` retries once,
  invalidating the pool when a worker is gone.
- One OS thread per worker running a Tokio runtime that launches Chromium,
  writes profile directories to disk and waits on timers.

## What loom would require

Every synchronization primitive in the path would have to be loom's
(`loom::sync::{Arc, Mutex}`, `loom::thread`, `loom::sync::atomic`) behind
`#[cfg(loom)]`, with a `loom::model(|| ...)` harness. The Tokio channel, the
runtime, the browser and the filesystem have no loom equivalents, so they would
have to be abstracted behind traits and replaced by fakes.

## Why it is not worth it today

- The model would exercise the fakes, not the shipped worker: Chromium
  lifecycle, idle timeouts and profile cleanup are where the real races live.
- Loom explores every interleaving: a four-worker pool with retries, a global
  lock and per-worker channels blows up quickly even with small bounds.
- The dependency and `cfg(loom)` plumbing would touch production code to gain
  little over the existing e2e coverage.

## What we do instead

- Unit tests of the coordination logic with fake workers: `pick` balancing,
  shutdown and drop signalling, in-flight accounting (`pdf_backend::pool`).
- The browser lifecycle stays covered by the ignored PDF e2e tests and the
  three-platform CI, including the pool reuse and recovery cases.

## Revisit if

The pool gains a seam that makes the workers replaceable without touching
production code (for example after the `PdfRenderer`/pool split), or the
concurrency grows (async pool, cancellation tokens).
