# 0.2.2 plan: fix docs.rs and document feature-gated inputs

## Goal

Restore a green docs.rs build and make the Polars/DuckDB input adapters
discoverable without enabling features that docs.rs cannot build.

## Root cause

`0.2.1` enabled `polars` and `duckdb` in `[package.metadata.docs.rs]`. The
docs.rs build failed on `libduckdb-sys`:

```
Failed to set up libduckdb: io: failed to lookup address information:
Temporary failure in name resolution
```

The crate downloads a prebuilt DuckDB library during its build script, but the
docs.rs sandbox has no network. A local offline build with `polars` alone
succeeded (8m14s), but DuckDB cannot be built there without `bundled` (too heavy)
or a system library (not present).

## Decision

- Keep docs.rs on the known-good feature set:
  `["cli", "arrow", "sqlite", "weasyprint-cli"]`.
- Document `from_polars`, `from_duckdb` and `from_duckdb_connection` manually in
  [`feature-gated-inputs.md`](feature-gated-inputs.md).
- Link the manual guide from the crate docs, README and migration guide.
- Publish the fix as `0.2.2` (patch; no API changes).

## Work items

- [x] Restore the docs.rs metadata to the known-good feature set.
- [x] Point the CI docs step at the same feature set.
- [x] Add `docs/feature-gated-inputs.md` with signatures and examples.
- [x] Link the guide from `lib.rs`, README and the migration guide.
- [ ] Bump to `0.2.2`, update the CHANGELOG and publish via OIDC.
- [ ] Verify the docs.rs `0.2.2` build and links.

## Acceptance criteria

- [ ] docs.rs `0.2.2` builds successfully with the known-good feature set.
- [ ] The crate docs link to the manual feature-gated input guide.
- [ ] `from_polars` and `from_duckdb*` have documented signatures/examples.
- [ ] No public API changes; semver checks pass against `0.2.1`.
- [ ] CI is green and `0.2.2` is published with the SBOM.

## Risks

- **Doc drift:** manual signatures can drift from code. Keep the guide short and
  update it with the input adapters.
- **Discoverability:** users searching docs.rs for DuckDB see a crate-level
  explanation and a direct link instead of a generated function page.
- **Regression:** the docs.rs metadata must stay on the known-good set; CI now
  checks the same set.
