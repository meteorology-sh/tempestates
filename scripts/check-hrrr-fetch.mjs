#!/usr/bin/env node
// Reads the Midland HRRR column (2025-08-04 00 UTC analysis) from NOAA's archive on AWS the
// way the operator page does (viewer/src/hrrr.ts and the engine's GRIB2 reader, from the
// Node WebAssembly build), and checks it against the column eccodes wrote
// (crates/data-prep/tests/data/hrrr-2025080400-f00-midland.tsv), line for line. Needs the
// network and `scripts/build-wasm.sh nodejs`.
//
//   node scripts/check-hrrr-fetch.mjs

import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import path from "node:path";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const require = createRequire(import.meta.url);
const { HrrrColumn, hrrr_case } = require(path.join(root, "target/wasm-node/sim_wasm.js"));
const { findCycle, readColumn } = await import(path.join(root, "viewer/src/hrrr.ts"));

const want = readFileSync(path.join(root, "crates/data-prep/tests/data/hrrr-2025080400-f00-midland.tsv"), "utf8");
const t0 = performance.now();
const { cycle, rows } = await findCycle(new Date("2025-08-04T00:00:00Z"));
if (cycle.fhour !== 0 || cycle.label !== "2025-08-04T00") throw new Error(`cycle ${cycle.label} f${cycle.fhour}`);
const col = new HrrrColumn(cycle.url, cycle.label, cycle.fhour, 31.9425, -102.1891);
let fileBytes = 0;
for (const r of rows) if (HrrrColumn.wants(r.name, r.level) && r.end != null) fileBytes += r.end - r.start + 1;
const stats = await readColumn(cycle, rows, col, (n, l) => HrrrColumn.wants(n, l));
const got = col.tsv();
const s = ((performance.now() - t0) / 1000).toFixed(1);
const a = got.split("\n"), b = want.split("\n");
let bad = 0;
for (let i = 0; i < Math.max(a.length, b.length); i++) {
  if (a[i] !== b[i]) {
    if (bad++ < 10) console.log(`line ${i + 1}:\n  page    ${a[i]}\n  eccodes ${b[i]}`);
  }
}
const mb = (n) => (n / 1e6).toFixed(1);
console.log(
  `${stats.records} records, ${stats.requests} requests, ${mb(stats.bytes)} MB of ${mb(fileBytes)} MB in the records, ${s} s; ` +
    `${bad ? `${bad} lines differ` : "the column matches eccodes line for line"}`,
);
const name = "HRRR analysis at Midland, 2025-08-04 00 UTC";
const template = readFileSync(path.join(root, "examples/cases/maf-20250804.case.json"), "utf8");
const fromPage = hrrr_case(template, got, name);
const fromFixture = hrrr_case(template, want, name);
console.log(fromPage === fromFixture ? "the case built from it matches the case built from the eccodes column" : "the cases differ");
process.exit(bad || fromPage !== fromFixture ? 1 : 0);
