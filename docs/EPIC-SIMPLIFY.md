# Simplification epic: where to light the flare

Status: accepted 2026-12-21 (decisions D1–D7 below); S1–S8 done 2026-12-21. Research (`research/PLAN.md`) stays paused until Nathan resumes it.

## Purpose

tempestates tells a drone operator where and when to light a flare under a target cell, and whether to fly at all. The operator has a science degree and some meteorology. The app gives an instruction. The science that produces it stays in the engine and in `docs/`, out of the default view, and is recalled when a publication is drafted.

## The answer

One screen gives:

| Item | Example |
|---|---|
| Decision | **Go**, **Hold**, or **No-go**, with one reason ("cell is decaying", "severe storm") |
| Where | A marker and a zone on a map of the cell: "1.5 km south-southeast of the updraft, on its inflow side". Latitude and longitude when the cell's position is entered |
| Altitude | Release altitude in feet and metres, above ground and above sea level |
| When | "Now", "within 10 min", or "too late for this cell" |
| Confidence | High, medium, or low, in words |
| Basis | One line: "Model guidance for today's sounding; field trials pending." |

A **Why** panel explains the answer in two or three plain sentences.

## Advanced

An **Advanced** switch on the answer screen, off by default, opens a section under the answer. It keeps the science one click away without putting it in the operator's path:

| Part | Content |
|---|---|
| Model comparison | One row per guidance source for the same case, each drawn on the answer map: the plume model (the answer), the leading-edge rule Texas pilots use, and the cloud-model rule from the CM1 check. Each row gives where, altitude, the plume model's time for half the flare to reach the seeding level at that point, the share that gets there, and whether the point is in the answer's zone. Later rows: the same case on the other sounding source, and a cloud-model run of the case |
| Numbers behind the answer | How many storm variations agree, the spread of time and share, the sounding and its source, cloud base, CAPE, shear |
| Storm settings | The model inputs an operator cannot observe (updraft strength, size, depth, variation ranges), editable, each marked as a typical value |
| Research view | A link to the full research tools (3D plume, response maps, dose field) |

Confidence is defined from the comparison: **high** when at least 80 % of the storm variations put their best point in the zone and an independent rule's point is in the zone too; **medium** when at least half the variations do; **low** otherwise.

## Inputs

| Input | Source |
|---|---|
| Place and time | Entered; the app picks the nearest radiosonde or an HRRR column (existing `data-prep`) |
| Target cell | Position and motion, entered from radar or observation. Cell motion is required: the research showed the answer depends on it |
| Cloud base | From the sounding; the operator can override it with an observed value |
| Drone | Ceiling, default 18,000 ft above sea level (the floor of Class A airspace), lowered to the drone's own ceiling; range and launch point, optional |
| Flare | Chosen from the flare catalogue |

## What leaves the default view

The 3D plume, the response-map metrics, the dose field, ensemble statistics, activation schemes, CCN numbers, citations, and fidelity-layer names. They move unchanged to a research view at a separate address. The epic does not maintain or extend them.

## Work packages

| ID | Deliverable | Exit criterion |
|---|---|---|
| S1 | Recommendation contract: a `Recommendation` (decision, position, zone, altitude, time, confidence, reason) computed in `sim-core` from a small sweep around the cell | Tests: the recommendation matches the sweep's best zone on the examples; the same inputs give the same answer natively and in the browser |
| S2 | Fast sweep for the field: a reduced grid and particle count that answers in under 30 s on this laptop | Measured time; ranking agreement with the full sweep reported |
| S3 | Input screen: place, time, cell, drone, flare | An operator sets up a case in under 2 min |
| S4 | Answer screen: the table above, the map, the Why panel, and the Advanced section | Nathan reads the answer for a recorded case without help |
| S5 | Research view: the current three tabs behind a separate address, out of the main navigation | The browser check still passes on the research view |
| S6 | Operator docs: README "How to use" for the operator; science docs grouped under `docs/research/` | README readable without the science docs |
| S7 | Plan and margin (2026-12-21 review): the answer allows for not knowing exactly where the updraft is. It compares getting ahead of the cell with releasing under the updraft, and says how far off the release can be in each direction | The plan maximises the expected share over the position error; margins and offsets agree with the share field (tests); the page shows the plan, options, margin, the "if you're off" map and table |
| S8 | Today's sounding on the page: fetch an HRRR column for a place and time from NOAA's archive on AWS (`noaa-hrrr-bdp-pds`, the bucket `weatherman` reads) and build the case in the browser | The page's column equals the committed eccodes column for the Midland fixture |

## Status

| ID | State |
|---|---|
| S1 | Done: `sim_core::recommend` (case, search, ranking, zone, comparison, decision, confidence, text), `tempestates recommend`, and `Recommender` in WebAssembly. Native, threaded, stepped, and WebAssembly runs give the same answer (tests; golden file) |
| S2 | Done: the default search answers the Midland case in 7 s and the textbook case in 4 s on 8 native threads, with the same release point as a search with five times the particles (research/PARAMETERS.md, Operator cases) |
| S3 | Done: the input screen (case, cell, drone, flare); only edited fields change the case |
| S4 | Done: the answer screen, map, Why panel, and the Advanced section (model comparison, numbers, storm settings, save) |
| S5 | Done: the research tools moved to `research.html`, linked from the operator page; the browser check passes on both pages and compares the operator page's answers with the committed native answers |
| S6 | Done: the README opens with the operator's how-to (start the page, make today's case with `data-prep ... --case`, enter the cell and drone, read the answer); the research documents are in `docs/research/` |
| S7 | Done: see D7 |
| S8 | Done: `data_prep::grib2` and `hrrr::ColumnBuilder` decode the records in WebAssembly; the page reads each record only as far as the column's grid point (about 87 MB at Midland, 10 to 30 s); the Midland column equals the eccodes column line for line, natively and on the page |

## Decisions

Accepted by Nathan on 2026-12-21.

| ID | Question | Decision |
|---|---|---|
| D1 | Which rule produces the answer: the engine's ranking, or the rule from the cloud-model check (inflow side of the strongest cloud-base updraft, 1 to 2.5 km out, on the leading edge) | The engine's ranking, run on the entered cell motion, shown as a zone. The cloud-model rule goes in the Why panel until field trials pick between them |
| D2 | Drone altitude envelope | Ceiling 18,000 ft above sea level by default, which the operator can lower to the drone's own ceiling. At Midland (ground 874 m, cloud base 2.8 km above ground) cloud base is within it. Below a lower ceiling the app ranks sub-cloud releases |
| D3 | Where the app runs: laptop in the truck, or tablet or phone in the field | Laptop first; tablet layout in S4 |
| D4 | Units | Feet and knots for altitude and wind, kilometres for distance, with metres alongside |
| D5 | What sets Go, Hold, No-go | No-go: the release point is outside the drone's envelope, or the cell exceeds severe thresholds Nathan sets (no sourced values exist). Hold: the operator marks the cell as decaying. Go otherwise |
| D7 | What the answer optimises (Nathan, 2026-12-21: "we're not going to be able to pinpoint it … whether we should get ahead of the storm and let the updraft suck it up, and what happens if we're X, Y, and Z meters off") | The plan is the point with the highest expected share of the flare at the seeding level when the release lands anywhere within the operator's position error (1000 m by default, an input). The drone hovers and lights when the updraft is at the given distance. The answer compares getting ahead of the cell (the best point within 45° ahead of its track) with releasing under the updraft centre, and gives the margin and the share 500 m to 2 km off in each direction and 500 to 2,000 ft up or down. Go needs an expected share of at least 25 % (an input). This replaces D1's zone |
| D6 | How much of the science the operator sees | The answer screen only; the Advanced switch opens the model comparison and the numbers; the research view holds the rest |
