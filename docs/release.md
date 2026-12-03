# Release checklist

## Preconditions

- [ ] Working tree is clean and `master` is up to date with `origin`.
- [ ] CI is green on all jobs: fmt, clippy, Linux/Windows/macOS tests, MSRV,
      cargo-deny, Chromium PDF e2e and the 85% coverage gate.
- [ ] `cargo test --workspace --all-features` passes locally.
- [ ] `cargo clippy --workspace --all-features --all-targets -- -D warnings`
      passes.
- [ ] `cargo fmt --all -- --check` passes.
- [ ] `cargo deny check` passes.
- [ ] `cargo +1.89 check -p isis-report-lib --features cli` passes.
- [ ] PDF e2e passes locally (or in CI):
      `cargo test -p isis-report-lib --features pdf pdf_backend::tests:: -- --ignored --test-threads=1`.
- [ ] No leftover `isis-report-chromium-*` profile directories.
- [ ] The crates.io account has a verified email address
      (<https://crates.io/settings/profile>).
- [ ] The `CARGO_REGISTRY_TOKEN` repository secret is configured for the
      `Release` workflow.

## Version and changelog

1. Bump `workspace.package.version` in `Cargo.toml`.
2. Run `cargo check --workspace` so `Cargo.lock` picks up the new version.
3. Move the `Unreleased` section in `CHANGELOG.md` to the release version and
   add the date.
4. Update any version in `README.md`/examples if present.

## Coverage

```console
cargo llvm-cov --workspace --all-features --summary-only
cargo llvm-cov --workspace --all-features --fail-under-lines 85 -- --include-ignored --test-threads=1
```

The threshold is a release gate; if a new feature lowers coverage, add a
regression test instead of lowering the gate. CI runs the same command with
`--include-ignored --test-threads=1` and a Chrome installation, so PDF e2e
coverage counts toward the 85% line gate.

## SBOM

Install `cargo-cyclonedx` once:

```console
cargo install cargo-cyclonedx --locked
```

Generate a CycloneDX JSON SBOM for the public crate:

```console
cd crates/isis-report-lib
cargo cyclonedx --format json --override-filename sbom
mv sbom.json sbom.cdx.json
```

Attach `sbom.cdx.json` to the GitHub release (do not commit build artifacts).

## Package review

```console
cargo package -p isis-report-lib --list
cargo publish -p isis-report-lib --dry-run
```

Confirm the package contains the README, LICENSE, templates, examples and
sources, and does not contain `target/`, local profiles or secrets.

Only `isis-report-lib` is published. `crates/isis-report-pdf` has
`publish = false` and is only a workspace facade.

## Publish

The `Release` workflow (`.github/workflows/release.yml`) publishes from a
`v*` tag using the `CARGO_REGISTRY_TOKEN` repository secret. It checks that the
tag matches the crate version, runs `cargo publish --dry-run --locked`, then
runs `cargo publish --locked`.

1. Confirm CI is green on the commit being released.
2. Create and push the tag:
   ```console
   git tag vX.Y.Z
   git push origin master --tags
   ```
3. Watch the `Release` workflow in GitHub Actions.

To publish without pushing a tag, run the workflow manually with `dry_run`
enabled first. Run it again with `dry_run` disabled only after the dry run
succeeds. Do not run `cargo publish` locally after the workflow has published
the same version; crates.io rejects duplicate versions.

Create a GitHub release from the tag using the changelog entry and attach the
SBOM artifact.

## Post-release

- [ ] `cargo install isis-report-lib --version X.Y.Z --features cli` succeeds.
- [ ] A fresh project can render HTML/CSV/XLSX and generate a PDF.
- [ ] The published crate docs build without warnings.
- [ ] Open a follow-up issue for any deferred parity work.
