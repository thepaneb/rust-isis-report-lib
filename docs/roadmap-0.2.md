# 0.2.0 plan: API ergonomics and stability

## Goal

Make the common path from JSON/rows to HTML/CSV/XLSX/PDF shorter and more
discoverable, without breaking existing users. The release is **additive with
documented deprecations**; no public API is removed before `1.0`.

## Principles

- Keep all current functions and Python-compatible aliases working.
- New APIs delegate to the existing service/pipeline; no second implementation.
- Every new entry point has rustdoc, a doctest and a migration note.
- Deprecations produce warnings with a replacement path and remain until `1.0`.
- Semver checks, coverage and performance gates stay green.

## Status

- **M1 implemented** (2026-12-03): `ReportBuilder`/`Report`, `RenderOptions`,
  `CsvOptions`, `TextOptions`, `XlsxOptions`, chainable `Meta` setters and root
  re-exports. Tests cover the builder, HTML/CSV/text/XLSX exports, quota
  tightening, non-array append errors, JSON/TOON inputs and the ignored
  Chromium PDF path.
- **M2 in progress**: README, migration guide and `quickstart` now show the
  builder first; `missing_docs` and rustdoc coverage remain.

## Milestones

### M1: Typed entry points (additive)

- [x] `ReportBuilder`/`Report`:
  - title, subtitle, company, locale, currency, direction
  - layout and data from `Value`, `serde_json::Value`, rows or TOON
  - validation at `build()` with the existing payload rules
- [x] `RenderOptions`, `CsvOptions`, `TextOptions`, `XlsxOptions` option
  structs with `Default` and value equality.
- [x] `MetaBuilder` or chainable `Meta` setters for common metadata.
- [x] `impl From<serde_json::Value> for Value` and small scalar conversions.
- [x] Re-export the new types from the crate root and document feature gates.

Target sketch:

```rust
use isis_report_lib::{CsvOptions, RenderOptions, Report};

let report = Report::builder()
    .title("Sales")
    .locale("en-US")
    .layout(serde_json::json!({
        "product": {"label": "Product", "format_mask": "str"},
        "total": {"label": "Total", "format_mask": "currency"}
    }))
    .data(serde_json::json!([{"product": "Pen", "total": 12.5}]))
    .build()?;

let html = report.render_html(&RenderOptions::default())?;
let csv = report.export_csv(CsvOptions::default())?;
```

`inline_css: true` requires the `email` feature.

### M2: Documentation and deprecations

- Enable `#![warn(missing_docs)]` and document public items.
- Raise rustdoc coverage from the current ~42% toward 80%.
- Add doctests for the builder, service and input adapters.
- Update README, migration guide and examples to show the new path first.
- Deprecate only clearly redundant aliases, never Python compatibility entry
  points; keep every deprecated item working until `1.0`.

### M3: Validation and release

- Add compile/doctest coverage for the new API.
- Run `cargo semver-checks` against `0.1.1`; expect only additions.
- Keep coverage above 90% and performance budgets met.
- Release `0.2.0` through the OIDC `Release` workflow with SBOM.

## Compatibility policy

| Change | Allowed in 0.2.0 |
| --- | --- |
| New types/functions/options | Yes |
| New trait implementations | Yes |
| Deprecation warning with replacement | Yes |
| Removal or signature change | No, not before 1.0 |
| Behavior change in existing API | Only with a documented migration note |

## Out of scope

- New export formats (DOCX, PDF/A, WASM) and streaming I/O; keep those for a
  later minor release.
- Python-only adapters (pandas/DB-API) remain N/A.
- Rewriting the `Value` or template model.

## Acceptance criteria

- [x] Existing tests, examples and Python aliases unchanged.
- [x] `cargo semver-checks` reports no breaking change against 0.1.1.
- [ ] `cargo doc` has no warnings and public API docs coverage is at least 80%.
- [x] New builder has doctests and is used by the quickstart example.
- [x] Coverage stays at or above 90% and performance budgets pass.
- [ ] `0.2.0` published via Trusted Publishing with the SBOM attached.

## Risks

- **API duplication:** wrappers can drift from the canonical service. Mitigate
  by delegating every method to `ReportService`/`prepare_report`.
- **Documentation load:** missing-docs warnings expose a large backlog. Land
  docs module by module and keep the warning enabled.
- **Deprecation fatigue:** only mark aliases that have a strictly better
  canonical spelling; do not deprecate Python parity names.
