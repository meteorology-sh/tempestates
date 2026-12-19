#!/usr/bin/env bash
# Build sim-wasm and generate JS bindings.
#   scripts/build-wasm.sh web     -> viewer/src/wasm   (for the browser viewer)
#   scripts/build-wasm.sh nodejs  -> target/wasm-node  (for scripts/check-wasm-golden.mjs)
# Needs: rustup target wasm32-unknown-unknown, wasm-bindgen-cli matching the wasm-bindgen
# version pinned in Cargo.toml (cargo install wasm-bindgen-cli --version 0.2.130 --locked).
set -euo pipefail
cd "$(dirname "$0")/.."
target="${1:-web}"
case "$target" in
  web) out=viewer/src/wasm ;;
  nodejs) out=target/wasm-node ;;
  *) echo "usage: $0 [web|nodejs]" >&2; exit 2 ;;
esac
cargo build -p sim-wasm --release --target wasm32-unknown-unknown
rm -rf "$out"
wasm-bindgen --target "$target" --out-dir "$out" target/wasm32-unknown-unknown/release/sim_wasm.wasm
echo "wrote $out"
