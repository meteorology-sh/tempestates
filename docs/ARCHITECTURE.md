# Architecture

## Fidelity layers

Each layer adds physics and a claim. A run's layer is set by its configuration (`Config::fidelity`): no `thermo` block is V0, a `thermo` block is V1. The viewer badge, the summary, and every export carry it.

| Layer | Adds | Status |
|---|---|---|
| V0 | Kinematic storm, Lagrangian plume | Built; plan WP 2 exit checks pass (`docs/VALIDATION.md`) |
| V1 | Sounding thermodynamics, seeding-window timing, AgI activation | Built except the `miller2024uav` check: thermodynamics, window timing, two AgI activation schemes, ice-nucleus counts and concentrations from a transferred per-gram yield, and the hygroscopic CCN increment against a Houston background. No AgI particle number yield, so no AgI total aerosol concentrations |
| V2 | Coarse dynamic core (optional; gated on V0/V1 results) | Not started |
| V3 | Replay of real cases | Not started |

## V0 as built

- **Storm.** Environmental wind (piecewise linear in height) plus an axisymmetric updraft `w = w_max · exp(-(r/R)²) · sin(πz/top)`. Horizontal inflow and outflow follow from constant-density mass continuity, so the perturbation field is non-divergent (tested). The storm centre moves at a fixed velocity. The updraft is steady unless `storm.lifecycle` gives it a prescribed life cycle: the whole field is then scaled by a trapezoid in cloud age (PARAMETERS.md), which keeps it non-divergent (tested). An optional `storm.downdraft` is a second column of the same form with the opposite sign, offset from the storm centre; its low-level divergence is the outflow pool (tested non-divergent). Without one there is no downdraft, outflow pool, vertical vorticity, or other storm-generated structure.
- **Source.** One flare as a moving line source: particles are emitted at stratified-random times over the burn and placed along the platform path. Mass is split equally over particles and conserved.
- **Transport.** Heun's method for advection; a random-displacement turbulence model with constant horizontal diffusivity and an optional height-dependent vertical diffusivity `K(z)` whose drift `dK/dz` keeps a well-mixed tracer well mixed (tested with and without the drift); reflection at the ground. The model has no velocity memory, so it overstates spread within a Lagrangian time scale of the source.
- **Ingestion and fate.** A particle counts as ingested once it has felt an updraft of at least `ingest_w_threshold`. At any time each emitted particle is in exactly one fate class: in the updraft, detrained aloft, detrained below base, missed below base, or missed aloft. The plan's sinks are reported separately as `sinks` (PARAMETERS.md): in updraft, downdraft, outflow, anvil, detrained mid-level, detrained below base, flank, and not ingested below base. They are defined on the prescribed fields: the anvil is detrained agent above half the updraft depth, and the downdraft and outflow classes exist only when a downdraft is prescribed.
- **Determinism.** SplitMix64 for random numbers, `libm` for transcendental functions, no platform math. The examples give byte-identical summaries natively and under WebAssembly; the golden files enforce agreement to 1e-9 relative.
- **Random access into the stream.** SplitMix64 is counter-based: draw `m` of a seed's stream is a pure function of `(seed, m)` (`rng::Stream`), checked against the sequential generator. A run's stream is laid out as the `n` uniforms for emission times, then three normals per active particle per step in particle order. Particle `i` at a step reads its normals at `normals_used + 3i`, so a step computes any particle independently of the others. Emission times strictly increase, so the active particles are always a prefix.
- **Chunked step.** Each step splits the active prefix into fixed chunks of 4096 particles. A chunk advances its particles and returns those that entered cloud; entries are then counted against the whole step's positions. With the `parallel` feature (`sim-core`, enabled by `sim-cli --features parallel` and by the threaded WebAssembly build) chunks run on a rayon pool; without it they run in order. Chunk boundaries and draws do not depend on the thread count, so the output is bit-identical on any number of threads (`tests/parallel_step.rs`: 1, 2, 3 and 8 threads, summaries and positions).

## V1 as built

- **Sounding.** Temperature and dew point on height levels; hydrostatic pressure with virtual temperature from the surface pressure.
- **Parcel.** A surface parcel follows the dry adiabat to its LCL (Bolton 1980) and a liquid-only pseudo-adiabat above it, with no entrainment. The LCL is cloud base; `storm.cloud_base` must then be omitted so there is one source of truth.
- **Particle temperature.** Inside the updraft column the environment and parcel temperatures blend with the updraft's horizontal shape `g = exp(−r²/R²)`: parcel on the axis, environment far from it. This is a modelling assumption.
- **In cloud.** Above cloud base and in an updraft of at least `ingest_w_threshold`. Outside the updraft there is no cloud in this model, including the anvil.
- **Window.** For each particle: time from emission to the first in-cloud step inside `window_c`, and accumulated in-cloud time inside it. Window edge heights are reported for the environment and for the updraft axis.
- **Activation (AgI only).** Immersion freezing treated as singular and irreversible: each particle's ice-nucleated fraction is the scheme's value at the coldest in-cloud temperature it has felt. Reported for in-window exposure and for all in-cloud exposure, under two schemes (O24 laboratory, M25 field; see `docs/PARAMETERS.md`), with the share of particles whose temperature lies outside the field-measured range.
- **Ice nuclei.** For AgI, each particle carries `mass_g / particles` grams of pyrotechnic and contributes that mass times the ICE cloud-chamber yield at its coldest in-cloud temperature (`agi::ice_yield_per_g`). The summary's `agi.ice_nuclei` block reports the total, the count per gram, and the shares held at the cold limit or counted as zero on the warm side. It also gives the concentration in cubic storm-relative cells (`concentration_cell_m`, default 500 m): the peak cell, its particle count and centre, and the nucleus-weighted mean. Cells are kept in a `BTreeMap` so the sums do not depend on iteration order, and native and WASM agree. The nuclei stay with their particles, so a concentration is an upper bound (see PARAMETERS.md).
- **Flare types and aerosol number.** `source.flare` names an entry of `sim_core::flares::FLARES`, and the release is validated against it (see PARAMETERS.md). When the entry gives particles per gram, the summary's `aerosol` block reports dry-particle number concentrations in the same cells as the ice nuclei: the peak cell and the particle-weighted mean, per cm³, and the same for particles larger than 1 µm. This works in V0 and V1. The response map carries `aerosol.peak_per_cm3` and `aerosol.mean_per_cm3`.
- **Hygroscopic CCN increment.** When the flare type gives particles per gram, the engine records each particle's entry into the cloud: its first step at or above cloud base with the updraft at least the ingestion threshold. At that step it counts the emitted particles in a cube of edge `concentration_cell_m` centred on the entering particle. Centring avoids a grid edge at cloud base. With an aligned grid, cloud base (999 m) sat on a cell face, and the example's median fell from 4.4 to 0.64 /cm³ between 250 m and 1000 m cells; centred, it falls from 4.4 to 2.1. Each particle enters once. The count bins the step's positions in cubes of the cell edge and searches the 27 neighbouring bins of each entrant, which gives the same counts as a pass over every particle. The summary's `ccn_increment` block gives the fraction that entered, the time to entry, and the entry concentration (p10, median, p90, max) for all flare particles and for those larger than 1 µm and 2 µm. With `background_ccn` set to a `roberts2026ccn` region (`sim_core::ccn`), it adds the median over the background CCN at 0.04, 0.4 and 0.8 % supersaturation. That ratio counts every flare particle as a CCN, so it is an upper bound. Recording entries draws no random numbers, so every other output is unchanged.
- **Not in V1.** Ice growth, latent heating of the plume, droplet activation spectra, an AgI size distribution, droplet activation and growth of hygroscopic particles (which needs the cloud-base supersaturation and the flare's size distribution), and a burn-time profile.

## Response map (WP 4)

`SweepSpec` (in `sim-core::sweep`) is a base configuration, a storm-relative grid of release points (`x`, `y`, `z` axes, each `start`, `stop`, `count`), a number of ensemble `members`, optional multiplicative `perturb` ranges for `w_max`, `updraft_radius`, `wind` (all levels and the storm motion), and `diffusion`, and an optional `severe_screen`. `tempestates sweep <spec.json> -o map.json [-j threads]` computes it on all cores.

- **Members are storm realisations.** A member's perturbation factors are drawn once from its own seed and shared by every release point, so within a member the map compares release positions under one storm. Without `perturb`, members differ only in seed and the spread is particle sampling alone; the file says which.
- **Determinism.** Each run's seed is derived from the base seed, the member, and the point, so the map is identical for any thread count (`sim-cli/tests/parallel.rs`) and equal to the single-threaded `SweepSpec::run_all`.
- **Severe screen.** The map header carries the sounding CAPE (surface parcel, temperature not virtual temperature) and the 0–6 km bulk shear. A spec may set `max_cape_j_kg` and `max_bulk_shear_0_6km_m_s`; the header then says `passed` or `exceeded: ...`. There are no default thresholds (`papaevangelou2026hail` found neither CAPE nor shear alone separates the hail response). The viewer enforces the plan's rule that such cells are not presented as candidates: it withholds the fields behind a banner, and an explicit "model inspection" switch shows them stamped "not candidates".
- **Cloud age.** With `base.storm.lifecycle` set, a spec may give `cloud_age_s`, a list of cloud ages at release start (plan §4, "at a few cloud-age times"). Each age replaces the base's `age_at_start_s`; the grid of positions is repeated at every age. The map's note says the life cycle is prescribed and its shape assumed. Without a life cycle the storm is steady and the note says cloud age is not a dimension.

### File format (`tempestates-response-map`, versions 1 and 2)

Version 2 adds the cloud-age axis `cloud_age_s` (seconds) and is written only when the spec has one; a map without it stays version 1. Point `i = ((ia · nz + iz) · ny + iy) · nx + ix`, with `ia` the age index (0 in version 1).

JSON. Header: `format`, `version`, `engine_version`, `fidelity`, `spread`, `notes`, the full `spec` (so the map regenerates from the file), and `environment` (`bulk_shear_0_6km_m_s`, `cape_j_kg`, `lcl_m`, `severe_screen`). Axes `x`, `y`, `z` in metres. Point order as above. `below_uav_ignition_limit[i]` flags release heights under the 105 m limit of `miller2024uav`. `metrics` maps a name to `{mean, sd, min, max, n}`, each an array over points; `sd` is the sample standard deviation over members, `n` the number of members for which the metric was defined, and an undefined value is `null`. Metrics: `frac_ingested`; the five `fate.*` classes; `aerosol.{peak_per_cm3,mean_per_cm3}` and `ccn.{frac_entered_cloud,at_entry_p50_per_cm3,at_entry_p90_per_cm3}` when the flare type has a particle number per gram; and in V1 `frac_reached_window`, `time_to_window_p50_s`, `time_in_window_p50_s`, `agi.activated_in_window.{o24,m25}`, `agi.activated_total.{o24,m25}`, `agi.frac_total_extrapolated`, `agi.ice_nuclei.{per_gram_emitted,peak_per_litre,mean_per_litre}`; with a life cycle `lifecycle.{frac_ingested_first_half_life,share_of_ingested_in_first_half_life}`; always `sinks.{flank,anvil}`; and with a downdraft `sinks.{downdraft,outflow,ever_in_downdraft}`. Metrics undefined at every point are omitted.

## Crates

`sim-core` is the only place with physics. `data-prep` reads archives offline and writes configurations; it uses `sim-core` for the thermodynamics and to validate what it writes. It starts no threads itself; its optional `parallel` feature runs a step's chunks on the caller's rayon pool. `sim-cli` adds the parallel sweep runner (`std::thread::scope`) and file I/O. `sim-wasm` is thin; its `threads` feature turns on `parallel` and exports `initThreadPool` (`wasm-bindgen-rayon`). Add new physics to `sim-core` with a native test first. `Sim<F: Flow>` runs any flow; tests use analytic flows (shear, solid-body rotation), the engine uses `KinematicStorm`.

## Observed soundings (`data-prep`, WP 10)

`data-prep` reads IGRA v2 radiosonde files (NOAA NCEI's Integrated Global Radiosonde Archive; format documents `igra2-data-format.txt` and `igra2-derived-format.txt`, v2.2) and writes a configuration from a template with the observed sounding and wind in place of the template's. It runs offline; the browser only ever sees the small JSON it writes.

- **Levels.** Only pressure levels are used: their temperature, dew point (temperature minus dew-point depression) and wind, at the reported geopotential height minus the station's. A missing height is filled from the level below by the hypsometric equation with virtual temperature (the engine's constants and vapour-pressure formula). Height-only wind levels are left out: they sit on a coarse fixed ladder, and the pressure levels carry wind at fine spacing. Levels go up to 16 km above ground by default; a level that does not rise above the one before is dropped and counted.
- **Provenance.** `thermo.source` records the archive, station, time, release time, the levels kept, and how many heights were filled. The engine ignores it; exports carry it, and the viewer's badge says "parcel from an observed sounding" and the panel prints it. The storm stays prescribed: the sounding is observed, the updraft is not.
- **Checks printed with every conversion.** The engine's hydrostatic pressure at each kept level against the reported pressure; with NCEI's derived-parameter file, the engine's cloud base and CAPE beside NCEI's LCL and CAPE (VALIDATION.md).
- **Texas release rule** (`--release texas-cloud-base`). `laroche2017texas`: cloud-base seeding only, a flare lit when the pilot meets an updraft of at least 300 ft/min, flying back and forth along the updraft's leading edge. The rule puts the release at cloud base (rounded down to 10 m), at the farthest point from the updraft axis along the storm motion where the updraft at t = 0 is at least 1.524 m/s, on a platform moving with the storm (the mean of flying back and forth). Reading "leading edge" as the side the storm moves toward, and the edge of the 300 ft/min region as the release point, are this tool's choices.

```sh
data-prep igra2-list   <USM00072265-data.txt> --derived <USM00072265-drvd.txt> --hour 0 --months 6,7,8
data-prep igra2-extract <data.txt> --at 2025-08-04T00
data-prep igra2-config <data.txt> --at 2025-08-04T00 --template examples/v1-wk82.json \
  [--top-m 13800] [--motion mean-0-6km|U,V] [--release texas-cloud-base] [--set path=JSON ...] [-o out.json]
```

## Model soundings (HRRR, `data-prep`, WP 10)

A burn rarely has a radiosonde beside it; the attribution epic's B1 tier takes its winds from HRRR (NOAA's 3 km High-Resolution Rapid Refresh). Two steps, both offline:

1. `scripts/hrrr-column.mjs` reads the `.idx` of one HRRR pressure-level file (`wrfprs`) in NOAA's archive on AWS (`noaa-hrrr-bdp-pds`), downloads only the records it needs by byte range (height, temperature, dew point and wind on the 40 pressure levels; surface pressure and height; 2 m temperature and dew point; 10 m wind; HRRR's CAPE, LCL and equilibrium-level heights; 209 records, about 15 s), and decodes them with ECMWF eccodes at the grid point nearest the requested one. It writes a small tab-separated column file with the source URL, cycle, forecast hour, requested and nearest point, and the grid keys. Pressure comes from the GRIB2 fixed-surface value, because the `level` key rounds HRRR's 1013.2 hPa level to 1013.
2. `data-prep hrrr-config <column.tsv>` takes the same options as `igra2-config` and writes a configuration; `hrrr-show` prints what the column gives.

- **Levels.** Pressure levels below the model surface (HRRR extrapolates them) are left out and counted. The 2 m temperature and dew point are the surface level, as a radiosonde's surface record is; the 10 m wind is put at 10 m.
- **Winds.** HRRR stores them relative to its Lambert conformal grid. They are turned to east and north by n(λ − λ0), with λ0 the grid's orientation longitude and n its cone constant (sin 38.5° for HRRR's tangent cone), both read from the file. At Midland the turn is 2.9°; the direction is checked against the radiosonde (VALIDATION.md).
- **Provenance.** `thermo.source` starts with `model: HRRR`, and names the analysis or forecast hour, valid time, cycle, grid point and its distance from the requested point. The badge then says "parcel from an HRRR model sounding".
- **HRRR's own CAPE, LCL and equilibrium level** are printed beside the engine's but not compared: their parcel definition is not in the sources at hand, and the heights are stored above sea level.

```sh
node scripts/hrrr-column.mjs --cycle 2025-08-04T00 --fhour 0 --lat 31.9425 --lon -102.1891 -o column.tsv
data-prep hrrr-show column.tsv
data-prep hrrr-config column.tsv --template examples/v1-wk82.json [igra2-config options] -o my-run.json
```

## Viewer

**Engine in a worker.** The simulation runs in a module Web Worker (`viewer/src/simworker.ts`; messages in `simprotocol.ts`). The main thread draws every animation frame and keeps at most one step request outstanding; each reply carries the particle positions and colour attribute as transferred buffers, and the summary when asked. A generation counter drops replies from a run that has since been replaced. Map mode keeps a single-threaded engine on the main thread for `sweep_run_config`.

**Threads.** `scripts/build-wasm.sh threads` builds `sim-wasm --features threads` with the pinned nightly (`-Z build-std`, atomics, shared imported memory) into `viewer/src/wasm-threads/`. The worker loads it when the page is cross-origin isolated and more than one thread is asked for (`?threads=N`, default `navigator.hardwareConcurrency`), and calls `initThreadPool`; otherwise it loads the single-threaded build. The panel shows the engine and the pool size, and why it fell back. The threaded build is optional: the viewer compiles without it. `scripts/check-browser.mjs` runs every example in headless Chrome on the pool and on one thread and compares both with the native golden files.

**Side by side (A and B).** The worker holds two runs, A and B, on the same thread pool. "Compare with (B)" in the plume panel, `&b=<example>`, or "Open as B" on a map point adds B beside A: two canvases with one orbit camera, one colour scale taken from A's configuration, both clocks, both metric blocks, and the badge naming both layers when they differ. Both restart from t = 0 together and step in lockstep (a step goes out only when both have answered), so their model times agree when their timesteps do. Exports carry both configurations and summaries, and the image shows both halves with their labels.

**Time scrubber.** The time slider seeks the shown runs. Forward steps on; back reloads from t = 0 and steps to the chosen time, which gives the same state as playing there because a run is a function of its configuration and seed (checked headless: the summary at 900 s is identical before and after seeking to 1800 s and back).

**Release marker.** A warm-white marker (a stalk from the ground, a ring and a cross at the release height) stands at the release start, relative to the storm centre at t = 0. It does not move with the storm: in the ground frame that point is fixed, and in the storm frame it is where the release began relative to the storm. A press within 18 px of it drags it instead of turning the camera: the pointer's ray is cut with the level at the release height, so a drag moves the release horizontally at its height. On letting go, the run's configuration gets the new position (to 10 m), both shown runs restart, and they re-run to the time on the clock; the clock says "running to t = …" until the frame arrives. Either view's marker can be dragged (A or B). The panel shows A's release start as three inputs (east and north in km, height in m) and offers the configuration's original release back. Labels and image exports carry the release.

**Readout.** The headline numbers are the fraction ever taken in, cloud base, and the median time to the configured window. The bars are the sink partition of the summary (`sinks`): every emitted particle is in exactly one row, so the rows add up to 100 %; the downdraft rows appear only with a prescribed downdraft. Each row's definition is its tooltip.

**Frame.** The scene is storm-relative by default. The ground frame (`&frame=ground`) shifts particles and storm lines by the storm's displacement since t = 0 over a fixed ground grid, with the origin at the storm centre at t = 0. At one instant this is a translation, so the plume's shape is the same in both frames; what changes is where it sits over the ground as the storm moves.

**Rendering.** WebGL2. Particles are coloured by one per-particle attribute (height, age, ingested, and in V1 temperature, in-window time, O24 frozen fraction). Rings mark cloud base, top, and in V1 the window edges on the updraft axis. The badge text depends on the layer. "Export run" saves the configuration (with its seed) and the summary. "Export image" (both tabs) saves a PNG of the view with what the panel says about it: the badge, the colour scale or scales, the spread key on a map (or, for a single run, that it has no ensemble spread), the run or map identity, the map's notes, and the export time (`viewer/src/snapshot.ts`). URL parameters open a view directly: `?example=v1-wk82&colour=temperature&t=1500`.

### Response-map view (WP 7)

The viewer's "Response map" tab slices a static map file; it never recomputes one (plan §4). The example map `examples/maps/sweep-v1-wk82.map.json` is committed and loaded on demand; any other map loads from a file.

- **Panels.** A plan view at one release height (square cells, x and y on one scale) and a vertical slice at one northing, for any metric in the file. Overlays: the prescribed updraft radius and storm motion at release start, and cloud base on the slice.
- **Spread on every cell.** The fill is the member mean; a white dot's diameter is the member standard deviation as a share of the colour range (a full cell is half the range). Hatched cells are undefined for every member; a notched corner means undefined for some. The readout gives mean, sd, min–max, and n for the key metrics at the pointer or selection.
- **Side by side.** "Compare with" puts a second metric of the same map (for example M25 beside O24), or the same metric of a second map with the same grid, next to the first. Same-unit pairs share one colour scale by default, so a scheme difference reads as a colour difference.
- **Open in 3D.** For the selected point and a chosen member, `sweep_run_config` (WASM) rebuilds the exact configuration and seed of that run from the spec in the map, and the plume tab runs it. `scripts/check-wasm-golden.mjs` checks that runs rebuilt this way in WASM reproduce the native map mean.
- The badge stays visible and adds "response map · spread shown as dots". URL parameters: `?view=map&map=sweep-v1-wk82-hygroscopic&metric=ccn.at_entry_p50_per_cm3&z=3&y=4&point=42&compare=A:frac_ingested` (`z` and `y` are level indices). A version 2 map adds a "cloud age at release" selector and `&age=` (an index); changing the age keeps the selected position. With a life cycle, the badge says "prescribed kinematic storm with an assumed life cycle", and the plume view shows cloud age, updraft strength, and first-half-life ingestion. Map notes follow the agent: a hygroscopic map carries the passive-tracer caveat instead of the AgI ones.

### JSON numbers

Seeds are capped at 2^53 − 1 (`config::MAX_SEED`), and derived run seeds are shifted into that range, because `JSON.parse` rounds larger integers and an exported config would no longer reproduce its run. `serde_json` is built with `float_roundtrip`, so a float written by the viewer or the engine parses back to the same bits.

## Not yet built (from `docs/PLAN.md`)

- Cell extraction in `data-prep` (needs the attribution epic's tracker, WP 1), and V3 replay.
- Burn-time profile and flare size distributions (no source gives them).
- SIMD for WASM, and a parallel summary (88 ms at 10⁶ particles, in the worker). Threads are built: 10⁶ particles step in 95 ms on the reference machine's 8 threads, but the display there is limited by software rendering (docs/BUDGET.md).
- WebGPU. The viewer renders with WebGL2; whether it moves to WebGPU (or to `wgpu` in Rust) is open.
