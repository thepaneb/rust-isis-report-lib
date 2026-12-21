# Performance and scale

The project keeps a smoke-level performance gate in CI and a set of criterion
benchmarks for measurements. The gate catches pathological regressions, not
small drifts.

## Running things

```console
# CI gate: fixed workload and JSON budgets
cargo run --release -p isis-report-lib --features cli --example perf_check

# Same, without the Chromium PDF work (QR benchmark included)
cargo run --release -p isis-report-lib --features xlsx,barcode --example perf_check -- --no-pdf

# Measurements
cargo bench -p isis-report-lib --features xlsx,barcode --bench pipeline
cargo bench -p isis-report-lib --features xlsx --bench large
cargo bench -p isis-report-lib --features pdf  --bench pdf
cargo bench -p isis-report-lib --features pdf  --bench attachments
cargo bench -p isis-report-lib --features pdf  --bench security

# Renderer throughput (the CI performance job runs the fulgur mode with a 2 s budget)
cargo run --release -p isis-report-lib --features fulgur --example fulgur_throughput -- fulgur 5 2000
cargo run --release -p isis-report-lib --features fulgur --example fulgur_throughput -- chromium 5
```

Budgets live in `crates/isis-report-lib/benches/budgets.json`. They are
deliberately generous because CI runners are shared.

## Latest local numbers (2.0.0)

| Measurement | Time | Budget |
| --- | ---: | ---: |
| `render_html` (300 rows) | 0.0074 s | 0.5 s |
| `generate_csv` | 0.0039 s | 0.5 s |
| `generate_markdown` | 0.0040 s | 0.5 s |
| `generate_json` | 0.0035 s | 0.5 s |
| `generate_jsonl` | 0.0033 s | 0.5 s |
| `generate_xlsx` | 0.0064 s | 0.75 s |
| `validate_payload` | 0.0022 s | 0.5 s |
| `qr_code` | 0.0007 s | 0.25 s |
| `large_csv` (100k rows) | 1.14 s | 10 s |
| `large_markdown` (100k rows) | 1.10 s | 10 s |
| `large_json` (100k rows) | 1.01 s | 10 s |
| `large_jsonl` (100k rows) | 1.01 s | 10 s |
| `large_html` (100k rows) | 3.10 s | 10 s |
| `large_text` (100k rows) | 1.55 s | 5 s |
| `large_xlsx` (100k rows) | 1.97 s | 30 s |
| `generate_pdf` | 0.466 s | 12 s |
| `attach_list` | 0.0003 s | 0.5 s |
| `attach_extract` | 0.0002 s | 0.5 s |
| `generate_many_4` (4 PDFs, concurrency 2) | 1.02 s | 20 s |
| `generate_pdf_1a` | 0.417 s | 12 s |
| `generate_pdf_2a` | 0.279 s | 12 s |
| `generate_pdf_2u` | 0.191 s | 12 s |
| `generate_pdf_ua2` | 0.342 s | 12 s |
| `generate_pdf_a1b` | 0.199 s | 12 s |

These are medians on one Windows machine with a warm Chromium pool; compare
medians across runs, not single samples.

## Renderer comparison (board pack)

The `fulgur` feature adds a pure-Rust renderer next to Chromium. On the demo
board pack (Windows, debug build, 5 warm renders, peak working set of the
process tree, measured with `examples/fulgur_throughput`):

| Metric | Chromium | fulgur |
| --- | ---: | ---: |
| ms per render | 130 | 147 |
| Peak memory | 573 MB | 6 MB |

fulgur uses about 95x less memory with comparable speed in an unoptimized
build. The [pure-Rust HTML to PDF spike](spike-pure-rust-html-pdf.md) has the
conformance details: the fulgur PDF/UA-1 output currently fails one veraPDF
rule, and PDF/A, attachments and encryption are not supported by it.

## Cold start (board pack, Windows)

`examples/pool_cold_start` renders once - creating the pool and launching
Chromium - and then five times more:

| Run | First render (pool + launch) | Warm render |
| --- | ---: | ---: |
| 1 | 1.51 s | 0.11 s |
| 2 | 0.54 s | 0.16 s |

The browser launch dominates the first render (0.5-1.5 s across runs, depending
on the OS cache); afterwards a render takes 0.11-0.16 s. The pool keeps the
browser for `ISIS_REPORT_PDF_IDLE_SECS` (300 s by default), and
`shutdown_pdf_pool()` closes it eagerly.

## Where the scale comes from

- **Incremental I/O.** `from_*_reader` and `write_*` APIs stream instead of
  materializing everything: CSV, JSONL, TOON and text readers, and CSV, text
  and XLSX writers.
- **Borrowed serialization and streaming renderers.** Markdown, JSON and JSON
  Lines build their output directly: Markdown escapes cells into one buffer,
  JSON/JSONL serialize borrowed tables and rows without building an intermediate
  `serde_json::Value` tree, and `Value` implements `Serialize` directly. The
  CLI's JSON-family output stays byte-identical to the Python reference.
- **Reused formatting caches.** Normalized locales and ICU decimal formatters
  are cached per process, and custom-mask lookup skips the read lock when no
  custom masks are registered.
- **Preallocated QR output.** QR SVG generation reserves space for every dark
  module and writes with `fmt::Write` instead of formatting temporary strings.
- **Early limits.** `ReadOptions` and `Limits` abort oversized input while
  reading, and payload quotas are enforced before shaping. The byte check
  serializes into a counting writer, so a large payload is not cloned into JSON
  and then into a full byte buffer just to be measured.
- **Bounded extraction.** PDF attachment extraction is capped at 64 MiB per
  file and 1024 files per document; listing attachments never decompresses
  embedded data.
- **Depth guards.** Payload, layout, TOON and structure-tree traversal are
  depth-limited, so nested input fails closed instead of overflowing the stack.
- **PDF concurrency.** Chromium runs in a process-wide worker pool; PDF work
  does not block the caller's runtime, and `generate_many` reuses workers. Four
  PDFs at concurrency 2 take 0.69 s, less than four sequential renders at
  0.26 s each, because the pool keeps the browsers warm and overlaps the work.

- **Performance gate coverage.** `perf_check` and the criterion `pipeline`
  benchmark now measure Markdown, JSON, JSON Lines, payload validation and QR
  generation, and the gate includes 100k-row Markdown, JSON and JSONL budgets.
  QR and the large JSON-family budgets were tightened after these measurements.

## Known limits

- `generate_csv`/`generate_xlsx` and the Markdown/JSON/JSON Lines renderers
  return the whole output in memory; use the writer variants
  (`Report::write_csv`, `write_text`, `write_xlsx`) for large exports. The CLI
  streams CSV and text output; HTML, Markdown, JSON and JSONL are still rendered
  as a string.
- Attachment extraction still holds the decompressed file in memory (bounded),
  because the underlying PDF library decodes a stream as one buffer.
- PDF rendering memory is dominated by Chromium, not by this crate.
