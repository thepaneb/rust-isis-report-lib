# 0.8.0 plan: PDF/A-4f

## Goal

Add PDF/A-4f as an additive conformance target: PDF 2.0 output with embedded
files, while keeping PDF/A-2b/3b and PDF/UA output unchanged.

## Status

- [x] M1 conformance variant, PDF 2.0 header and XMP identification.
- [x] M2 attachment requirement and PDF/A-4f metadata.
- [x] M3 veraPDF 4f validation and CLI flag.
- [ ] M4 docs and release `0.8.0`.

## Decisions

- PDF/A-4f uses a PDF 2.0 header (`%PDF-2.0`), `pdfaid:part=4`,
  `pdfaid:conformance=F` and `pdfaid:rev=2020`.
- PDF/A-4f requires at least one embedded file; an empty attachment list is
  rejected before Chromium runs.
- PDF/A-4f writes XMP metadata but omits the legacy Info dictionary, as
  required by ISO 19005-4.
- PDF/A-4f keeps the sRGB output intent from PDF/A-2b/3b.
- PDF/A-4f cannot be combined with PDF/UA-1: UA1 requires a PDF 1.7 header.
  PDF/UA remains available with PDF/A-2b/3b. PDF/UA-2 is out of scope.
- Attachments reuse `PdfAttachment` and the existing `/Names/EmbeddedFiles` and
  `/AF` structure.
- PDF/A-2b still rejects attachments; PDF/A-3b is unchanged.

## API

`PdfAConformance` is `#[non_exhaustive]`, so the new variant is additive:

```rust
pub enum PdfAConformance {
    A2b,
    A3b,
    A4f,
}
```

```rust
let profile = PdfProfile::new()
    .with_pdf_a(PdfAConformance::A4f)
    .with_attachment(PdfAttachment::new(
        "data.csv",
        "text/csv",
        b"a,b\n1,2\n".to_vec(),
    ));
```

CLI: `--pdf-a 4f` together with at least one `--attach`.

## In scope

- `PdfAConformance::A4f`, `part() == 4`, `conformance() == "F"`.
- PDF 2.0 version, `pdfaid:rev=2020`, no Info dictionary.
- Attachment requirement validation and clear errors.
- CLI `--pdf-a 4f`.
- Unit tests for version, XMP, Info removal and attachment validation.
- veraPDF 4f validation with an attachment.
- README, migration guide, roadmap and changelog updates.

## Out of scope

- PDF/A-4 base or PDF/A-4e.
- PDF/UA-2.
- PDF/A-1b, PDF/X, encryption and OCR.
- Changing the PDF/A-2b/3b or PDF/UA output.

## Acceptance criteria

- [x] PDF/A-4f with an attachment passes veraPDF `4f`.
- [x] PDF/A-4f without attachments fails before rendering.
- [x] PDF/A-4f XMP contains part 4, conformance F and rev 2020.
- [x] PDF/A-4f output has a PDF 2.0 header and no Info dictionary.
- [x] PDF/A-2b/3b validation and attachments still pass.
- [x] PDF/A-4f + PDF/UA-1 fails with a clear error.
- [x] Coverage stays above 90% and `pdf_backend` stays above 90%
      (92.37% total, `pdf_backend` 91.74%).
- [ ] `0.8.0` is published via Trusted Publishing with the SBOM.
