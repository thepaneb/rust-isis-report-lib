#!/usr/bin/env bash
# Build the npm package (playground/pkg) for the wasm bindings.
#
#   ./playground/build.sh            # web target, release
#   ./playground/build.sh nodejs     # node target (for the Node smoke test)
#
# Requires the wasm32 target and a wasm-bindgen CLI matching the crate version:
#   rustup target add wasm32-unknown-unknown
#   cargo install wasm-bindgen-cli --version <the wasm-bindgen version in Cargo.lock>
# Set WASM_BINDGEN to the executable when it is not on PATH.
set -euo pipefail

target="${1:-web}"
profile="${2:-release}"
wasm_bindgen="${WASM_BINDGEN:-wasm-bindgen}"
root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/playground/pkg"

cd "$root/crates/isis-report-lib"
cargo build --target wasm32-unknown-unknown --features wasm,xlsx --profile "$profile"

profile_dir="$profile"
if [[ "$profile" == "dev" ]]; then profile_dir="debug"; fi
wasm="$root/target/wasm32-unknown-unknown/$profile_dir/isis_report_lib.wasm"

rm -rf "$out"
"$wasm_bindgen" --target "$target" --out-dir "$out" "$wasm"
cp "$root/playground/package.json" "$out/package.json"
echo "package written to $out (target $target, profile $profile)"
