# Particle budget

The plan (`docs/research/PLAN.md` §5) asks for interactive runs of 10⁵ to 10⁶ particles, "measured on a stated reference machine, not assumed". This file states the machine and the measurement. Rerun the benchmark after any change to the engine's inner loop, the worker, or the renderer.

## Reference machine

| | |
|---|---|
| CPU | AMD Ryzen 3 7320C (4 cores, 8 threads) |
| Memory | 6.4 GiB visible to the Linux container |
| OS | ChromeOS Linux container (Crostini), kernel 6.6 |
| Browser | Chrome 152, headless |
| WebGL | ANGLE on SwiftShader (software). The container exposes no hardware GPU to headless Chrome; `--use-angle=gl` and `--use-angle=vulkan` give no WebGL context |

This is a low-end laptop with software rendering, so it is a floor. On it the display rate is set by software rasterisation, not by the engine.

## How the viewer runs the engine

- The simulation runs in a Web Worker (`viewer/src/simworker.ts`), so stepping never blocks drawing: the view keeps turning while the engine catches up, and a new particle state is drawn when it arrives.
- With cross-origin isolation (the dev and preview servers send the headers) the worker loads the threaded build and steps particle chunks on a pool of `navigator.hardwareConcurrency` threads (`?threads=N` overrides; `?threads=1` forces the single-threaded build). Without isolation, or without the threaded build, it falls back to one thread and the panel says why.
- Threads change nothing in the result. Each particle draws its turbulence from its own place in the seed's random stream, so any order or chunking gives the same run. Checked: native runs on 1, 2, 3 and 8 threads are identical (`sim-core/tests/parallel_step.rs`), and in the browser the 8-thread run, the 1-thread run, and the native golden file have equal summaries (`v1-wk82`, full run).

## Method

`scripts/bench-viewer.mjs` drives the real viewer through the Chrome DevTools protocol. For each case it opens `research.html?example=…&particles=N&threads=T&bench=8`. The viewer runs untimed to the end of the burn, so every particle is in the air, then plays one step (2 s of model time) per update for 8 s after 1.5 s of warm-up. Medians:
- **frame:** the display interval (requestAnimationFrame)
- **update:** the interval between new particle states reaching the screen
- **step:** the engine's step, in the worker
- **upload:** the position and colour buffer upload on the main thread
- **summary:** the summary JSON, rebuilt every 250 ms in the worker

```sh
cd viewer && npm run build && npx vite preview --port 4173 &
CHROME_FLAGS="--use-angle=swiftshader --enable-unsafe-swiftshader" node scripts/bench-viewer.mjs http://localhost:4173/
```

## Result (2026-12-19, `v1-wk82`)

Same session, same machine. "Before" is the previous viewer, which stepped on the main thread between frames.

| Particles | Before: frame (ms) | Before: step (ms) | 1 thread: frame / update (ms) | 1 thread: step (ms) | 8 threads: frame / update (ms) | 8 threads: step (ms) |
|---|---|---|---|---|---|---|
| 10 000 | 33 | 6.7 | 33 / 33 | 7.0 | 33 / 33 | 4.6 |
| 30 000 | 50 | 18.4 | 50 / 45 | 19.8 | 50 / 46 | 7.4 |
| 100 000 | 100 | 57.4 | 100 / 97 | 62.5 | 100 / 101 | 15.7 |
| 300 000 | 9 650 | 146 | 217 / 302 | 187 | 233 / 237 | 31.6 |
| 1 000 000 | 32 300 | 525 | 750 / 1 260 | 603 | 767 / 973 | 95.2 |

- **The engine scales with threads:** a step of 10⁶ particles takes 95 ms on 8 threads against 603 ms on one (6.3×); 10⁵ takes 16 ms against 63 ms. Pool sizes of 2, 4 and 6 give 331, 171 and 123 ms at 10⁶.
- **The worker removed the stall:** at 3 × 10⁵ and 10⁶ the previous viewer took 10 to 32 s per frame; the view now redraws every 0.2 to 0.8 s.
- **Software raster sets the display rate.** Paused, with no stepping at all, 10⁴ particles still draw at 30 frames/s in this session (the earlier measurement got 60 in another session). At 10⁶ the upload median is 150 to 650 ms, because the buffer upload waits on the same software GPU process. None of this is the engine.
- **Summary:** 88 ms at 10⁶, every 250 ms, in the worker. Not yet parallel.

## Budget on this machine

| Target | Particles |
|---|---|
| Smooth (30 frames/s) | 10⁴ (raster-bound; the engine steps 3 × 10⁴ in 7 ms) |
| Usable (10 frames/s, 10 updates/s) | 10⁵ |
| Plan's upper target, 10⁶ | Engine: 95 ms per step on 8 threads, about 10 updates/s of engine capacity. Display here: 1.3 frames/s, 1 update/s, limited by software rendering. Not shown interactive on this machine; a hardware GPU is needed to confirm it |

Sweeps run natively and are not limited by this budget. Native runs use the same chunked step with `--features parallel` (`tempestates run`): 2.6 s against 10.8 s for a 200 000-particle, 600 s run on this CPU.
