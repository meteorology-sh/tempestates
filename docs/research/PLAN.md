# Plan: flare release placement visualizer

This is the software plan and status for tempestates: the fidelity layers, model components, architecture, validation, work packages, rules, risks, literature status, and open decisions. The project description (purpose, questions, non-goals, and how it relates to the seeding attribution epic) lives in the Oracle research library as `proposals/flare-plume-visualizer.md`. Citekeys below refer to Oracle publications; check a number against the full text there before quoting it elsewhere.

Companion documents in this repository: `docs/ARCHITECTURE.md` (what is built), `PARAMETERS.md` (the source of every default), `VALIDATION.md` (every check and its result), `BUDGET.md` (the measured particle budget).

## 1. Questions (from the description)

The tool exists to answer one question and to show how far the answer can be trusted: **where, relative to a convective cell, should a flare be released so the agent reaches the seeding window in the updraft?** Q1–Q4 are the parts of that answer. Work that does not bring the release ranking closer to being right, or closer to being checked against observations, comes second (decided 2026-12-20).

- **Q1.** For a release at (x, y, z, t) relative to the cell, what fraction of the agent is taken into the updraft, and what fraction is lost to the flanks, the outflow, or the downdraft?
- **Q2.** How long after release does the agent reach the seeding temperature window (−5 to −18 °C; PARAMETERS.md), and how long does it stay in it?
- **Q3.** What predicted ice-nuclei concentration (silver iodide) or cloud-base CCN increment (hygroscopic) does the plume reach, and where?
- **Q4.** How does the answer change with the storm's updraft strength, the environmental shear, and the sounding?

Outputs: an interactive 3D view of the storm, release, and plume; a release-position response map over candidate release points for one storm and sounding (§4); and a dose field in the format the attribution epic's B1 and dose-response steps consume (WP 11).

## 2. Fidelity ladder

Each layer adds physics and a claim. The run summary and exported runs carry the layer; the page does not show it (decided 2026-12-22: the model is described in the documentation and, later, a publication).

| Layer | Adds | What it can support | What it cannot support |
|---|---|---|---|
| V0 | Kinematic storm and a Lagrangian plume: prescribed updraft, inflow, outflow, environmental wind and shear; turbulent diffusion | Ingestion fraction, transit times, plume shape, sensitivity to the prescribed fields | Anything that depends on storm-generated structure, such as flank vortex pairs, unless prescribed |
| V1 | Sounding thermodynamics and a particle nucleation/activation step along each trajectory | Time in the seeding window, predicted ice-nuclei concentration, hygroscopic cloud-base CCN increment | Cloud-water depletion, riming, ice growth, precipitation |
| V2 | A coarse dynamic core (anelastic or compressible, small domain) that generates the storm's own flow | Whether storm-generated structure changes ingestion (the `curic2006dispersion` result) | Plume-scale fidelity: `xue2022snowie` needed LES for that, and a coarse core does not resolve the plume |
| V3 | Replay of real cases: HRRR sounding, a tracked NEXRAD cell, an actual release position | A reconstruction of a recorded burn, shown beside radar | Verification that the model matched the storm |

V2 is optional and gated on V0/V1 results (WP 8). Cell counts set the limit: a 100 m grid over a 20 × 20 × 15 km domain is 6 × 10⁶ cells and is not interactive in a browser; 250 m over the same domain is about 3.8 × 10⁵ cells and is plausible.

## 3. Model components

**Storm (V0).** A parameterized updraft with a convergence zone feeding it at low levels, a downdraft and outflow pool, and a storm-relative motion vector. Wind comes from a sounding profile with a hodograph. Parameters (updraft width and peak, base height, inflow depth, outflow strength, motion) are explicit inputs and are included in every export. Built: the axisymmetric updraft, an optional prescribed life cycle, and an optional prescribed downdraft whose low-level divergence is the outflow pool (docs/ARCHITECTURE.md).

**Thermodynamics (V1).** A parcel ascent from the sounding gives cloud base, the temperature profile in cloud, and the heights of the seeding window. The CCN and updraft inputs follow the parcel seedability score of `hirst2023uas`; its CCN data are from the UAE, so the Texas CCN input is `roberts2026ccn`.

**Source term.** Flare agent, burn duration (5–6 min for the Zeus MK2 in `miller2024uav`), platform speed or hover, and mass emitted as a time series. Particle size distribution, active fraction, and critical-size gating from `chen2024agi`. The flare types in Texas operations (the `G` and `H` entries of the WTWMA tables) get separate source terms. A release below the 105 m ignition limit of `miller2024uav` is flagged: a UAV safety rule from that platform, not a Texas rule.

**Transport.** Particles carry mass weights and are advected by the storm field plus a stochastic turbulent displacement that satisfies the well-mixed condition (Thomson 1987). Timestep and particle-count convergence are tested. Plume-scale mixing parameters are inputs, not tuned, until a comparison with `xue2017les` or B2 output exists.

**Nucleation and activation (V1).**
- Silver iodide: activation along each trajectory under two schemes, the laboratory sigmoid of `omanovic2024wbf` and the field fit of `miller2025agi` (activated fraction 0.07 %–1.63 %, measured only between −5.1 and −8.3 °C). Outside the measured range the result is marked as extrapolation. The `xue2013agi` parameterization (deposition, condensation-freezing, contact and immersion freezing, scavenging) is the reference for the modes a fuller scheme needs.
- Hygroscopic: delivery to cloud base and ingestion, with the CCN increment as the output, and then the droplets that form at cloud base with and without the flare (`sim_core::droplet`). The goal is to model both flares through to what their particles do inside the cloud (decided 2026-12-27). Next: AgI ice formation and growth (`xue2013agi`, `fukuta1999growth`), then collisions (`shima2020superdroplet`).

**Outputs per particle and per release:** time in the window, ingestion fraction, residence time, concentration on a grid, and the sink partition. Uncertainty enters through an ensemble over storm and wind parameters; the tool reports the spread, not a single run.

## 4. Release-position response map

For one storm and sounding: release points on a storm-relative (x, y, z) grid, at a few cloud-age times. Per point, an ensemble, storing ingestion fraction, time to and in the window, peak and mean predicted concentration, and the fraction of agent lost to each sink (flank, outflow, downdraft, anvil).

- The map is a model output; the map file carries the layer and the ensemble spread.
- It is computed natively and shipped as a static file; the browser slices it and never recomputes it.
- A map for a storm whose parameters came from a real case (V3) is labelled a reconstruction.
- The map shows delivery. Whether more delivery means more rain is not a result of this tool.

## 5. Architecture

| Crate | Role |
|---|---|
| `sim-core` | Pure Rust, no I/O, deterministic with a seeded generator. Storm fields, thermodynamics, source, transport, nucleation, sweeps |
| `sim-cli` | Native batch runner for runs, ensembles, and response maps; multi-core |
| `sim-wasm` | `wasm-bindgen` bindings over `sim-core`; a single-threaded and a threaded build |
| `viewer` | TypeScript front end; WebGL2 renderer; the simulation runs in a Web Worker |
| `data-prep` | Offline extraction into small static files; the browser never reads an archive. Built: IGRA v2 radiosonde soundings and HRRR model columns into a configuration. Not built: a tracked cell |

- **Determinism.** The same configuration and seed give the same run natively, in WebAssembly, and on any number of threads. Golden files enforce it.
- **Threads.** Built. WebAssembly threads need `SharedArrayBuffer`, which needs cross-origin isolation (COOP/COEP headers). The viewer uses the thread pool only when the page is isolated and falls back to one thread otherwise. This constrains hosting (§12).
- **Particle budget.** Interactive runs target 10⁵ to 10⁶ particles; sweeps run natively. Measured on a stated reference machine (BUDGET.md).
- **Static delivery.** The app is static files; configurations are JSON; a run is reproducible from the configuration and the seed.
- **Dependencies** are admitted on evidence of maintenance and non-redundancy.

## 6. Validation plan

Validation tests whether the model does what it claims, layer by layer. None of it uses rain. Results are in VALIDATION.md.

| Check | Layer | Pass condition | State |
|---|---|---|---|
| Analytic transport: uniform flow, solid-body rotation, shear flow | V0 | Position and moments match within tolerance | Pass |
| Mass conservation; particle-count and timestep convergence | V0 | Mass conserved; metrics converge | Pass |
| Well-mixed condition in a stratified turbulent profile | V0 | Density stays uniform within sampling error | Pass (fails without the drift term, as it should) |
| Shear dependence of `curic2006dispersion` (flank loss under strong low-level directional shear) | V2 | V2 reproduces the direction of the effect; if V0 cannot, that is recorded as a limit | Recorded as a V0/V1 structural limit; stays with V2 |
| Plume concentrations against `miller2024uav` peaks (up to 1.5 orders above a 1000 cm⁻³ background) | V1 | Predicted range includes the measurement, or the gap is reported | Blocked: no AgI particle number yield |
| Near-source spread against `henneberger2023seeding` | V0 | Spread compared, gap reported | Engine 1.4 to 8 times wider at 50 s; not tuned |
| Activated fraction against `miller2025agi` | V1 | Reproduces 0.07 %–1.63 % in the measured range | O24 is 9 to 39 times the field fit; M25 matches by construction |
| Footprint and arrival time against a B2 seed/no-seed run on the same sounding | V1/V2 | Disagreement reported with a metric; no tuning | Blocked on attribution-epic WP 9 |
| Replay of recorded Texas burns against radar | V3 | Descriptive overlay; no accept/reject statistic | Not started |

**Validating the release ranking (priority, decided 2026-12-20).** The response map's ranking (`near_best.*`, chiefly the half-delivery time) is robust across members, soundings, schemes, and cloud ages (VALIDATION.md), but every member shares the prescribed updraft, so the ranking is only as right as that shape. In order of what each check tests:

| Check | Tests | Needs | State |
|---|---|---|---|
| Cloud-base updraft speed against Texas seeding flights | The strength that decides how fast the agent rises | `tdwr1977hiplex`, `twdb1996texarc` | Done: the Midland storm takes its speed and range from these flights (PARAMETERS.md, Midland's updraft) |
| In-cloud updraft and transit time against Texas operations | Whether the agent can reach the window as fast as the model says | `woodley2001twdb` | Done: members with peaks of 9.7 to 15.5 m/s take 10.3 to 6.5 min, against the stated 6–7 min minimum |
| Cloud-base updraft width and how long it lasts | How far from the updraft a release still works, and how soon to release | `huston1991seeded` (radius 1.5–2 km at cloud base, Great Plains); `riggio1983hiplex` (2.0 ± 0.7 km across at −5 to −8 °C, West Texas); `patil2026supersaturation` (0.4–4.2 km across, coastal Texas and Louisiana); `twdb1996texarc` (one base gone 15 min after seeding began, another seeded for 57 min) | In use: radius 1.0 to 2.0 km. Below about 1.2 km few release points deliver, and the operator answer turns to No-go near 1 km. Until #60, with the wind blowing through the updraft, none did. No Texas source gives a radius at cloud base |
| Ranking in a storm whose updraft responds to shear (a small cloud-resolving run on this machine, Lagrangian parcels released on the same grid) | Where to release when the updraft is as weak and narrow as observed, which the upright column cannot answer | `tools/cm1` (CM1 r21.1) | Done for a mature multicell storm on the Midland sounding (VALIDATION.md, Cloud-resolving check): the fastest release is 1 to 2.5 km from the strongest cloud-base updraft on the inflow side, on the leading edge at two of three times; tempestates matched to it gets the time within about 10 % at cloud base and ranks points with Spearman 0.71–0.86, but picks the axis, delivers from up to twice the area, and fails once the storm is multicellular. Weak cells (Texas-flight updrafts) did not reach the window at 500 m spacing; testing them needs a 250 m grid (about 3 h per run here) |
| The same at 200 m, on real Texas evenings | Whether the share delivered is right, evening by evening, and which missing piece matters most | `tools/cm1/run_evening.sh`, a rented machine | Done for nine evenings (VALIDATION.md, Texas evenings): right near the updraft, too generous further out on the inflow side |
| Time and dilution from a cloud-base release to the −5 to −18 °C levels, by release position, against tracer experiments | The ranking's quantity itself | Literature | Partial: `huston1991seeded` (ice near −10 °C about 15 min after base seeding) bounds arrival from above, and the storms that deliver pass; no tracer study reports delivery by release position |
| Ranking of release points in a cloud-resolving seed run (B2) | Whether a simulated storm agrees where the prescribed one is sure | Attribution-epic WP 9 | Blocked |
| Radar response by release position in recorded burns | Whether the ranked positions produce the response | Epic tracker and ledger | Blocked |

Checks of how much (plume concentration against `miller2024uav`, activated fraction against `miller2025agi`) matter less for where: they scale every point alike.

**What the cloud-resolving check changes (2026-12-21).** Three things, in order of what gets closer to where to release:

1. **Cell motion.** The ranking needs the cell's observed motion. With the motion the example assumes instead of the one tracked in CM1, tempestates's best point moved to the other side of the updraft and its agreement with CM1 fell from Spearman 0.81–0.85 to 0.49–0.65. For a replay (WP 10) the motion comes from the radar track (attribution-epic WP 1); for a planning map it is an input with a range.
2. **The Texas regime.** Done in #64 at 200 m on nine evenings; the inflow-side result holds. As written before that: weak cells with the cloud-base updrafts Texas flights report did not reach the window at 500 m spacing. Next: CM1 at 250 m on a smaller domain (about 1 to 3 h per run on this laptop), on the Midland sounding and a second Texas sounding, to see whether the inflow-side result holds for weak cells.
3. **The engine.** The prescribed column has no storm-made inflow, so it cannot favour a side, and it has one cell, so it fails once the storm is multicellular. Either the flow gains a parameterised inflow asymmetry (unsourced, and tuned only against CM1), or tempestates runs its plume in CM1's wind fields, which is V2 by another route (WP 8 and 9). The second keeps the rule against tuning; it is the decision for WP 8 once the 250 m runs are in.

The attribution epic's WP 8 exit criterion (footprint and timing scored against the physical-chain cases) applies if this engine becomes B1. Passing the checks above is necessary and not sufficient for that.

## 7. Views

- A 3D storm-relative scene with a toggle to the ground frame; a draggable release marker; a time scrubber; the seeding window drawn as a slab.
- Plume colouring by concentration, activated fraction, or particle age.
- Plan-view and vertical-slice views of the response map with the ensemble spread as a second layer.
- Side-by-side comparison of two releases and of two parameter sets.
- Parameters panel; export of configuration, seed, and image. (The fidelity badge was removed from the page on 2026-12-22.)
- No rain, and no radar-reflectivity look-alike field drawn from the model: a model field drawn like radar invites a reading as a prediction.

All built: the 3D scene (storm-relative) and the ground-frame toggle; colouring by height, age, ingestion, temperature, window time, or activated fraction; the window rings; the map views with spread; comparison of two metrics or two maps; "open in 3D"; side by side of two runs in 3D (two releases from a map, two parameter sets, or two dragged releases); a time scrubber (going back re-runs from t = 0, so the state at a time is the same however it was reached); a draggable release marker (a move plays the run again from t = 0); the badge; the sink partition as a readout; configuration export; and image export carrying the badge, scales, spread, release, and notes. A third tab draws a dose file (WP 11) in plan view by field, time, and member, with the spread as dots.

## 8. Work packages and status

Status as of 2026-12-21 (PRs #1–#30). **Paused:** all work below waits for the simplification epic (`docs/EPIC-SIMPLIFY.md`).

| WP | Deliverable | Depends on | Exit criterion | State |
|---|---|---|---|---|
| 0 | Parameters extracted from the sources; table of every parameter with a source or "input, unsourced" | — | Every default cited or marked unsourced | Done: PARAMETERS.md |
| 1 | Workspace, CI, `sim-core` skeleton, seeded RNG, golden files | — | Native and WASM builds match on a trivial case | Done. Native, WebAssembly, and threaded runs are byte-identical for every example |
| 2 | V0: kinematic storm, sounding wind, Lagrangian plume | 1 | Analytic, conservation, and convergence checks pass | Done |
| 3 | Viewer: renderer, scene, badge, configuration export | 1 | Runs a V0 case in a browser at the particle budget on the reference machine | Done. Budget measured (BUDGET.md); the engine steps 10⁶ particles in 95 ms on 8 threads; display on the reference machine is limited by software rendering |
| 4 | Native sweep runner and response-map file format | 2 | A map for one storm and sounding with ensemble spread | Done. Now with a cloud-age axis (map format version 2), the sink fractions, and the release ranking (`near_best.*`, member values) |
| 5 | Source term: burn-time profile, size distribution, active fraction, `G` and `H` flare types | 2, 0 | Reproduces the cited per-flare numbers | Partly: a catalogue of five cited flares, checked against their sources, including the two Texas flares (`laroche2017texas`) taken as `G` and `H` until the ledger confirms them. The ICE 150 g flare now has a burn time and AgI content (`slocounty2020cloudseeding`), and a Texas report confirms the G/H notation with agent per flare (`stwma2025operations`). No source gives a burn-time profile, an AgI size distribution, or the Texas flares' burn times and particle numbers |
| 6 | V1: parcel thermodynamics, window times, AgI activation, hygroscopic CCN increment | 2, 5 | `miller2025agi` and `miller2024uav` checks reported | Partly: all built; the `miller2025agi` check is reported; the `miller2024uav` check is blocked on a particle number yield |
| 7 | Response-map viewer: plan, slice, spread, side by side | 3, 4, 6 | A user can read ingestion and window time for any point and see the badge | Done |
| 8 | Comparison with a B2 run and a decision on V2 | 6, attribution-epic WP 9 | Comparison table; V2 go/no-go with reasons | Blocked on B2 output |
| 9 | V2 coarse dynamic core, if approved | 8 | Direction of the `curic2006dispersion` effect reproduced, or recorded as not | Not started |
| 10 | V3: sounding and cell extraction; replay of a recorded burn beside radar | 6, attribution-epic WP 1 and 2 | One Texas burn replayed from archived data | Started: observed IGRA v2 soundings and HRRR model columns into configurations, checked hydrostatically, against NCEI's derived parameters, and against each other; Midland examples and maps on both. Cell extraction and replay wait on the attribution epic's tracker and ledger |
| 11 | Interface to the attribution epic: dose field and template-family export | 6, attribution-epic WP 8 | B1 consumes the file; format documented | Partly: the dose field of a burn sequence over a storm and wind ensemble, its format (`tempestates-dose-field` v1, docs/ARCHITECTURE.md), the `dose` command, a viewer tab, and examples on the WK82 storm and on HRRR winds at Midland. The member ensemble is the template family over storm, wind, and release error. Waiting for B1 (attribution-epic WP 8) to read it; onset delay and microphysics, the epic's other template dimensions, are not this tool's |

## 9. Standing rules

- **Fidelity is documented.** Every exported run and map file carries the layer; the documentation states what each layer leaves out. The page shows results, not the model description (decided 2026-12-22).
- **No rain from this tool.** Output ends at delivery and activation. A rain or acre-foot number comes only from the attribution epic's pipeline.
- **No tuning to produce a picture.** A parameter is cited, an input, or calibrated against a stated check. Matching an expected look is not a check.
- **Prescribed means prescribed.** A V0 result that depends on a prescribed feature says so. Features the model does not generate (flank vortices, hail growth) are not shown as results.
- **Reproducible runs.** A configuration plus a seed regenerates the run and the export.
- **Two agents only.** Silver iodide and hygroscopic salt. Adding an agent needs citations for effectiveness and environmental safety.
- **Severe and hail-capable cells.** The attribution epic excludes them from the burn pool (`papaevangelou2026hail`). The tool does not present release positions in such a cell as candidates.
- **A model ranking until validated.** The response map ranks release points (`near_best.*`) within a model of the cell. Until the checks in §6 that test the ranking against observations pass, every view says the ranking is not yet validated, and it does not drive operations. Weatherman targeting and its evaluation stay separate until then.
- **Heavy compute on the evaluation box.** Large sweeps do not run on a laptop. Until a box is available, example maps are downscaled and say so.

## 10. Risks

- **A prescribed storm answers the question it assumes.** Mitigation: the documented fidelity layers, the V2 gate, the B2 comparison. Seen in practice: the prescribed outflow cuts ingestion from kilometres away because it has no gust front (PARAMETERS.md).
- **A convincing picture is read as evidence.** Mitigation: no radar-like fields, no rain, the documented fidelity layers.
- **Browser limits.** Threads, memory, and GPU vary. Mitigation: the single-thread fallback, the measured budget, WebGL2.
- **Engine drift between native and WASM.** Mitigation: golden files, the browser check, shared `sim-core`.
- **Scope growth toward a full cloud model.** V2 is gated on evidence that V0/V1 miss something that matters.

## 11. Literature

### 11.1 Still needed

- Klemp and Wilhelmson (1978), idealized 3D storm simulation: no XML full text found, so not added under Oracle's XML-first rule.
- Thomson (1987), criteria for stochastic particle-trajectory models (the well-mixed condition): closed publisher, no XML; cited only.
- A parcel-model and microphysics reference for droplet activation and ice nucleation by mode (for example Pruppacher and Klett, a book): cited only.
- **A flare particle number yield**: ice-active nuclei per gram of mixture as a function of temperature, or a measured AgI flare size distribution with its AgI mass fraction. Without it the engine gives activated fractions and an ICE-yield transfer, but no AgI particle concentration, and the `miller2024uav` plume check stays blocked.
- A burn-time emission profile for a flare, and the burn time and particle output of the two Texas flares. `laroche2017texas` gives only their masses and makers. `stwma2025operations` gives the agent per flare for the South Texas program (5.5 g AgI, 500 g NaCl), but not the total mass or burn time. The Texas program reports and the ICE product test reports could not be obtained.
- The position and altitude error of a recorded release, to size the dose ensemble's `release_offset_m`. WTWMA records give the UTC minute and position but no altitude (attribution epic §7); the dose examples leave the offset unset. The wind offset's size comes from one HRRR-versus-radiosonde comparison (Midland, 2025-08-04), not from an error study.

### 11.2 Used, and what each contributes

- `omanovic2024wbf`: the laboratory AgI freezing sigmoid (b = 0.97, k = 0.88, T0 = 263.95 K), an emission of 10⁶ m⁻³ s⁻¹ for 6 min over 400 m legs in three grid boxes, a droplet-limited cap on ice number, and a plume-dilution threshold (ICNC ≥ 0.001 cm⁻³). Stable stratus, not convective.
- `miller2025agi`: the field activated fraction (0.07 %–1.63 %, −5.1 to −8.3 °C).
- `miller2024uav`, `henneberger2023seeding`: the Zeus MK2 flare and the CLOUDLAB hover spread.
- `gilbert2016alberta`: the ICE pyrotechnic ice-nucleus yield per gram (CSU cloud chamber).
- `rosenfeld2010hygroscopic`: the hygroscopic flare's particle number and large-particle shares.
- `roberts2026ccn`: Houston CCN spectra, the background for the CCN increment. The CCN spectrum, not number alone, controls the cloud-borne response.
- `weisman1982`: the example sounding (checked against eqs. 1–2 and the stated buoyancy), and downshear outflow placement. Added to Oracle from an OCR of a scanned copy, labelled as such.
- `laroche2017texas`: TITAN cloud lifetimes, the Texas first-half-lifetime timing criterion, and Texas practice: cloud-base seeding only, the 27 g TWMA AgI and 1 kg ICE hygroscopic flares, lit in updrafts of at least 300 ft/min along the leading edge.
- `tuftedal2024houston`: 48,773 tracked Houston cells; echo-top life stages used for the life-cycle breakpoints; the early ascent of about 5 m/s is an echo-top rate, not a peak updraft, and is not used as `w_max`.
- `satrio2026uas`: radar time scales of UAS seeding signatures (median detection 18 min, peak reflectivity 33 min, peak precipitation 36 min, maximum area 42 min, lifetime 51 min), for V3. Winter orographic, expert-judgement attribution.
- `zhang2021houston`: Morrison versus spectral-bin microphysics for a Houston storm; a caveat for V2 scheme choice.
- `papaevangelou2026hail`: severe-cell screen inputs; neither CAPE nor shear alone separates the hail response, so there is no default threshold.
- `curic2006dispersion`: the shear-dependent flank loss; a V2 check.
- `chen2010highplains`: model downdraft maxima, for scale only.
- `slocounty2020cloudseeding`: the ICE 150 g flare's burn time (3 to 4 min) and AgI content (16.2 g), and the fuller CSU chamber table its three-point yield comes from.
- `stwma2025operations`: Texas daily G/H flare counts, and the agent per flare in the South Texas program (5.5 g AgI; 500 g NaCl).
- `woodley2001twdb`: Texas program-level flare classes and an order-of-magnitude yield (about 10¹⁴ per gram at −10 °C).
- `bolton1980epth`: latent heat (eq. 2), saturation vapour pressure (eq. 10) and LCL temperature (eq. 15), as the engine uses them; eq. 43 tests the lifted parcel.
- IGRA v2.2 product description supplement (Oracle note `igra2-product-description-supplement`, no full text): NCEI's surface-parcel LCL (Bolton), LFC, equilibrium level and layer CAPE with temperature, not virtual temperature. Its lapse rate applied in height explains why NCEI's CAPE is above the engine's (VALIDATION.md).

### 11.3 Further reading added for later layers

`chen2020dns` and `chen2018bridging` (parcel–DNS droplet growth; bulk schemes miss spectrum width), `fuchs2025growth` (in-situ ice growth rates, −5.1 to −8.3 °C), `chen2025snowy` (ensemble design; convective versus stratiform response), `zhang2026selflofting` (seeded plumes self-loft after nucleation, so V0/V1 delivery holds only up to nucleation), `zhang2026aggregation` and `karrer2021aggregation` (aggregation, for V2).

### 11.4 What the literature changed

- `omanovic2024wbf` and `miller2025agi` disagree by one to two orders of magnitude on the activated fraction, so any dose carries a scheme choice; the map carries both.
- `zhang2026selflofting` supports stopping at nucleation.
- `papaevangelou2026hail` turned the severe-cell rule into a CAPE and shear screen with user-set thresholds.
- `henneberger2023seeding` shows the constant-K default is too diffusive near the source, so near-source concentrations are likely underestimated.

## 12. Open decisions

- **Hosting.** Threads need COOP/COEP headers. Local dev and preview servers send them. A static host without those headers (for example GitHub Pages) still works, single-threaded; a host that can set headers, or a service-worker shim, gives threads.
- **Whether V2 is in scope** for the first release, or deferred behind WP 8.
- **Licence** for exported response maps. The engine carries an MIT licence.
- Decided: the code lives in this repository; Weisman and Klemp (1982) was added to Oracle from a scanned copy (2026-12-19).

## 13. Change log

| PR | What |
|---|---|
| #1 | V0 transport checks; V1 thermodynamics and AgI activation under two schemes |
| #2 | Response-map sweep runner and file format (WP 4); CAPE and shear severe screen |
| #3 | Response-map view (WP 7) |
| #4 | Weisman–Klemp sounding checked against the paper |
| #5 | Ice nuclei from the ICE yield (a formulation transfer) |
| #6 | Flare catalogue (WP 5) |
| #7 | Hygroscopic CCN increment against `roberts2026ccn` |
| #8 | CLOUDLAB near-source spread |
| #9 | Particle budget measured (WP 3) |
| #10 | Prescribed updraft life cycle; cloud-age map axis |
| #11 | Prescribed downdraft and outflow pool; the sink partition |
| #12 | Threaded WebAssembly, the simulation worker, the browser golden check; this plan moved here from Oracle |
| #13 | Image export from both views, carrying the badge, scales, spread, and notes |
| #14 | Side by side of two runs in 3D (A and B), from examples or from two map points |
| #15 | Time scrubber; ground-frame toggle |
| #16 | Viewer redesign (another agent): layout, type, the question panel, the headline readout |
| #17 | Draggable release marker and release inputs; the readout shows the full sink partition |
| #18 | The two Texas flares from `laroche2017texas`; `G` and `H` mapped to them pending the ledger |
| #19 | `data-prep`: observed IGRA v2 soundings into configurations; the Midland 2025-08-04 example and map; the Texas cloud-base release rule; map copy that does not read as release advice |
| #20 | HRRR model columns (`scripts/hrrr-column.mjs`, `data-prep hrrr-config`), checked against the Midland radiosonde; the same case on HRRR, with a map on the observed grid; the badge names the sounding's source |
| #21 | Flare sources from Hermes's search: the ICE 150 g flare's burn time and AgI content; its yield table checked against the fuller CSU table; the Texas G/H notation and agent per flare |
| #22 | Dose field for the attribution epic (WP 11): `tempestates dose`, the file format, wind and release offsets in the ensemble; a fix to the sweep, which offset release points by the storm's starting centre twice (no example affected) |
| #23 | Dose-field view: a tab that draws a dose file by field, time, and member, with the spread and the badge; the browser check reads a cell against the file. A dose example on the HRRR Midland case with three Texas G flares (the epic's B1 path). Peak ice-nucleus and particle concentrations over layers in each cell |
| #24 | Release ranking: the half-delivery time, per-member values in maps, `near_best.*` shares, the map opening on the ranking; a 500 m Midland map around the best point; the plan refocused on validating where to release |
| #25 | Updraft at the release point (`w_at_release_m_s`); a Midland map with the cloud-base updraft observed on Texas seeding flights, which moves the best release 2 km upwind; validation plan updated with the literature found |
| #26 | Woodley (2001) transit check; a Midland map with the 1.5–2 km updraft radius, where the upright column fails; the cloud-resolving check made the next step |
| #27 | Viewer language: concise technical English that says what each thing is (Hermes) |
| #28 | Engine notes in map and dose files in the same style; `severe_screen` "unset" |
| #29 | Viewer colours: the Petrichor brand palette, with ramps derived from it and checked for colour-vision deficiency and contrast (Hermes); spread dots that contrast with their cell |
| #30 | Cloud-resolving check (`tools/cm1`): CM1 on the Midland sounding with parcels on the release lattice, ranked as tempestates ranks, and compared with tempestates matched to the CM1 storm |
| #31 | Simplification epic (`docs/EPIC-SIMPLIFY.md`) accepted; research paused |
| #32 | Operator answer in the engine (S1, S2): case, search, zone, comparison, decision, text; `tempestates recommend`; `Recommender` in WebAssembly |
| #33 | Operator page (S3–S5) with the Advanced switch; the research tools move to `research.html` |
| #34 | Operator how-to in the README; `data-prep ... --case` writes today's case; research documents move to `docs/research/` |
| #35 | Operator plan and margin (S7): the plan maximises the share expected over the position error; margins, offsets, and getting ahead of the cell against releasing under the updraft |
| #36 | HRRR sounding on the operator page (S8): GRIB2 reader in WebAssembly, records read only as far as the grid point from NOAA's archive |
| #37 | Research view: plan view over the ground in latitude and longitude; drag the flare to re-run from any point |
| #38 | Research view: scenarios with one-line notes, one-change comparisons and a settings table; the top view moves with the storm and has no latitude or longitude; shorter text |
| #40 | Elevated storms: an updraft base (`storm.base`) with the parcel lifted from it; the operator answer detects a storm that feeds from above a cool layer and searches from there; HRRR dew points capped at the temperature |
| #41 | Research view: the Storm menu is updraft scenarios in one sounding (steady, growing, dying, downdraft, elevated, none); ice/salt flare tabs; a strip under the 3D view with A and B top views and the peak updraft over time |
| #42 | Research view UX cleanup: removed the on-page A/B banners (the strip's tags and chart key keep A and B apart); collapsed the comparison controls into a "Compare with" section, open when a comparison is shown, with "Remove comparison" returning to A; renamed the steady updraft option, unified the sounding name (Weisman–Klemp (1982)), dropped the Physics row, and showed the release as ΔX/ΔY/ΔZ in metres; the result figures sit in one row at a smaller size with one helper line each; renamed the fate heading and removed the header tagline |
| #43 | Research view: weak-updraft and new-cell-upshear scenarios (`storm.new_cell`); replay (scenarios play from the start, Reset at the end); one flare for A and B; flare-specific note and readouts |
| #44 | Operator answer: optional updraft from CAPE (`updraft_from_cape`), 42–89 % of parcel theory per storm variation (`marinescu2020updraft`); No-go for a sounding with no CAPE |
| #45 | Research view: the release map and several flares follow the Storm menu and flare tabs, and are computed in the browser (`SweepJob`, `Mapper`, `dose_field`); plain figures, one instruction line each; the static map and dose file viewers are removed |
| #46 | Research view: removed the model banner under the header on every tab; the model line now sits in the Storm card's Settings table as a Model row and in exported images |
| #47 | Release map: the Result card follows the selected square (its value, the time to half, the worst case 1 km off), and the side view is centred under it. The Several flares tab is removed; `tempestates dose` and its files for the attribution epic are unchanged |
| #48 | Seeding band −5 to −18 °C (`satrio2026uas`) in every example, named "seeding band" in the research view; release heights measured from the updraft floor (cloud base, or the elevated updraft base); the model line removed from the page and exports; goldens, maps, dose fields and answers regenerated |
| #49 | Oracle paper names brought up to date |
| #50 | Salt droplets at cloud base (`tempestates droplets`): κ-Köhler activation and an adiabatic parcel, compared with the parcel model of `roberts2026ccn` |
| #51 | Engine checked against the repaired literature: the lifted parcel is stepped in pressure with Bolton's latent heat (CAPE about 14 % lower, seeding band up to 115 m lower); background κ takes the limits of `roberts2026ccn` outside the measured sizes; ICE 150 g flare burn 3 to 4.5 min; goldens, maps, dose fields and answers regenerated |
| #52 | Midland's updraft from Texas flights (8.6 m/s, 1.5 km); CM1 comparison rerun with the −5 to −18 °C band |
| #53 | Research view: moving the flare plays the run again from t = 0 |
| #54 | Research view: the scenarios take updraft speed and radius from Texas flights (`v1-texas*`; typical, weak, strong and narrow updrafts), the default flare is lit by the Texas rule and flown with the storm, and the updraft chart shows the speed at cloud base |
| #55 | Research view: the updraft chart is split into speed by height now and peak speed over time, each with its values; `PARAMETERS.md` records that the sine profile by height has no source and how it compares with measured ones |
| #56 | Updraft by height: the half sine is replaced by a profile fitted to measured cores (`patil2026supersaturation`), half the peak at cloud base; below cloud base the shape comes from the CM1 storm (`tools/cm1/profile.py`). The Midland examples' peak is 9.1 m/s, as in the Texas scenarios; goldens, maps, dose fields, answers and the CM1 comparison regenerated |
| #57 | The research view says whether the drone flies with the storm or holds its position, and lets the user choose; the updraft charts trace the peak speed and the plume; the toolbar keeps its width |
| #58 | Research view: the charts' titles sit on their axes; under the top view, the flare's Δx and Δy and a Following/Stationary toggle for the drone |
| #59 | Research view: the Texas scenarios take their wind and storm motion from the Texas HIPLEX soundings and an updraft radius of 0.8 km (narrow: 0.6 km); the default flare is lit on the inflow side; the release map is finer around a narrow updraft; the Settings table shows the wind; goldens and the release map regenerated |
| #60 | The updraft keeps part of the storm-relative wind out, `w / (w + wind)` of it, and that part flows around it; strength from two CM1 storms (`tools/cm1/shielding.py`), checked against where CM1 lifts flares from; every golden, map, dose field and operator answer regenerated |
| #61 | Research view: the wind of the Texas scenarios no longer turns with height, so the release map favours neither side of the track (`scripts/inflow_side.py`: on 326 stormy evenings the inflow came from the right on 41 % and the left on 39 %); the default flare is lit ahead of the storm; the top view, release map and Settings table mark the inflow side |
| #62 | Release map averaged over real Texas evenings, summer or spring, with a ring that shows where the inflow comes from (`scripts/inflow_side.py`, 1996 to 2026: from the right on 43 % and the left on 34 % in summer, 61 and 15 % in spring; this corrects #61); `scripts/realism.py` ranks what changes delivery most |
| #63 | Updrafts come in pulses (`storm.pulses`): one every 8 min, rising at half the speed of their air, falling to 40 % of the peak in between; the timing fits a tracer released in a real cloud. The Texas storms are stronger: 12 m/s (8 to 20) instead of 9.1 (6.4 to 17.3), from the strongest cells of the Texas seeding experiment. The downdraft scenario has the measured distance, size and speed. The charts show the pulses, and the release map averages over them. Goldens, maps, dose field and operator answer regenerated |
| #64 | Nine real Texas evenings in CM1 at 200 m, with the same flares lit in tempestates (`tools/cm1/run_evening.sh`, `compare_evenings.py`): given the evening's updraft strength and width, tempestates misses the share delivered from within 1 km by 7 points on average, and delivers about twice too much from 1 to 4 km out on the inflow side. A steady downdraft or a short life makes it worse, so neither was added. No change to the engine or the page |
| #65 | The release map opens on real summer evenings, lined up by their inflow side, which is the top of the map; the ring of inflow directions moved to the Wind card; "This storm" keeps the one-direction wind. The opening map comes with the page, and a test keeps it current |
| #66 | The model stands for the range of Texas storms, not for one day (decided 2026-12-29). The release map averages over 32 storms of a whole season that differ in wind, motion, strength (8 to 20 m/s) and radius (0.6 to 1.0 km). The scenarios' wind is as strong past the storm as on the average evening instead of an average of winds that cancel each other, so Plume 3D agrees with the map: the typical flare delivers 32 % instead of 81 %. Goldens and maps of the Texas scenarios regenerated |
| #67 | Fall is part of the season (decided 2026-12-29): October and November soundings of the same seven stations, 4 of now 36 storms, and a "Fall" choice on the release map. The scenarios' wind is made from all 36 (`scripts/inflow_side.py --typical`) and is up to 0.4 m/s stronger at low levels. Goldens and maps of the Texas scenarios regenerated |
| #68 | The chart of the updraft by height shows the updraft only: no values at two heights and no dot for the middle of the plume, which seemed to say that nothing reached the seeding band (feedback, 2026-12-29) |
| #69 | The Texas storms pulse every 5 min instead of 8 (decided 2026-12-29), from simulated Houston storms and the nine simulated Texas evenings. At that spacing the tracer check needs a lull of 50 % of the peak instead of 40 %. The typical flare delivers 50 % instead of 37, and hardly depends on the moment it is lit. The Midland and operator cases keep the old pulses. Goldens and maps of the Texas scenarios regenerated |
| #70 | Plume 3D's main number is the flare's average over the season's 36 storms at the page's updraft strength, with the number of storms that stay under 10 %, instead of the share taken in, which was near 100 % (decided 2026-12-29). The view's own storm is marked as one example and its numbers stand below. The typical flare: 39 % on average, 48 % in the one storm |
| #71 | Smoke mixes sideways at 170 m²/s inside the cloud of the Texas storms instead of 50 (decided 2026-12-30), from the spread measured in 30 Montana cumuli (`weil1993dispersion`) and a tracer followed in an Illinois one (`stith1995buoyancy`). Outside the cloud it stays 50. The typical flare's average over the season's 36 storms goes from 39 to 34 %. Goldens and maps of the Texas scenarios regenerated; the Midland and operator cases keep the old mixing |
