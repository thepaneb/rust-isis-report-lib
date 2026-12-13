# Support and release policy

The short version is in [SUPPORT.md](https://github.com/thepaneb/rust-isis-report-lib/blob/main/SUPPORT.md). This page records the
details that matter when you operate the crate in production.

## Release series

The project follows [Semantic Versioning](https://semver.org/). Before `1.0`,
minor releases may contain breaking changes; the `0.10.0` release is the
release candidate for the `1.0` contract and the only planned break is the
`#[non_exhaustive]` sweep described in the [upgrade guide](upgrade-1.0.md).

| Series | Status | Fixes |
| --- | --- | --- |
| `1.2.x` | Supported | Bug and security fixes |
| `1.1.x` | Security fixes only | Security fixes |
| `1.0.x` and earlier | Unsupported | None |

Once `1.0.0` ships, the latest two minor releases of the `1.x` series receive
fixes. A release leaves support when a third minor is published; the move is
announced in the changelog.

## Cadence

Releases are tag-driven (`vX.Y.Z`) and published from `main` by the release
workflow. There is no fixed calendar: patches ship when a fix is ready, minors
when a coherent set of additive changes is ready.

## MSRV

The MSRV is Rust **1.89** for the `0.10`/`1.0` line. It is tested in CI on every
push and pull request. Raising it requires a minor release and a changelog
entry; patch releases keep the current MSRV.

## Features

Cargo features are part of the public contract:

- Adding a feature, or adding items behind an existing feature, is additive.
- Removing or renaming a feature is breaking.
- Enabling a feature must not silently change the behavior of another feature.
- The `cli` feature enables `pdf`, `xlsx`, `email`, `sign` and `schema`, which
  is why the CLI ships with the full export surface.

Feature combinations are checked by the `Feature matrix` CI job:
`--no-default-features`, each feature in isolation, and `--all-features`.

## Platforms

The library is tested on Linux, macOS and Windows. The PDF e2e suite runs on
all three with a real Chromium installation. The CLI uses the same code paths
and is covered by `tests/cli_e2e.rs`.

The `weasyprint-cli` feature is a best-effort shim around an external
`weasyprint` executable. It rejects options it cannot honor and is not part of
the PDF conformance guarantees.

## Security

Security fixes are prepared privately and released as a patch when possible.
The advisory lists the affected versions and the fixed version. When a fix
requires a breaking change, the advisory explains why and the change ships in
the next minor with a deprecation where one is possible.

## Deprecation in practice

1. The item is marked `#[deprecated(since = "x.y.z", note = "...")]`.
2. The changelog lists the item and the replacement.
3. The item keeps working for at least one minor.
4. Removal happens in a major release.

## Getting help

Use GitHub Discussions for usage questions and GitHub Issues for reproducible
bugs. For security issues, open a private advisory as described in
[SECURITY.md](https://github.com/thepaneb/rust-isis-report-lib/blob/main/SECURITY.md).
