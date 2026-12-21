// Viewer particle budget in a real browser. The simulation steps in a worker (on a thread
// pool when the page is cross-origin isolated), so drawing and stepping are timed apart:
// frame_ms is the display interval, update_ms the interval between new particle states.
// Serve a build first (cd viewer && npm run build && npx vite preview --port 4173), then
//   node scripts/bench-viewer.mjs [base-url] [counts...]
// CHROME (default google-chrome) and CHROME_FLAGS (extra flags, space-separated) choose
// the browser and its GL backend; the result states the WebGL renderer it got.
// BENCH_THREADS (space-separated, default "1 8") sets the thread counts to compare.
import { spawn } from "node:child_process";

const args = process.argv.slice(2);
const base = args[0]?.startsWith("http") ? args.shift() : "http://localhost:4173/";
const counts = args.length ? args.map(Number) : [1e4, 3e4, 1e5, 3e5, 1e6];
const examples = (process.env.BENCH_EXAMPLES ?? "v0-baseline v1-wk82").split(" ");
const seconds = Number(process.env.BENCH_SECONDS ?? 12);
const threadCounts = (process.env.BENCH_THREADS ?? "1 8").split(" ").map(Number);
const port = 9300 + Math.floor(Math.random() * 600);
const flags = (process.env.CHROME_FLAGS ?? "").split(" ").filter(Boolean);
const chrome = spawn(process.env.CHROME ?? "google-chrome", [
  "--headless=new", "--no-sandbox", "--window-size=1500,950", `--remote-debugging-port=${port}`, ...flags, "about:blank",
], { stdio: "ignore" });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// Attach the open listener in the same tick the socket is made, or the event is missed.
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
ws.addEventListener("message", (e) => {
  const m = JSON.parse(e.data);
  if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); }
});
const send = (method, params = {}) => new Promise((r) => { const i = ++id; pending.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
const evalJs = async (expr) => (await send("Runtime.evaluate", { expression: expr, returnByValue: true })).result?.result?.value;

console.log("example\tparticles\tthreads\tframe_ms\tfps\tdraw_ms\tupdate_ms\tupdates_per_s\tstep_ms\tupload_ms\tsummary_ms");
let info = null;
for (const ex of examples) {
  for (const n of counts) for (const th of threadCounts) {
    await send("Page.navigate", { url: `${base}research.html?example=${ex}&particles=${n}&colour=height&bench=${seconds}&threads=${th}` });
    let r = null;
    for (let k = 0; k < 1200 && !r; k++) {
      await sleep(250);
      r = await evalJs("window.__bench ?? null");
    }
    if (!r) { console.log(`${ex}\t${n}\t${th}\ttimed out`); continue; }
    info ??= r;
    const f = (v) => (Number.isFinite(v) ? v.toFixed(1) : "-");
    if (process.env.BENCH_VERBOSE) console.log(JSON.stringify(r));
    const engine = r.threaded ? r.threads : 1;
    console.log(`${ex}\t${n}\t${engine}\t${f(r.frame_ms)}\t${f(1000 / r.frame_ms)}\t${f(r.draw_ms)}\t${f(r.update_ms)}\t${f(1000 / r.update_ms)}\t${f(r.step_ms)}\t${f(r.upload_ms)}\t${f(r.summary_ms)}`);
  }
}
if (info) console.log(`# WebGL renderer: ${info.renderer}; canvas ${info.canvas.join("x")} at DPR ${info.device_pixel_ratio}; ${info.user_agent}`);
ws.close();
chrome.kill();
