# Simplification epic: where to light the flare

Status: draft for review, 2026-12-21. All other tempestates development, including the research in PLAN.md, is paused until this epic is complete.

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

A **Why** panel explains the answer in two or three plain sentences and links to the research view.

## Inputs

| Input | Source |
|---|---|
| Place and time | Entered; the app picks the nearest radiosonde or an HRRR column (existing `data-prep`) |
| Target cell | Position and motion, entered from radar or observation. Cell motion is required: the research showed the answer depends on it |
| Cloud base | From the sounding; the operator can override it with an observed value |
| Drone | Maximum altitude (legal and physical) and range |
| Flare | Chosen from the flare catalogue |

## What leaves the default view

The 3D plume, the response-map metrics, the dose field, ensemble statistics, activation schemes, CCN numbers, citations, and fidelity-layer names. They move unchanged to a research view at a separate address. The epic does not maintain or extend them.

## Work packages

| ID | Deliverable | Exit criterion |
|---|---|---|
| S1 | Recommendation contract: a `Recommendation` (decision, position, zone, altitude, time, confidence, reason) computed in `sim-core` from a small sweep around the cell | Tests: the recommendation matches the sweep's best zone on the examples; the same inputs give the same answer natively and in the browser |
| S2 | Fast sweep for the field: a reduced grid and particle count that answers in under 30 s on this laptop | Measured time; ranking agreement with the full sweep reported |
| S3 | Input screen: place, time, cell, drone, flare | An operator sets up a case in under 2 min |
| S4 | Answer screen: the table above, the map, the Why panel | Nathan reads the answer for a recorded case without help |
| S5 | Research view: the current three tabs behind a separate address, out of the main navigation | The browser check still passes on the research view |
| S6 | Operator docs: README "How to use" for the operator; science docs grouped under `docs/research/` | README readable without the science docs |

## Decisions for Nathan

| ID | Question | Recommendation |
|---|---|---|
| D1 | Which rule produces the answer: the engine's ranking, or the rule from the cloud-model check (inflow side of the strongest cloud-base updraft, 1 to 2.5 km out, on the leading edge) | The engine's ranking, run on the entered cell motion, shown as a zone. The cloud-model rule goes in the Why panel until field trials pick between them |
| D2 | Drone altitude envelope. Midland's cloud base was 2.8 km above ground; Part 107 allows 400 ft without a waiver | Ask the operator for the ceiling; below cloud base, the app ranks sub-cloud releases in the inflow |
| D3 | Where the app runs: laptop in the truck, or tablet or phone in the field | Laptop first; tablet layout in S4 |
| D4 | Units | Feet and knots for altitude and wind, kilometres for distance, with metres alongside |
| D5 | What sets Go, Hold, No-go | No-go: the release point is outside the drone's envelope, or the cell exceeds severe thresholds Nathan sets (no sourced values exist). Hold: the operator marks the cell as decaying. Go otherwise |
