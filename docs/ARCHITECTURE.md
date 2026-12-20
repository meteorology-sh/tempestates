# Architecture

## Fidelity layers

Each layer adds physics and a claim. A run's layer is set by its configuration (`Config::fidelity`): no `thermo` block is V0, a `thermo` block is V1. The viewer badge, the summary, and every export carry it.

| Layer | Adds | Status |
|---|---|---|
| V0 | Kinematic storm, Lagrangian plume | Built; proposal WP 2 exit checks pass (`docs/VALIDATION.md`) |
| V1 | Sounding thermodynamics, seeding-window timing, AgI activation | Partly built: thermodynamics, window timing, two AgI schemes. No particle number yield, so no concentrations; no hygroscopic CCN step |
| V2 | Coarse dynamic core (optional; gated on V0/V1 results) | Not started |
| V3 | Replay of real cases | Not started |

## V0 as built

- **Storm.** Environmental wind (piecewise linear in height) plus an axisymmetric updraft `w = w_max · exp(-(r/R)²) · sin(πz/top)`. Horizontal inflow and outflow follow from constant-density mass continuity, so the perturbation field is non-divergent (tested). The storm centre moves at a fixed velocity. There is no downdraft, outflow pool, vertical vorticity, or other storm-generated structure.
- **Source.** One flare as a moving line source: particles are emitted at stratified-random times over the burn and placed along the platform path. Mass is split equally over particles and conserved.
- **Transport.** Heun's method for advection; a random-displacement turbulence model with constant horizontal diffusivity and an optional height-dependent vertical diffusivity `K(z)` whose drift `dK/dz` keeps a well-mixed tracer well mixed (tested with and without the drift); reflection at the ground. The model has no velocity memory, so it overstates spread within a Lagrangian time scale of the source.
- **Ingestion and fate.** A particle counts as ingested once it has felt an updraft of at least `ingest_w_threshold`. At any time each emitted particle is in exactly one fate class: in the updraft, detrained aloft, detrained below base, missed below base, or missed aloft. The proposal's flank, outflow, downdraft and anvil sinks map onto these only partly, because V0 prescribes no downdraft or anvil.
- **Determinism.** SplitMix64 for random numbers, `libm` for transcendental functions, no platform math. The examples give byte-identical summaries natively and under WebAssembly; the golden files enforce agreement to 1e-9 relative.

## V1 as built

- **Sounding.** Temperature and dew point on height levels; hydrostatic pressure with virtual temperature from the surface pressure.
- **Parcel.** A surface parcel follows the dry adiabat to its LCL (Bolton 1980) and a liquid-only pseudo-adiabat above it, with no entrainment. The LCL is cloud base; `storm.cloud_base` must then be omitted so there is one source of truth.
- **Particle temperature.** Inside the updraft column the environment and parcel temperatures blend with the updraft's horizontal shape `g = exp(−r²/R²)`: parcel on the axis, environment far from it. This is a modelling assumption.
- **In cloud.** Above cloud base and in an updraft of at least `ingest_w_threshold`. Outside the updraft there is no cloud in this model, including the anvil.
- **Window.** For each particle: time from emission to the first in-cloud step inside `window_c`, and accumulated in-cloud time inside it. Window edge heights are reported for the environment and for the updraft axis.
- **Activation (AgI only).** Immersion freezing treated as singular and irreversible: each particle's ice-nucleated fraction is the scheme's value at the coldest in-cloud temperature it has felt. Reported for in-window exposure and for all in-cloud exposure, under two schemes (O24 laboratory, M25 field; see `docs/PARAMETERS.md`), with the share of particles whose temperature lies outside the field-measured range.
- **Not in V1.** Ice growth, latent heating of the plume, droplet activation spectra, a size distribution, particle number concentrations, and the hygroscopic CCN increment.

## Crates

`sim-core` is the only place with logic. `sim-cli` and `sim-wasm` are thin. Add new physics to `sim-core` with a native test first. `Sim<F: Flow>` runs any flow; tests use analytic flows (shear, solid-body rotation), the engine uses `KinematicStorm`.

## Viewer

WebGL2. Particles are coloured by one per-particle attribute (height, age, ingested, and in V1 temperature, in-window time, O24 frozen fraction). Rings mark cloud base, top, and in V1 the window edges on the updraft axis. The badge text depends on the layer. "Export run" saves the configuration (with its seed) and the summary. URL parameters open a view directly: `?example=v1-wk82&colour=temperature&t=1500`.

## Not yet built (from the proposal)

- The native sweep runner and the release-position response map file format (WP 4), and the response-map views (WP 7).
- `data-prep` (offline sounding and cell extraction) and V3 replay.
- Burn-time profile, size distribution, and separate `G` and `H` flare types (WP 5).
- Threads and SIMD for WASM. The Vite dev and preview servers already send the COOP/COEP headers so the constraint is exercised, but the engine is single-threaded.
- WebGPU. The viewer renders with WebGL2; whether it moves to WebGPU (or to `wgpu` in Rust) is open.
