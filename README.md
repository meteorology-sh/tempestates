# tempestates

A flare plume visualizer for the meteorology of cloud seeding.

It simulates where the agent from one flare release goes relative to a convective storm cell, and shows it in the browser. The engine is Rust, compiled to WebAssembly for the viewer and natively for batch sweeps. The plan and its reasoning are in the Oracle proposal `proposals/flare-plume-visualizer.md` (in the `oracle` repository).

**Current state: skeleton, fidelity layer V0.** The storm is prescribed, not simulated; the plume is advected through it; there is no nucleation and no rain. The viewer shows this on screen at all times. Do not read any output as a prediction.

## Layout

| Path | What |
|---|---|
| `crates/sim-core` | Pure Rust engine: config, flow, RNG, simulation loop. No I/O, deterministic |
| `crates/sim-cli` | Native runner: `tempestates run <config.json>` |
| `crates/sim-wasm` | `wasm-bindgen` bindings over `sim-core` |
| `viewer/` | Vite + TypeScript front end, WebGL2 renderer |
| `examples/` | Run configurations (JSON) |
| `scripts/` | WASM build and native/WASM golden check |
| `docs/` | `ARCHITECTURE.md`, `PARAMETERS.md` |

## Quick start

Needs Rust (the toolchain file pins stable and the `wasm32-unknown-unknown` target), Node 20+, and `wasm-bindgen-cli` at the version pinned in `Cargo.toml`:

```sh
cargo install wasm-bindgen-cli --version 0.2.130 --locked

cargo test                                   # physics checks and the golden file
cargo run --release -p sim-cli -- run examples/v0-baseline.json

scripts/build-wasm.sh nodejs && node scripts/check-wasm-golden.mjs   # WASM matches native

cd viewer && npm install && npm run dev      # builds the WASM, serves the viewer
```

## Rules

- A configuration plus its seed reproduces a run exactly, natively and in WASM. The golden file enforces it.
- Every default is cited in `docs/PARAMETERS.md` or marked as an unsourced input.
- The tool ends at delivery. It never outputs rainfall or acre-feet.
