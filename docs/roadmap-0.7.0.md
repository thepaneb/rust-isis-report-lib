# 0.7.0 plan: PDF/UA links and attachment reading

## Goal

Restore clickable table-of-contents links in PDF/UA output without breaking
UA1, and let callers list and extract embedded files from existing PDFs. Both
features are additive and keep the current API signatures working.

## Status

- [x] M1 clickable TOC with annotation `/Contents`.
- [x] M2 attachment listing and extraction API.
- [x] M3 CLI `attachments list|extract`.
- [x] M4 tests and docs; release folded into `0.8.0`.

## Decisions

- PDF/UA TOC links are restored. Each `/Link` annotation receives a `/Contents`
  entry with the real TOC title; a generic label is not acceptable.
- The TOC title map is derived from the prepared report sections and passed to
  the PDF backend through a crate-private parameter. Public render functions
  keep their signatures.
- Chromium does not emit `LBody` for `<ul><li>` content, so PDF/UA TOCs use a
  `<nav>` with paragraph links. Non-PDF/UA markup keeps the list.
- Non-ASCII annotation titles are written as UTF-16BE strings with a BOM.
- Attachment reading is fail-closed: encrypted PDFs, missing streams, invalid
  name trees and oversized decompressed data return a clear error.
- The reader supports nested name trees and `/AF`-only files, and caps each
  extraction at 64 MiB (`PDF_ATTACHMENT_MAX_BYTES`).
- The CLI exposes a dedicated `attachments` subcommand:
  `attachments list <pdf>` and `attachments extract <pdf> --name <name> [-o <path>]`.
- Extraction writes raw bytes; `-o -` writes to stdout. Text output is never
  mixed with binary data.
- PDF/A-4f and AES-256 encryption remain scheduled for `0.8.0` and `0.9.0`.

## API sketch

```rust
/// Metadata for one embedded file, without its bytes.
#[non_exhaustive]
pub struct PdfAttachmentInfo {
    pub name: String,
    pub description: Option<String>,
    pub mime_type: String,
    pub size: usize,
    pub relationship: PdfAttachmentRelationship,
}

pub fn list_pdf_attachments(pdf: &[u8]) -> Result<Vec<PdfAttachmentInfo>, PdfError>;
pub fn extract_pdf_attachment(pdf: &[u8], name: &str) -> Result<Vec<u8>, PdfError>;
```

Both functions accept PDFs produced by this crate and by other tools. Name-tree
lookup is case-sensitive and uses the `/F` or `/UF` name, preferring `/UF`.

## In scope

- `/Contents` on TOC link annotations, matched by named destination.
- Remove the text-only PDF/UA TOC branch and keep `<ul><li><a>` markup.
- `list_pdf_attachments` and `extract_pdf_attachment` with size limits.
- CLI `attachments list` and `attachments extract`, including `--json` for list.
- Unit tests for name trees, missing files, filters, encrypted PDFs and limits.
- A Chromium + veraPDF test for a PDF/UA TOC with clickable links.
- README, migration guide, roadmap and changelog updates.

## Out of scope

- Updating or deleting attachments inside a PDF.
- Extracting attachments from encrypted PDFs; decrypt first.
- PDF/A-4f (0.8.0) and encryption/permissions (0.9.0).
- OCR, PDF/X and PDF/A-1b.

## Milestones

### M1: PDF/UA TOC links

- Collect anchor-to-title pairs from the prepared sections.
- Pass the map to the PDF backend without changing public signatures.
- Set `/Contents` on `/Link` annotations by destination.
- Restore the link-based TOC macro for PDF/UA.
- Validate UA1 and assert every link annotation has a non-empty `/Contents`.

### M2: Attachment reading

- Implement name-tree traversal and `/Filespec` resolution.
- Read `/EF/F` streams with FlateDecode and enforce a decompressed-size limit.
- Return metadata for `list_pdf_attachments` and bytes for
  `extract_pdf_attachment`.
- Test regular PDFs, PDF/A-3b, nested name trees, missing names, malformed
  files and encrypted input.

### M3: CLI

- Add `attachments list <pdf> [--json]`.
- Add `attachments extract <pdf> --name <name> [-o <path>]`.
- Reject `-o -` for list output and keep binary stdout for extraction only.

### M4: Release

- Run tests, clippy, docs, semver, coverage, performance and package checks.
- Publish `0.7.0` via Trusted Publishing with the SBOM after approval.

## Acceptance criteria

- [x] PDF/UA with a TOC passes veraPDF UA1 and every link has real `/Contents`.
- [x] Non-PDF/UA TOC markup is unchanged.
- [x] `list_pdf_attachments` reads regular and PDF/A-3b files.
- [x] `extract_pdf_attachment` round-trips the embedded bytes.
- [x] Missing, duplicate, malformed and oversized attachments fail closed.
- [x] CLI list/extract are covered by e2e tests.
- [x] No breaking API changes; semver checks pass.
- [x] Coverage stays above 90% and `pdf_backend` stays above 90%
      (92.35% total, `pdf_backend` 91.76%).
- [ ] The 0.7.0 features ship with `0.8.0` (publication pending).

## Risks

- **Structure mapping:** the anchor-to-title map must cover every TOC link; any
  unmatched link keeps the text-only fallback for that item.
- **Decompression bombs:** enforce byte limits before returning extracted data.
- **Name encoding:** PDF text strings may be UTF-16BE; decode `/UF` first.
- **Encrypted input:** return an explicit error instead of partial output.
