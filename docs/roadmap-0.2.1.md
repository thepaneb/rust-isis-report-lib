# 0.2.1 plan: complete docs.rs input coverage

## Goal

Publish a docs-only patch (`0.2.1`) whose docs.rs build renders the Polars and
DuckDB input adapters, so every public feature-gated input function appears in
the generated API docs.

## Context

`docs.rs` currently builds `isis-report-lib` with:

```toml
[package.metadata.docs.rs]
features = ["cli", "arrow", "sqlite", "weasyprint-cli"]
```

`cli` pulls in PDF, XLSX, email and signing, but **not** `polars` or `duckdb`.
As a result, `from_polars`, `from_duckdb` and `from_duckdb_connection` are
missing from the generated docs even though they are public.

The `0.2.0` docs.rs build took **47s** and **3.35 GB** of the 6.4 GB sandbox
limit, so there is room, but Polars and DuckDB are the two heaviest optional
dependencies and must be measured before enabling them.

## Measurement (2026-12-04)

A clean local docs build with the proposed feature set:

```console
CARGO_TARGET_DIR=<disposable> cargo doc -p isis-report-lib --no-deps \
  --features "cli,arrow,sqlite,weasyprint-cli,polars,duckdb"
```

- **Time:** 5m20s-5m29s (two clean runs, Windows, stable 1.99.1).
- **Peak sampled memory:** about **2.5 GB** across `rustc`/`cargo` processes.
- **Result:** exit 0, `RUSTDOCFLAGS="-D warnings"`, docs generated.
- **Docs.rs limits:** 15 minutes / 6.4 GB, so enabling both is feasible.
  Docs.rs itself remains the final gate (nightly/Linux).

## Status

- [x] Clean build measured and within the docs.rs limits.
- [x] Docs.rs metadata now includes `polars` and `duckdb`.
- [x] CI runs `cargo doc` with the docs.rs feature set and `-D warnings`.
- [x] `0.2.1` was published; its docs.rs build failed and was fixed in `0.2.2`.

## Outcome (2026-12-04)

`0.2.1` was published, but its docs.rs build **failed**: `libduckdb-sys`
downloads a prebuilt DuckDB library at build time and the docs.rs sandbox has no
network. The docs.rs feature set was reverted in `0.2.2`, and the Polars/DuckDB
adapters now have a manual guide. `0.2.1` was yanked on 2026-12-04; see the
[0.2.2 fix plan](roadmap-0.2.2.md).

## Approach

Enable both features in the docs.rs metadata **after** proving a clean local
build fits the docs.rs limits. Fall back to a manual feature-gated API page if
the build is too heavy.

## Work items

1. **Measure a clean build**
   - Use a disposable target directory to avoid cache effects:
     ```console
     CARGO_TARGET_DIR=target-docsrs cargo doc -p isis-report-lib --no-deps \
       --features "cli,arrow,sqlite,weasyprint-cli,polars,duckdb"
     ```
   - Record wall time and peak memory on Linux (closest to docs.rs):
     ```console
     /usr/bin/time -v cargo doc ...
     ```
   - Target: comfortably below the 15-minute rustdoc limit and 6.4 GB RAM.
2. **Update docs.rs metadata**
   ```toml
   features = ["cli", "arrow", "sqlite", "weasyprint-cli", "polars", "duckdb"]
   ```
3. **Add a docs regression check**
   - Add a CI step (or extend an existing job) that runs `cargo doc` with the
     docs.rs feature set and `RUSTDOCFLAGS="-D warnings"`.
   - This catches feature-combination doc warnings before a release.
4. **Optional cleanup (separate decision)**
   - `env_logger` is an optional dependency with no use in the crate; remove it
     or document why it stays. It currently appears as a public feature flag.
5. **Release `0.2.1`**
   - Bump the workspace and `isis-report-pdf` versions.
   - Add a `0.2.1` CHANGELOG entry (documentation only).
   - Update `docs/migration-python.md` and the roadmap.
   - Run `cargo semver-checks` against `0.2.0`.
   - Tag `v0.2.1`; Trusted Publishing publishes and attaches the SBOM.
6. **Verify docs.rs**
   - The `0.2.1` build must list `from_polars`, `from_duckdb` and
     `from_duckdb_connection`.
   - Confirm the build remains within the sandbox limits.

## Acceptance criteria

- [x] Clean docs build with `polars` + `duckdb` measured and documented.
- [x] `docs.rs` metadata includes both features.
- [ ] `from_polars` and `from_duckdb*` appear in the docs.rs API.
- [x] `cargo doc` with the docs.rs feature set has no warnings.
- [ ] `cargo semver-checks` reports no breaking change against `0.2.0`.
- [ ] CI is green and `0.2.1` is published via Trusted Publishing with SBOM.

## Fallback

If the combined build exceeds roughly 10 minutes or approaches 6.4 GB:

1. Enable only the cheaper feature and keep the other in a manual page.
2. Or add a `Feature-gated inputs` section to the crate docs and
   `docs/migration-python.md` with signatures and examples, leaving docs.rs
   metadata unchanged.
3. Do not remove the feature-gated APIs from the crate; the fallback only changes
   how they are documented.

## Out of scope

- New input backends or API changes.
- Changing the default feature set.
- Reworking docs.rs metadata for unrelated crates.

## Risks

- **Build limits:** Polars/DuckDB can be slow and memory-hungry on docs.rs.
- **Nightly drift:** docs.rs uses nightly; local stable measurements are a
  strong but not exact proxy.
- **Docs-only patch:** metadata changes require a new version; `0.2.1` keeps the
  API unchanged and is the lowest-risk vehicle.
