// Engine-only particle budget under WebAssembly (Node, single thread, the same build
// the viewer loads). For each example and particle count: step until every particle is
// emitted (untimed), then time steps, the position and attribute export the viewer
// does every frame, and one summary. Build first: scripts/build-wasm.sh nodejs
// Usage: node scripts/bench-engine.mjs [counts...]   (default 1e4 3e4 1e5 3e5 1e6)
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import os from "node:os";
import path from "node:path";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const require = createRequire(import.meta.url);
const { Simulation } = require(path.join(root, "target/wasm-node/sim_wasm.js"));

const counts = process.argv.slice(2).map(Number);
if (!counts.length) counts.push(1e4, 3e4, 1e5, 3e5, 1e6);
const examples = ["v0-baseline", "v1-wk82"];
const median = (v) => [...v].sort((a, b) => a - b)[Math.floor(v.length / 2)];

console.log(`# ${os.cpus()[0].model}, ${os.cpus().length} logical CPUs, ${(os.totalmem() / 2 ** 30).toFixed(1)} GiB, Node ${process.version}`);
console.log("example\tparticles\tstep_ms\texport_ms\tframe_ms\tsummary_ms");
for (const name of examples) {
  for (const n of counts) {
    const cfg = JSON.parse(readFileSync(path.join(root, `examples/${name}.json`), "utf8"));
    cfg.particles = n;
    const sim = new Simulation(JSON.stringify(cfg));
    while (sim.time() < cfg.source.burn_duration + cfg.dt) sim.step(1);
    const steps = [], exports = [];
    const reps = n >= 3e5 ? 10 : 30;
    for (let k = 0; k < reps; k++) {
      let t = performance.now();
      sim.step(1);
      steps.push(performance.now() - t);
      t = performance.now();
      sim.positions();
      sim.attribute("height");
      exports.push(performance.now() - t);
    }
    let t = performance.now();
    sim.summary_json();
    const summary = performance.now() - t;
    sim.free();
    const s = median(steps), e = median(exports);
    console.log(`${name}\t${n}\t${s.toFixed(1)}\t${e.toFixed(1)}\t${(s + e).toFixed(1)}\t${summary.toFixed(0)}`);
  }
}
