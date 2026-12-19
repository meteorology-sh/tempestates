# Parameters

Every default in `examples/v0-baseline.json` has a source or is marked as an unsourced input. The baseline is a placeholder for exercising the engine, not a representation of any Texas storm.

Sources are Oracle citekeys (see the `oracle` repository); check numbers against the full text before quoting.

| Parameter | Value | Source |
|---|---|---|
| `seed` | 20260101 | Arbitrary |
| `dt`, `duration` | 2 s, 1200 s | Numerical choice; convergence not yet tested |
| `particles` | 20000 | Interactive budget not yet measured |
| `source.burn_duration` | 330 s | Inside the 5–6 min burn of one Zeus MK2 flare (`miller2024uav`) |
| `source.mass_g` | 200 g | Mass of mixture in one MK2 flare (`miller2024uav`). About 20 g of it is ice-active; V0 tracks the mixture as a tracer and does not use the ice-active fraction |
| `source.agent` | `agi` | A label in V0 |
| `source.position` | (−4000, −1000, 1200) m | Unsourced input |
| `source.platform_velocity` | hover | Unsourced input |
| `storm.motion` | (8, 3) m/s | Unsourced input |
| `storm.cloud_base`, `storm.top` | 1500 m, 12000 m | Unsourced input |
| `storm.updraft_radius` | 3000 m | Unsourced input |
| `storm.w_max` | 20 m/s | Unsourced input |
| `storm.ingest_w_threshold` | 1 m/s | Unsourced input; the definition of "ingested" is provisional |
| `wind` | three levels | Unsourced placeholder; to be replaced by a sounding (HRRR) |
| `diffusion.k_h`, `k_v` | 50, 20 m²/s | Unsourced input |

## Known gaps

- The 105 m minimum ignition height in `miller2024uav` is a UAV safety rule from that platform and is not enforced.
- No CCN spectrum is set. The only source in Oracle (`hirst2023uas`) uses UAE data; a Texas source is needed before V1.
- Glaciogenic activation and the particle-size gating of `chen2024agi` and `miller2025agi` belong to V1.
