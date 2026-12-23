# Release checklist

## Preconditions

- [ ] Working tree is clean and `main` is up to date with `origin`.
- [ ] CI is green on all jobs: fmt, clippy, semver checks, fuzz target
      compilation, Linux/Windows/macOS tests (with full Chrome PDF e2e on all
      three), MSRV, cargo-deny, performance budgets, the feature matrix and the
      90% coverage gate.
- [ ] `cargo test --workspace --all-features` passes locally.
- [ ] `cargo clippy --workspace --all-features --all-targets -- -D warnings`
      passes.
- [ ] `cargo fmt --all -- --check` passes.
- [ ] `cargo deny check` passes.
- [ ] `cargo +1.89 check -p isis-report-lib --features cli` passes.
- [ ] `cargo check --manifest-path fuzz/Cargo.toml --all-targets` passes.
- [ ] The feature matrix passes:
      `cargo check -p isis-report-lib --no-default-features` plus each feature
      in isolation.
- [ ] [support policy](support.md), [stability.md](stability.md) and the
      [upgrade guide](upgrade-1.0.md) are current.
- [ ] `cargo run --release -p isis-report-lib --features cli --example perf_check`
      passes.
- [ ] PDF e2e passes locally (or in CI):
      `cargo test -p isis-report-lib --features pdf pdf_backend::tests:: -- --ignored --test-threads=1`.
- [ ] No leftover `isis-report-chromium-*` profile directories.
- [ ] GitHub Pages is configured with **GitHub Actions** as its source
      (only needed once; the `Docs` workflow deploys `mdbook build`).
- [ ] The crates.io account has a verified email address
      (<https://crates.io/settings/profile>).
- [ ] The `CARGO_REGISTRY_TOKEN` repository secret is configured, or crates.io
      Trusted Publishing is enabled for the `Release` workflow.

## Version and changelog

1. Bump `workspace.package.version` in `Cargo.toml`.
2. Run `cargo check --workspace` so `Cargo.lock` picks up the new version.
3. Move the `Unreleased` section in `CHANGELOG.md` to the release version and
   add the date.
4. Update any version in `README.md`/examples if present.

## Release naming

The GitHub release title is exactly the tag: `vX.Y.Z`. Do not prefix it with the
crate name; the tag already identifies the package and version. The `Release`
workflow passes the checked-out tag as `--title`, and the tag remains coupled to
the crate version (`vX.Y.Z` for crate version `X.Y.Z`).

## Coverage

```console
cargo llvm-cov --workspace --all-features --summary-only
cargo llvm-cov --workspace --all-features --fail-under-lines 90 -- --include-ignored --test-threads=1
```

The threshold is a release gate; if a new feature lowers coverage, add a
regression test instead of lowering the gate. CI runs the same command with
`--include-ignored --test-threads=1` and a Chrome installation, so PDF e2e
coverage counts toward the 90% line gate. The current target is 95% total; the
gate is deliberately lower so a single untested error path does not block a
release.

## SBOM

The `Release` workflow generates a CycloneDX JSON SBOM for the public crate and
attaches it to the GitHub release automatically. The artifact is named
`isis-report-lib-X.Y.Z.sbom.cdx.json`.

To reproduce it locally:

```console
cargo install cargo-cyclonedx --locked
cd crates/isis-report-lib
cargo cyclonedx --format json --override-filename sbom
mv sbom.json sbom.cdx.json
```

Do not commit the generated SBOM; it is a release artifact.

## Package review

```console
cargo package -p isis-report-core --list
cargo package -p isis-report-pdf --list
cargo package -p isis-report-lib --list
for crate in isis-report-core isis-report-pdf isis-report-lib; do
  cargo publish -p "$crate" --dry-run
done
```

Confirm each package contains the README, LICENSE, templates, examples and
sources, and does not contain `target/`, local profiles or secrets.

Three crates are published: `isis-report-core` (value model, pyops, logging,
metadata and limits), `isis-report-pdf` (PDF backends and post-processing) and
`isis-report-lib` (the report pipeline, CLI, MCP, WASM and Python bindings).
Dependencies must be published in that order; the `Release` workflow does it.

## Trusted publishing (optional, recommended)

The crate already exists on crates.io, so the long-lived token can be replaced
by OIDC Trusted Publishing:

1. Open the crate settings on crates.io and add a Trusted Publisher for
   repository `thepaneb/rust-isis-report-lib`, workflow `release.yml`.
2. In GitHub, create the repository variable
   `CRATES_IO_TRUSTED_PUBLISHING=true` under
   **Settings > Secrets and variables > Actions > Variables**.
3. The workflow then exchanges a short-lived OIDC token with
   `rust-lang/crates-io-auth-action`; `CARGO_REGISTRY_TOKEN` remains as a
   fallback when the variable is absent.

## Publish

The `Release` workflow (`.github/workflows/release.yml`) publishes from a
`v*` tag. It checks that the tag matches the crate version, runs
`cargo publish --dry-run --locked`, publishes with the configured credential,
generates the SBOM, creates the GitHub release from the changelog entry and
uploads the SBOM.

1. Confirm CI is green on the commit being released.
2. Create and push the tag:
   ```console
   git tag vX.Y.Z
   git push origin main --tags
   ```
3. Watch the `Release` workflow in GitHub Actions.

To publish without pushing a tag, run the workflow manually with `dry_run`
enabled first. Run it again with `dry_run` disabled only after the dry run
succeeds. If crates.io succeeded but the GitHub release failed, rerun with
`skip_publish=true` to retry only the release/SBOM steps.

Do not run `cargo publish` locally after the workflow has published the same
version; crates.io rejects duplicate versions.

## Post-release

- [ ] `cargo install isis-report-lib --version X.Y.Z --features cli` succeeds.
- [ ] A fresh project can render HTML/CSV/XLSX and generate a PDF.
- [ ] The published crate docs build without warnings.
- [ ] The GitHub release contains the `isis-report-lib-X.Y.Z.sbom.cdx.json`
      asset.
- [ ] The GitHub release contains the CLI binaries
      (`isis-report-X.Y.Z-<target>.tar.gz|zip`).
- [ ] The `Docker` workflow published `ghcr.io/thepaneb/rust-isis-report-lib:X.Y.Z`
      and `docker run --rm ghcr.io/thepaneb/rust-isis-report-lib:X.Y.Z --version`
      prints the version.
- [ ] The `action/` default version points at the new release.
- [ ] Open a follow-up issue for any deferred parity work.
