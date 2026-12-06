# 0.6.0 plan: PDF attachments (PDF/A-3b)

## Goal

Complete the PDF/A-3b target with embedded files and expose attachments for
regular PDFs as well, without changing `PdfOptions`.

## Status

- [x] M1 attachment model, validation and PDF structure.
- [x] M2 PDF/A-3b validation with veraPDF.
- [x] M3 CLI `--attach`, docs and e2e tests.
- [x] M4 release: `0.6.0` published with the SBOM.

## Decisions

- Attachments live in `PdfProfile.attachments` and are added with
  `with_attachment`.
- Attachments are accepted for regular PDFs and PDF/A-3b. PDF/A-2b rejects
  attachments with a clear error.
- CLI syntax is `--attach <path>`, repeatable. The attachment name is the file
  basename; MIME is inferred from the extension with
  `application/octet-stream` as fallback.
- The PDF/A-3b `AFRelationship` defaults to `/Unspecified` and can be
  overridden through the API.
- Encryption, OCR and embedded-file extraction remain out of scope.

## In scope

- `PdfAttachment` (`name`, `description`, `mime_type`, `data`, `relationship`).
- Base64 serde for attachment bytes.
- Catalog `/Names/EmbeddedFiles`, `/AF`, `/Filespec` and `/EmbeddedFile`
  streams.
- Validation: empty names, duplicate names and PDF/A-2b incompatibility.
- CLI `--attach` with repeatable paths and MIME inference.
- veraPDF PDF/A-3b validation with an attachment.
- Docs, changelog and release notes.

## Out of scope

- Encryption and permissions.
- Attachments under PDF/A-2b or PDF/A-1b.
- Extracting, listing or updating existing embedded files.
- OCR, PDF/A-4, PDF/X and Ghostscript post-processing.

## API sketch

```rust
pub enum PdfAttachmentRelationship {
    Unspecified,
    Data,
    Source,
    Alternative,
    Supplement,
    EncryptedPayload,
    FormData,
    Schema,
}

pub struct PdfAttachment {
    pub name: String,
    pub description: Option<String>,
    pub mime_type: String,
    pub data: Vec<u8>,
    pub relationship: PdfAttachmentRelationship,
}

impl PdfAttachment {
    pub fn new(name: impl Into<String>, mime_type: impl Into<String>, data: impl Into<Vec<u8>>) -> Self;
    pub fn with_description(self, description: impl Into<String>) -> Self;
    pub fn with_relationship(self, relationship: PdfAttachmentRelationship) -> Self;
}

pub struct PdfProfile {
    pub attachments: Vec<PdfAttachment>,
    // existing fields...
}

impl PdfProfile {
    pub fn with_attachment(self, attachment: PdfAttachment) -> Self;
    pub fn with_attachments(self, attachments: impl IntoIterator<Item = PdfAttachment>) -> Self;
}
```

The low-level renderer gets a new additive function:

```rust
pub async fn render_html_to_pdf_with_metadata_and_attachments(
    html: &str,
    options: &PdfOptions,
    metadata: &PdfMetadata,
    pdf_ua: bool,
    pdf_a: Option<PdfAConformance>,
    attachments: &[PdfAttachment],
) -> Result<Vec<u8>, PdfError>;
```

The existing functions delegate with an empty attachment slice.

## Milestones

### M1: Model and PDF structure

- Add `PdfAttachment`, `PdfAttachmentRelationship`, serde and builders.
- Add `PdfProfile.attachments`, `with_attachment` and `with_attachments`.
- Validate names, MIME types and PDF/A-2b compatibility.
- Write `/Names/EmbeddedFiles`, `/AF`, `/Filespec` and `/EmbeddedFile`.
- Tests: serialization, catalog structure, stream content and validation.

### M2: PDF/A-3b validation

- Generate a real PDF/A-3b with an attachment through Chromium.
- Validate with veraPDF `--flavour 3b`; keep the test local/ignored.
- Verify a regular PDF attachment and the PDF/A-2b rejection path.

### M3: CLI and docs

- CLI: repeatable `--attach <path>` with basename and MIME inference.
- e2e: generate a PDF/A-3b with an attachment and inspect `/Names`, `/AF`
  and the embedded stream.
- Docs: README, migration guide, PDF/A-3b attachment section and release
  notes.

### M4: Release

- Run tests, clippy, docs, package, semver, coverage and performance budgets.
- Publish `0.6.0` via Trusted Publishing with the SBOM.

## Acceptance criteria

- [x] `PdfProfile::with_attachment` writes a valid embedded file and catalog
  association.
- [x] PDF/A-3b with an attachment passes veraPDF `3b`.
- [x] PDF/A-2b with an attachment fails before launching Chromium.
- [x] Regular PDFs can carry attachments without a PDF/A profile.
- [x] CLI `--attach` is covered by an e2e test and MIME inference.
- [x] Coverage stays above 90%, docs have zero warnings and semver checks pass
  (92.37% line coverage).
- [x] `0.6.0` is published via Trusted Publishing with the SBOM.

## Risks

- **PDF/A-3 details:** `/AFRelationship`, `/Names` and `/AF` must agree;
  veraPDF is the gate.
- **Filename encoding:** non-ASCII names need a valid PDF text string; start
  with literal strings and add UTF-16BE if validation requires it.
- **Size:** attachments can be large; the API accepts bytes and the CLI reads
  files, so document limits remain the caller's responsibility.
- **Conformance conflict:** attachments are invalid under PDF/A-2b and must
  fail closed.
