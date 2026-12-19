// Runs the baseline config under WebAssembly (Node) and compares it with the golden
// file that the native test also checks. Build first: scripts/build-wasm.sh nodejs
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import path from "node:path";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const require = createRequire(import.meta.url);
const { Simulation } = require(path.join(root, "target/wasm-node/sim_wasm.js"));

const config = readFileSync(path.join(root, "examples/v0-baseline.json"), "utf8");
const golden = JSON.parse(
  readFileSync(path.join(root, "crates/sim-core/tests/golden/v0_baseline.json"), "utf8"),
);

const sim = new Simulation(config);
while (!sim.finished()) sim.step(100);
const got = JSON.parse(sim.summary_json());

const close = (a, b) => Math.abs(a - b) <= 1e-9 * Math.max(Math.abs(b), 1);
const checks = [
  ["emitted", got.emitted === golden.emitted],
  ["fidelity", got.fidelity === golden.fidelity],
  ...[0, 1, 2].map((k) => [`mean_position[${k}]`, close(got.mean_position[k], golden.mean_position[k])]),
  ["frac_ingested", close(got.frac_ingested, golden.frac_ingested)],
  ["frac_above_cloud_base", close(got.frac_above_cloud_base, golden.frac_above_cloud_base)],
  ["max_height_m", close(got.max_height_m, golden.max_height_m)],
];
const failed = checks.filter(([, ok]) => !ok);
for (const [name, ok] of checks) console.log(`${ok ? "ok  " : "FAIL"} ${name}`);
if (failed.length) {
  console.error("WASM output does not match the native golden file");
  process.exit(1);
}
