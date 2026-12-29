// Runs each example config under WebAssembly (Node) and compares it with the golden
// file that the native test also checks. Build first: scripts/build-wasm.sh nodejs
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import path from "node:path";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const require = createRequire(import.meta.url);
const { Simulation, Recommender, sweep_run_config } = require(path.join(root, "target/wasm-node/sim_wasm.js"));

const cases = [
  ["examples/v0-baseline.json", "crates/sim-core/tests/golden/v0_baseline.json"],
  ["examples/v1-wk82.json", "crates/sim-core/tests/golden/v1_wk82.json"],
  ["examples/v1-wk82-hygroscopic.json", "crates/sim-core/tests/golden/v1_wk82_hygroscopic.json"],
  ["examples/v1-wk82-lifecycle.json", "crates/sim-core/tests/golden/v1_wk82_lifecycle.json"],
  ["examples/v1-wk82-downdraft.json", "crates/sim-core/tests/golden/v1_wk82_downdraft.json"],
  ["examples/v1-texas.json", "crates/sim-core/tests/golden/v1_texas.json"],
  ["examples/v1-texas-strong.json", "crates/sim-core/tests/golden/v1_texas_strong.json"],
  ["examples/v1-texas-narrow.json", "crates/sim-core/tests/golden/v1_texas_narrow.json"],
  ["examples/v1-texas-downdraft.json", "crates/sim-core/tests/golden/v1_texas_downdraft.json"],
  ["examples/v1-texas-growing.json", "crates/sim-core/tests/golden/v1_texas_growing.json"],
  ["examples/v1-texas-dying.json", "crates/sim-core/tests/golden/v1_texas_dying.json"],
  ["examples/v1-texas-elevated.json", "crates/sim-core/tests/golden/v1_texas_elevated.json"],
  ["examples/v1-texas-no-updraft.json", "crates/sim-core/tests/golden/v1_texas_no_updraft.json"],
  ["examples/v1-texas-modest.json", "crates/sim-core/tests/golden/v1_texas_modest.json"],
  ["examples/v1-texas-new-cell.json", "crates/sim-core/tests/golden/v1_texas_new_cell.json"],
  ["examples/v1-maf-20250804.json", "crates/sim-core/tests/golden/v1_maf_20250804.json"],
  ["examples/v1-maf-20250804-hrrr.json", "crates/sim-core/tests/golden/v1_maf_20250804_hrrr.json"],
];

const close = (a, b) => Math.abs(a - b) <= 1e-9 * Math.max(Math.abs(b), 1);
let failures = 0;
for (const [configPath, goldenPath] of cases) {
  const config = readFileSync(path.join(root, configPath), "utf8");
  const golden = JSON.parse(readFileSync(path.join(root, goldenPath), "utf8"));
  const sim = new Simulation(config);
  while (!sim.finished()) sim.step(100);
  const got = JSON.parse(sim.summary_json());

  const checks = [
    ["emitted", got.emitted === golden.emitted],
    ["fidelity", got.fidelity === golden.fidelity],
    ...[0, 1, 2].map((k) => [`mean_position[${k}]`, close(got.mean_position[k], golden.mean_position[k])]),
    ["frac_ingested", close(got.frac_ingested, golden.frac_ingested)],
    ["frac_above_cloud_base", close(got.frac_above_cloud_base, golden.frac_above_cloud_base)],
    ["max_height_m", close(got.max_height_m, golden.max_height_m)],
    ["cloud_base_m", close(got.cloud_base_m, golden.cloud_base_m)],
    ["fate.in_updraft", close(got.fate.in_updraft, golden.fate.in_updraft)],
    ["v1 presence", (got.v1 === undefined) === (golden.v1 === undefined)],
  ];
  if (golden.v1) {
    const [g, w] = [got.v1, golden.v1];
    checks.push(
      ["v1.lcl_m", close(g.lcl_m, w.lcl_m)],
      ["v1.frac_reached_window", close(g.frac_reached_window, w.frac_reached_window)],
      // No particle reached the window: no quantiles, in both.
      w.time_to_window_s
        ? ["v1.time_to_window_s.p50", close(g.time_to_window_s?.p50, w.time_to_window_s.p50)]
        : ["v1.time_to_window_s absent", g.time_to_window_s == null],
    );
    if (w.agi) {
      checks.push(
        ["v1.agi.activated_total.o24", close(g.agi.activated_total.o24, w.agi.activated_total.o24)],
        ["v1.agi.activated_total.m25", close(g.agi.activated_total.m25, w.agi.activated_total.m25)],
      );
      if (w.agi.ice_nuclei)
        checks.push(
          ["v1.agi.ice_nuclei.total", close(g.agi.ice_nuclei?.total, w.agi.ice_nuclei.total)],
          ["v1.agi.ice_nuclei.peak_per_litre", close(g.agi.ice_nuclei?.peak_per_litre, w.agi.ice_nuclei.peak_per_litre)],
        );
      else checks.push(["v1.agi.ice_nuclei absent", g.agi.ice_nuclei == null]);
    } else checks.push(["v1.agi absent", g.agi === undefined]);
  }
  checks.push(["aerosol presence", (got.aerosol === undefined) === (golden.aerosol === undefined)]);
  if (golden.aerosol) {
    checks.push(
      ["aerosol.total", close(got.aerosol.total, golden.aerosol.total)],
      ["aerosol.peak_per_cm3", close(got.aerosol.peak_per_cm3, golden.aerosol.peak_per_cm3)],
      ["aerosol.mean_per_cm3", close(got.aerosol.mean_per_cm3, golden.aerosol.mean_per_cm3)],
    );
  }
  const gs = got.sinks, ws = golden.sinks;
  checks.push(
    ["sinks.anvil", close(gs.anvil, ws.anvil)],
    ["sinks.flank", close(gs.flank, ws.flank)],
    ["sinks.downdraft presence", (gs.downdraft == null) === (ws.downdraft == null)],
  );
  if (ws.ever_in_downdraft != null) {
    checks.push(
      ["sinks.ever_in_downdraft", close(gs.ever_in_downdraft, ws.ever_in_downdraft)],
      ["sinks.outflow", close(gs.outflow, ws.outflow)],
    );
  }
  const gl = got.lifecycle, wl = golden.lifecycle;
  checks.push(["lifecycle presence", (gl === undefined) === (wl === undefined)]);
  if (wl) {
    checks.push(
      ["lifecycle.frac_ingested_first_half_life", close(gl.frac_ingested_first_half_life, wl.frac_ingested_first_half_life)],
      ["lifecycle.age_at_ingestion_s.p50", close(gl.age_at_ingestion_s.p50, wl.age_at_ingestion_s.p50)],
    );
  }
  const gc = got.ccn_increment, wc = golden.ccn_increment;
  checks.push(["ccn_increment presence", (gc === undefined) === (wc === undefined)]);
  if (wc) {
    checks.push(
      ["ccn_increment.frac_entered_cloud", close(gc.frac_entered_cloud, wc.frac_entered_cloud)],
      ["ccn_increment.at_entry_per_cm3.p50", close(gc.at_entry_per_cm3.p50, wc.at_entry_per_cm3.p50)],
      ["ccn_increment.at_entry_max_per_cm3", close(gc.at_entry_max_per_cm3, wc.at_entry_max_per_cm3)],
    );
  }
  console.log(configPath);
  for (const [name, ok] of checks) {
    console.log(`  ${ok ? "ok  " : "FAIL"} ${name}`);
    if (!ok) failures++;
  }
  sim.free();
}
// The operator's answer: the small Midland case in WebAssembly, in uneven steps, against
// the golden recommendation the native test checks.
{
  const dir = "crates/sim-core/tests/golden";
  const caseJson = readFileSync(path.join(root, dir, "recommend_small.case.json"), "utf8");
  const want = JSON.parse(readFileSync(path.join(root, dir, "recommend_small.json"), "utf8"));
  const rec = new Recommender(caseJson);
  while (!rec.advance(13));
  const got = JSON.parse(rec.result_json());
  rec.free();
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
  const checks = [
    ["decision", got.decision === want.decision],
    ["release", same(got.release, want.release)],
    ["expected", same(got.expected, want.expected)],
    ["margins", same(got.margins, want.margins)],
    ["offsets", same(got.offsets, want.offsets)],
    ["member_best", same(got.member_best, want.member_best)],
    ["grid.share", same(got.grid.share, want.grid.share)],
    ["grid.expected", same(got.grid.expected, want.grid.expected)],
    ...want.choices.map((c, i) => [`choice ${c.id}`, same(got.choices[i].position, c.position) && same(got.choices[i].expected, c.expected) && (c.time_to_half_s == null ? got.choices[i].time_to_half_s == null : close(got.choices[i].time_to_half_s.median, c.time_to_half_s.median))]),
    ["text", same(got.text, want.text)],
  ];
  console.log(`${dir}/recommend_small.case.json (recommendation)`);
  for (const [name, ok] of checks) {
    console.log(`  ${ok ? "ok  " : "FAIL"} ${name}`);
    if (!ok) failures++;
  }
}
// The viewer's "open in 3D" path: rebuild a map's runs in WebAssembly from the spec
// embedded in the committed map, and check they reproduce the native per-point mean.
for (const mapPath of [
  "examples/maps/sweep-v1-wk82.map.json",
  "examples/maps/sweep-v1-wk82-hygroscopic.map.json",
  "examples/maps/sweep-v1-wk82-lifecycle.map.json",
  "examples/maps/sweep-v1-wk82-downdraft.map.json",
  "examples/maps/sweep-v1-maf-20250804.map.json",
  "examples/maps/sweep-v1-maf-20250804-hrrr.map.json",
  "examples/maps/sweep-v1-maf-20250804-fine.map.json",
]) {
  const map = JSON.parse(readFileSync(path.join(root, mapPath), "utf8"));
  const spec = JSON.stringify(map.spec);
  const perAge = map.x.length * map.y.length * map.z.length;
  const nAges = map.cloud_age_s ? map.cloud_age_s.length : 1;
  console.log(`${mapPath} (runs rebuilt from the embedded spec)`);
  // z = 200 m, y = 0, x = +4 km, at the first and the last cloud age.
  for (const point of new Set([4 * 9 + 6, (nAges - 1) * perAge + 4 * 9 + 6])) {
    const vals = [];
    for (let m = 0; m < map.spec.members; m++) {
      const sim = new Simulation(sweep_run_config(spec, point, m));
      while (!sim.finished()) sim.step(100);
      vals.push(JSON.parse(sim.summary_json()).frac_ingested);
      sim.free();
    }
    const mean = vals.reduce((a, b) => a + b, 0) / vals.length;
    const ok = close(mean, map.metrics.frac_ingested.mean[point]);
    console.log(`  ${ok ? "ok  " : "FAIL"} frac_ingested mean at point ${point}`);
    if (!ok) failures++;
  }
}

if (failures) {
  console.error("WASM output does not match the native golden files");
  process.exit(1);
}
