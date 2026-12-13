# Fuzz targets

Coverage-guided fuzzing for the untrusted-input boundaries of
`isis-report-lib`, using [`cargo-fuzz`](https://github.com/rust-fuzz/cargo-fuzz)
and libFuzzer.

## Requirements

- Rust nightly (`rustup toolchain install nightly`)
- `cargo-fuzz` (`cargo install cargo-fuzz`)
- Linux or macOS; libFuzzer is not supported on Windows

## Targets

| Target | Input | Invariant |
| --- | --- | --- |
| `toon` | UTF-8 text | `parse_toon` returns an object or a structured error; it never panics |
| `payload` | JSON | `prepare_report` either returns an object-shaped report or an error |
| `layout` | JSON layout | `build_report` either returns object-shaped results or an error |
| `render` | JSON payload | `prepare_report` + `render_report_html` never panic |
| `signing` | arbitrary bytes | `verify_pdf` never panics on malformed input |
| `pdf_reader` | arbitrary bytes | Attachment listing/extraction, font audit, security inspection and decryption fail closed instead of panicking |

## Run

From the repository root:

```console
cargo +nightly fuzz run toon -- -max_total_time=60
cargo +nightly fuzz run payload -- -max_total_time=60
cargo +nightly fuzz run layout -- -max_total_time=60
cargo +nightly fuzz run render -- -max_total_time=60
cargo +nightly fuzz run signing -- -max_total_time=60
cargo +nightly fuzz run pdf_reader -- -max_total_time=60
```

Run all targets sequentially:

```console
for target in toon payload layout render signing pdf_reader; do
  cargo +nightly fuzz run "$target" -- -max_total_time=60
done
```

A crash writes a reproducer under `fuzz/artifacts/<target>/`. Reproduce it with:

```console
cargo +nightly fuzz run <target> fuzz/artifacts/<target>/<file>
```

## Corpus

- `corpus/toon`, `corpus/payload` and `corpus/layout` are seeded from the Python
  project's Atheris corpus.
- `corpus/render` contains the golden payload fixtures.
- `corpus/signing/signed.pdf` is a minimal HMAC-signed PDF.
- `corpus/pdf_reader/minimal.pdf` is a minimal tagged-free PDF with an xref table.

`cargo fuzz cmin <target>` minimizes the corpus after adding seeds. Commit only
small, stable seeds; generated corpora and artifacts are ignored.

## CI

`.github/workflows/fuzz.yml` runs every target for a bounded time on manual
dispatch and on a weekly schedule. Failures upload the `fuzz/artifacts`
directory.
