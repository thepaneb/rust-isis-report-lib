# Spike: PAdES signatures with a timestamp authority

Status: implemented through the `underskrift` crate; the design section below
is the historical record of the decision.

## Where we are

`sign_pdf` appends a `%ISIS-SIGNATURE` envelope after `%%EOF` (HMAC-SHA256 or
Ed25519). It is a tamper-evident origin seal, not a PDF digital signature:
readers ignore it, and it does not appear in the signature panel. PAdES is the
standard for real PDF signatures.

## What PAdES requires

- A signature field (`/Sig`, `/FT /Sig`, `/V` signature dictionary) added with
  an **incremental update**, so the original bytes stay untouched.
- A `/ByteRange` covering the whole file except the `/Contents` placeholder,
  which holds the DER-encoded CMS `SignedData` (detached, signing certificate
  included).
- PAdES baseline profiles (ETSI EN 319 142): **B-B** (CMS signature), **B-T**
  (plus an RFC 3161 timestamp token from a TSA), **B-LT** (validation data in a
  DSS) and **B-LTA** (archival timestamp).

## Ecosystem (checked December 2026)

| Need | Crate | State |
| --- | --- | --- |
| PDF signing | none | `signpdf` does not exist on crates.io; `pades` 0.1 is a **reader/validator**, not a signer |
| CMS SignedData | `cms` 0.2 | RustCrypto building block, no high-level builder |
| Certificates | `x509-cert` 0.3 | parse/build |
| Keys | `rsa` 0.10, `p256` 0.14, `ed25519-dalek` 3 | sign/verify |
| PDF edits | `lopdf` 0.47 | supports incremental updates |
| Test certificates | `rcgen` (dev-dependency) | self-signed certificates |

There is no ready-made signer, so B-B means assembling the CMS structure from
RustCrypto primitives.

## Proposed design

- Feature `pades = ["pdf", "dep:cms", "dep:x509-cert", "dep:der", "dep:rsa"]`
  plus one key backend per algorithm.
- API sketch:

  ```rust
  let signer = PadesSigner::from_pem(certificate_pem, key_pem)?;
  let signed = sign_pdf_pades(&pdf, &signer, None)?;              // B-B
  let stamped = sign_pdf_pades(&pdf, &signer, Some(&tsa))?;       // B-T
  ```

- `TimestampAuthority` is a **trait**: the application owns the HTTP client,
  credentials and TSA URL, consistent with the crate's no-network model.
- Two-pass signing: reserve a fixed `/Contents` size (e.g. 32 KiB), compute the
  `/ByteRange`, sign, then patch the bytes into the placeholder.

## Test plan

- Generate a self-signed certificate with `rcgen` in a fixture test.
- Verify the output independently: `openssl cms -verify` (B-B) and
  `openssl ts -verify` with a local timestamp response (B-T), plus the `pades`
  crate as a third-party reader.
- veraPDF validates PDF/A but not signatures; keep it for the archival
  combination (PAdES + PDF/A is a common pairing).
- Adobe Reader and DocuSign cannot run in CI; document manual checks.

## Risks

- Getting the incremental update and byte ranges exactly right is the hard
  part; a wrong range invalidates the signature silently.
- DER construction and certificate chain handling are error-prone without a
  high-level CMS crate.
- Timestamping needs a TSA at runtime, so it cannot be a default.
- Long-term validation (DSS, OCSP/CRL) is another profile on top.

## Recommendation

Start with **B-B** (no TSA) using a self-signed fixture, then add **B-T**
through the `TimestampAuthority` trait. Keep the existing seal for the cases
that only need integrity.

## Implemented

The `pades` feature wraps the [`underskrift`](https://crates.io/crates/underskrift)
crate (BSD-2-Clause, MSRV 1.75) instead of assembling CMS by hand:

```rust
let signed = sign_pdf_pades(&pdf, &pkcs12_bytes, "password")?;
```

`sign_pdf_pades` loads a PKCS#12 identity and `sign_pdf_pades_with_key` takes
an RSA DER key plus a certificate chain; both produce a PAdES B-B signature
with the ETSI.CAdES.detached subfilter. The PKCS#12 parser only understands
the classic encryption, so DER key material is the portable path. The tests
sign a gallery PDF with a synthetic self-signed identity
(`tests/fixtures/pades-key.der` and `pades-cert.der`) and check that the
original bytes are preserved and the signature dictionary is appended.

B-T (a timestamp on the signature) is `sign_pdf_pades_with_timestamp` behind
the `pades-timestamp` feature. `underskrift` 0.1 only creates the B-B
signature and ignores its own `pades_level`/`tsa_url` options, so the wrapper
computes the RFC 3161 message imprint over the CMS signature value, requests
the token with `underskrift`'s TSA client and embeds it as the
`signatureTimeStampToken` unsigned attribute (1.2.840.113549.1.9.16.2.14),
keeping the `/ByteRange` unchanged and zero-padding the 16 KiB `/Contents`
placeholder. Invalid keys or TSA URLs fail closed with typed signature errors.
The tests cover B-B signing with DER and PKCS#12 identities, the CMS rewrite
with a synthetic token, and the live TSA request is ignored unless `TSA_URL`
is set.
