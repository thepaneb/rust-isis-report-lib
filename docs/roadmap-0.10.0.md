# 0.10.0 plan: 1.0 release candidate

`0.10.0` is the release candidate for `1.0.0`. The goal is to freeze the public
contract without changing behavior, close the coverage gap against the Python
reference and make the release process boring.

## Status

- [x] Public-contract freeze with `#[non_exhaustive]` and builders.
- [x] Support, stability and upgrade documentation.
- [x] 95.10% total line coverage and a 90% CI gate.
- [x] Feature-matrix CI job.
- [x] `0.10.0` published via Trusted Publishing with the SBOM; the GitHub
      release is titled `v0.10.0` and docs.rs builds the crate.
- [ ] `1.0.0` after the feedback window.

## Scope

1. **API contract**
   - Apply `#[non_exhaustive]` to public option structs and enums.
   - Add builders where the attribute removes struct literals.
   - Document the public API in [stability.md](stability.md).
   - Add [SUPPORT.md](https://github.com/thepaneb/rust-isis-report-lib/blob/main/SUPPORT.md), [support.md](support.md) and
     [upgrade-1.0.md](upgrade-1.0.md).
2. **Quality**
   - Raise total line coverage to at least 95% and the CI gate to 90%.
   - Add edge-case tests for attachments, sections, CLI errors, formatting,
     payload validation and signing.
   - Add a feature-matrix CI job (`--no-default-features`, each feature in
     isolation, `--all-features`).
3. **Documentation and process**
   - README stability/support section.
   - Update the release checklist for the 90% gate.
   - Refresh the parity matrix and test counts.
4. **Release**
   - Publish `0.10.0` with the usual Trusted Publishing + SBOM flow.
   - After a short feedback window, publish `1.0.0` as a version bump with no
     code changes.

## Non-goals

- New PDF flavours (PDF/A-4 base/4e, PDF/UA-2) or encrypted-PDF reading.
- Python logger/pandas/DB-API parity.
- PT-BR documentation, gallery, demo, Docker or GitHub Action.
- Performance work beyond keeping the existing budgets green.

These remain candidates for `1.1` or later.

## Acceptance criteria

- [x] `cargo test --workspace --all-features` passes.
- [x] `cargo clippy --workspace --all-features --all-targets -- -D warnings`
      passes.
- [x] `cargo fmt --all -- --check` passes.
- [x] `cargo semver-checks check-release -p isis-report-lib` passes against the
      published baseline (the `0.x` minor reports the intentional
      `#[non_exhaustive]` break; it is recorded in the release notes).
- [x] `cargo doc -p isis-report-lib --no-deps --features "cli,arrow,sqlite,weasyprint-cli"`
      passes with `RUSTDOCFLAGS=-D warnings`.
- [x] Total line coverage is 95.10%; the CI gate is 90%.
- [x] veraPDF still accepts `2b`, `3b`, `4f` and `ua1` in the local checks.
- [x] The release workflow published `0.10.0`, the GitHub release is titled
      `v0.10.0`, and the SBOM asset is attached.
- [x] `cargo install isis-report-lib --version 0.10.0 --features cli` succeeds
      in a fresh directory and generates a PDF/UA file.

## Release sequence

1. Commit the stabilization work.
2. Bump `workspace.package.version` to `0.10.0`, update `CHANGELOG.md`, tag
   `v0.10.0`.
3. Watch CI and the release workflow; smoke-test the installed crate.
4. After the feedback window, bump to `1.0.0`, add the release notes and tag
   `v1.0.0`.

The `0.10.0` release is the last one allowed to break the `0.x` contract; the
`1.0.0` release is a freeze, not a redesign.
