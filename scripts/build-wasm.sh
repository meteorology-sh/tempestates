#!/usr/bin/env bash
# Build sim-wasm and generate JS bindings.
#   scripts/build-wasm.sh web      -> viewer/src/wasm          (browser viewer, one thread)
#   scripts/build-wasm.sh threads  -> viewer/src/wasm-threads  (browser viewer, thread pool)
#   scripts/build-wasm.sh nodejs   -> target/wasm-node         (scripts/check-wasm-golden.mjs)
# Needs: rustup target wasm32-unknown-unknown, wasm-bindgen-cli matching the wasm-bindgen
# version pinned in Cargo.toml (cargo install wasm-bindgen-cli --version 0.2.130 --locked).
# The threaded build also needs the pinned nightly below with rust-src, because the
# standard library must be rebuilt with WebAssembly atomics:
#   rustup toolchain install nightly-2026-12-01 --profile minimal --component rust-src --target wasm32-unknown-unknown
set -euo pipefail
cd "$(dirname "$0")/.."
target="${1:-web}"
NIGHTLY="${NIGHTLY:-nightly-2026-12-01}"
case "$target" in
  web) out=viewer/src/wasm ;;
  threads) out=viewer/src/wasm-threads ;;
  nodejs) out=target/wasm-node ;;
  *) echo "usage: $0 [web|threads|nodejs]" >&2; exit 2 ;;
esac
# Remove the old output first, so a failed build cannot leave a stale engine behind.
rm -rf "$out"
if [ "$target" = threads ]; then
  # Shared, imported memory and exported TLS symbols, so wasm-bindgen can start worker
  # threads on the same module and memory. 1 GiB maximum memory.
  RUSTFLAGS='-C target-feature=+atomics,+bulk-memory -C link-arg=--shared-memory -C link-arg=--max-memory=1073741824 -C link-arg=--import-memory -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size -C link-arg=--export=__tls_align -C link-arg=--export=__tls_base' \
    cargo "+$NIGHTLY" build -p sim-wasm --release --target wasm32-unknown-unknown \
      --features threads --target-dir target/wasm-threads -Z build-std=panic_abort,std
  wasm=target/wasm-threads/wasm32-unknown-unknown/release/sim_wasm.wasm
  bindgen_target=web
else
  cargo build -p sim-wasm --release --target wasm32-unknown-unknown
  wasm=target/wasm32-unknown-unknown/release/sim_wasm.wasm
  bindgen_target="$target"
fi
wasm-bindgen --target "$bindgen_target" --out-dir "$out" "$wasm"
if [ "$target" = threads ]; then
  # wasm-bindgen-rayon's worker imports the package root ("../../.." from its snippet),
  # which bundlers resolve through a package.json, as wasm-pack would write.
  printf '{ "name": "sim-wasm-threads", "type": "module", "main": "sim_wasm.js", "module": "sim_wasm.js", "sideEffects": false }\n' > "$out/package.json"
fi
echo "wrote $out"
