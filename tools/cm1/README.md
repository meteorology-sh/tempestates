# CM1 release-ranking check

A cloud-resolving check of where to release a flare. CM1 (release 21.1, MIT licence) simulates a storm on a tempestates example's sounding, and passive parcels released on a lattice around the storm measure how fast each release point delivers agent to the −5 to −15 °C window. `analyze.py` ranks the lattice the way `sim-core` ranks a response map, so the two answers can be compared point for point.

The CM1 updraft is dynamically consistent with the sounding: its strength, width, and tilt in shear come from the model physics. The tempestates storm prescribes all three.

## Requirements

- `gfortran` (any version with OpenMP), `make`, `cpp`, `patch`, `curl`.
- Python 3 with `numpy`.
- About 1 GB of disk per run. On an 8-core laptop, 80 model minutes take about 35 min on 6 threads.

## Use

```sh
tools/cm1/setup.sh ~/cm1-build                    # fetch, verify, patch, build (about 2 min)
tools/cm1/run.sh ~/cm1-build /path/to/run examples/v1-maf-20250804.json --half-width 8000
```

`run.sh` writes the inputs, runs CM1, and calls `analyze.py`, which prints the storm's evolution and the ranking and writes `ranking.json` in the run directory.

## Files

| File | What it is |
|---|---|
| `setup.sh` | Downloads CM1 r21.1 from GitHub, checks its SHA-256, applies the patch, builds `cm1.exe` with OpenMP. |
| `tempestates-cm1.patch` | Reads parcel positions and release times from `parcels.txt`; a parcel stays at its position until the model time reaches its release time. Four files: `input.F` (two module variables), `init3d.F` (reading the file), `parcel.F` (holding a parcel until release), `solve3.F` (passing the model time). |
| `make_inputs.py` | Writes `input_sounding` (CM1 `isnd = 7`), `parcels.txt`, `namelist.input`, and `lattice.json` from a tempestates example. |
| `namelist.input` | The run configuration (template; `make_inputs.py` fills in the parcel count and storm motion). |
| `analyze.py` | Reads CM1's GrADS output and ranks the lattice. |

## Choices

| Choice | Value | Basis |
|---|---|---|
| Grid | 500 m horizontal, 250 m vertical, 48 × 48 km, top 15.5 km | Downscaled to this machine. 500 m resolves a 1.5 to 2 km radius updraft with 6 to 8 points across. Rayleigh damping above 12 km. |
| Time step | 3 s, fixed | CM1's guidance for 500 m. Fixed so the run repeats. |
| Domain motion | the example's `storm.motion` | Keeps the storm near the domain centre. |
| Microphysics | Morrison double-moment with hail (`ptype = 5`) | CM1's default. |
| Turbulence | 1.5-order TKE closure, no boundary-layer scheme, no surface fluxes, no radiation, no Coriolis | CM1's idealised-storm defaults. |
| Initiation | Updraft nudging (`iinit = 12`, which CM1's README.namelist attributes to Naylor and Gilmore 2012) with CM1's default settings: 10 m/s target, 10 km radius, centred 1.5 km above ground, off after 20 min | CM1's documented initiation for storms in sheared environments. A placeholder for how real cells start. |
| Sounding | The example's sounding and wind; pressure from the hypsometric equation with virtual temperature; mixing ratio from the dew point (Bolton 1980, as `thermo.rs`) | Same profile tempestates uses. The afternoon surface layer is superadiabatic; potential temperature is set to the mixed-layer value below it, because CM1's base state must be statically stable or neutral. |
| Release lattice | 500 m spacing, ±8 km around the domain centre, at the example sweep's release heights, at three release times; each point releases three parcels 0, 30, and 60 s after its release time | Matches the tempestates fine grid and a one-minute burn. |
| Arrival in the window | First parcel output (every 60 s) at which the parcel is in cloud (cloud water plus cloud ice ≥ 0.01 g/kg) at a temperature in the window, timed from its own release | As `sim.rs` counts arrival (in cloud, particle temperature in the window). |
| Half delivery | The second-fastest of a point's three parcels | As `time_to_half_in_window_s`. |
| Reference point | The strongest updraft at the release level at the release time | Where a pilot flying cloud base finds the best updraft. |

Each parcel follows the resolved wind only; CM1 parcels have no subgrid dispersion. A point's three parcels sample the storm's evolution over the burn, not plume spread.
