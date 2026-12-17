# Packaging manifests

Templates for the CLI binaries that the `Release` workflow uploads (Linux
x86_64, macOS arm64 and Windows x86_64). The hashes are placeholders: fill them
from a real release before publishing.

Assets per tag `vX.Y.Z`:

- `isis-report-X.Y.Z-x86_64-unknown-linux-gnu.tar.gz`
- `isis-report-X.Y.Z-aarch64-apple-darwin.tar.gz`
- `isis-report-X.Y.Z-x86_64-pc-windows-msvc.zip`

## Scoop (Windows)

1. Put `isis-report.json` in a bucket (or in `scoop/isis-report.json`).
2. Set the `hash` of the Windows asset: `scoop hash path/to/isis-report-X.Y.Z-x86_64-pc-windows-msvc.zip`.
3. `scoop install isis-report`.

`checkver`/`autoupdate` read the GitHub releases, so later versions only need
`scoop checkup`/`scoop update`.

## Homebrew (macOS arm64, Linux)

```console
brew install --build-from-source packaging/homebrew/isis-report.rb
# or copy the formula into a tap
```

Set `url`, `version` and `sha256` (`shasum -a 256` of the tarball) after a
release. The template targets macOS arm64; use the Linux tarball on Linux
Homebrew.

## winget (Windows)

The three manifests follow the winget-pkgs layout:

```console
winget install --manifest packaging/winget
```

Fill `InstallerSha256` from the Windows zip (`Get-FileHash -Algorithm SHA256`)
and submit with `wingetcreate submit` or a pull request to
microsoft/winget-pkgs.

## After a release

The `binaries` job in `.github/workflows/release.yml` publishes the archives;
the hashes can then be computed and the manifest `version`/`url`/`hash` fields
updated (`checkver`/`autoupdate` handle Scoop automatically).
