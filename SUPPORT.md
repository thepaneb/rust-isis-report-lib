# Support policy

This page is the short version. The full policy, including the public API
contract and the upgrade process, lives in [docs/support.md](docs/support.md)
and [docs/stability.md](docs/stability.md).

## Supported versions

The latest two minor releases of the current series receive fixes. For the
1.x series that means `1.N` and `1.N-1`; while the crate is still `0.x`, the
latest minor is fully supported and the previous minor receives security fixes
only.

| Version | Supported |
| --- | --- |
| `0.11.x` | Yes |
| `0.10.x` | Security fixes only |
| Earlier | No |

Security fixes target the latest two minors. A critical issue may be backported
further when the fix is small and the affected version is still widely used;
that decision is documented in the advisory.

## Minimum supported Rust version

The MSRV is **Rust 1.89**. It can rise in a minor release, never in a patch,
and the new value is announced in `CHANGELOG.md` and checked by CI. The MSRV
covers the library and the `cli` feature.

## Deprecation

A public item is deprecated for at least one minor release before removal.
Deprecated items keep working, carry `#[deprecated]` with a replacement, and
are listed in the changelog. Removal happens only in a major release, except
for security fixes that cannot be expressed without breaking the contract; such
cases are called out in the advisory.

## What is supported

- The public library API on Linux, macOS and Windows.
- The `isis-report` CLI when built with the `cli` feature.
- The Chromium/CDP PDF backend when Chrome or Chromium is installed.
- Feature-gated input adapters (`arrow`, `polars`, `duckdb`, `sqlite`) when the
  feature is enabled.
- The optional external WeasyPrint shim (`weasyprint-cli`) on a best-effort
  basis.

## What is not supported

- Bundling or installing Chromium, veraPDF or WeasyPrint.
- Byte-for-byte PDF parity with the Python/Playwright reference.
- Python-only integrations (pandas dataframes and arbitrary DB-API
  connections); use `from_rows`, Arrow, Polars, DuckDB or SQLite instead.
- Browser engines other than Chromium for PDF output.

## Getting help

- Usage questions and design discussions: GitHub Discussions.
- Reproducible bugs and feature requests: GitHub Issues.
- Security reports: a private advisory, as described in [SECURITY.md](SECURITY.md).

Please include the crate version, the enabled features, the target triple and a
minimal payload when reporting a rendering or export problem.
