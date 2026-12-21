# tempestates

tempestates tells a drone operator where and when to light a silver iodide seeding flare under a storm cell, at what altitude, and whether to fly. It runs in the browser on a laptop.

## How to use

**1. Start the page** (setup in "Open it in the browser" below): `cd viewer && npm run dev`, then open http://localhost:5173/.

**2. Fetch today's sounding.** Under **Sounding**, enter the latitude and longitude (blank uses the updraft's, under **Cell**) and the time on this computer's clock (the current hour by default), and press **Fetch the HRRR sounding**. The page reads NOAA's HRRR model at the nearest 3 km grid point from its archive on AWS (`noaa-hrrr-bdp-pds`): the analysis for that hour if it is out, else the forecast from the newest run, up to 18 h ahead. It reads about 90 MB and takes 10 to 30 s. The case keeps the storm, drone, and flare settings on the page, and the radar motion and updraft position if you entered them; otherwise the cell motion is the model's mean 0–6 km wind until you enter the radar track. **Save case** keeps it.

A case can also be made offline, from an HRRR column or a radiosonde (a station's IGRA v2 file from NOAA NCEI; `data-y2d/` holds the current year):

```sh
node scripts/hrrr-column.mjs --cycle 2026-06-01T18 --fhour 0 --lat 31.94 --lon -102.19 -o column.tsv
cargo run --release -p data-prep -- hrrr-config column.tsv --case examples/cases/maf-20250804.case.json --name "HRRR at Midland, 2026-06-01 18 UTC" -o today.case.json
```



```sh
cargo run --release -p data-prep -- igra2-config USM00072265-data.txt --at 2026-06-01T00 --case examples/cases/maf-20250804.case.json -o today.case.json
```

That case takes the storm settings, the drone default, and the search from the example case, and the ground elevation from the sounding; open it on the page with **Or open a case file**.

**3. Enter the cell and the drone.** Set the cell's motion from the radar track (the direction it moves toward and its speed in knots): the answer depends on it most. Set the stage (growing, mature, decaying), if known the updraft's latitude and longitude, and the position error: how far the updraft may be from where you think it is (1,000 m by default). Set the drone's ceiling in feet above sea level (18,000 ft by default, the floor of Class A airspace) and, if wanted, its range and launch point. Choose the flare. Press **Find the release point**: about half a minute.

**4. Read the answer.**

| Line | What it is |
|---|---|
| Decision | **Go**, **Hold** (the cell is decaying), or **No-go** (severe-storm limits exceeded, or no point within the drone's ceiling and range reaches the Go threshold), with the reason |
| Plan | One sentence: get ahead of the cell, release under the updraft, or release on a flank, how far out, at what height |
| Where | Distance and direction from the updraft centre, ahead or behind and left or right of it, and latitude and longitude when the updraft position is entered |
| Altitude | Feet above ground and above sea level |
| When | Hover at the point and light the flare when the updraft centre is a given distance and direction from you; wait (Hold); or stand down (No-go) |
| Effect | The share of the flare expected at the seeding level (−5 to −15 °C) with the release anywhere within your position error, its range over the storm variations, and the share and time exactly on the point |
| Margin | How far off the point the release can be in each direction with at least half the point's share still arriving |
| Options | Expected share for the plan, for getting ahead of the cell, and for releasing under the updraft |
| Confidence | How many storm variations do nearly as well at the plan as at their own best point, and whether an independent rule's point does |
| Basis | The sounding the answer comes from. The answer is model guidance: field trials pending |

Below it, the map shows the share at every point around the cell with the cell's motion pointing up, and **If you're off** gives the share 500 m to 2 km off in each direction and at each height.

**Advanced** (switch in the header) shows the storm settings, the Go threshold and severe-storm limits, the model comparison (the plume model against the leading-edge rule Texas pilots use and the cloud-model result), the numbers behind the answer, and saves the case or the answer. **Research view** opens the research tools.

The same answer from the command line: `cargo run --release -p sim-cli -- recommend today.case.json`.

## Research tools

The answer comes from a research engine, documented in `docs/research/`. It simulates where the agent from one flare release goes relative to a convective storm cell, and shows it in the browser. The engine is Rust, compiled to WebAssembly for the viewer and natively for batch sweeps. The project description lives in the Oracle research library (`proposals/flare-plume-visualizer.md`); the software plan, work packages and status are in [`docs/research/PLAN.md`](docs/research/PLAN.md).

**Current state: fidelity layers V0 and V1 (partial).** The storm is prescribed, not simulated; the plume is advected through it as a passive tracer. A configuration with a `thermo` block (a sounding) runs at V1: it adds a surface parcel and cloud base from the sounding, the time each particle takes to reach the seeding temperature window and how long it stays, and silver iodide activation under two published schemes that disagree by one to two orders of magnitude. For silver iodide it also counts ice nuclei, and their concentration, from a cloud-chamber yield measured for another flare formulation. That count is an upper bound with no growth or fallout. A flare type from the catalogue (`source.flare`) checks the release against cited per-flare numbers. For the hygroscopic flare it also gives dry-particle number concentrations, and the CCN increment: the flare-particle concentration where the plume enters cloud base, against a Houston background CCN from `roberts2026ccn`. The storm can follow a prescribed life cycle and carry a prescribed downdraft and outflow pool, and every run splits the agent into sinks (updraft, downdraft, outflow, anvil, mid-level, below base, flank). For the attribution epic it writes a dose field: the column dose of a burn sequence on a storm-relative grid, for every member of a storm and wind ensemble. There is no droplet activation, no ice growth, and no rain. The viewer shows the layer and what it leaves out at all times. Do not read any output as a prediction.

In the research view's plume tab, pick a storm and drag the flare in the **top view**: the run restarts from there. Compare with a second storm to see what one change does; the Settings table marks what differs.

### Open it in the browser

Needs Rust (the toolchain file pins stable and the `wasm32-unknown-unknown` target), Node 20+, and `wasm-bindgen-cli` at the version pinned in `Cargo.toml`:

```sh
cargo install wasm-bindgen-cli --version 0.2.130 --locked
cd viewer
npm install
npm run dev          # builds the engine, then serves http://localhost:5173/
```

Open http://localhost:5173/ for the operator page: pick a case, set the cell's motion and the drone's ceiling, and press **Find the release point**. **Research view** in its header opens the research tools (http://localhost:5173/research.html): pick an updraft scenario and a flare (ice or salt), drag the flare in the top view under the 3D view, or open the **Response map** or **Dose field** tab. On ChromeOS (Linux container) the same addresses work from the ChromeOS browser. To try it without the dev server, `npm run build && npx vite preview` serves the production build at http://localhost:4173/.

**Threads.** The engine runs in a Web Worker and, when it can, steps particles on a thread pool, which is about 4 to 6 times faster at 10⁵ particles and above. That needs two things, and the panel says which one is missing if the viewer falls back to one thread:
1. The threaded build, which needs the pinned nightly toolchain: `rustup toolchain install nightly-2026-12-01 --component rust-src --target wasm32-unknown-unknown`. `npm run dev` and `npm run build` build it when that toolchain is present and skip it otherwise.
2. A cross-origin-isolated page. The dev and preview servers send the COOP/COEP headers. A static host that cannot send them still works, single-threaded.

Threads never change a result: a run is bit-identical on any number of threads.

The time slider seeks: going back re-runs from t = 0, so the state at a time is the same however you got there. "Frame" switches between storm-relative and ground (`&frame=ground`). The warm-white marker is the release start: drag it (or type the position under "Release start") to move the release, and the run re-runs to the time shown. With a second run shown, each view's marker moves its own release.

**URL parameters** open the operator page with `?case=maf-20250804&run=1&advanced=1`, and a research view (`research.html`) directly:
- `research.html?example=v1-wk82&colour=temperature&t=1500`: an example, a colouring, and a model time to jump to. Add `&b=v1-wk82-dying` to show a second run beside it (same camera, one colour scale), and `&flare=salt` for the salt flare; on a map, "Open as B" does the same for two release points.
- `research.html?view=map&map=sweep-v1-maf-20250804-texarc&z=4&mapb=sweep-v1-maf-20250804`: the ranking with the cloud-base updraft observed on Texas seeding flights, beside the placeholder storm.
- `research.html?view=map&map=sweep-v1-maf-20250804-fine&z=4`: the release ranking (the default metric, `near_best.time_to_half_in_window_s`) at cloud base around the best Midland release.
- `research.html?view=map&map=sweep-v1-wk82-hygroscopic&metric=ccn.at_entry_p50_per_cm3&z=3`: a response map (`z` is a level index; `&age=` picks a cloud age on a map that has them).
- `research.html?view=dose&field=ice_nuclei_m2&stat=mean&t=1200`: the example dose field (the **Dose field** tab), one field at one time after the first release; `stat` is `mean`, `share` (of members with any), or a member index.
- `research.html?particles=N` overrides an example's particle count; `?threads=N` sets the pool size (`1` forces the single-threaded engine); `&bench=8` times the frames (see `docs/research/BUDGET.md`).

### Command line

The operator answer (format in `docs/ARCHITECTURE.md`, "Operator answer"):

```sh
cargo run --release -p sim-cli -- recommend examples/cases/maf-20250804.case.json -o answer.json   # ~7 s on 8 threads
```

Research tools:

```sh
cargo test                                   # physics checks and the golden files
cargo test -p sim-core --features parallel   # the same, plus the thread-count identity test
cargo run --release -p sim-cli -- run examples/v0-baseline.json
cargo run --release -p sim-cli -- run examples/v1-wk82.json               # V1: sounding, window, AgI activation
cargo run --release -p sim-cli -- run examples/v1-wk82-hygroscopic.json   # V1: two hygroscopic flares, particle concentrations
cargo run --release -p sim-cli -- run examples/v0-cloudlab-hover.json     # V0: the CLOUDLAB hover dispersion experiment, no updraft
cargo run --release -p sim-cli -- run examples/v1-wk82-lifecycle.json     # V1 with a prescribed updraft life cycle
cargo run --release -p sim-cli -- run examples/v1-wk82-downdraft.json     # V1 with a prescribed downdraft and outflow pool
cargo run --release -p sim-cli -- run examples/v1-maf-20250804.json       # V1 on an observed Midland, Texas sounding
cargo run --release -p sim-cli -- run examples/v1-maf-20250804-hrrr.json  # the same on HRRR's analysis
cargo run --release -p sim-cli --features parallel -- run examples/v1-wk82.json   # one run on all cores; same output
```

Response maps (each runs on all cores; times are for the 8-thread reference laptop, and the example maps are downscaled to fit it):

```sh
cargo run --release -p sim-cli -- sweep examples/sweep-v1-wk82.json -o examples/maps/sweep-v1-wk82.map.json                           # ~1.5 min
cargo run --release -p sim-cli -- sweep examples/sweep-v1-wk82-hygroscopic.json -o examples/maps/sweep-v1-wk82-hygroscopic.map.json
cargo run --release -p sim-cli -- sweep examples/sweep-v1-wk82-lifecycle.json -o examples/maps/sweep-v1-wk82-lifecycle.map.json       # three cloud ages, ~3 min
cargo run --release -p sim-cli -- sweep examples/sweep-v1-wk82-downdraft.json -o examples/maps/sweep-v1-wk82-downdraft.map.json       # same grid as sweep-v1-wk82, to compare
cargo run --release -p sim-cli -- sweep examples/sweep-v1-maf-20250804.json -o examples/maps/sweep-v1-maf-20250804.map.json           # observed Midland sounding, ~3 min
cargo run --release -p sim-cli -- sweep examples/sweep-v1-maf-20250804-hrrr.json -o examples/maps/sweep-v1-maf-20250804-hrrr.map.json # same grid on HRRR, ~3 min
cargo run --release -p sim-cli -- sweep examples/sweep-v1-maf-20250804-fine.json -o examples/maps/sweep-v1-maf-20250804-fine.map.json # 500 m grid around the best release, ~5.5 min
cargo run --release -p sim-cli -- sweep examples/sweep-v1-maf-20250804-texarc.json -o examples/maps/sweep-v1-maf-20250804-texarc.map.json # updraft from Texas seeding flights, ~2 min
cargo run --release -p sim-cli -- sweep examples/sweep-v1-maf-20250804-texarc-narrow.json -o examples/maps/sweep-v1-maf-20250804-texarc-narrow.map.json # same, updraft radius 1.5-2 km, ~2 min
```

Dose field for the attribution epic: the column dose of a burn sequence on a storm-relative grid, for every member of a storm and wind ensemble (format in `docs/ARCHITECTURE.md`):

```sh
cargo run --release -p sim-cli -- dose examples/dose-v1-wk82.json -o examples/dose/dose-v1-wk82.dose.json   # three flares, six members, ~2 s
cargo run --release -p sim-cli -- dose examples/dose-v1-maf-20250804-hrrr.json -o examples/dose/dose-v1-maf-20250804-hrrr.dose.json   # on HRRR winds, three Texas G flares
```

Observed soundings (`data-prep`, offline): download a station's IGRA v2 file from NOAA NCEI (`https://www.ncei.noaa.gov/data/integrated-global-radiosonde-archive/access/data-por/`, for example `USM00072265-data.txt.zip` for Midland, Texas), unzip it, and build a configuration from a template:

```sh
cargo run --release -p data-prep -- igra2-list USM00072265-data.txt --hour 0 --months 6,7,8    # what each sounding gives
cargo run --release -p data-prep -- igra2-config USM00072265-data.txt --at 2025-08-04T00 --template examples/v1-wk82.json -o my-run.json
```

Model soundings: extract one HRRR column at a point from NOAA's archive on AWS (needs network access and ECMWF eccodes, Debian package `libeccodes-tools`), then build a configuration the same way:

```sh
node scripts/hrrr-column.mjs --cycle 2025-08-04T00 --fhour 0 --lat 31.9425 --lon -102.1891 -o column.tsv   # ~15 s
cargo run --release -p data-prep -- hrrr-show column.tsv
cargo run --release -p data-prep -- hrrr-config column.tsv --template examples/v1-wk82.json -o my-run.json
```

`docs/research/PARAMETERS.md` has the exact commands behind `examples/v1-maf-20250804.json` and `examples/v1-maf-20250804-hrrr.json`.

Checks that WebAssembly matches native:

```sh
scripts/build-wasm.sh nodejs && node scripts/check-wasm-golden.mjs     # Node, single-threaded
cd viewer && npm run build && npx vite preview --port 4173 &
node scripts/check-browser.mjs http://localhost:4173/                  # headless Chrome: research view (thread pool, one thread, A and B, marker drag, dose) and operator answers
```

The cloud-resolving check (about 20 to 35 min per CM1 run on 8 cores):

```sh
tools/cm1/setup.sh ~/cm1-build                                         # fetch, verify, patch, build CM1
```

`tools/cm1/README.md` gives the two-pass run and the comparison.

## Layout

| Path | What |
|---|---|
| `crates/sim-core` | Pure Rust engine: config, flow, RNG, simulation loop, sweeps. No I/O, deterministic. Feature `parallel` steps particle chunks on a rayon pool |
| `crates/sim-cli` | Native runner: `tempestates recommend <case.json>`, `tempestates run <config.json>`, `tempestates sweep <spec.json> -o map.json`, `tempestates dose <spec.json> -o dose.json` |
| `crates/sim-wasm` | `wasm-bindgen` bindings over `sim-core`; feature `threads` for the browser thread pool |
| `crates/data-prep` | Offline: observed IGRA v2 radiosonde soundings and HRRR model columns into configurations and operator cases, with checks. Fixtures: one Midland sounding and two HRRR columns |
| `viewer/` | Vite + TypeScript front end: the operator page (`index.html`) and the research view (`research.html`: 3D plume (WebGL2), response-map views (plan, slice, spread, side by side), and the dose-field view). The engine runs in a Web Worker |
| `examples/` | Operator cases (`cases/`), run, sweep, and dose configurations (JSON), the example maps, and the example dose field |
| `scripts/` | WebAssembly builds, native/WASM golden checks, the browser check, benchmarks, the Weisman–Klemp sounding generator, the HRRR column extractor |
| `tools/cm1/` | Cloud-resolving check: CM1 r21.1 with parcels released on the response-map lattice, ranked as tempestates ranks, and compared with tempestates matched to the CM1 storm (needs `gfortran`; see its README). Summaries of the Midland runs in `results/` |
| `docs/` | See below |

## Documents

| File | What |
|---|---|
| [`docs/EPIC-SIMPLIFY.md`](docs/EPIC-SIMPLIFY.md) | The operator answer: purpose, screens, decisions, status |
| [`docs/research/PLAN.md`](docs/research/PLAN.md) | Research plan (paused): fidelity layers, components, work packages and their status, rules, risks, literature, open decisions |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | What is built and how it fits together |
| [`docs/research/PARAMETERS.md`](docs/research/PARAMETERS.md) | The source of every default, or "input, unsourced" |
| [`docs/research/VALIDATION.md`](docs/research/VALIDATION.md) | Every check and its result |
| [`docs/research/BUDGET.md`](docs/research/BUDGET.md) | The particle budget measured on the reference machine |

## Rules

- A configuration plus its seed reproduces a run exactly: natively, in WebAssembly, and on any number of threads. Golden files enforce it.
- Every default is cited in `docs/research/PARAMETERS.md` or marked as an unsourced input.
- The tool ends at delivery. It never outputs rainfall or acre-feet.
