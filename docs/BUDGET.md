# Particle budget

The proposal (§5) asks for interactive runs of 10⁵ to 10⁶ particles, "measured on a stated reference machine, not assumed". This file states the machine and the measurement. Rerun both scripts after any change to the engine's inner loop or to the renderer.

## Reference machine

| | |
|---|---|
| CPU | AMD Ryzen 3 7320C (4 cores, 8 threads) |
| Memory | 6.4 GiB visible to the Linux container |
| OS | ChromeOS Linux container (Crostini), kernel 6.6 |
| Browser | Chrome 152, headless |
| WebGL | ANGLE on SwiftShader (software). The container exposes no hardware GPU to headless Chrome |
| Node | 24.15 (engine-only benchmark) |
| Engine | Single-threaded WebAssembly, the build the viewer loads |

This is a low-end laptop with software rendering, so it is a floor. A machine with a hardware GPU draws faster. The engine step does not change with the GPU, and above about 10⁵ particles it is the larger cost.

## Method

**`scripts/bench-viewer.mjs`** drives the real viewer through the Chrome DevTools protocol. It opens `?example=…&particles=N&bench=12` for each case. Before timing, the viewer runs untimed to the end of the burn, so every particle is in the air. It then plays one step per frame for 12 s, after 1.5 s of warm-up, and times each frame:
- **step:** the engine's step
- **upload:** position and colour export from WebAssembly, plus the buffer upload
- **draw:** the draw, waited for with `gl.finish`
- **summary:** the summary JSON, rebuilt every 250 ms
- **frame:** the requestAnimationFrame interval

The **frame** interval is the number that matters: it includes the compositor, which does the software raster here. Medians are reported.

**`scripts/bench-engine.mjs`** times the same WebAssembly build under Node with no rendering.

```sh
cd viewer && npm run build && npx vite preview --port 4173 &
node scripts/bench-viewer.mjs http://localhost:4173/
scripts/build-wasm.sh nodejs && node scripts/bench-engine.mjs
```

## Result

Browser, one simulation step (2 s of model time) per frame:

| Example | Particles | Frame (ms) | Frames/s | Step (ms) | Upload (ms) | Summary (ms) |
|---|---|---|---|---|---|---|
| `v0-baseline` | 10 000 | 16.7 | 60 | 4.6 | 0.4 | 0.5 |
| | 30 000 | 33.3 | 30 | 11.6 | 0.9 | 1.4 |
| | 100 000 | 100 | 10 | 35.9 | 2.9 | 4.5 |
| | 300 000 | 300 | 3.3 | 105 | 11.3 | 13.1 |
| | 1 000 000 | 30 700 | 0.03 | 347 | 34.2 | 44.8 |
| `v1-wk82` | 10 000 | 16.7 | 60 | 4.8 | 0.5 | 0.9 |
| | 30 000 | 33.3 | 30 | 12.5 | 0.9 | 1.7 |
| | 100 000 | 100 | 10 | 40.0 | 3.3 | 5.3 |
| | 300 000 | 317 | 3.2 | 115 | 10.8 | 15.6 |
| | 1 000 000 | 32 700 | 0.03 | 377 | 50.1 | 54.6 |

The draw call measured 0.5–0.7 ms at every count. The software raster happens in the compositor and shows up only in the frame interval. Up to 10⁵ particles it roughly doubles the CPU time (step plus upload plus summary). At 10⁶ particles frames take about 30 s, so the run is not interactive.

Engine alone (Node, same build): 0.35 µs per particle-step for V0 and 0.38–0.41 µs for V1, linear in the particle count. A step of 10⁵ particles takes 36–40 ms whatever the GPU. Native code takes about 0.2 µs per particle-step.

## Budget on this machine

| Target | Particles |
|---|---|
| Smooth (30 frames/s, one step per frame) | 3 × 10⁴ |
| Usable (10 frames/s) | 10⁵ |
| Proposal's upper target | 10⁶: not met (0.03 frames/s) |

The examples use 10 000 to 36 000 particles and run at 30 to 60 frames/s here. The proposal's range is met only at its lower end, and only at 10 frames/s. There are three ways up, none of them built:
1. Threads and SIMD for the WebAssembly engine. The dev and preview servers already send the cross-origin isolation headers threads need.
2. Decouple stepping from drawing, so the view stays responsive while the engine catches up.
3. A hardware GPU, which removes the software-raster share but not the engine share.

Sweeps run natively and are not limited by this budget.
