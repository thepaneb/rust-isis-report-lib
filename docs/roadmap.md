# Roadmap

Updated after the `0.1.0` release.

## Current state

- `isis-report-lib 0.1.0` is published on crates.io and docs.rs.
- GitHub release `v0.1.0` includes the CycloneDX SBOM.
- Default branch: `main`; releases are tag-driven (`vX.Y.Z`).
- **278 Rust test entries**; the Python suite has **29 files / 452 tests**
  mapped in the [parity audit](parity.md).
- Line coverage: **90.80%** with `--include-ignored`; the CI gate is 85%.
- CI: 12 jobs covering fmt, clippy, semver, fuzz compilation, Linux/Windows/macOS
  tests, MSRV, cargo-deny, full Chromium PDF e2e on all three platforms,
  performance budgets and coverage.

## Now

### 0.1.1 + Trusted Publishing

1. Make `log` optional and enable it only with the `pdf` feature.
2. Fix the unused `homepage` workspace metadata warning.
3. Move `Unreleased` to `0.1.1`, bump `workspace.package.version` and update
   docs that mention the version.
4. Configure the crates.io Trusted Publisher for workflow `release.yml`.
5. Create the GitHub variable `CRATES_IO_TRUSTED_PUBLISHING=true`.
6. Tag `v0.1.1`; the `Release` workflow validates, publishes and attaches the
   SBOM. Remove `CARGO_REGISTRY_TOKEN` after OIDC is verified.

## Next

- Raise `pdf_backend` (85.70%) and `signing` (83.49%) coverage toward 90% and
  keep the overall coverage trend above 90%.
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
