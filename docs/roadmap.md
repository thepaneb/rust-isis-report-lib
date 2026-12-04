# Roadmap

Updated after the `0.1.1` release.

## Current state

- `isis-report-lib 0.1.1` is published on crates.io and docs.rs.
- GitHub release `v0.1.1` includes the CycloneDX SBOM.
- Trusted Publishing (OIDC) is active; the long-lived crates.io token secret
  has been removed.
- Default branch: `main`; releases are tag-driven (`vX.Y.Z`).
- **299 Rust test entries** plus **6 doctests**; the Python suite has **29 files
  / 452 tests** mapped in the [parity audit](parity.md).
- Line coverage: **92.28%** with `--include-ignored` (`report.rs` 98.76%);
  the CI gate is 85%.
- Rustdoc: `#![warn(missing_docs)]` with **zero missing docs** under default and
  all features; doctests cover the builder, service and input adapters.
- CI: 12 jobs covering fmt, clippy, semver, fuzz compilation, Linux/Windows/macOS
  tests, MSRV, cargo-deny, full Chromium PDF e2e on all three platforms,
  performance budgets and coverage.

## Now

- `0.2.0` **M1, M2 and M3 validation are complete**: typed `Report` builder
  and options, zero missing-doc warnings, doctests for the builder/service/
  inputs, no deprecations, semver checks green and 92.28% line coverage. The
  `0.2.0` release is intentionally deferred until requested.
- No release-blocking work: `0.1.1` shipped with Trusted Publishing. Keep CI
  green and monitor the release on crates.io/docs.rs.

## Next

- [0.2.0 plan: API ergonomics and stability](roadmap-0.2.md) - additive typed
  builders and options, documented deprecations, docs coverage and a stable
  path to 1.0.
- Keep `pdf_backend` and `signing` above 90% while the APIs evolve.
- Refresh the parity matrix test counts and keep `docs/parity.md` current.
- Review the [release checklist](release.md) after the first OIDC release.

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
- [Parity audit](parity.md)
- [Python migration guide](migration-python.md)
- [ADRs](adr/README.md)
- [Changelog](../CHANGELOG.md)

