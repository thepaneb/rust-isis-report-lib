# 0.9.0 plan: AES-256 encryption and permissions

## Goal

Add optional AES-256 encryption with user/owner passwords and document
permissions for regular PDFs, without changing existing output when encryption
is not requested.

## Status

- [x] M1 encryption and permission model with password redaction.
- [x] M2 AES-256 V5/R6 post-processing and permission bits.
- [x] M3 CLI environment-based passwords and permission lists.
- [x] M4 tests, docs and release `0.9.0`.

## Decisions

- Encryption uses the PDF 2.0 AES-256 security handler (`V 5`, `R 6`) through
  lopdf's `EncryptionVersion::V5`/`Aes256CryptFilter`.
- `PdfEncryption::new(user_password, owner_password)` defaults to all
  permissions. An empty user password is allowed for owner-only permissions;
  both passwords empty is rejected.
- `PdfPermissions` defaults to `all()`; `none()` plus `with_*` builders creates
  restricted sets. Copy-for-accessibility stays enabled regardless of the copy
  permission.
- XMP metadata is encrypted by default; `with_encrypt_metadata(false)` leaves it
  readable.
- PDF/A and PDF/UA output reject encryption: PDF/A forbids encryption and
  PDF/UA-1 encrypted output is not validated in this release.
- Passwords are redacted from `Debug`; `PdfProfile` does not serialize
  encryption settings.
- The CLI never accepts passwords as flags. It reads them from environment
  variables named by `--user-password-env`/`--owner-password-env` to avoid shell
  history and process listings.
- The CLI permission list accepts `all`, `none`, `print`, `high-quality-print`,
  `modify`, `copy`, `annotate`, `fill-forms` and `assemble`.

## API sketch

```rust
pub struct PdfPermissions {
    pub print: bool,
    pub print_high_quality: bool,
    pub modify: bool,
    pub copy: bool,
    pub annotate: bool,
    pub fill_forms: bool,
    pub assemble: bool,
}

pub struct PdfEncryption {
    pub user_password: String,
    pub owner_password: String,
    pub permissions: PdfPermissions,
    pub encrypt_metadata: bool,
}

impl PdfProfile {
    pub fn with_encryption(self, encryption: PdfEncryption) -> Self;
    pub fn without_encryption(self) -> Self;
}
```

## In scope

- AES-256 V5/R6 encryption with user/owner passwords.
- Permission bits for print, high-quality print, modify, copy, annotate,
  fill-forms and assembly.
- CLI env password inputs, `--permissions` and `--no-encrypt-metadata`.
- Fail-closed validation: empty passwords, >127-byte passwords, NUL bytes and
  conformance conflicts.
- Unit, e2e and ignored Chromium tests for encrypted output.
- README, migration guide, roadmap and changelog updates.

## Out of scope

- RC4/AES-128 legacy encryption.
- Reading or decrypting arbitrary encrypted PDFs.
- Encryption combined with PDF/A or PDF/UA-1.
- Certificate-based encryption and DRM.

## Acceptance criteria

- [x] Encrypted PDFs open with the user and owner passwords and reject a wrong
      password.
- [x] Permission bits are written and copy/modify restrictions are preserved.
- [x] Empty, oversized and NUL-containing passwords fail closed.
- [x] PDF/A and PDF/UA reject encryption.
- [x] CLI reads passwords only from environment variables.
- [x] `--permissions` accepts the documented list and rejects unknown names.
- [x] Coverage stays above 90% and `pdf_backend` stays above 90%
      (92.47% total, `pdf_backend` 92.09%).
- [x] `0.9.0` is published via Trusted Publishing with the SBOM.
