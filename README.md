# tempestates

A flare plume visualizer for the meteorology of cloud seeding.

It simulates where the agent from one flare release goes relative to a convective storm cell, and shows it in the browser. The engine is Rust, compiled to WebAssembly for the viewer and natively for batch sweeps. The plan and its reasoning are in the Oracle proposal `proposals/flare-plume-visualizer.md` (in the `oracle` repository).

**Current state: fidelity layers V0 and V1 (partial).** The storm is prescribed, not simulated; the plume is advected through it as a passive tracer. A configuration with a `thermo` block (a sounding) runs at V1: it adds a surface parcel and cloud base from the sounding, the time each particle takes to reach the seeding temperature window and how long it stays, and silver iodide activation under two published schemes that disagree by one to two orders of magnitude. For silver iodide it also counts ice nuclei, and their concentration, from a cloud-chamber yield measured for another flare formulation. That count is an upper bound with no growth or fallout. A flare type from the catalogue (`source.flare`) checks the release against cited per-flare numbers. For the hygroscopic flare it also gives dry-particle number concentrations, and the CCN increment: the flare-particle concentration where the plume enters cloud base, against a Houston background CCN from `roberts2026ccn`. There is no droplet activation, no ice growth, and no rain. The viewer shows the layer and what it leaves out at all times. Do not read any output as a prediction.

## Layout

| Path | What |
|---|---|
| `crates/sim-core` | Pure Rust engine: config, flow, RNG, simulation loop. No I/O, deterministic |
| `crates/sim-cli` | Native runner: `tempestates run <config.json>`, `tempestates sweep <spec.json> -o map.json` (response map on all cores) |
| `crates/sim-wasm` | `wasm-bindgen` bindings over `sim-core` |
| `viewer/` | Vite + TypeScript front end: 3D plume (WebGL2) and response-map views (plan, slice, spread, side by side) |
| `examples/` | Run configurations (JSON) |
| `scripts/` | WASM build, native/WASM golden check, Weisman–Klemp sounding generator |
| `docs/` | `ARCHITECTURE.md`, `PARAMETERS.md` (source of every default), `VALIDATION.md` (what is checked and what is not) |

## Quick start

Needs Rust (the toolchain file pins stable and the `wasm32-unknown-unknown` target), Node 20+, and `wasm-bindgen-cli` at the version pinned in `Cargo.toml`:

```sh
cargo install wasm-bindgen-cli --version 0.2.130 --locked

cargo test                                   # physics checks and the golden files
cargo run --release -p sim-cli -- run examples/v0-baseline.json
cargo run --release -p sim-cli -- run examples/v1-wk82.json      # V1: sounding, window, AgI activation
cargo run --release -p sim-cli -- run examples/v1-wk82-hygroscopic.json   # V1: two hygroscopic flares, particle concentrations
cargo run --release -p sim-cli -- run examples/v0-cloudlab-hover.json     # V0: the CLOUDLAB hover dispersion experiment, no updraft
cargo run --release -p sim-cli -- run examples/v1-wk82-lifecycle.json     # V1 with a prescribed updraft life cycle
cargo run --release -p sim-cli -- run examples/v1-wk82-downdraft.json     # V1 with a prescribed downdraft and outflow pool
cargo run --release -p sim-cli -- sweep examples/sweep-v1-wk82.json -o examples/maps/sweep-v1-wk82.map.json   # regenerate the example map (~1.5 min on 8 cores)
cargo run --release -p sim-cli -- sweep examples/sweep-v1-wk82-hygroscopic.json -o examples/maps/sweep-v1-wk82-hygroscopic.map.json   # the hygroscopic map
cargo run --release -p sim-cli -- sweep examples/sweep-v1-wk82-lifecycle.json -o examples/maps/sweep-v1-wk82-lifecycle.map.json   # three cloud ages (~3 min on 8 cores)
cargo run --release -p sim-cli -- sweep examples/sweep-v1-wk82-downdraft.json -o examples/maps/sweep-v1-wk82-downdraft.map.json   # with the downdraft; same grid as sweep-v1-wk82, so the two compare side by side

scripts/build-wasm.sh nodejs && node scripts/check-wasm-golden.mjs   # WASM matches native

cd viewer && npm install && npm run dev      # builds the WASM, serves the viewer
```

The viewer takes URL parameters to open a view directly, e.g. `?example=v1-wk82&colour=temperature&t=1500`, or `?view=map&map=sweep-v1-wk82-hygroscopic&metric=ccn.at_entry_p50_per_cm3&z=3` for a response map (`z` is a level index; `&age=` picks a cloud age on a map that has them). `?particles=N` overrides an example's particle count, and `&bench=12` times the frames (docs/BUDGET.md has the particle budget measured on the reference machine).

## Rules

- A configuration plus its seed reproduces a run exactly, natively and in WASM. The golden file enforces it.
- Every default is cited in `docs/PARAMETERS.md` or marked as an unsourced input.
- The tool ends at delivery. It never outputs rainfall or acre-feet.
