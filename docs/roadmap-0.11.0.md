# 0.11.0 plan: post-1.0-candidate features, docs and scale

## Goal

Ship the work that was deliberately left out of the `0.10.0` release candidate:
encrypted-PDF reading, the remaining PDF/A-4 flavours, a PDF/UA-2 spike, the
docs/adoption surface, performance measurements and the next coverage ratchet.
Everything stays additive.

## Scope

1. **Encrypted-PDF reading**
   - `list_pdf_attachments_with_password` and
     `extract_pdf_attachment_with_password`.
   - `decrypt_pdf` returns plain bytes.
   - CLI `attachments list|extract --password-env`.
2. **PDF conformance**
   - `PdfAConformance::A4` (base) and `A4e`: PDF 2.0, `pdfaid:part=4`,
     optional `pdfaid:conformance` (`E`/`F`), `pdfaid:rev=2020`, no Info
     dictionary.
   - Base `4` rejects attachments; `4e` and `4f` allow them.
   - PDF/A-4 of any level cannot be combined with PDF/UA-1.
   - A documented PDF/UA-2 spike ([spike-pdf-ua-2.md](spike-pdf-ua-2.md)).
3. **Docs and adoption**
   - PT-BR quickstart, gallery with committed outputs, runnable demo payload,
     Dockerfile + GHCR workflow, and a composite GitHub Action.
4. **Performance and scale**
   - Listing attachments never decompresses payload data.
   - Perf budgets for attachment listing/extraction.
   - A criterion benchmark for the attachment reader.
5. **Quality**
   - New edge-case tests across the modules.
   - Coverage stays above 95% with a 90% CI gate.

## Decisions

- Encrypted reading is additive: the existing functions keep failing closed on
  encrypted input, and the new `*_with_password` variants take `Option<&str>`.
- Passwords in the CLI come only from environment variables, matching `0.9.0`.
- PDF/A-4 base conformance has no `pdfaid:conformance` element; `conformance()`
  returns an empty string for it.
- PDF/UA-2 stays a spike: the empirical gap list is documented, but no output
  claims UA-2 yet.
- Docs assets are real CLI output from `demo/board_pack.json`.

## Out of scope

- Claiming PDF/UA-2 conformance.
- PDF/A-1b (Chromium emits PDF 1.7 with transparency).
- Python logger/pandas/DB-API parity.

## Acceptance criteria

- [ ] `cargo test --workspace --all-features` passes.
- [ ] `cargo clippy --workspace --all-features --all-targets -- -D warnings`
      passes.
- [ ] `cargo fmt --all -- --check` passes.
- [ ] Feature matrix passes (`--no-default-features`, each feature,
      `--all-features`).
- [x] veraPDF accepts `2b`, `3b`, `4`, `4e`, `4f` and `ua1` locally.
- [x] Encrypted PDFs can be listed, extracted and decrypted with the user or
      owner password; a wrong password fails closed.
- [x] `perf_check` passes with the new attachment budgets.
- [x] Total line coverage is 95.82% with the optional veraPDF tests (95.16%
      without); the CI gate is 90%, `pdf_backend` is 95.15% (92.56% without
      veraPDF) and `cli` is 95.50%.
- [x] The Docker image builds, runs `isis-report --version` and generates a
      PDF/UA report.
- [x] The action and the demo are documented and reproducible.
- [x] `0.11.0` is published via Trusted Publishing with the SBOM.
