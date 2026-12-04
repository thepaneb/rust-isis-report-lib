# Roadmap

Updated after the `0.2.2` release.

## Current state

- `isis-report-lib 0.2.2` is published on crates.io and docs.rs.
- GitHub release `v0.2.2` includes the CycloneDX SBOM.
- `0.2.1` is **yanked**: its docs.rs build failed because DuckDB downloads a
  prebuilt library at build time; `0.2.2` supersedes it.
- Trusted Publishing (OIDC) is active; the long-lived crates.io token secret
  has been removed.
- Default branch: `main`; releases are tag-driven (`vX.Y.Z`).
- **312 Rust test entries**, including **11 doctests**; the Python suite has
  **29 files / 452 tests** mapped in the [parity audit](parity.md).
- Line coverage: **92.36%** with `--include-ignored` (`report.rs` 98.76%, inputs 91.24%);
  the CI gate is 85%.
- Rustdoc: `#![warn(missing_docs)]` with **zero missing docs** under default and
  all features; doctests cover the builder, service and input adapters.
- CI: 12 jobs covering fmt, clippy, semver, fuzz compilation, Linux/Windows/macOS
  tests, MSRV, cargo-deny, full Chromium PDF e2e on all three platforms,
  performance budgets and coverage.

## Now

- `0.2.2` restored the docs.rs build and documents the Polars/DuckDB adapters in
  the feature-gated input guide; `0.2.0` added the typed `Report` builder and
  options, zero missing-doc warnings, doctests and 92.28% line coverage.
- Keep CI green and monitor the `0.2.2` release on crates.io/docs.rs.

## Next

- [0.3.0 plan: incremental I/O and scale](roadmap-0.3.0.md) - reader/writer
  adapters, early limits, CLI stdin/stdout and 100k-row benchmarks.
- Keep `pdf_backend` and `signing` above 90% while the APIs evolve.
- Refresh the parity matrix test counts and keep `docs/parity.md` current.
- Keep the [release checklist](release.md) current after each release.

## Later or deferred

- **Python logger filter:** Python installs a logging filter; Rust exposes the
  safe `log_value` helper and leaves logger setup to the application (N/A).
- **Pandas / arbitrary DB-API:** Python-only; Rust provides `from_rows`, Arrow,
  Polars, DuckDB and SQLite adapters.
- **API reference test:** Python checks a Markdown reference; Rust uses rustdoc
  and docs.rs.
- **Browser matrix:** PDF is Chromium-only by design; Firefox/WebKit are out of
  scope.
- **Additional locales:** the 13-locale matrix matches Babel; locales outside it
  use ICU4X/CLDR and may differ in edge cases.

## Ongoing

- Weekly `cargo-fuzz` workflow.
- `cargo-semver-checks` against the latest published crate.
- `cargo-deny`, MSRV 1.89 and multi-platform test jobs.
- Coverage and performance budgets on every push/PR.

## Links

- [Release checklist](release.md)
- [0.2.0 plan (shipped)](roadmap-0.2.md)
- [0.2.1 docs.rs attempt](roadmap-0.2.1.md)
- [0.2.2 docs.rs fix (shipped)](roadmap-0.2.2.md)
- [0.3.0 plan: incremental I/O and scale](roadmap-0.3.0.md)
- [Feature-gated input adapters](feature-gated-inputs.md)
- [Parity audit](parity.md)
- [Python migration guide](migration-python.md)
- [ADRs](adr/README.md)
- [Changelog](../CHANGELOG.md)

