# Architecture

## Fidelity layers

Each layer adds physics and a claim. The viewer badge and every export carry the layer (`sim_core::FIDELITY`).

| Layer | Adds | Status |
|---|---|---|
| V0 | Kinematic storm, Lagrangian plume | skeleton |
| V1 | Sounding thermodynamics, nucleation and activation | not started |
| V2 | Coarse dynamic core (optional; gated on V0/V1 results) | not started |
| V3 | Replay of real cases | not started |

## V0 as built

- **Storm.** Environmental wind (piecewise linear in height) plus an axisymmetric updraft `w = w_max · exp(-(r/R)²) · sin(πz/top)`. Horizontal inflow and outflow follow from constant-density mass continuity, so the perturbation field is non-divergent (tested). The storm centre moves at a fixed velocity. There is no downdraft, outflow pool, or storm-generated structure.
- **Source.** One flare as a moving line source: particles are emitted at stratified-random times over the burn and placed along the platform path. Mass is split equally over particles and conserved.
- **Transport.** Heun's method for advection, constant-diffusivity random walk, reflection at the ground. The diffusion is a placeholder for a stochastic model that satisfies the well-mixed condition.
- **Ingestion flag.** A particle counts as ingested once it has felt an updraft of at least `ingest_w_threshold`. The definition is provisional.
- **Determinism.** SplitMix64 for random numbers, `libm` for transcendental functions, no platform math. The same config and seed give the same result natively and in WASM to within the golden tolerance (1e-9 relative).

## Crates

`sim-core` is the only place with logic. `sim-cli` and `sim-wasm` are thin. Add new physics to `sim-core` with a native test first.

## Not yet built (from the proposal)

- `data-prep` (offline sounding and cell extraction), the release-position response map and its file format, the sweep runner, the two-agent source terms, parcel thermodynamics, nucleation, and the response-map views.
- Threads and SIMD for WASM. Threads need cross-origin isolation; the Vite dev and preview servers already send the COOP/COEP headers so the constraint is exercised, but the skeleton is single-threaded.
- WebGPU. The skeleton renders with WebGL2. Whether the renderer moves to WebGPU (or to `wgpu` in Rust) is open.

## Validation status

Checked now: advection in uniform wind is exact; same seed gives the same run; mass is conserved; the updraft flow is non-divergent; ingestion is near 1 for a core release and near 0 for a distant one; native and WASM output agree with the golden file. Everything else in the proposal's validation table is not started.
