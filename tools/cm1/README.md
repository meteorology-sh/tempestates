# CM1 release-ranking check

A cloud-resolving check of where to release a flare. CM1 (release 21.1, MIT licence) simulates a storm on a tempestates example's sounding, and passive parcels released on a lattice around the storm measure how fast each release point delivers agent to the example's seeding band (`window_c`, −5 to −18 °C). `analyze.py` ranks the lattice the way `sim-core` ranks a response map, so the two answers can be compared point for point.

The CM1 updraft is dynamically consistent with the sounding: its strength, width, and tilt in shear come from the model physics. The tempestates storm prescribes all three.

## Requirements

- `gfortran` (any version with OpenMP), `make`, `cpp`, `patch`, `curl`.
- Python 3 with `numpy`.
- About 0.5 GB of disk for a first pass with scalar output, 0.2 GB for a second pass. On an 8-core laptop, 80 model minutes take 20 to 35 min.

## Use

```sh
tools/cm1/setup.sh ~/cm1-build                    # fetch, verify, patch, build (about 2 min)
tools/cm1/run.sh ~/cm1-build /path/to/run examples/v1-maf-20250804.json --half-width 8000
```

`run.sh` writes the inputs, runs CM1, and calls `analyze.py`, which prints the storm's evolution and the ranking and writes `ranking.json` in the run directory.

The storm drifts in the moving frame, so a lattice fixed at the domain centre can miss it. The check therefore runs twice. The first pass locates the strongest cloud-base updraft at each output time. The second pass centres one lattice on that updraft per release time (`--centres T:x:y,...`). CM1 repeats bit for bit across thread counts and parcel sets (checked: identical `w` output), so the second pass sees the same storm.

```sh
tools/cm1/run.sh ~/cm1-build /path/to/pass1 examples/v1-maf-20250804.json --spacing 4000 --levels 2770 --releases 600 --burn 0
tools/cm1/run.sh ~/cm1-build /path/to/pass2 examples/v1-maf-20250804.json --half-width 8000 --centres 1500:-250:3250,1800:1250:250
python3 tools/cm1/compare.py /path/to/pass2 0 examples/v1-maf-20250804.json /path/to/cmp0 --first-pass /path/to/pass1
```

`compare.py` builds a tempestates sweep on the same lattice with its prescribed updraft matched to CM1 at that release time (cloud-base updraft speed, equivalent radius, cloud top, motion), runs it, and compares the two rankings point for point.

To measure how much of the wind blows through an updraft, a run writes its winds and `w` once a minute. Scalars can be left out: the flow does not depend on them. `--set` changes any namelist variable.

```sh
tools/cm1/run.sh ~/cm1-build /path/to/run examples/v1-maf-20250804.json --half-width 8000 --centres 1800:-8250:250,2400:-11750:-1750,3000:-11250:-2750 \
  --set tapfrq=60 --set output_u=1 --set output_v=1 --set output_q=0 --set output_dbz=0
python3 tools/cm1/shielding.py /path/to/run 2770
```

Namelist `&param8` sets the trigger without rebuilding: `var1`..`var4` the warm bubble's centre height, horizontal and vertical radius (m), and perturbation (K) for `iinit = 1`; `var5`..`var8` the nudging's horizontal radius, target `w`, centre height, and vertical radius for `iinit = 12`. Zero keeps CM1's default.

### Texas evenings

Nine real evenings at 200 m, each compared with tempestates. This is work for a rented machine: six cores take 1 to 2 hours per evening, and the output reaches tens of GB before `reduce.py` boils it down. CM1 parallelises well only when no other work shares its cores.

```sh
tools/cm1/run_evening.sh ~/cm1-build /path/to/summer-22 summer-22 6
python3 tools/cm1/evenings.py /path/to/summer-22/reduced.npz --from-s 1800
python3 tools/cm1/compare_evenings.py /path/to/out/app summer-22=/path/to/summer-22/reduced.npz:tools/cm1/evenings/summer-22.json --threads 6
python3 tools/cm1/score_evenings.py app=/path/to/out/app
```

`&param8` also sets the lift that starts these storms: `var9` its convergence at the centre (s⁻¹), `var10` its depth (m), `var11` its radius (m), `var12` how fast a shortfall is made up (s), `var13` when it has faded (s). `var9 = 0` turns it off. The wind pattern is that of `loftus2008forcing`. It is not written over the wind, as CM1's `iinit = 9` does: each step a least-squares fit finds how much of the pattern the wind already holds, and only the missing part is pushed. With `var12 = 300` only a fifth of the convergence was held and no storm formed; with 10 s it is 90 to 97 %.

| Setting | Value | Basis |
|---|---|---|
| Grid | 200 m, 40 × 40 km, top 15 km | 500 to 250 m changed little, and 250 m best matched the updraft widths measured in Oklahoma (`wang2022grayzone`) |
| Ground heat and moisture | 0.17 K m/s (about 200 W/m²) and 8.9e-5 g/g m/s (about 250 W/m²), constant | Afternoon peak at the Houston towers (`rahman2024houston`), read off its plots |
| Droplets | 400 per cm³ on the coast, 300 inland | `patil2026supersaturation`, `detwiler2004highplains` |
| Lift | 1.0e-3 s⁻¹ at the centre (spring: 1.5e-3), 2 km deep, 5 km radius | The same inflow as 1.0e-4 s⁻¹ (1.7e-4) over a 16 km cell, which Texas networks measured before storms and along a dryline (`griesinger2005dryline`) |
| Evenings | Radiosondes at 00 UTC whose low-level air can rise; nine of 23, those with the most lasting storms in 400 m trials | `evenings/` |

## Files

| File | What it is |
|---|---|
| `setup.sh` | Downloads CM1 r21.1 from GitHub, checks its SHA-256, applies the patch, builds `cm1.exe` with OpenMP. |
| `tempestates-cm1.patch` | Reads parcel positions and release times from `parcels.txt`; a parcel stays at its position until the model time reaches its release time. Lets `&param8` set the bubble, the nudging and the lift. Five files: `input.F` (two module variables), `init3d.F` (reading the file; trigger settings), `parcel.F` (holding a parcel until release), `solve3.F` (passing the model time), `solve1.F` (the lift). |
| `make_inputs.py` | Writes `input_sounding` (CM1 `isnd = 7`), `parcels.txt`, `namelist.input`, and `lattice.json` from a tempestates example. |
| `namelist.input` | The run configuration (template; `make_inputs.py` fills in the parcel count and storm motion). |
| `analyze.py` | Reads CM1's GrADS output and ranks the lattice. |
| `compare.py` | Ranks the same lattice in tempestates with the storm matched to CM1, and compares: times, best points, and where flares are lifted from by distance and side. |
| `shielding.py` | How much of the storm-relative wind crosses the updraft cores, by height and by updraft over wind (used by `sim_core::flow::UpdraftProfile::shielding`). |
| `run_evening.sh`, `evenings/` | One real Texas evening at 200 m: the run and its inputs. |
| `reduce.py` | Boils a run down to `reduced.npz`: which parcels arrived, the updraft cores with their axes, the nearest downdrafts. |
| `evenings.py` | Life, pulses, lean and downdrafts of the cores. |
| `compare_evenings.py`, `score_evenings.py` | The same flares in both models, by distance and side of the updraft; one line per variant of the engine's storm. |
| `profile.py` | Updraft speed by height in the CM1 storm's cores: the shape below cloud base (used by `sim_core::flow::UpdraftProfile`) and the cloud-base speed as a share of the peak. |

## Choices

| Choice | Value | Basis |
|---|---|---|
| Grid | 500 m horizontal, 250 m vertical, 48 × 48 km, top 15.5 km | Downscaled to this machine. 500 m resolves a 1.5 to 2 km radius updraft with 6 to 8 points across. Rayleigh damping above 12 km. |
| Time step | 3 s, fixed | CM1's guidance for 500 m. Fixed so the run repeats. |
| Domain motion | the example's `storm.motion` | Keeps the storm near the domain centre. |
| Microphysics | Morrison double-moment with hail (`ptype = 5`) | CM1's default. |
| Turbulence | 1.5-order TKE closure, no boundary-layer scheme, no surface fluxes, no radiation, no Coriolis | CM1's idealised-storm defaults. |
| Initiation | Updraft nudging (`iinit = 12`, which CM1's README.namelist attributes to Naylor and Gilmore 2012), off after 20 min. Wide: CM1's defaults (10 m/s target, 10 km radius, centred 1.5 km above ground). Narrow: 3 km radius. Sustained: 4 m/s toward a 3 km radius centred at 2.5 km, 1 km deep. A 1 K warm bubble of 5 km radius made no cloud | CM1's documented initiation for storms in sheared environments. A placeholder for how real cells start; the three settings span strong to weak cells. |
| Sounding | The example's sounding and wind; pressure from the hypsometric equation with virtual temperature; mixing ratio from the dew point (Bolton 1980, as `thermo.rs`) | Same profile tempestates uses. The afternoon surface layer is superadiabatic; potential temperature is set to the mixed-layer value below it, because CM1's base state must be statically stable or neutral. |
| Release lattice | 500 m spacing, ±8 km around the domain centre, at the example sweep's release heights, at three release times; each point releases three parcels 0, 30, and 60 s after its release time | Matches the tempestates fine grid and a one-minute burn. |
| Arrival in the window | First parcel output (every 60 s) at which the parcel is in cloud (cloud water plus cloud ice ≥ 0.01 g/kg) at a temperature in the window, timed from its own release | As `sim.rs` counts arrival (in cloud, particle temperature in the window). |
| Half delivery | The second-fastest of a point's three parcels | As `time_to_half_in_window_s`. |
| Reference point | The strongest updraft at the release level at the release time | Where a pilot flying cloud base finds the best updraft. |

Results are in `docs/research/VALIDATION.md` (Cloud-resolving check), `results/texas-evenings/`, `results/maf-20250804/` (Midland; `compare-narrow.json` is the single cell of the 3 km trigger) and `results/v1-texas/` (the sounding and wind of the Texas scenarios until #61, turning with height). In the last two, `before_60` is the engine whose wind blew through the updraft. Those two runs used `--set var5=3000`, a 250 m lattice, one parcel per point, and releases at 10 and 15 min.

Each parcel follows the resolved wind only; CM1 parcels have no subgrid dispersion. A point's three parcels sample the storm's evolution over the burn, not plume spread.
