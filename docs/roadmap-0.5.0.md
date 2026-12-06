# 0.5.0 plan: PDF/A archival output

## Goal

Add PDF/A-2b and PDF/A-3b targets to the corporate PDF pipeline, reusing the
metadata, tagging, font audit and CLI work shipped in `0.4.0`.

## Status

- [x] M1 profile model, ICC output intent and PDF/A XMP.
- [x] M2 structural validation and optional veraPDF coverage.
- [x] M3 CLI, docs and e2e tests.
- [x] M4 release: `0.5.0` published with the SBOM.

## Decisions

- Targets: **PDF/A-2b and PDF/A-3b**. PDF/A-1b, PDF/A-4 and PDF/X remain out
  of scope.
- ICC: bundle the ICC `sRGB2014.icc` profile, whose license permits copying,
  distribution and embedding. Keep the copyright/identification fields intact.
- veraPDF: keep it as a local/ignored validation test, not a mandatory CI job.
- PDF/A-3b support does not add an attachment API in this release; embedded
  files stay out of scope.
- PDF/A and PDF/UA can be combined. The XMP packet carries both `pdfaid` and
  `pdfuaid` markers when both profiles are enabled.

## In scope

- `PdfAConformance` (`A2b`, `A3b`) and `PdfProfile.pdf_a`.
- A bundled sRGB ICC output intent (`/OutputIntents`, `/GTS_PDFA1`).
- PDF/A XMP (`pdfaid:part`, `pdfaid:conformance`) and PDF version 1.7.
- Consistent Info/XMP metadata, embedded fonts and no encryption.
- `PdfProfile::with_pdf_a` and CLI `--pdf-a <2b|3b>`.
- Optional veraPDF test for PDF/A-2b/3b; clear skip instructions.
- Docs for the profile, licensing of the ICC asset and validation workflow.

## Out of scope

- PDF/A-1b (PDF 1.4/transparency restrictions), PDF/A-4 and PDF/X.
- ICC profile generation or user-supplied output intents.
- Attachments/embedded files, encryption, OCR and Ghostscript post-processing.
- Mandatory veraPDF CI job.

## API sketch

```rust
pub enum PdfAConformance {
    A2b,
    A3b,
}

pub struct PdfProfile {
    pub pdf_ua: bool,
    pub pdf_a: Option<PdfAConformance>,
    pub metadata: Option<PdfMetadata>,
}

impl PdfProfile {
    pub fn with_pdf_a(self, pdf_a: PdfAConformance) -> Self;
}
```

The existing `Report::export_pdf_with_profile*` and
`ReportService::generate_pdf*_with_profile*` methods carry the new profile
without changing `PdfOptions`.

## Milestones

### M1: Profile model and PDF/A metadata

- Add `PdfAConformance`, `PdfProfile.pdf_a` and `with_pdf_a`.
- Add the `sRGB2014.icc` asset with attribution/license notice.
- Set the PDF version to 1.7 and add the output intent and ICC stream.
- Write `pdfaid:part`/`pdfaid:conformance` XMP and keep Info/XMP in sync.
- Tests: serialization, XMP contents, catalog output intent and PDF version.

### M2: Structural validation

- Check PDF/A-2b/3b requirements that affect our pipeline: embedded fonts,
  metadata, no encryption and output intent.
- Add ignored veraPDF tests for `--flavour 2b` and `--flavour 3b`; print
  instructions when `VERAPDF` is unavailable.
- Exercise PDF/A and PDF/UA together and verify both XMP markers.
- Validated with veraPDF 1.30.4 (Docker) for PDF/A-2b and PDF/A-3b.

### M3: CLI and docs

- CLI: `--pdf-a <2b|3b>` with the same PDF-only guard as `--pdf-ua`.
- e2e: generate a PDF/A through the binary, parse the output and assert the
  output intent, XMP and fonts.
- Docs: README, migration guide, PDF/A section, ICC attribution and release
  notes.

### M4: Release

- Run tests, clippy, docs, package, semver, coverage and performance budgets.
- Publish `0.5.0` via Trusted Publishing with the SBOM.

## Acceptance criteria

- [x] `PdfProfile::with_pdf_a(A2b/A3b)` produces a PDF/A-2b/3b marker and an
  sRGB output intent.
- [x] Info and XMP metadata stay consistent; all fonts remain embedded.
- [x] PDF/A and PDF/UA can be enabled together without conflicting XMP.
- [x] veraPDF validation is documented and passes when the tool is available
  (validated with veraPDF 1.30.4).
- [x] CLI `--pdf-a` is covered by an e2e test.
- [x] Coverage stays above 90%, docs have zero warnings and semver checks pass
  (92.31% line coverage).
- [x] `0.5.0` is published via Trusted Publishing with the SBOM.

## Risks

- **Chromium output differences:** PDF/A-2b allows transparency, but some
  Chromium constructs may still need post-processing; veraPDF is the honest
  gate.
- **ICC licensing:** keep the original `sRGB2014.icc` unchanged and preserve
  its copyright/identification fields.
- **XMP drift:** PDF/A metadata and Info must be generated from one resolved
  `PdfMetadata` value.
- **PDF/A-3b expectations:** without an attachment API, 3b is a conformance
  marker, not an embedded-file feature.
