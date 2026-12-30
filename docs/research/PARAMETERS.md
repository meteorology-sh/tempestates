# Parameters

Every default in `examples/` has a source or is marked as an unsourced input. The `wk82` examples are an idealised storm for exercising the engine. The `v1-texas` examples, the research view's scenarios, put updraft speeds and radii, wind speeds and storm motion measured in Texas into that same sounding (Texas updrafts, below). The Midland examples take the sounding from observation and the updraft from Texas flights (Midland's updraft, below); none of them represents a storm that occurred.

Sources are Oracle citekeys (see the `oracle` repository). Numbers marked "full text" were checked against the paper in Oracle; check any other number against the full text before quoting it.

## Transport and storm (V0, both examples)

| Parameter | Value | Source |
|---|---|---|
| `seed` | 20260101 | Arbitrary |
| `dt` | 2 s | Numerical choice. Halving it moves ingestion by 0.001 and mean height by 0.4 % (`docs/research/VALIDATION.md`) |
| `duration` | 1200 s (V0), 1800 s (V1) | V1 runs longer so the plume reaches the window; median time to it is about 23 min in `v1-wk82` |
| `particles` | 20000 | Sampling error of a fraction is about 0.003; interactive budget not yet measured |
| `source.burn_duration` | 330 s | Inside the 5–6 min burn of one Zeus MK2 flare (`miller2024uav`); `omanovic2024wbf` models one flare as 6 min (full text) |
| `source.mass_g` | 200 g | Mass of material in one Zeus MK2 flare, about 10 % of it ice-active (`miller2024uav`; `henneberger2023seeding`: "a single flare burns 200 g of material ... over 5–6 min"). The activated fractions do not use it. The ice-nucleus count does, as grams of pyrotechnic, the basis of the ICE yield |
| `source.agent` | `agi` | Activation is computed only for `agi`; `hygroscopic` gets delivery, window timing, and (with a flare type) particle number concentrations |
| `source.flare` | `zeus-mk2` (V1 examples) | Catalogue id; see Flare types. Absent in `v0-baseline` |
| `source.position` | (−4000, −1000, 1200) m in V0; (−4000, −1000, 700) m in V1 | Unsourced input. Both are about 300 m below cloud base |
| `source.platform_velocity` | hover | Unsourced input |
| `storm.motion` | (8, 3) m/s | Unsourced input |
| `storm.cloud_base` | 1500 m (V0 only) | Unsourced input. In V1 it is omitted: cloud base is the sounding's LCL |
| `storm.top` | 12000 m | Unsourced input |
| `storm.updraft_radius` | 3000 m | Input for an idealised storm, wider than nearly every Texas core measured: updrafts 2.0 ± 0.7 km across in West Texas clouds (`riggio1983hiplex` Table 3.16), 0.4 to 4.2 km near the Texas and Louisiana coast (`patil2026supersaturation`). The Midland examples use 1500 m |
| `storm.w_max` | 20 m/s | Input for an idealised storm, within what was measured near Houston: at least 75 of 271 cores above 10 m/s, highest 29 m/s (`kollias2025escape`). It is a strong updraft: the mean of the core medians is 5.5 m/s (`patil2026supersaturation`). The research view's scenarios and the Midland examples use 12 m/s, and 8 to 20 as the range. `tuftedal2024houston` reports early-stage echo-top ascent of about 5 m/s in Houston cells (full text); that is an ascent rate of the echo top, not a peak updraft, so it is not used here |
| `storm.ingest_w_threshold` | 1 m/s | Unsourced input. Defines "ingested", and in V1 "in cloud" above cloud base. Provisional |
| `wind` | three levels | Unsourced placeholder; to be replaced by a sounding (HRRR, V3) |
| `diffusion.k_h`, `k_v` | 50, 20 m²/s | `k_h`: unsourced input for the air outside the cloud, and for the whole storm where `k_h_cloud` is absent. `k_v`: unsourced input. `k_v_profile` (height-dependent K with drift correction) is available and unused by the examples. Against the CLOUDLAB hover experiment (`henneberger2023seeding`), `k_h` = 50 m²/s spreads the plume wider at 50 s than measured: σ_y 71 m against a mean spread of about 50 m, and 20–30 m single-transect widths (VALIDATION.md). Not tuned |
| `diffusion.k_h_cloud` | 170 m²/s (Texas scenarios) | The constant that best fits the mean spread of seeded ice in 30 Montana cumuli, 165 m after 2.4 min to 615 m after 12 min (`weil1993dispersion` Fig. 9; VALIDATION.md, Spread inside a cloud). Full in the middle of the cloud, from cloud base up, falling off to `k_h` as a Gaussian twice as wide as the updraft: Weil's clouds were 2 to 8 km across, their updrafts 1 to 2 km. The Midland and operator cases do without it while the operator page is on hold |

## Updraft by height

Every updraft in the model has one profile, `w = w_max · exp(-(r/R)²) · s(z)` (`sim_core::flow::UpdraftProfile`). Until #56 it was half a sine wave from the ground to the storm top, which had no source.

| Part | `s(z)` | Basis |
|---|---|---|
| Cloud base | 0.5 | Fit to `patil2026supersaturation` Fig. 7d |
| Cloud base to 4 km above it | Smoothstep from 0.5 to 1 | Same fit |
| To 2 km below the storm top | 1 | Yang et al.: the strongest updraft lies within 2 km of cloud top (`yang2016vertical` §4.5). Oklahoma profiler: mean core speed of 3.7 to 4.7 m/s at every height from 5.5 to 11.4 km (Wang et al. 2020, below) |
| The last 2 km | Smoothstep from 1 to 0 | The updraft ends at `storm.top`; the shape is an assumption |
| Updraft base (the ground unless `storm.base` is set) to cloud base | Parabola from 0 to 0.5, `0.5 q (1.5 − 0.5 q)` with q the height over cloud base | A cloud-resolving run, not a measurement (below). The inflow weakens evenly with height to a third at cloud base |

**The fit.** `patil2026supersaturation` sorted 219 updraft cores over coastal Texas and Louisiana into five groups by height above cloud base. The group means were read from the plot; the text gives the lowest (3.25 m/s) and the highest ("up to 6 m/s"), which fixes the reading. Fitting the cloud-base share, the slope there and the height of the full peak gives 0.495, zero and 3.8 km, rounded to 0.5, zero and 4 km. `physics::the_updraft_profile_fits_the_measured_one` checks it.

| Height above cloud base | Measured | Model, peak 6.1 m/s | Half sine, best peak |
|---|---|---|---|
| 0.65 km | 3.25 m/s | 3.3 | 2.7 |
| 1.48 km | 3.9 | 4.0 | 3.9 |
| 2.40 km | 5.1 | 5.0 | 5.0 |
| 3.24 km | 5.9 | 5.8 | 5.8 |
| 4.84 km | 6.0 | 6.1 | 6.4 |

**Other measurements.** None is used in the fit.

| Source | Where | Against the model |
|---|---|---|
| `tdwr1977hiplex`, `twdb1996texarc` | Cloud base, West Texas | With the peak of 12 m/s of the typical storm (Texas updrafts, below), cloud base has 6 m/s at the peak of a pulse, against a 1977 median flight maximum of 5.1 m/s |
| `zipser1980cvpartii` Fig. 1 | Thunderstorm Project (Florida, Ohio) | The median core rises from 4.4 m/s at 1.6 km to 5.9 at 3.2 km, then 6.3 to 7.4 up to 7.7 km. Same form, levelling off somewhat lower than the model |
| `zipser1980cvpartii` Fig. 1 | Tropical Atlantic | The median core has 1.6 m/s at 0.5 km and about 2.8 m/s at 3 km: 0.57 of the peak near the ground |
| `yang2016vertical` Fig. 10a | High Plains, isolated clouds | The maximum increases up to 8 km, then decreases; the median changes little from 2 to 8 km |
| `giangrande2016goaz` | Amazon | Increases up to 6 to 10 km, depending on cloud top |
| Wang et al. (2020), [doi:10.1029/2019JD031774](https://doi.org/10.1029/2019JD031774), Fig. 9b; accepted manuscript read, not in Oracle | Oklahoma, mature storm complexes | Mean core speed of 4.4 to 5.5 m/s from 2.2 to 2.9 km and 3.7 to 4.7 m/s from 5.5 to 11.4 km: no fall-off below 11.4 km. The weak increase differs from the Texas cores |

**Limits.**
- The fitted cores are from different storms, so the profile is an average and not one storm's.
- They are coastal, with low cloud bases. For West Texas, only the two single-level checks above exist.
- Where cloud base is less than 500 m above the updraft's base, the 0.5 share is reached 500 m above the base instead. A shallower layer would need an inflow stronger than its depth can feed. This matters only for an elevated storm or an almost saturated surface.
- A storm less than 6 km deep above cloud base gets the 4 km rise and the 2 km fall in proportion.

**Below cloud base** no flight in Oracle measured the profile, so its shape comes from a cloud-resolving run: the CM1 storm on Midland's sounding (`tools/cm1/profile.py`; VALIDATION.md). Over its 124 updraft cores between 25 and 50 min, the median speed half-way to cloud base is 0.65 of the cloud-base speed. The parabola `q (1 + c − c q)`, with q the height over cloud base, fits each core with a curvature c of −0.94, 0.63 and 1.78 (quartiles): cores differ far more than the choice of a middle value. The model uses 0.5. The same cores support the 0.5 share at cloud base: their cloud-base speed is 0.47 of the strongest updraft above them (quartiles 0.30 and 0.78).

**When the part below cloud base matters.** Between a straight line (c = 0) and a quarter sine (c close to 1), no Texas scenario changed its share reaching the seeding band by more than 0.5 percentage points or its median time by more than 0.1 min (tested in #56, with a 1.5 km radius and the `wk82` wind; not repeated since), and the Midland answer keeps its release point and 41 to 42 %: those flares are lit just below cloud base, in or near the updraft. A flare lit far from the updraft depends on it, because only the inflow can bring it in: in `v1-wk82`, 4.1 km from the axis, 97 % was taken in with the straight line, 78 % with the model's curve and 45 % with the quarter sine, and 67, 26 and 5 % reached the band (in #56; with part of the wind kept out, the model's curve gives 89 and 58 %). Do not read a result for a far release as more certain than that.

## The wind around the updraft

Seen from the storm, the wind at each height is the wind over the ground minus the storm's motion. Until #60 it blew straight through the updraft, as if the rising air were not there. Now the updraft keeps part of it out (`sim_core::flow::shield`):

`share kept out on the axis = w / (w + wind)`, with `w` the axis speed and `wind` the storm-relative wind at that height.

| Part | Value | Basis |
|---|---|---|
| Share in cloud | `w / (w + wind)`: half where the two are equal, two thirds where the updraft is twice as fast | Two CM1 storms on Midland's sounding (below). No measurement in Oracle gives a number |
| Below cloud base | Falls to none 500 m below it (smoothstep) | Same runs: from 0.5 to 2.5 km below cloud base the wind crosses the core unhindered (0.94 and 1.02 of it). The air there is still outside air on its way in |
| Size of the sheltered area | `exp(-(r/2R)²)`, R the updraft's radius | Choice. The wind is slowed further out in CM1 (4 to 6 R), but that includes the rest of the storm; with 4 R the model lifted flares from still more places than CM1 below cloud base, and starved flares lit far upwind |
| Where the wind goes | Around the column, faster along its flanks | A stream function at each height, so the flow stays non-divergent (tested) |

**How it was measured** (`tools/cm1/shielding.py`). Every updraft core is followed up from cloud base and tracked for 5 min either side. The wind that really crosses it is the velocity of its air, minus the core's own motion, minus the part that the core follows by leaning. An upright column cannot lean, so the lean counts as shielding.

| Updraft over wind | Narrow cell, trigger off (20 to 40 min) | Large storm (25 to 50 min) | Rule |
|---|---|---|---|
| Below 0.75 (medians 0.5 and 0.4) | 0.54 | 0.22 | 0.35 and 0.28 |
| 0.75 to 1.5 (1.0 and 1.1) | 0.68 | 0.53 | 0.49 and 0.51 |
| 1.5 to 3 (1.9 and 2.1) | 0.67 | 0.69 | 0.66 and 0.67 |

Heights from 250 m above cloud base. Above a ratio of 3 the wind is too weak to measure a share of it (0.85 ± 0.31 and 0.07 ± 0.34). The narrow cell (cores of 5 to 23 m/s and 1.2 to 1.6 km radius) is closer to the Texas scenarios than the large storm (up to 40 m/s, 2 to 3 km); the rule lies between them.

**What supports it.** Over Wyoming, rising air had less horizontal momentum than the air around it (`damiani2005horizontal`). Tracer lit under Great Plains cumulus arrived aloft within about 10 min (`huston1991seeded`). VALIDATION.md compares where flares are lifted from, with and without it.

**Limits.** Two storms, one sounding, one model at 500 m spacing. The share scatters widely from core to core.

**Why the updraft does not lean.** Wind shear above about 0.003 s⁻¹ tilts a growing cloud (`damiani2005horizontal`), which 13 % of the summer evenings and 64 % of the spring ones below exceed. The measured shares above already count the lean: what the simulated cores followed by leaning does not blow the plume out of them. A leaning axis on top would count it twice. What the upright column gets wrong is where the plume is aloft, off by the lean. No source in Oracle gives the angle for a Texas storm, and the same Wyoming clouds had thermals that leaned against the shear, so no angle was made up. In nine simulated Texas storms (VALIDATION.md, Texas evenings) the axis leaned with the shear by a median of 0.14 m per m of height: −0.15 to 0.14 below 0.002 s⁻¹, and 0.38 at 0.0066 s⁻¹, more than a kilometre between cloud base and 3 km above it.

## Downdraft, outflow pool, and sinks (`storm.downdraft`, examples `v1-wk82-downdraft`, `v1-texas-downdraft` and `sweep-v1-wk82-downdraft`)

Optional. A second Gaussian column with the opposite sign, `w = -w_max · exp(-(r/R)²) · sin(πz/top)`, centred at `offset` from the storm centre and moving with it. Mass continuity gives it convergence aloft and, below `top/2`, divergence near the ground: that divergence is the outflow pool. The field superposes on the updraft and stays non-divergent. It is steady (it does not follow `lifecycle`).

| Parameter | Value | Source |
|---|---|---|
| `offset` | (6000, 1000) m; (−832, −809) m in `v1-texas-downdraft` | 6.1 km downshear in the first is an unsourced input. 1.16 km in the second is the median distance from an updraft to the nearest downdraft near Houston (`mckeown2026drafts`, a preprint). **Which side is not measured.** Behind the storm keeps the map even about the track and gives nearly the same result as either flank (below) |
| `radius` | 2000 m; 800 m in `v1-texas-downdraft` | 2000 m is an unsourced input. 800 m is the updraft's own radius: near Houston, updrafts and downdrafts have the same median area, 1.04 km² (`mckeown2026drafts`, a preprint), and over the tropical Atlantic, updrafts and downdrafts near cloud base "are comparable in size and intensity" and downdraft cores are smaller than updraft cores at all altitudes (`lemon1980cvparti`) |
| `w_max` | 8 m/s; 12 m/s in `v1-texas-downdraft` | 8 m/s is an unsourced input. In the second it equals the updraft: near Houston the median downdraft is as fast as the median updraft (7.7 and 7.4 m/s, `mckeown2026drafts`); continental thunderstorm cores at 4.5 km had 0.92 of it (`zipser1980cvpartii` Table 1). It does not pulse |
| `top` | 5000 m; 6000 m in `v1-texas-downdraft` | 5000 m is an unsourced input. Near Houston most drafts are in the lowest 6 km (`mckeown2026drafts`) |

**What the kinematic outflow is not.** A real outflow is a density current bounded by a gust front; `weisman1982` reports a gust front 10 km east of the parent storm by 40 min in its 15 m/s shear case (full text). The prescribed divergence has no front and falls off as 1/r, so it pushes on the updraft's inflow from kilometres away. In the example that push (about 1.5 m/s westward at low levels at the updraft) is what cuts ingestion; it is a property of the construction.

**Sinks** (`Summary.sinks`, plan §1 and §4). At any time each emitted particle is in exactly one class, taken in this order: in the updraft; in the downdraft (downward speed at least `ingest_w_threshold`); outflow (has been in the downdraft, now in neither draft and below cloud base); anvil (ingested, now out of the updraft at or above half the updraft depth, where the prescribed updraft diverges); detrained mid-level; detrained below base; flank (never ingested, above cloud base); not ingested below base (still on its way, or passed underneath). `ever_in_downdraft` counts agent that passed through the downdraft at any time. Without a downdraft the downdraft classes are absent and the sinks refine the fate classes (tested). The anvil base is a property of the prescribed updraft, not an observed anvil.

**What the example says.** `v1-wk82-downdraft` is `v1-wk82` with the downdraft and 10 000 particles, from the same release west of the storm. No agent enters the downdraft, yet ingestion falls from 88.9 % to 77.7 %, the window share from 57.5 % to 35.3 %, and activation from 52.3 % to 31.8 % (O24) and 3.09 % to 1.77 % (M25); flank loss rises from 10.6 % to 20.2 %. In the sweep, agent passes through the downdraft only from releases on the east side (x of 4 km or more; all of it from x = +8 km, y = 0 to +2 km, 800 to 1000 m), and almost all of it is then ingested by the updraft: at most 0.02 % is left in the outflow class. The grid-mean ingestion falls from 0.68 (steady map) to 0.61. Every input is a placeholder: these numbers exercise the engine.

**The side of a nearby downdraft.** `v1-texas-downdraft` with the downdraft on each side of the storm (mean over eight phases of the pulse; no downdraft: 37 and 26 %):

| Downdraft | Default flare, 834 m ahead | Lit under the core |
|---|---|---|
| Behind (the example) | 34 % | 11 % |
| Left / right | 40 / 39 % | 13 / 13 % |
| Ahead | 15 % | 9 % |

Its outflow spreads over the ground. Ahead of the storm it pushes the inflow back, and the flare delivers less than half as much; under the core it always costs delivery. Behind or beside the storm it does no harm to a flare on the inflow side.

**Why only one scenario has it.** In nine simulated Texas storms nearly every updraft had a downdraft of about 4 m/s some 1 km away higher up, on no fixed side. Giving the engine's storm a steady one made its deliveries worse, not better: 5 to 8 % from within 1 km against 21 % in CM1 and 21 % without it (VALIDATION.md, Texas evenings). So the scenario shows a strong case, not the usual one.

## Updraft base (`storm.base`)

Optional. Without it the updraft and its inflow start at the ground. With it they start at `base` m above ground (Updraft by height, above), with no updraft or inflow below, and with a sounding the parcel behind the updraft's temperatures (and cloud base, its LCL) is lifted from `base`. This is an elevated storm: one that feeds from above a cool layer at the ground. A flare lit below the base stays in that layer.

**In the operator answer.** When the case's sounding has no CAPE from the ground (below 1 J/kg) and a parcel lifted from up to 3 km (every 100 m) has at least 100 J/kg, the search sets `base` to that parcel's height, unless the case sets it. The answer names the height. The 1 J/kg follows the zero-CAPE note; the 100 J/kg and 3 km are prototype choices with no source. Releases are searched no lower than the base.

**Example.** HRRR at the 13 December 2026 storm near Austin (21 UTC analysis): no CAPE from the ground, 625 J/kg from 1300 m, so the base is 1300 m (4,270 ft). (Computed before the parcel correction of 2026-12-28 and not rerun; CAPE now comes out lower.)

## New cell (`storm.new_cell`, example `v1-texas-new-cell`)

Optional. A second updraft with the main updraft's shape, base and top, about a centre offset from the storm centre (it moves with the storm), with its own radius, peak speed and life cycle. Its flow adds to the main updraft's, so the field stays non-divergent. A particle counts as ingested in either cell, and inside either core its temperature follows the parcel (the nearer core sets the weight).

**Example.** The dying cell of `v1-texas-dying` (26 min old at release) and a new cell born at release, 5 km upshear: opposite to the scenarios' 0–6 km shear, which points north-east along the track, so the offset is (−3.6, −3.5) km. Its radius, peak speed and life cycle equal the main cell's. Seeding the new growth on the upshear side is the practice in `gilbert2016alberta` ("the new growth zone … located on the upshear side of linear multicell storms") and `wctma2002ops` ("Developing turrets on the upshear sides of cloud systems should be the primary targets"). The 5 km spacing has no source.

## Texas updrafts (examples `v1-texas*`)

The research view's scenarios. Updraft speed and radius, the wind, and the storm's motion come from measurements of Texas storms. The sounding (Weisman–Klemp 1982) and the storm top are still those of `v1-wk82`: placeholders, to be replaced later.

| Scenario | `w_max` | Radius | At cloud base (999 m) | Basis |
|---|---|---|---|---|
| Typical (`v1-texas`) | 12 m/s | 0.8 km | 6 m/s | The strongest cell of a middling storm (Strength, below) |
| Modest (`-modest`) | 8 m/s | 0.8 km | 4 m/s | An average cell of a storm, not its strongest: the median pass had 6.2 m/s, 8.3 on the axis |
| Strong (`-strong`) | 20 m/s | 0.8 km | 10 m/s | Near the top of the ordinary storms: the fastest of 86 passes had 17.8 m/s, about 24 on the axis. Near Houston one updraft in 271 reached 29 m/s (`kollias2025escape`). Supercells are faster and are not a target here |
| Narrow (`-narrow`) | 12 m/s | 0.6 km | 6 m/s | The median Houston updraft: 1.04 km², a circle of 0.58 km radius (`mckeown2026drafts`, a preprint) |
| Growing, dying, new cell, downdraft, elevated | 12 m/s | 0.8 km | 6 m/s (elevated: 1.9 m/s at 1611 m, 111 m above its base) | As typical, with the life cycle, new cell, downdraft or base of their own sections |

All of them come in pulses (Pulses, below). The speeds are those at the peak of a pulse.

**Strength.** Until #63 the three speeds were 6.4, 9.1 and 17.3 m/s: the axis speed that fits 12 penetrations of Texas clouds (`riggio1983hiplex` Table 3.16), and the quartiles of the 1977 seeding flights around it. That describes an updraft that an aircraft happens to meet. A seeding pilot looks for the strongest cell of a storm, and that one is faster.

| Measurement | Value | Source |
|---|---|---|
| Strongest updraft on the first pass, 86 cells of the Texas seeding experiment, August and September 1989 and 1990, about −8 to −12 °C | Quartiles 4.4, 6.2 and 8.2 m/s; 15 % above 10; highest 17.8 | `rosenfeld1993westtexas` Table A1 (computed from the table) |
| The strongest cell of each of the 11 storms in it | 5.5 to 17.8 m/s; quartiles 8.5, 10.3 and 11.6 | Same |
| Three growing clouds, August 1995 | 11.5, 13 and 15 m/s | `rosenfeld1997texasmodel` |
| 15 passes of the 1987 season | Median 8.9, highest 16.7 m/s | `woodley1988swcp` |
| 271 cores near Houston | At least 75 above 10 m/s; highest 29 | `kollias2025escape` |
| 13,044 updrafts near Houston, their maximum by radar | Quartiles 5.6, 7.4 and 12.3 m/s | `mckeown2026drafts`, a preprint |

- **From a pass to the axis.** An aircraft rarely crosses the centre. At a random distance within the radius of a bell curve it meets 0.75 of the axis speed on average. So 10.3 m/s is about 14 on the axis, 6.2 about 8 and 17.8 about 24.
- **The choice.** 12 m/s lies between the strongest cell of a median storm as measured (10.3) and on the axis (13.7). 8 and 20 m/s are the range around it. The flights avoided large thunderstorms, so the range is that of the storms that get seeded and not of the most violent ones.
- **Cloud base agrees.** Half of the peak is 4, 6 and 10 m/s. The strongest updrafts of the 1977 flights there had quartiles of 3.6, 5.1 and 9.7 m/s (`tdwr1977hiplex`), and those of 1996 momentary maxima of 5.1 (`twdb1996texarc`).
- **Season.** Texas programs seed from spring to fall (about April to October or November). The flights above are from April to September. The energy for updrafts is the same in spring: the evenings of The range of storms, below, have a median CAPE of 2190 J/kg in April and May and 2115 from June to September. In October and November it is 1750, which would make updrafts about 8 % slower if they follow the square root of CAPE. No flight in the library measured updrafts in those months. So one range serves the season.

- **Radius.** 0.8 km fits the 12 penetrations if the aircraft crossed the centre (1.0 km if it crossed at random; Midland's updraft, below), and lies between the Houston radar median and the coastal flights (cores about 1 km wide on average, 4.2 km at most, `patil2026supersaturation`). Until #59 it was 1.5 km, the middle of a range that included the only radius measured at cloud base, 1.5 to 2 km on the Great Plains (`huston1991seeded`). Midland's operator cases still use 1.5 km.
- **Wind and storm motion: one storm that stands for all of them.** The model is a proxy for the storms a Texas season brings, not a replay of one day. So the wind of the scenarios is made from 36 evenings of the season (The range of storms, below; `scripts/inflow_side.py --typical`), seen from each moving storm with its inflow side turned the same way. At each height it blows as hard as on the average evening, toward the updraft up to 1.5 km above cloud base and away from it higher up, as the average direction does. It does not turn with height. The storm moves at the mean speed of the 36 (6.6 m/s) toward the north-east.

| Height above cloud base (1 km) | −0.5 km | 0 | 0.5 | 1 | 1.5 | 2 | 3 | 4 | 5 | 6 | 7 |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Speed past the moving storm, m/s | 7.3 | 6.4 | 5.2 | 3.4 | 3.0 | 2.7 | 4.5 | 6.7 | 8.3 | 9.7 | 11.4 |

- **Why not an average wind.** Averaging the winds of many days cancels most of what the storm feels, because they blow from different sides. Until #66 the scenarios used the average near 33 storms of the Texas HIPLEX summers (`scoggins1983hiplex`), 0.9 m/s past the storm at cloud base instead of 6. The typical flare then delivered 81 %, and on real evenings about a third of it. The plain average of the 24 summer winds has the same fault: 96 % from 1 km out, against 40 % one by one.
- **How well one wind stands for 36.** For the typical storm, 1 km out on the inflow side it delivers 50 % against 39 % for the 36 winds one by one, under the core 22 and 27 %; over the map 6 points rms. So one storm is about ten points too hopeful for the typical storm at its best places, and since #70 the main number of Plume 3D is the average over the 36 winds. No single wind can stand for that average: storm by storm the default flare delivers under 10 % in 12 of the 36 and at least 70 % in 8. A wind as strong as the root mean square of the 36, instead of their mean, brings the typical storm to 44 % (39 one by one) but the modest one to 1 % (11) and the strong one to 67 % (77). The placeholder sounding is not the cause either: on the nine simulated evenings of VALIDATION.md the app's typical storm delivers 17.5 % from within 1 km with each evening's own sounding and 18.2 % with the scenarios'. What decides is how fast the low-level air passes the storm: evenings with 1.7 to 3.3 m/s at cloud base deliver 21 to 84 %, those with 5.8 to 14.5 m/s 0 to 13 %. (With a pulse every 8 min, until #69, the two were 36 and 37 %.) With a stationary drone it is 25 and 22 % at 1 km and 7 points rms, because real storms pass a waiting drone from any side. The proxy turns from inflow to outflow at once, between 1.5 and 2 km above cloud base, where on a real evening the wind turns gradually. So its shear is a little high: 14.7 m/s between cloud base and 5 km above it, against 12.6 on average over the 36 evenings (quartiles 9.7 and 16.0).
- **Release.** Just below cloud base (990 m), ahead of the storm at the edge of the updraft, as in Texas practice (`laroche2017texas`: along the leading edge, where the pilot meets at least 300 ft/min, 1.5 m/s): 834 m ahead of the axis (600 m east, 580 m north), flown with the storm. The updraft there has 2.0 m/s at the peak of a pulse and 1.5 over a whole one; in the modest storm 1.3 and 1.0, in the narrow one 0.9 and 0.7. In the scenarios the leading side is also the side the air comes from. On a real day it need not be.

**No preferred side.** Until #61 the scenarios used the averaged directions too. That wind turns with height, so the air at cloud base arrived 53° to the right of the track, and the release map favoured the right. That was one averaged wind, not a property of storms:

- **The model has no side of its own.** At cloud base, for the typical storm, 32 % of the map's delivery lies left of the track and 37 % right (the default flare and the squares do not line up exactly with the track). With the averaged directions it was 2 and 86 %, and with their turning reversed 86 and 2 % (squares on the track line are not counted).
- **The side changes from day to day, and with the season** (The range of storms, below): from the right on 43 % of summer evenings and the left on 34 %, but 61 and 15 % in April and May, and 66 and 15 % in October and November. Until #62 this section rested on the summer of 2026 alone (41 and 39 %) and said that storms have no preferred side. That holds roughly for summer and not for spring or fall.

What generalizes is to light the flare on the side the low-level air comes from, seen from the moving storm. The page marks it on the top view and the release map ("inflow"), from each run's own wind and motion. In the scenarios it is ahead of the storm. That is a property of this simplified wind: the inflow comes from within 20° of straight ahead on 17 % of the season's evenings.

**What the examples say.** Share of the ice flare that reaches the seeding band by 30 min, over eight runs that start at different moments of a pulse (mean, lowest and highest). The page shows one of them, with the phase of the example file. For the typical storm that is 45 %, as the mean. Until #71, with the weaker mixing of the clear air inside the cloud too, the first four storms had 50, 10, 83 and 37 %. Until #69, with a pulse every 8 min that fell to 40 %, the first four storms had 37, 11, 85 and 29 %.

| Scenario | Following the storm | From a stationary drone | Lit under the core, following |
|---|---|---|---|
| Typical | 45 % (44 to 46) | 17 % (8 to 23) | 20 % |
| Modest | 7 % (6 to 7) | 2 % (1 to 3) | 1 % |
| Strong | 82 % (81 to 83) | 45 % (37 to 54) | 75 % |
| Narrow | 25 % (23 to 26) | 8 % (2 to 13) | 7 % |
| Growing | 5 % (2 to 8) | 0 % | 0 % |
| Dying | 0 % (0 to 1) | 0 % (0 to 2) | 0 % (0 to 2) |
| New cell, flare left under the dying one | 1 % (0 to 2) | 12 % (5 to 21) | 8 % |
| With a downdraft behind it | 34 % (32 to 35) | 9 % (3 to 14) | 8 % |
| Elevated, flare below the updraft's base | 0 % | 0 % | 0 % |

**What decides these shares.** The air at cloud base passes the moving storm at 6 m/s, about as fast as the updraft rises there. At the peak of a pulse the updraft keeps about half of it out, in a lull less. Part of the plume is lifted; the rest is carried through and past. A stronger updraft does both better, so strength matters most. A flare on the inflow side mostly does better than one under the core, because the plume crosses the whole updraft. A cell that is only born when the flare is lit is too weak at first: the plume has blown past before it can lift much. For the new cell the best place is 2.5 to 4 km out on its inflow side (23 to 29 %, eight moments of the pulse); under it nothing arrives. Until #66 the scenarios' wind was too calm, and the shares were 81, 38, 98 and 59 % for the first four storms.

**Why part of the plume falls behind the storm.** Smoke moves with the air, not with the drone or the storm. In the typical wind the air at cloud base hardly moves over the ground (0.2 m/s) while the storm travels at 6.6 m/s, so smoke that is not lifted out of it stays behind. In the typical storm's example run that is 24 % of the default flare, and 24 to 28 % over eight moments of the pulse. It passes through the foot of the updraft in a lull, or is mixed out of its side. The rest is lifted to where the wind is faster than the storm, and ends up ahead of it. Real clouds do this too: 45 min after a release below cloud base, part of the tracer was still there (`stith1995buoyancy`). With the weaker mixing (until #71) the share was 12 to 17 %.

**The moment hardly matters.** The ice flare burns for 5.5 min, a little longer than one pulse, so it meets a peak and a lull whenever it is lit: the typical storm's share moves by 2 points. With a pulse every 8 min it moved by up to 7. From a stationary drone the moment still matters (8 to 23 %), because the storm passes it once. Sweeps, maps and operator answers spread their storm variations over the pulse.

## Pulses (`storm.pulses`)

Without it an updraft blows evenly. With it, the updraft comes as one pulse after another: they leave cloud base together with a pulse of inflow and rise through the cloud (`sim_core::flow::PulseTrain`). The strength at a height is `lull + (1 − lull) · sin²`, between `lull` and 1, times the profile and the life cycle.

| Parameter | Value | Basis |
|---|---|---|
| Rise speed | Half the peak updraft at that height (at least a quarter of `w_max`) | A thermal rises at about half its highest updraft speed (`damiani2005horizontal`). `rosenfeld1993westtexas` and `rosenfeld1997texasmodel` take the same for the tops of Texas clouds |
| `period_s` | 300 s (Texas scenarios) | In a simulated Houston storm a new group of thermals passes about every 5 min, 3.5 to 7 (counted from a figure of `hernandezdeckers2026thermals`). The nine simulated Texas evenings pulse every 5 min, 4 to 7 (VALIDATION.md). Both are simulations: radar near Houston shows short-lived, unsteady updrafts (`bruning2024lightning`) but scans only every 5 min or so, too slowly for a spacing; it saw peaks 13 and 28 min apart (`fridlind2019tracking`). Elsewhere: 7 min on average over three cells in England (`till2021pulses`), close to ten minutes in growing cumulus (Anderson 1960, an MIT thesis; abstract only) |
| `lull` | 0.5 (Texas scenarios) | Fitted to a tracer, below: with a pulse every 5 min, 0.4 brings the tracer 2 km up after 12.1 min and 0.5 after 11.3. No source measures it. The simulated Texas evenings have 0.75 |
| The same in the Midland and operator cases | 480 s, 0.4 | The values of #63, from the two older sources above and the same tracer. Kept while the operator page is on hold |
| `phase` | 0.25 in the examples: half-way up the first pulse at release | Choice. The members of a sweep are spread evenly over the period |
| Shape (sin²), all updrafts of a storm alike | | Choice |

**The check** (`pulses::the_first_tracer_arrives_when_it_did_in_a_real_cloud`). Sulfur hexafluoride lit at the base of a North Dakota congestus with updrafts up to 7 m/s passed 1 km above cloud base after 4 to 8 min and 2 km after 8 to 11 min (`huston1991seeded` §4a).

| Model, peak 7 m/s | 1 km up | 2 km up |
|---|---|---|
| Even updraft | 4.1 min | 6.7 min |
| A pulse every 5 min, `lull` 0.5 (median over the phases) | 6.2 min | 11.3 min |
| A pulse every 8 min, `lull` 0.4 | 6.3 min | 11.4 min |
| Every 5 min, with a full stop in between (`lull` 0) | 8.3 min | 13.5 min |

- **What it costs.** On real evenings (next section) the typical storm's flare, lit under the core, delivers 30 % with pulses and 60 % with an even updraft of the same peak.
- **The cloud stays between pulses.** Whether a point is in cloud, and the band where the agent counts, follow the peak of a pulse and not the moment.
- **The shielding follows the moment.** In a lull the updraft keeps less of the wind out, as the rule in The wind around the updraft says for a weaker updraft. That rule was measured in cores above 3 m/s.
- **Not modelled:** the ring-shaped circulation in each pulse, and air that a pulse leaves behind to sink. Both would slow the agent further. `lull` stands in for them, because it is fitted to when the tracer arrives.

## The range of storms (the release map's "Season", "Spring", "Summer" and "Fall")

The release map does not show one storm. It averages over 36 that stand for the range Texas has in a seeding season, April to November: 24 evenings from June to September, 8 from April and May and 4 from October and November, in proportion to the soundings. "Spring", "Summer" and "Fall" show 24 each. Each storm has

- **its own wind and motion**, from `viewer/src/texas-evenings.json` (`scripts/inflow_side.py --evenings`), below;
- **its own strength and radius**, drawn evenly from 8 to 20 m/s and 0.6 to 1.0 km, the ranges of Texas updrafts, above. A scenario chosen for its strength or width keeps that (modest, strong, narrow);
- **its own moment of the pulse.**

Life cycles and downdrafts are not in it, unless the scenario has them.

- **Soundings.** The 00 UTC radiosondes of seven stations in and near Texas, 1996 to 2026 ([IGRA v2](https://www.ncei.noaa.gov/products/weather-balloon/integrated-global-radiosonde-archive)): Fort Worth, Brownsville, Corpus Christi, Del Rio, Midland, Amarillo and Santa Teresa. Kept where the engine's CAPE is at least 1000 J/kg. These are environments that support storms, not observed storms.
- **Storm motion.** The 700 mb wind, as Texas cells moved in summer (`riggio1983hiplex`). With the 0–6 km mean wind instead, the shares below move by at most 7 points (June to August, and April and May). Evenings with a motion or an inflow below 1 m/s have no defined side and are left out (about 10 % in summer).

| Side of the track the cloud-base air comes from | Spring (April and May, 3,509) | Summer (June to September, 9,873) | Fall (October and November, 1,473) |
|---|---|---|---|
| Right (20 to 160°) | 61 % | 43 % | 66 % |
| Left (20 to 160°) | 15 % | 34 % | 15 % |
| Ahead (within 20°) | 21 % | 16 % | 15 % |
| Behind (within 20°) | 4 % | 7 % | 4 % |
| Shear from cloud base to 4.5 km above it over 0.003 s⁻¹ | 64 % | 13 % | 41 % |

With no preferred side the four rows would be 39, 39, 11 and 11 %.

Fall is a small and mostly coastal part: 1,110 of 1,522 soundings with enough CAPE are from October, and two thirds are from Brownsville and Corpus Christi. The cloud-base air passes the storm faster then, 9 m/s on average against 6 over the season.

**The map.** 24 evenings for each part of the season, evenly spaced along the sorted inflow angle, each turned so that its inflow comes from the top of the map, with cloud base at the page's updraft floor. (Until #65 the evenings were lined up by the way their storms move, which smeared the inflow side over the map.) The storm's temperatures stay the scenario's. The map is the mean over the storms. Against the mean of 108 summer evenings, 24 picked this way differ by 2 points rms and by about 9 in the worst square.

**What changes the answer most.** `scripts/realism.py`: the typical storm's flare lit just below cloud base under the core, flown with the storm, over the 24 summer evenings, one change at a time. Mean share that reaches the seeding band by 30 min, and the 2nd lowest and 2nd highest evening:

| Change | Mean | Range | Basis of the change |
|---|---|---|---|
| None | 30 % | 0 to 78 % | In the scenario's own wind: 20 % |
| Even updraft, no pulses | 60 % | 2 to 99 % | How the model blew until #63, at today's peak speed |
| Peak 8 / 20 m/s | 8 / 62 % | 0 to 34 / 19 to 98 % | Modest and strong scenarios (Texas updrafts, above) |
| Pulses fall to 0.25 / 0.75 of the peak | 21 / 46 % | 0 to 60 / 0 to 96 % | Around the fitted 0.5 (Pulses, above); 0.75 in the simulated Texas evenings |
| A pulse every 8 / 15 min | 32 / 39 % | 0 to 86 / 0 to 95 % | Range of the pulse starts in `till2021pulses` |
| Radius 0.6 / 1.0 km | 19 / 39 % | 0 to 60 / 1 to 89 % | Texas updrafts, above |
| Cell of 53 min, lit at 13 min / of 35 min, lit at birth | 28 / 16 % | 0 to 78 / 0 to 75 % | 35 min: cold clusters (`riggio1983hiplex`). 53 min: median echo life of deep cells near Houston on days with wind from the sea (`mise2026tracer`) |
| Downdraft 1.16 km away, as large and fast as the updraft | 20 % | 0 to 57 % | Median distance (`mckeown2026drafts`); no side is measured |
| Mixing in the cloud 50 / 500 m²/s | 34 / 21 % | 0 to 93 / 0 to 54 % | As in the clear air, the value until #71 / the long-time limit in `weil1993dispersion` (velocity variance × time scale) |
| Lit 1 km out: inflow side / ahead / away from the inflow | 35 / 14 / 3 % | 1 to 83 / 0 to 50 / 0 to 20 % | |
| Stationary drone: under the core / 1 km ahead | 16 / 21 % | 0 to 45 / 0 to 67 % | |

- **The opening map** (whole season, ice flare, drone following) is best 1 km out on the inflow side: 46 % on average, at least half in 17 of the 36 storms, and under 5 % in 6. Under the core it is 35 %, and 1 km out on the far side 5 %. With the typical strength and width in all 36 it is 33, 24 and 2 %. Until #71, with weaker mixing in the cloud, the first three were 52, 38 and 5 %.
- **The luck of the draw.** Strength and width are drawn at random, so another 36 storms give another number. Ten draws with the same winds gave 39 to 50 % at that square, 43 % on average with a standard deviation of 4.
- **By part of the season,** 24 storms each, at 1 km on the inflow side: spring 30 %, summer 42 %, fall 36 %. At least half arrives in 7, 8 and 8 of them.
- **Knowing the inflow side matters as much as anything about the storm.** One kilometre out on that side is as good as under the core; one kilometre straight ahead costs more than half of the delivery.
- **A cloud model agrees on the side.** In nine simulated Texas storms, flares lit 1 to 4 km out on the inflow side delivered 10 to 16 %, on the far side 0 to 11 % (VALIDATION.md, Texas evenings). The engine gives about twice too much there.
- **A stationary drone does worse on real evenings** (16 to 21 % against 30 to 35 %). The scenarios agree (17 against 45 %).
- **The strength of the updraft and its pulses matter most.** Pulses halve the delivery of the same peak speed. Before #63 the updraft was even and weaker (9.1 m/s), and the share was 48 %. How far the updraft falls between two pulses is the least known number here, and matters far more than how often they come.
- **Spring is harder.** In April and May the typical storm delivers 10 % under the core (31 % with an even updraft) and the strong one 40 %. The wind changes faster with height then: on 64 % of those evenings the shear exceeds the 0.003 s⁻¹ at which clouds lean. The loss already counts the lean (The wind around the updraft, above), but only as measured in two simulated summer storms.

**Considered and left out.** Entraining CAPE ([Peters et al. 2023](https://arxiv.org/abs/2301.04712)) derives updraft width and speed from the storm-relative inflow. It is meant for storms in moderate to strong shear, and the authors call it less accurate for narrow updrafts that mix strongly with the air around them. Texas updrafts are 1 to 2 km wide, and on most summer evenings the shear is small. Dilution by outside air (9 to 18 %, `lebel2023wake`) lowers the concentration in the core more than the share that arrives.

## Storm life cycle (`storm.lifecycle`, examples `v1-wk82-lifecycle` and `sweep-v1-wk82-lifecycle`)

Optional. Without it the updraft is steady. With it, the whole updraft field (`w` and the inflow that feeds it) is multiplied by a factor of cloud age, so the flow stays non-divergent at every instant. The factor is a trapezoid: 0 at birth, rising linearly to 1 at `growth_end × lifetime`, 1 until `decay_start × lifetime`, then falling linearly to 0 at the end of life.

| Parameter | Value | Source |
|---|---|---|
| shape (trapezoid, linear ramps) | — | Assumption. No source in Oracle gives the time course of peak updraft speed over a convective cell's life |
| `lifetime_s` | 2562 s (42.7 min) | Mean lifetime of the 179 unseeded small control clouds in the 2016 TITAN evaluation (`laroche2017texas` Table 2, from Ruiz-Columbie 2016; the 179 seeded small clouds lived 65.4 min). This is a radar-echo lifetime, not an updraft lifetime. In the Texas HIPLEX area the median echo lived 10 min for a cell and 35 min for a cold cluster (`riggio1983hiplex` Table 3.5) |
| `growth_end` | 0.4 | `tuftedal2024houston` (Houston, 4 years of tracked cells): deep cells' echo tops ascend at about 5 m/s "in the early stage (normalized lifetime < 0.4)"; vigorous deep cells reach their maximum echo-top height within the first 15–35 % of their lives and modest deep cells within 35–55 %. Echo-top behaviour, not updraft speed |
| `decay_start` | 0.8 | Same source: echo-top ascent is negative "for the later stage (normalized lifetime > 0.8)" for deep cells. The paper reads those late descents as orphan anvils falling out as virga, so the core updraft may decay earlier than this |
| `age_at_start_s` | 640 s in `v1-wk82-lifecycle` (a quarter of the life); 0, 640.5, 1281 s on the sweep's age axis (0, ¼, ½) | Unsourced inputs. For scale only: Texas large clouds were "generally 23 minutes old when seeding operations took place" and type B clouds 118 min (`laroche2017texas`), in clouds of other lifetimes |

**Timing metric.** `lifecycle.frac_ingested_first_half_life` is the fraction of emitted agent first ingested while the cloud is at most half its lifetime old. It follows the Texas operational criterion: `laroche2017texas` rates 2016 timing by it, with 95 % for seeded small clouds ("excellent"), 100 % for large clouds, and 87 % for type B clouds, from TITAN. Those are radar-tracked operational numbers in other clouds, so they are a scale, not a check.

**What the example says.** `v1-wk82-lifecycle` is `v1-wk82` with the life cycle, released at a quarter of the cloud's life, with 10 000 particles. By the end (cloud age 40.7 min, updraft at 24 % of peak), 86.3 % is ingested (88.9 % in the steady storm), 44.9 % reaches the window (57.5 %), and activation is 39.6 % on O24 and 1.96 % on M25 (52.3 % and 3.09 %). Of the emitted agent 59.3 %, 69 % of what is ingested, enters in the first half-life: the median cloud age at ingestion is 18.0 min, before the 21.4 min half-life. In the sweep, the grid-mean first-half-life fraction is 0.47 for releases at birth, 0.39 at a quarter of the life, and 0 at half the life (by construction). Every input is a placeholder: these numbers exercise the engine.

## Thermodynamics and activation (V1, `v1-wk82`)

| Parameter | Value | Source |
|---|---|---|
| `thermo.sounding` | Weisman–Klemp analytic sounding, 500 m levels, 0–15 km, q_v0 = 14 g/kg | Generated by `scripts/wk82_sounding.py`. Constants checked against the scanned article, `weisman1982` in Oracle (eqs. 1–2, p. 506): θ0 = 300 K, θtr = 343 K, ztr = 12 km, Ttr = 213 K, RH = 1 − ¾(z/ztr)^5/4 below ztr and 0.25 above, mixing ratio capped at q_v0 near the surface. q_v0 = 14 g/kg is within the paper's 11–16 g/kg range |
| `thermo.surface_pressure_hpa` | 1000 | Convention of the idealized sounding |
| `thermo.window_c` (the seeding band) | [−18, −5] °C | `satrio2026uas` (full text), UAS glaciogenic seeding: "Release temperatures near or colder than −5 °C, but not colder than about −18 °C". That paper states it as a release-temperature criterion in its attribution protocol; using it as the band the agent must reach is this project's choice. Until #48 the band was [−15, −5] °C, from the Texas cell-top criterion (`bates2002titan`, `ruizcolumbie2012dual`) |
| Latent heat, saturation vapour pressure, LCL temperature | Bolton (1980) eq. 2, 10 and 15 | `bolton1980epth` (full text): eq. 2, L = (2.501 − 0.00237T) × 10⁶ J/kg, T in °C; eq. 10, e_s = 6.112 exp(17.67T/(T + 243.5)), T in °C, e_s in mb; eq. 15, T_L = 1/(1/(T_D − 56) + ln(T_K/T_D)/800) + 56, all temperatures absolute. The engine's constants match |
| Pseudo-adiabat | liquid only, no ice latent heat, no entrainment; stepped in the environment's pressure | Standard textbook form; keeps the equivalent potential temperature of `bolton1980epth` eq. 43 within 0.3 K (tested). An undilute parcel overstates core temperature, so the core window sits too high |
| Temperature blend in the updraft | `T = T_env + g(r) · (T_parcel − T_env)`, `g = exp(−r²/R²)` | V1 modelling assumption (unsourced): the updraft's own shape decides how parcel-like a particle's air is |
| O24 activation | `FF = −b / (1 + exp(−k (T − T0))) + b`, b = 0.97, k = 0.88, T0 = 263.95 K | `omanovic2024wbf` eq. 1 (full text), a fit to the Marcolli et al. (2016) 400 nm laboratory immersion-freezing data |
| M25 activation | `INF = −0.0015 T − 0.0047` (T in °C), clamped to [0, 1] | `miller2025agi` Fig. 4a regression of the median in-cloud INF of 16 CLOUDLAB experiments on temperature (full text); r = −0.40, p = 0.125, so the slope is weakly constrained |
| Measured range | −8.3 to −5.1 °C | `miller2025agi` (full text). Activation at colder temperatures is reported as extrapolated |

### Example sweep (`sweep-v1-wk82`)

| Parameter | Value | Source |
|---|---|---|
| Grid | x and y −8 to 8 km in 2 km steps; z 200 to 1000 m in 200 m steps (up to the ~1 km LCL) | Unsourced input |
| `members` | 6 | Unsourced input |
| `base.particles` | 1000 | Numerical choice; a fraction's sampling error is about 0.015 per run |
| `perturb.w_max`, `perturb.updraft_radius`, `perturb.wind` | ×[0.75, 1.25], ×[0.8, 1.2], ×[0.8, 1.2] | Unsourced placeholder ranges, to exercise the ensemble. The spread they produce is not an uncertainty estimate until the ranges are sourced |
| `severe_screen` | unset | Thresholds await a source (see Known gaps) |
| Release ranking threshold `NEAR_BEST` | 0.9 | Numerical choice: "near the best" means at least 90 % of the best point's delivery in the same storm realisation. `member_values` lets a reader use another threshold |

### Example dose field (`dose-v1-wk82`, WP 11)

| Parameter | Value | Source |
|---|---|---|
| Storm and sounding | `v1-wk82` | As above |
| `releases` | Three Zeus MK2 flares (200 g, 330 s burn) at t = 0, 360 and 720 s, each 4 km west and 1 km south of the storm centre at 700 m | Flare mass and burn from the catalogue (`miller2024uav`, `henneberger2023seeding`); the sequence and position are placeholders |
| `grid` | 1 km cells, ±20 km | Unsourced input |
| `layer_m` | 500 m (default) | Numerical choice, the run summary's `concentration_cell_m`. With 1 km cells, the peak concentration is a mean over 0.5 km³ |
| `output_every_s` | 120 | Unsourced input |
| `members`, `base.particles` | 6, 4000 per release | Downscaled for the laptop |
| `perturb.w_max`, `updraft_radius`, `wind` | as `sweep-v1-wk82` | Unsourced placeholder ranges |
| `perturb.wind_offset_m_s` | 2.72 (a disc; rms 1.92 m/s) | The rms vector wind difference between HRRR's analysis and the Midland radiosonde on 2025-08-04 00 UTC, 1.92 m/s (`v1-maf-20250804-hrrr`, VALIDATION.md). One case at one station: a starting size for B1's wind error, not an error model |
| `perturb.release_offset_m` | not set | No source yet gives the position error of a burn record; the ledger (attribution epic WP 2) should |

**What the example says.** It takes 1.4 s on 8 threads and gives a 174 kB file. By 30 min the six members put 6.3×10¹⁴ to 8.3×10¹⁵ ice nuclei on the grid (median 4.0×10¹⁵), and the first nuclei appear 12 to 16 min after the first flare is lit. The densest grid cell and layer reaches 92 to 694 nuclei per litre over the members (an upper bound, as every ICE-yield number). Ingestion ranges from 33–43 % of each flare in one member to 89–95 % in another; no single draw explains it, since the updraft size, strength, wind scale, and wind offset all move the release relative to the inflow. Later flares have had less time by the end, so their fractions are lower. Every input except the flare and the wind-offset size is a placeholder, so these numbers exercise the format.

### Example dose field on HRRR (`dose-v1-maf-20250804-hrrr`)

The B1 path of the attribution epic (a plume from HRRR winds at the burn position and altitude) on the Midland case: `v1-maf-20250804-hrrr` as the base, with three `twma-agi-27` flares (27 g, 60 s burn, unsourced as above) lit at 0, 120 and 240 s at that example's Texas-rule release (the leading edge of the updraft at cloud base, the platform moving with the storm). The sequence is a placeholder; WTWMA records give the UTC minute and position of each release, but not its altitude (attribution epic §7), which is what `release_offset_m` is for once its size is known. Grid, output interval, members, particles, and perturbation ranges as `dose-v1-wk82`, with the `sweep-v1-maf-20250804-hrrr` ranges for `w_max`, `updraft_radius`, and `wind`.

**What the example says.** The members split all or nothing: the three with an updraft radius of 1.6 km or more ingest almost every flare, and the three under 1.2 km ingest none. The Texas rule puts the release where the base storm's updraft at cloud base peaks at 1.5 m/s, close to the 1 m/s ingestion threshold, so a narrower updraft leaves the release outside it. Only the strongest member (18.0 m/s) reaches the window within 30 min, with 10 % of each flare, and carries 1.2×10¹⁴ ice nuclei from the three; the others carry none. A release on the edge of a prescribed updraft is a knife edge in this model; the split says that, not how often real releases miss.

### What the two activation schemes say

| T (°C) | O24 (lab) | M25 (field) | O24 / M25 |
|---|---|---|---|
| −5.1 | 2.6 % | 0.30 % | 9 |
| −6.5 | 8.3 % | 0.51 % | 16 |
| −8.3 | 30 % | 0.78 % | 39 |
| −15 | 96 % | 1.8 % (extrapolated) | 54 |

`miller2025agi` measured median field INFs of 0.07 %–1.63 % and states that its INFs were an order of magnitude below laboratory measurements of the same flare particles (Chen et al. 2024), attributing part of the gap to limited water vapour after initial nucleation (full text). The engine reports both schemes side by side and does not choose. M25 reproduces the field range by construction (it is a fit to those data), so it is not an independent check.

Particle size also matters: flare particles need about 90 nm to reach full activity (40 nm for pure AgI), and the commercial flare operated at 70 m/s or more has a 52 nm mode (`chen2024agi`, full text). O24 is fitted to 400 nm particles, which `omanovic2024wbf` justifies because curves above 40 nm are similar. Neither scheme models a size distribution yet.

## Flare types (`sim_core::flares`, WP 5)

A config names its flare with `source.flare`. Validation then requires the agent to match. `mass_g` must be 1 to 10 whole flares. `burn_duration` must lie between one flare's burn (all burning together) and the flares' burns end to end (in sequence). `flares::catalogue_reproduces_the_cited_numbers` asserts each value against its source.

| Id | Agent | Mass per flare | Burn | Other numbers | Source (full text in Oracle) |
|---|---|---|---|---|---|
| `zeus-mk2` | AgI | 200 g | 5–6 min | Around 20 g (10 %) ice-active | `miller2024uav`; `henneberger2023seeding` |
| `ice-bip-150` | AgI | 150 g, of which 16.2 g silver iodide | 3–4.5 min | The ICE ice-nucleus yield was measured on this formulation, so no transfer is flagged. The burn time is 3 to 4 min at ground sites in a California program and about 4.5 min for burn-in-place flares on an aircraft with the same 16.2 g of AgI, taken to be the same product | `gilbert2016alberta`; `slocounty2020cloudseeding`; `tessendorf2019snowie` |
| `twma-agi-27` | AgI | 27 g | Not given | Burn-in-place on wing racks. Texas practice: cloud-base seeding only, a flare lit when the pilot meets an updraft of at least 300 ft/min (1.5 m/s), along the updraft's leading edge | `laroche2017texas` (the 2016 Texas programs) |
| `ice-hygroscopic-1kg` | Hygroscopic | 1000 g | Not given | Made by Ice Crystal Engineering (a burn-in-place 1000 g hygroscopic flare is one of its three products, `slocounty2020cloudseeding`); salt content not given. No particle number: the `sa-hygroscopic-1kg` numbers are for another flare, so a run with this flare reports no concentrations and cannot carry a `background_ccn` comparison | `laroche2017texas` (the 2016 Texas programs) |
| `sa-hygroscopic-1kg` | Hygroscopic | 1000 g | 5 min | 6.4 × 10¹⁵ particles per flare (6.4 × 10¹² g⁻¹); 0.5 % of particles larger than 1 µm | `rosenfeld2010hygroscopic`, integrating the measured size distribution of Cooper et al. (1997). The lognormal fit in Cooper et al. gives 8 × 10¹⁴, a factor of 8 fewer |

**The `G` and `H` columns of the WTWMA tables** count glaciogenic and hygroscopic flares (attribution epic §1). The South Texas association's 2025 report writes its daily counts the same way ("Uvalde County (10G+0H). 10 glaciogenic flares and 0 hygroscopic flares were burned") and states "1 glaciogenic flare = 5.5 grams AgI and 1 hygroscopic flare = 500 grams NaCl" (`stwma2025operations`). That gives the agent per flare for that program, but not the flare's total mass or maker, so it is not a catalogue entry. In the 2016 Texas programs the flares were `twma-agi-27` and `ice-hygroscopic-1kg` (`laroche2017texas`). That the 2025 WTWMA season burned the same two flares is an assumption until the treatment ledger (attribution epic WP 2) confirms it. With it, a `G` count converts to flare mass at 27 g per flare and an `H` count at 1 kg per flare. If a 27 g flare carried the South Texas 5.5 g of AgI, its AgI share would be 20 %, against 10.8 % for the ICE 150 g flare. That is a comparison, not an assumption the engine makes.

Not in the catalogue, and why:
- **The ICE 20 g ejectable flare** (`gilbert2016alberta`): it falls while burning, and the engine has no falling source.
- **A burn-time profile:** emission is uniform over the burn. No source gives a profile. `chen2024agi` vented the first 20 s of a roughly 90 s test-flare burn before sampling, "after the burning stabilized"; that is a sampling choice, not a profile.
- **A size distribution for AgI flares:** `chen2024agi` gives a 52 nm mode at 70 m/s and a 90 nm size for full activity, but no number per gram. No Texas source gives one either (`woodley2001twdb`, `stwma2025operations`).
- **Program-level flare classes** (`woodley2001twdb`, a 2001 Texas Water Development Board assessment): hygroscopic flares "about 1 kilogram mass, and comprised largely of calcium chloride (CaCl) or potassium chloride (KCl)"; burn-in-place AgI flares "from 40 grams up to 150 grams"; "The industry standard for ejectable pyrotechnics is 20 grams". These are classes, not particular flares.

### Example `v1-wk82-hygroscopic`

The `v1-wk82` storm, sounding, and release point, with two `sa-hygroscopic-1kg` flares burned together: 2000 g over 300 s, 10 000 particles. At 30 min the peak cell holds 3.33 particles/cm³ (325 particles), the particle-weighted mean is 1.07 /cm³, and the concentration larger than 1 µm peaks at 0.017 /cm³. For scale, `rosenfeld2010hygroscopic` inferred about 6 /cm³ inside a small seeded cloud from SF6 at 100 ppt, against natural CCN "in the hundreds per centimeter cubed". That was a different, weaker cloud, so this is not a check.

### Hygroscopic CCN increment (`ccn_increment`)

| Input | Value | Source |
|---|---|---|
| Particles per gram, share > 1 µm | 6.4 × 10¹² g⁻¹, 0.5 % | `sa-hygroscopic-1kg` (above) |
| Share > 2 µm (giant CCN) | 0.05 % | `rosenfeld2010hygroscopic`: "About 0.05% of the particles produced by the flare are GCCN (i.e., >2 µm)" |
| Entry into the cloud | First step at or above cloud base with updraft ≥ `ingest_w_threshold` | The V1 in-cloud condition, used for window timing |
| Counting cube | `concentration_cell_m`, 500 m, centred on the entrant | Numerical choice; see the sensitivity below |
| `background_ccn` | Absent by default; `rural-inland` in the hygroscopic examples | `roberts2026ccn` Table 3 (below). The plan accepts no CCN default without a Texas source, so there is none |

Background CCN, `roberts2026ccn` Table 3 (ESCAPE research flight RF09 over Houston, 12 June 2022; CV-580 means and 1 σ over each source region's transects), cm⁻³:

| `background_ccn` | Region | N4 | CCN 0.04 % | CCN 0.4 % | CCN 0.8 % |
|---|---|---|---|---|---|
| `gulf-marine` | Marine (Gulf of Mexico) | 621 ± 16 | 29.9 ± 4.0 | 339 ± 26 | 485 ± 16 |
| `rural-inland` | Rural Inland | 1466 ± 201 | 32.0 ± 7.3 | 389 ± 16 | 580 ± 29 |
| `houston-urban-core` | Houston Urban Core | 4340 ± 1140 | 51 ± 11 | 451 ± 17 | 735 ± 53 |
| `wpgs-1.5h` | W. A. Parish plume, 1.5 h | 17850 ± 16630 | 30.2 ± 3.8 | 1462 ± 1550 | 7432 ± 7860 |
| `wpgs-4.5h` | W. A. Parish plume, 4.5 h | 12790 ± 4540 | 60.0 ± 11 | 2466 ± 2180 | 4145 ± 3270 |
| `houston-ship-channel` | Houston Ship Channel | 24130 ± 5830 | 42.3 ± 8.9 | 788 ± 246 | 1922 ± 562 |

These are one flight on one day. The ratio the engine reports counts every flare particle as a CCN, as `rosenfeld2010hygroscopic` does. Flare particles smaller than the critical diameter at a given supersaturation would not activate, so the ratio is an upper bound on the relative increment.

In `v1-wk82-hygroscopic`, 90.5 % of the flare particles enter cloud base in the updraft, with a median 5.7 min after emission. At entry the median concentration is 7.53 /cm³ (p10 1.54, p90 13.2, max 15.9; one simulated particle is 0.010 /cm³). That is at most 24 %, 1.9 % and 1.3 % of the Rural Inland CCN at 0.04, 0.4 and 0.8 %. Particles larger than 1 µm enter at a median 0.038 /cm³, and those larger than 2 µm at 3.8 /L.

For scale only, from `rosenfeld2010hygroscopic`:
- It estimated 6 CCN cm⁻³, and 3 L⁻¹ larger than 2 µm, from SF6 at 100 ppt in a small West Texas cloud.
- It notes that Cooper et al. (1997) assumed 1 cm⁻³ larger than 1 µm when computing the flare's effectiveness. The example gives about 27 times fewer.

Different clouds and releases, so none of this is a check. The best release in `sweep-v1-wk82-hygroscopic` is 6 km east and 2 km north of the storm centre at 800 m, about 200 m below cloud base. There the median entry concentration is 40 ± 6 /cm³ (ensemble mean ± sd), at most 10 % of the Rural Inland CCN at 0.4 %.

### Salt droplets at cloud base (`sim_core::droplet`)

| Input | Value | Source |
|---|---|---|
| Critical supersaturation and equilibrium size | κ-Köhler, σ = 0.072 J m⁻² | `petters2007kappa` Eqs. 6 and 10 |
| Droplet growth | `r dr/dt` with vapour diffusion, heat conduction, and kinetic corrections | `chen2020dns` Eq. 1 |
| Vapour diffusivity, air conductivity | 2.11 × 10⁻⁵ (T/273.15)^1.94 (1013.25/p) m² s⁻¹; 4.1868 × 10⁻³ (5.69 + 0.017 T) W m⁻¹ K⁻¹, T in °C | Pruppacher and Klett (1997), cited only. Within 3 % of the values at 20 °C in `shima2020superdroplet` |
| Mass and thermal accommodation coefficients | 1 | Unsourced; 1 is the upper limit. VALIDATION.md gives the effect of 0.06 |
| Background sizes | Three lognormal modes per region | `roberts2026ccn` Table 4 |
| Background κ | By size, so that the modes return the CCN measured at 0.04, 0.4 and 0.8 % | Derived from `roberts2026ccn` Tables 3 and 4 with `petters2007kappa` Eq. 10, the method the paper describes. Outside those sizes, the limits of its §4.2: 0.16 (organic) at 30 nm and below, 1.2 (sea salt) at 200 nm and above |
| `sa-hygroscopic-1kg` sizes | One lognormal: median 0.082 µm, geometric standard deviation 2.64 | Derived from two shares in `rosenfeld2010hygroscopic` (0.5 % larger than 1 µm, 0.05 % larger than 2 µm). It gives 1.1 × 10⁻⁵ larger than 5 µm; the paper says about 10⁻⁵ |
| `ice-hygroscopic-1kg` sizes | Two lognormals: 0.30 µm (ln σ 0.27) and 0.80 µm (ln σ 1.0), the second 1.2 % of particles | `bruintjes2012flares` Fig. 15, ICE 70 % flare. The 1.2 % is read from the plot. That the Texas flare is this formulation is an assumption |
| Flare κ | 0.6; 1.1 as the upper case | `kuo2024hygroscopic`: 0.6 measured for the ICE flare's particles up to 0.1 µm, 1.1 for pure KCl |

`kuo2024hygroscopic` also measured many ICE flare particles near 0.1 µm, which the `bruintjes2012flares` fit does not have. With them the flare adds more droplets than the table in VALIDATION.md shows. The ICE flare still has no particle number per gram, so `tempestates droplets` needs `sa-hygroscopic-1kg`.

### Ice-nucleus yield (V1, AgI)

| Parameter | Value | Source |
|---|---|---|
| ICE pyrotechnic yield | 1.04 × 10¹¹ g⁻¹ at −4.0 °C; 6.00 × 10¹² g⁻¹ at −6.3 °C; 3.07 × 10¹³ g⁻¹ at −10.5 °C, per gram of pyrotechnic | `gilbert2016alberta` Table 2, citing DeMott (1999): CSU isothermal cloud chamber, LWC 1.5 g m⁻³, Ice Crystal Engineering glaciogenic pyrotechnic. DeMott (1999) itself could not be obtained. The same three values are rows of the fuller CSU table for the ICE flare in `slocounty2020cloudseeding` Table 3-2 (corrected yield per gram of pyrotechnic) |
| The fuller table | Nine rows at LWC 1.5 g m⁻³ from −3.8 to −10.5 °C, including a repeat at −10.5 °C (2.91 × 10¹³) and rows at −4.2, −4.3, −6.1 and −6.4 °C | `slocounty2020cloudseeding` Table 3-2. Not used by the engine: the rows between −6.1 and −6.4 °C are not monotone (6.62, 6.00, 6.85 × 10¹²), and the three-point table is what the earlier source gives. Against the other rows, the three-point interpolation reads 0.64 to 1.06 of the measured yield, lowest at −6.1 °C (`flares::three_point_yield_against_the_full_chamber_table`) |
| Order-of-magnitude check | "about 10¹⁴ ice nuclei per gram of formulation at −10 °C" for AgI flares in general | `woodley2001twdb`. The ICE value at −10.5 °C is 3.07 × 10¹³, a factor of about 3 lower |
| Activation time (T90) | 4.32, 1.12, 0.73 min at the same temperatures | Same table. Not applied: the engine counts the full yield at once |
| Between the measured temperatures | Log-linear in yield | Numerical choice |
| Colder than −10.5 °C | Held at 3.07 × 10¹³ g⁻¹ | Not extrapolated upward; the share of nuclei held there is reported |
| Warmer than −4.0 °C | Zero | AgI is ice-active below about −5 °C (`henneberger2023seeding`). The fuller CSU table has one warmer row, 4.18 × 10¹⁰ g⁻¹ at −3.8 °C (`slocounty2020cloudseeding`), so this undercounts a little there. The share of mass in cloud below 0 °C that never got colder than −4.0 °C is reported |
| `concentration_cell_m` | 500 m | Numerical choice: a third of the 1.5 km Midland updraft radius and a sixth of the `wk82` one, large enough to hold many particles. The peak depends on it, so every output reports it with the particle count in the peak cell |

What these numbers are and are not:
- **A formulation transfer** unless `source.flare` is `ice-bip-150`. The yield was measured for the ICE pyrotechnic. The examples use `zeus-mk2`, a different formulation, and the summary says so (`formulation_transfer`). No per-gram yield for the MK2 is in Oracle.
- **An upper bound on seeded ice number.** Each particle carries mass × yield at its coldest in-cloud temperature. The nuclei then stay with the particle, with no activation time, growth, fallout, or scavenging. The median in-window time in `v1-wk82` is 160 s, against a T90 of 0.7–4.3 min in the chamber.
- **Not a particle number concentration.** This is ice nuclei, not total aerosol, so the `miller2024uav` and `henneberger2023seeding` plume peaks (10⁴ cm⁻³ in POPS at 350 m downwind) cannot be compared with it. Neither source gives a number emission rate.
- **Scale for reading it.** The Texas conceptual model aims for about 100 ice nuclei per litre (the "dynamic mode"), and the dual-seeding sample averaged about 55 per litre (`ruizcolumbie2012dual`). That is context, not a check.

## Observed sounding (`v1-maf-20250804`, `sweep-v1-maf-20250804`)

Made by `data-prep` (docs/ARCHITECTURE.md) from the IGRA v2 file for Midland, Texas (USM00072265), with:

```sh
data-prep igra2-config USM00072265-data.txt --at 2025-08-04T00 --template examples/v1-wk82.json \
  --top-m 13800 --motion mean-0-6km --release texas-cloud-base \
  --set seed=20250804 --set source.flare='"twma-agi-27"' --set source.mass_g=27 --set source.burn_duration=60 \
  --set storm.w_max=12.0 --set storm.pulses='{"period_s":480.0,"lull":0.4,"phase":0.25}' --set storm.updraft_radius=1500.0 \
  -o examples/v1-maf-20250804.json
```

The one sounding used is in `crates/data-prep/tests/data/`, and a test rebuilds the example from it byte for byte.

| Input | Value | Source |
|---|---|---|
| Sounding and wind | 135 levels from the surface (874 m, 913.8 hPa) to 16 km above ground | Observed: IGRA v2, balloon released 23:04 UTC on 3 August 2025 (18:04 local daylight time) |
| Which sounding | 2025-08-04 00 UTC | Rule fixed before looking at any run: the median CAPE in NCEI's derived parameters among the 89 Midland 00 UTC soundings of June to August 2025 (all had CAPE above zero) |
| `storm.top` | 13 800 m | NCEI's level of neutral buoyancy for that sounding (13 801 m above the surface) |
| `storm.motion` | 5.31, −4.24 m/s | Input, by a stated rule: the mean wind from the surface to 6 km of the same sounding. A tracked cell would give it (attribution epic WP 1). Texas HIPLEX echoes moved with the 700 mb wind: the median cold cell differed by 6° and 0.1 m/s, but only 35 to 40 % were within 30° of it (`riggio1983hiplex` Tables 3.5 to 3.7) |
| `w_max`, `updraft_radius` | 12 m/s in pulses, 1.5 km | Texas flights (Midland's updraft, below) |
| `ingest_w_threshold` | 1 m/s | Template value from `v1-wk82`: unsourced. `patil2026supersaturation` uses the same 1 m/s to define an updraft core |
| Flare and mass | `twma-agi-27`, one flare (27 g) | `laroche2017texas` |
| `burn_duration` | 60 s | Input, unsourced: no source gives the 27 g flare's burn time |
| Release | 1368 m east, 1092 m south of the axis, 2770 m above ground, moving with the storm | The Texas rule (`laroche2017texas`; docs/ARCHITECTURE.md): cloud base, the leading edge's 300 ft/min point at the peak of a pulse |
| Map grid | 9 × 9 points, 2 km apart, at 1970–2770 m (cloud base and 800 m below); 6 members; 1000 particles | Downscaled to run in 3 min on the reference laptop |

### Midland's updraft

Every Midland example (single runs, maps, dose field, operator cases) uses one storm: `w_max` 12 m/s, varied by 0.67 to 1.67 (8 to 20 m/s), in pulses, and `updraft_radius` 1500 m, varied by 0.667 to 1.333. The variations start at different moments of a pulse.

| Measurement | Value | Source |
|---|---|---|
| Strongest updraft at cloud base, 39 seeding flights near Big Spring, 1977 | Quartiles 3.6, 5.1 and 9.7 m/s; range 1.0 to 12.7 | `tdwr1977hiplex` Table 3 (pilot readings; quartiles computed from the table) |
| Updraft at cloud base under West Texas seeding targets, 1996 | About 2.5 m/s, momentary maxima 5.1 m/s | `twdb1996texarc` (printed pp. 52, 54, 56, 64, 89–90) |
| Updraft at −5 to −8 °C, 12 West Texas clouds, parts above 2 m/s | 2.0 ± 0.7 km along the flight, mean 6.0 ± 3.0 m/s | `riggio1983hiplex` Table 3.16 |
| 219 cores above 1 m/s near the Texas and Louisiana coast, 2022 | Width about 1 km on average, 0.4 to 4.2 km; core medians 1.1 to 16 m/s | `patil2026supersaturation` |
| Radius at cloud base of a seeded cumulus congestus | 1.5 to 2 km | `huston1991seeded` §4c. Great Plains, not Texas |

- **Speed.** The peak and its range are those of the Texas scenarios (Texas updrafts, Strength): the strongest updraft of an ordinary storm. At cloud base that is 6 m/s (4 to 10), against 1977 quartiles of 3.6, 5.1 and 9.7. Until #63 it was 9.1 m/s, varied by 0.70 to 1.90 and even, and until #56 8.6 m/s.
- **Radius.** The same fit gives 0.8 km if the aircraft crossed the centre and 1.0 km if it crossed at random. No Texas source gives a radius at cloud base; the only one in Oracle is 1.5 to 2 km. The range 1.0 to 2.0 km spans both, and 1.5 km is its middle. Using these as the Gaussian e-folding radius is a choice.

**The answer depends on the radius more than on anything else here.** `maf-20250804` with other radii, everything else equal:

| Radius | Answer | Share of the flare expected at the seeding level |
|---|---|---|
| 3 km (the earlier, unsourced value) | Go | 89 % |
| 1.75 km | Go | 45 % |
| **1.5 km (used)** | **Go** | **37 %** |
| 1.0 km | No-go | At most 18 % |
| 0.8 km (the fit to Texas penetrations) | No-go | At most 9 % |

With an even updraft of the same speeds the share at 1.5 km is 60 %. Above Midland's cloud base the storm-relative wind blows from the north at 4 to 14 m/s, faster than a narrow updraft rises, and the agent needs several minutes to rise 3 to 4.7 km. The updraft now keeps out about half of that wind, and the rest still empties most of a column of 0.8 km. The No-go there is not evidence that seeding such clouds fails: in real seeded congestus, tracer reached the −1 °C level 4 to 8 min after release at cloud base (`huston1991seeded` §4a).

### Where to release at Midland (`sweep-v1-maf-20250804-fine`)

The observed Midland case on a 500 m grid around the best points of `sweep-v1-maf-20250804`: x −2 to 4 km, y −3 to 3 km, release 2370 to 2770 m (cloud base, the LCL, is 2773 m), the platform moving with the storm, one 27 g flare, six members with the same perturbation ranges. 845 points.

**What the ranking says.**
- **Four of six members deliver.** The three with a radius of 1.6 km or more get half the flare into the window from a wide area. One of the three under 1.2 km (12.2 m/s) does so from 11 points, 4 of them at cloud base; the other two (both 9.8 m/s) from none (at most 38 and 2 %).
- **The best place is 0.5 to 1.5 km north of the axis**, at or below cloud base: 5.2, 8.7, 11.6 and 11.9 min to half delivery. North is upwind in the cell's own wind, so the agent drifts across the column while it rises.
- **The area that works lies north.** Straight north of the axis the mean share is 31 % at 0.5 km, highest at 1.5 km (68 %), and 56 % at 3 km, the map's edge.
- **South fails.** At the grid points nearest the Texas-rule release (1.4 km east, 1.1 km south, the leading edge) no member delivers more than 10 %, and 0.5 km further out none delivers.
- **The updraft felt at the release predicts little.** 2.5 km north it is 0.4 m/s, below the 300 ft/min ignition rule of `laroche2017texas`, and the mean share is 52 %; on the axis it is 4.4 m/s when the flare is lit and the share is 17 %.

**What this rests on.** Part of the wind still crosses the updraft, so releasing upwind of the core gains time in it. How far upwind depends on the shielding, which comes from two simulated storms. The direction (release upshear, as `wctma2002ops` and `twdb1996texarc` describe) may hold while the offset is a property of the model. The cloud-resolving check puts the best point on the inflow side instead (VALIDATION.md).

### The same case on HRRR (`v1-maf-20250804-hrrr`, `sweep-v1-maf-20250804-hrrr`)

```sh
node scripts/hrrr-column.mjs --cycle 2025-08-04T00 --fhour 0 --lat 31.9425 --lon -102.1891 \
  -o crates/data-prep/tests/data/hrrr-2025080400-f00-midland.tsv
data-prep hrrr-config crates/data-prep/tests/data/hrrr-2025080400-f00-midland.tsv --template examples/v1-wk82.json \
  --top-m 13800 --motion 5.31,-4.24 --release texas-cloud-base \
  --set seed=20250804 --set source.flare='"twma-agi-27"' --set source.mass_g=27 --set source.burn_duration=60 \
  --set storm.w_max=12.0 --set storm.pulses='{"period_s":480.0,"lull":0.4,"phase":0.25}' --set storm.updraft_radius=1500.0 \
  -o examples/v1-maf-20250804-hrrr.json
```

| Input | Value | Source |
|---|---|---|
| Sounding and wind | HRRR analysis valid 2025-08-04 00 UTC at the grid point 1.1 km from the radiosonde site: the surface (874 m, 913.7 hPa) and 33 pressure levels to 16 km | Model: NOAA's HRRR archive on AWS. The column is committed, and a test rebuilds the example from it byte for byte |
| `storm.motion`, `storm.top` | 5.31, −4.24 m/s; 13 800 m | Held at `v1-maf-20250804`'s values, so that only the environment changes |
| Release | 1368 m east, 1092 m south of the axis, 3170 m above ground | The Texas rule on HRRR's cloud base (3171 m) |
| Everything else | As `v1-maf-20250804` | |
| Map | The observed map's grid, members and perturbations; only the base differs | So the two maps can be compared point by point |

## Operator cases (`examples/cases`, simplification epic)

| Parameter | Value | Source or status |
|---|---|---|
| Drone ceiling | 18,000 ft above sea level by default | The floor of Class A airspace (decision D2); the operator lowers it to the drone's own ceiling |
| Lowest release height | 105 m above ground | The UAV ignition limit of `miller2024uav` (as in response maps) |
| Search grid | ±4.5 km along and across the cell's track at 750 m; 3 heights, 600 m apart, from cloud base or the ceiling down | Numerical choice (S2, S7): answers in about 15 s natively and 25 s in the browser on this laptop |
| Storm variations | 4 | Numerical choice (S2) |
| Particles | 200 per search run, 1000 per comparison run | Numerical choice (S2) |
| Search time | 1200 s | Choice: the share counts the flare that reaches the window within 20 min of lighting |
| Platform | Hovers at a fixed point over the ground during the burn | Choice (S7): the operator waits at the point for the cell |
| Position error | 1000 m by default, uniform over a disc at the release height | Input. A literature search (Hermes, 2026-12-21; full text not in Oracle, not checked here) reports the low-level reflectivity core about 1 km from the updraft core in a tilted updraft (Szumowski et al. 1997, J. Atmos. Sci. 54, 369–385, §3a, Hawaiian cumulus) and cloud-base updraft radii of 1.5 to 2 km (`huston1991seeded` §4c, checked in Oracle) |
| Plan | Highest mean expected share over the disc; ties broken by the share over twice the radius, weight 0.25 | Choice (S7) |
| Margin | Where the mean share falls below half the plan's | Choice (S7) |
| Go threshold | 25 % expected at the seeding level | Input, unsourced; the operator sets it under Advanced |
| Confidence | High: in ≥ 80 % of variations the plan's expected share is ≥ 80 % of the variation's own best, and a rule's point does as well; medium: ≥ 50 % | Decision in docs/EPIC-SIMPLIFY.md |
| Leading-edge rule | Cloud base, along the motion, where the updraft is 300 ft/min | `laroche2017texas` |
| Cloud-model rule | 1.75 km ahead of the updraft along the motion, at cloud base | The middle of the 1 to 2.5 km the CM1 check found on the Midland sounding (VALIDATION.md); one case |
| Cell motion error (`perturb.motion_offset_m_s`) | 2 m/s radius in the example cases | Input, unsourced as a tracking error. For scale: about 75 % of Texas HIPLEX echoes moved within 5 m/s of the 700 mb wind's speed (`riggio1983hiplex`) |
| Storm settings and variation ranges of `maf-20250804` and `maf-20250804-hrrr` | `w_max` 12 m/s (×0.67–1.67), pulses, radius 1.5 km (×0.667–1.333), wind ×0.8–1.2 | Texas flights (Midland's updraft, above); the wind range is unsourced |
| Storm settings of `wk82` | Those of `v1-wk82` and `sweep-v1-wk82` | Placeholders (section above) |
| Updraft from CAPE (`updraft_from_cape`, optional) | Peak updraft `factor × √(2·CAPE)`, with `factor` drawn per storm variation from 0.42–0.89 (replaces `w_max` and its range); CAPE of the parcel the search lifts (the elevated one for an elevated storm). With 0 J/kg the answer is No-go | `marinescu2020updraft`: "The ratio of w_air to w_MLCAPE ranges from 42% to 89%", from five radiosondes in two supercells, with 0–90 hPa mixed-layer CAPE. Here the parcel is the lifted one, by temperature; the ratio is from supercells and is used for every storm. Midland with it: left flank, 2.4 km NNE of the updraft at 9,090 ft, about 98 % (26–55 m/s, far above the Texas flights) |
| Flare | `twma-agi-27` (Midland cases), `zeus-mk2` (`wk82`) | Flare catalogue; the 60 s burn of `twma-agi-27` is unsourced |

**How fast (S2, S7).** Native, 8 threads on this laptop: `maf-20250804` 14.6 s, `wk82` 7.7 s; in headless Chrome on 8 threads, `maf-20250804` about 25 s. The S2 comparison of the earlier time-ranked search against fuller searches is in the git history (before the S7 change); the S7 search has not been compared with a fuller one yet.

**What the Midland case says.** Release 1.7 km north-north-east of the updraft centre at cloud base (9,090 ft above ground): 750 m behind and 1.5 km left, upwind of it in the cell's own wind at that height. With the release anywhere within 1 km, about 37 % of the flare is expected at the seeding level (0 % to 77 % over the variations; the narrow updrafts miss). At least half of the point's share still arrives up to 1.4 km ahead, 1.9 km behind, 1.4 km left, 0.9 km right, and 1,520 ft lower. Getting ahead of the cell delivers 24 %, under the updraft 13 %. Confidence is medium. On HRRR's sounding (`maf-20250804-hrrr`) the point is 2.7 km out on the left flank at 10,400 ft, with 47 % expected. Until #63, with a weaker (9.1 m/s) and even updraft, 53 % was expected at the same point.

## Known gaps

- **No AgI particle number yield.** Oracle has no sourced number of particles per gram, or per second, of a glaciogenic flare mixture (the hygroscopic flare has one). Ice-nucleus numbers come from the ICE chamber yield above, a transfer from another formulation. Total particle number concentrations, and the `miller2024uav` plume-peak check, still wait on a number yield or a size distribution plus composition. `omanovic2024wbf` sidesteps this with a volumetric emission rate of 10⁶ particles m⁻³ s⁻¹ in three 130 m grid boxes for 6 min, tuned to observed ice concentrations (full text); that is a model calibration, not a flare yield. `ruizcolumbie2012dual` gives the Texas dosage target (about 100 ice nuclei per litre) once concentrations exist.
- **Passive tracer.** The plume does not affect the flow. `zhang2026selflofting` shows seeded plumes self-loft from latent heat of ice growth, so updraft-seeded plumes reach a 600 m stratus top in 6–10 min and downdraft-seeded plumes eventually rise too (full text). After nucleation a real plume is not passive; V0/V1 stop at nucleation and do not represent this.
- **No ice growth.** `fuchs2025growth` gives in-situ diffusional growth rates of 0.17–0.81 µm/s between −5.1 and −8.3 °C (full text). Growth is downstream of this tool's scope (the project's non-goals; docs/research/PLAN.md §9).
- **No collisions between droplets.** `tempestates droplets` says how many droplets the flare particles form, not what they do next. The giant-particle effect that `rosenfeld2010hygroscopic` favours needs collisions. `chen2020dns` warns that a parcel misses the droplet-spectrum width that controls drizzle onset.
- **105 m ignition limit** of `miller2024uav` is a UAV safety rule from that platform and is not enforced.
- **Severe and hail-capable cells.** `papaevangelou2026hail` released AgI at 20 cm⁻³ into the cumulus-stage updraft near cloud base and found a median increase of 7.6 % in mean hail diameter, about 31 % in kinetic energy, with larger hail in 80 % of cases (full text). The response map carries the sounding CAPE and 0–6 km shear and takes an optional screen, and the viewer withholds a map that exceeds it (docs/ARCHITECTURE.md); there are no default thresholds, because that paper found neither measure alone separates the hail response.
