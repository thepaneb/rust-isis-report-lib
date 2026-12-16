# Contributing

Thanks for helping! This repository is the Rust port of `isis-report-lib`; the
Python library remains the behavioral reference.

## Before you start

- Search the [issues](https://github.com/thepaneb/rust-isis-report-lib/issues)
  and open one for anything larger than a typo so we can agree on the design.
- Security problems go to a private advisory, never a public issue. See
  [SECURITY.md](SECURITY.md).
- Be respectful. Harassment, discrimination or personal attacks are not
  tolerated in issues, pull requests or discussions.

## Development setup

- Rust **1.89** or newer (the MSRV). `rust-toolchain.toml` selects `stable`.
- Chrome or Chromium for the PDF e2e tests. Set `CHROME` to its path if it is
  not in the default location.
- Optional: veraPDF for the conformance tests (or Docker, using the
  `verapdf_docker` example), and `cargo-fuzz` on Linux/macOS for the fuzz
  targets.

## Checks

Run before opening a pull request:

```console
cargo fmt --all -- --check
cargo clippy --workspace --all-features --all-targets -- -D warnings
cargo test --workspace --all-features
cargo check --manifest-path fuzz/Cargo.toml --all-targets
```

Useful extras:

```console
# Feature combinations (the CI job runs every feature in isolation)
cargo check -p isis-report-lib --no-default-features
cargo check -p isis-report-lib --no-default-features --features pdf

# Coverage; the CI gate is 90%
cargo llvm-cov --workspace --all-features --summary-only -- --include-ignored --test-threads=1

# PDF e2e (requires Chromium)
cargo test -p isis-report-lib --features pdf pdf_backend::tests:: -- --ignored --test-threads=1

# Optional veraPDF checks
cargo build -p isis-report-lib --features pdf --example verapdf_docker
VERAPDF=target/debug/examples/verapdf_docker cargo test -p isis-report-lib --features pdf verapdf_ -- --ignored --test-threads=1
```

## Resource limits

The all-features build compiles a very large dependency graph (Fulgur, Polars,
DuckDB, Arrow, PyO3), and `cargo` defaults to one rustc job per logical CPU. On
a 16-thread machine the parallel compilers plus the single-threaded MSVC linker
can exhaust RAM and the pagefile, which makes the whole desktop unresponsive.

- Limit the build: `cargo test -j 4` (or `CARGO_BUILD_JOBS=4`).
- Limit the test harness: append `-- --test-threads=4`.
- Limit the Chromium pool: `ISIS_REPORT_PDF_WORKERS=2` (1-8).
- The `dev` profile keeps line tables only and unpacks debug info
  (`split-debuginfo = "unpacked"`), which keeps the MSVC PDB small; use a
  custom profile when you need full debug info.
- Close leftover Chromium processes from aborted runs before rebuilding.

## Guidelines

- Keep changes consistent with the surrounding code and the existing module
  layout. New public items need a doc comment; the crate warns on missing docs.
- Add a regression test for every bug fix and a test for every new branch.
- User-visible changes update `CHANGELOG.md` (under `[Unreleased]`) and the
  relevant docs. `docs/` is published as a book, so keep links relative to
  `docs/` or absolute GitHub URLs.
- Public API changes are additive where possible. The API is `#[non_exhaustive]`
  so fields and variants can be added in a minor release; removals and signature
  changes need a major release. Run
  `cargo semver-checks check-release -p isis-report-lib` when in doubt.
- Formatting and clippy are enforced by CI; do not bypass them.
- No secrets, customer data or large binary files in commits. Test fixtures
  should be small and synthetic.

## AI-assisted contributions

AI assistance is welcome, but you are responsible for what you submit.

- Disclose AI assistance in the pull request when it produced a substantial
  part of the change.
- Review and understand the code you submit; do not paste unreviewed output.
- Never send secrets, customer data or private documents in a prompt.
- Treat model output as untrusted input: it can contain prompt injection or
  incorrect API usage.

## Commits and pull requests

- Write imperative, scoped commit messages (`feat: ...`, `fix: ...`,
  `docs: ...`, `test: ...`, `perf: ...`).
- One logical change per commit when possible.
- Describe the motivation, the behavior change and the testing in the pull
  request. Link the issue it closes.
- Wait for CI; a maintainer reviews and merges.

## Releases

Releases are maintainer-only and tag-driven; the process is documented in
[docs/release.md](docs/release.md).
