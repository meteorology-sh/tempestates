// Runs every example to the end in a real browser, on the thread pool and on one thread,
// and checks that both summaries equal the native golden file exactly. Also runs two
// examples side by side, and drags the release marker away and back. Serve a build
// first (cd viewer && npm run build && npx vite preview --port 4173), then
//   node scripts/check-browser.mjs [base-url]
// CHROME (default google-chrome) and CHROME_FLAGS choose the browser. THREADS (default 4)
// is the pool size of the threaded run; the check fails if the page does not get it.
// Headless Chrome without a GPU needs CHROME_FLAGS="--use-angle=swiftshader
// --enable-unsafe-swiftshader" for WebGL. CASE_TIMEOUT_S (default 240) bounds each run.
import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import path from "node:path";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const base = process.argv[2] ?? "http://localhost:4173/";
const threads = Number(process.env.THREADS ?? 4);
const cases = [
  ["v0-baseline", "v0_baseline.json"],
  ["v1-wk82", "v1_wk82.json"],
  ["v1-wk82-hygroscopic", "v1_wk82_hygroscopic.json"],
  ["v1-wk82-lifecycle", "v1_wk82_lifecycle.json"],
  ["v1-wk82-downdraft", "v1_wk82_downdraft.json"],
  ["v1-maf-20250804", "v1_maf_20250804.json"],
  ["v1-maf-20250804-hrrr", "v1_maf_20250804_hrrr.json"],
];
const port = 9300 + Math.floor(Math.random() * 600);
const flags = (process.env.CHROME_FLAGS ?? "").split(" ").filter(Boolean);
const chrome = spawn(process.env.CHROME ?? "google-chrome", [
  "--headless=new", "--no-sandbox", "--window-size=1200,800", `--remote-debugging-port=${port}`, ...flags, "about:blank",
], { stdio: "ignore" });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let ws;
for (let k = 0; k < 100 && !ws; k++) {
  try {
    const page = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === "page");
    if (page) {
      ws = new WebSocket(page.webSocketDebuggerUrl);
      await new Promise((r) => ws.addEventListener("open", r));
      break;
    }
  } catch {}
  await sleep(200);
}
let id = 0;
const pending = new Map();
let thrown = "";
let consoleLines = [];
ws.addEventListener("message", (e) => {
  const m = JSON.parse(e.data);
  if (m.method === "Runtime.consoleAPICalled") {
    consoleLines.push(`${m.params.type}: ${m.params.args.map((a) => a.value ?? a.description ?? "").join(" ")}`);
  }
  if (m.method === "Log.entryAdded") consoleLines.push(`${m.params.entry.level}: ${m.params.entry.text}`);
  if (m.method === "Runtime.exceptionThrown") {
    const d = m.params.exceptionDetails;
    thrown = d.exception?.description ?? d.text ?? "exception";
  }
  if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); }
});
const send = (method, params = {}) => new Promise((r) => { const i = ++id; pending.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
const evalJs = async (expr) => (await send("Runtime.evaluate", { expression: expr, returnByValue: true })).result?.result?.value;

await send("Runtime.enable");
await send("Log.enable");
let failures = 0;
for (const [example, golden] of cases) {
  const want = JSON.parse(readFileSync(path.join(root, "crates/sim-core/tests/golden", golden), "utf8"));
  for (const th of [threads, 1]) {
    // ?t= past the end runs the whole configuration before the first frame.
    thrown = "";
    consoleLines = [];
    await send("Page.navigate", { url: `${base}?example=${example}&threads=${th}&t=1e9` });
    let got = null, engine = "", error = "";
    const deadline = Date.now() + Number(process.env.CASE_TIMEOUT_S ?? 240) * 1000;
    while (!got && !error && Date.now() < deadline) {
      await sleep(250);
      const clock = await evalJs(`document.getElementById('clock')?.textContent ?? ''`);
      error = (await evalJs(`document.getElementById('error')?.textContent ?? ''`)) || thrown;
      if (clock.includes("finished")) {
        got = JSON.parse(await evalJs(`document.getElementById('summary').textContent`));
        engine = await evalJs(`document.getElementById('engine').textContent`);
      }
    }
    const pool = th > 1 ? engine.includes(`${th} threads`) : engine.includes("1 thread");
    const ok = got !== null && pool && JSON.stringify(got) === JSON.stringify(want);
    const why = got !== null ? engine : error ? `page error: ${error}` : "timed out";
    console.log(`${ok ? "ok  " : "FAIL"} ${example} on ${th} thread(s): ${why}`);
    if (!ok) {
      failures++;
      const state = await evalJs(`JSON.stringify({ clock: document.getElementById('clock')?.textContent, engine: document.getElementById('engine')?.textContent, isolated: self.crossOriginIsolated, webgl2: !!document.createElement('canvas').getContext('webgl2') })`);
      console.log(`     page: ${state}`);
      for (const l of consoleLines.slice(-15)) console.log(`     ${l}`);
    }
  }
}
// A and B side by side in one worker: each must still equal its own golden file.
{
  const [a, b] = [cases[1], cases[4]];
  const wantA = JSON.parse(readFileSync(path.join(root, "crates/sim-core/tests/golden", a[1]), "utf8"));
  const wantB = JSON.parse(readFileSync(path.join(root, "crates/sim-core/tests/golden", b[1]), "utf8"));
  thrown = "";
  consoleLines = [];
  await send("Page.navigate", { url: `${base}?example=${a[0]}&b=${b[0]}&threads=${threads}&t=1e9` });
  let got = null, error = "";
  const deadline = Date.now() + Number(process.env.CASE_TIMEOUT_S ?? 240) * 1000;
  while (!got && !error && Date.now() < deadline) {
    await sleep(250);
    const clocks = await evalJs(`(document.getElementById('clock')?.textContent ?? '') + '|' + (document.getElementById('clock-b')?.textContent ?? '')`);
    error = (await evalJs(`document.getElementById('error')?.textContent ?? ''`)) || thrown;
    if (clocks.split("|").every((c) => c.includes("finished")))
      got = [
        JSON.parse(await evalJs(`document.getElementById('summary').textContent`)),
        JSON.parse(await evalJs(`document.getElementById('summary-b').textContent`)),
      ];
  }
  const ok = got !== null && JSON.stringify(got[0]) === JSON.stringify(wantA) && JSON.stringify(got[1]) === JSON.stringify(wantB);
  console.log(`${ok ? "ok  " : "FAIL"} ${a[0]} beside ${b[0]} (A and B) on ${threads} thread(s)${got === null ? (error ? `: page error: ${error}` : ": timed out") : ""}`);
  if (!ok) {
    failures++;
    for (const l of consoleLines.slice(-15)) console.log(`     ${l}`);
  }
}

// Drag the release marker: the run restarts from the new release and re-runs to the end;
// going back to the example's release must then give the golden summary again.
{
  const [example, golden] = cases[1];
  const want = JSON.stringify(JSON.parse(readFileSync(path.join(root, "crates/sim-core/tests/golden", golden), "utf8")));
  thrown = "";
  consoleLines = [];
  await send("Page.navigate", { url: `${base}?example=${example}&threads=${threads}&t=1e9` });
  const deadline = Date.now() + Number(process.env.CASE_TIMEOUT_S ?? 240) * 1000;
  const page = () => evalJs(`JSON.stringify({ clock: document.getElementById('clock').textContent, rel: ['rel-x', 'rel-y', 'rel-z'].map((i) => document.getElementById(i).value).join(','), summary: document.getElementById('summary').textContent })`).then(JSON.parse);
  // Wait until the page shows a finished run whose release differs from `prev`'s.
  async function settle(prev) {
    while (Date.now() < deadline && !thrown) {
      await sleep(250);
      const p = await page();
      if (p.clock.includes("finished") && p.summary && (!prev || (p.rel !== prev.rel && p.summary !== prev.summary))) return p;
    }
    return null;
  }
  const first = await settle();
  let ok = first !== null && JSON.stringify(JSON.parse(first.summary)) === want;
  let moved = null, back = null;
  if (ok) {
    const at = await evalJs(`window.__releaseScreen('a')`);
    const mouse = (type, x, y) => send("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mouseReleased" ? 0 : 1, clickCount: 1 });
    await mouse("mouseMoved", at[0], at[1]);
    await mouse("mousePressed", at[0], at[1]);
    for (let k = 1; k <= 8; k++) await mouse("mouseMoved", at[0] + 12 * k, at[1] + 4 * k);
    await mouse("mouseReleased", at[0] + 96, at[1] + 32);
    moved = await settle(first);
    ok = moved !== null && JSON.stringify(JSON.parse(moved.summary)) !== want;
  }
  if (ok) {
    await evalJs(`document.getElementById('rel-restore').click()`);
    back = await settle(moved);
    ok = back !== null && back.rel === first.rel && JSON.stringify(JSON.parse(back.summary)) === want;
  }
  const what = moved ? `release ${first.rel} -> ${moved.rel} -> ${back?.rel ?? "?"}` : thrown ? `page error: ${thrown}` : "did not move";
  console.log(`${ok ? "ok  " : "FAIL"} ${example}: drag the release marker and back (${what})`);
  if (!ok) {
    failures++;
    for (const l of consoleLines.slice(-15)) console.log(`     ${l}`);
  }
}

ws.close();
chrome.kill();
if (failures) {
  console.error("browser runs do not match the native golden files");
  process.exit(1);
}
