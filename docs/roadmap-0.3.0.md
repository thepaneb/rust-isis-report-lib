# 0.3.0 plan: incremental I/O and scale

## Goal

Make large reports cheaper to read and write without changing the rendering
model: readers accept any `Read`/`BufRead` source, writers target any
`Write` sink, limits fail fast, and the CLI accepts stdin/stdout. The report
dataset is still materialized for layouts, aggregations, crosstabs and charts.

## Scope

### In

- Reader-based input adapters for JSON, JSONL, TOON and CSV.
- Early `Limits` enforcement while reading.
- Writer-based CSV, text and XLSX output.
- `Report` convenience methods that delegate to the writers.
- CLI `--input -` / `--output -` for the formats that fit a stream.
- 100k-row benchmarks and performance budgets.
- Docs, doctests and CLI e2e tests.

### Out

- One-pass constant-memory reports (layout, crosstab, charts and sections still
  need the dataset).
- Streaming HTML/PDF; Minijinja and Chromium materialize the document.
- Async streaming adapters.

## API sketch

```rust
pub struct ReadOptions {
    pub limits: Option<Limits>,
    pub delimiter: char,
}

pub fn from_json_reader<R: Read>(reader: R, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value>;
pub fn from_jsonl_reader<R: BufRead>(reader: R, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value>;
pub fn from_toon_reader<R: Read>(reader: R, meta: Option<&Value>, layout: Option<&Value>) -> Result<Value>;
pub fn from_csv_reader_with_options<R: Read>(
    reader: R,
    meta: Option<&Value>,
    layout: Option<&Value>,
    options: ReadOptions,
) -> Result<Value>;

impl Report {
    pub fn write_csv<W: Write>(&self, writer: W, options: CsvOptions) -> Result<()>;
    pub fn write_text<W: Write>(&self, writer: W, options: TextOptions) -> Result<()>;
    #[cfg(feature = "xlsx")]
    pub fn write_xlsx<W: Write + Send>(&self, writer: W, options: XlsxOptions) -> Result<()>;
}
```

The existing `from_*`, `export_csv`, `render_text` and `export_xlsx` entry
points stay and delegate to the new code paths.

## Status

- [x] M1 readers: `ReadOptions`, JSON/JSONL/TOON/CSV reader adapters and early
  limits (tests include an abort-before-EOF check).
- [x] M2 writers: `write_csv`, `write_workbook`, `Report::write_csv`,
  `write_text` and `write_xlsx`; old APIs delegate and outputs are
  byte-identical.
- [x] M3 CLI stdin/stdout: `--input -`/`--output -` for CSV, text and HTML;
  PDF/XLSX reject stdout before rendering.
- [x] M4 scale benchmarks: 100k-row Criterion workload and `perf_check`
  budgets for CSV/XLSX.
- [ ] `0.3.0` release via Trusted Publishing.

## CLI

```console
cat rows.jsonl | isis-report generate - --input-format jsonl --format csv -o -
cat rows.csv   | isis-report generate - --input-format csv --format text -o -
```

- `-` means stdin for `input` and stdout for `output`.
- CSV, text and HTML may be written to stdout.
- PDF and XLSX require a file path; `-o -` is rejected for them.
- The input format must be explicit when reading stdin (`auto` cannot infer an
  extension).

## Milestones

### M1: Readers

- Add `ReadOptions` and the reader adapters.
- Enforce `max_rows` and `max_bytes` as data is consumed, with the same
  `Limits` semantics as payload validation.
- Keep file/string functions as wrappers.
- Tests: reader/file/string equivalence, malformed input, limit aborts.

### M2: Writers

- Refactor `render_csv` and `build_workbook` around `write_*` primitives.
- Add `Report::write_csv`, `write_text` and `write_xlsx`.
- Keep the existing `String`/`Vec<u8>` functions as wrappers.
- Tests: byte-for-byte equivalence with the old outputs.

### M3: CLI stdin/stdout

- Detect `-` for input/output.
- Read stdin with the appropriate reader; write stdout for supported formats.
- Reject binary output to stdout with a clear error.
- CLI e2e tests for JSONL→CSV, CSV→text and error cases.

### M4: Scale and release

- Add a 100k-row Criterion workload for JSONL read, CSV write, text write and
  XLSX write.
- Add budgets to `examples/perf_check.rs` / `benches/budgets.json`.
- Document the APIs and add doctests.
- Run coverage, semver, docs and package checks.
- Publish `0.3.0` via Trusted Publishing with the SBOM.

## Acceptance criteria

- [x] `from_json_reader`, `from_jsonl_reader`, `from_toon_reader` and
  `from_csv_reader_with_options` are available and documented.
- [x] Limits abort large inputs before the full payload is materialized.
- [x] `Report::write_csv` and `write_text` are byte-identical to the existing
  `String` APIs; `write_xlsx` produces an equivalent archive (signature/size).
- [x] CLI supports `-` for stdin/stdout on CSV, text and HTML; PDF/XLSX reject
  stdout with a clear error.
- [x] 100k-row benchmarks run in CI within the budget.
- [ ] Coverage stays above 90%, docs have zero warnings and semver checks pass.
- [ ] `0.3.0` is published via Trusted Publishing with the SBOM.

## Risks

- **Limit semantics:** reading limits and payload limits must agree; document
  whether bytes mean raw input bytes or serialized payload bytes.
- **API duplication:** wrappers must delegate, not reimplement, to avoid drift.
- **XLSX writer:** `save_to_writer` requires `Write + Send`; keep the buffer API
  for callers that need `Vec<u8>`.
- **Benchmark noise:** large workloads can be slow or flaky in CI; keep budgets
  generous and separate from the default test suite.
- **CLI stdout:** binary formats must never corrupt terminal output.
