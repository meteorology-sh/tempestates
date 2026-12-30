// Runs every example to the end in a real browser (the research view), on the thread pool
// and on one thread, and checks that both summaries equal the native golden file exactly.
// On the operator page it computes the example answers and checks them against the
// committed native answers, and checks the Advanced comparison. Also runs two
// examples side by side, drags the release marker away and back, and reads a cell of the
// example dose field against the file. With HRRR=1 it also reads the Midland HRRR column
// on the operator page from NOAA's archive (network) and compares it with eccodes'. Serve a build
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
  ["v1-texas", "v1_texas.json"],
  ["v1-texas-strong", "v1_texas_strong.json"],
  ["v1-texas-narrow", "v1_texas_narrow.json"],
  ["v1-texas-downdraft", "v1_texas_downdraft.json"],
  ["v1-texas-growing", "v1_texas_growing.json"],
  ["v1-texas-dying", "v1_texas_dying.json"],
  ["v1-texas-elevated", "v1_texas_elevated.json"],
  ["v1-texas-no-updraft", "v1_texas_no_updraft.json"],
  ["v1-texas-modest", "v1_texas_modest.json"],
  ["v1-texas-new-cell", "v1_texas_new_cell.json"],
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
const clockTime = (p) => Number(/t = (\d+)/.exec(p.clock)?.[1] ?? NaN);
// A run that is playing from the start, not sought to a later time.
const fromStart = (p) => !p.clock.includes("finished") && clockTime(p) < 600;
// The time slider, moved to the end.
const seekEnd = () => evalJs(`(() => { const s = document.getElementById('scrub'); s.value = s.max; s.dispatchEvent(new Event('change')); })()`);

await send("Runtime.enable");
await send("Log.enable");
let failures = 0;
for (const [example, golden] of cases) {
  const want = JSON.parse(readFileSync(path.join(root, "crates/sim-core/tests/golden", golden), "utf8"));
  for (const th of [threads, 1]) {
    // ?t= past the end runs the whole configuration before the first frame.
    thrown = "";
    consoleLines = [];
    await send("Page.navigate", { url: `${base}research.html?example=${example}&threads=${th}&t=1e9` });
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
  await send("Page.navigate", { url: `${base}research.html?example=${a[0]}&b=${b[0]}&threads=${threads}&t=1e9` });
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
  // The scenario table marks the rows where B differs from A: the downdraft, and B's
  // smaller particle count.
  const differs = await evalJs(`[...document.querySelectorAll('#scenario-table tr.differs th')].map((t) => t.textContent).join(',')`);
  const ok = got !== null && JSON.stringify(got[0]) === JSON.stringify(wantA) && JSON.stringify(got[1]) === JSON.stringify(wantB) && differs === "Updraft,Run";
  console.log(`${ok ? "ok  " : "FAIL"} ${a[0]} beside ${b[0]} (A and B) on ${threads} thread(s); rows that differ: ${differs}${got === null ? (error ? `: page error: ${error}` : ": timed out") : ""}`);
  if (!ok) {
    failures++;
    for (const l of consoleLines.slice(-15)) console.log(`     ${l}`);
  }
}

// Drag the release marker: the run plays from t = 0 with the new release, and is sought to
// the end; going back to the example's release must then give the golden summary again.
{
  const [example, golden] = cases[1];
  const want = JSON.stringify(JSON.parse(readFileSync(path.join(root, "crates/sim-core/tests/golden", golden), "utf8")));
  thrown = "";
  consoleLines = [];
  await send("Page.navigate", { url: `${base}research.html?example=${example}&threads=${threads}&t=1e9` });
  const deadline = Date.now() + Number(process.env.CASE_TIMEOUT_S ?? 240) * 1000;
  const page = () => evalJs(`JSON.stringify({ clock: document.getElementById('clock').textContent, rel: ['rel-x', 'rel-y', 'rel-z'].map((i) => document.getElementById(i).value).join(','), summary: document.getElementById('summary').textContent })`).then(JSON.parse);
  // The finished run. With `prev`, the release has moved since: the run must first play from
  // the start, and is then sought to the end.
  async function settle(prev) {
    let restarted = !prev;
    while (Date.now() < deadline && !thrown) {
      await sleep(250);
      const p = await page();
      if (!restarted) {
        if (p.rel === prev.rel || !fromStart(p)) continue;
        restarted = true;
        await seekEnd();
      } else if (p.clock.includes("finished") && p.summary && p.summary !== prev?.summary) return p;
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

// The top view: drag the flare into the updraft. The release moves there, the run plays from
// t = 0, and by the end the updraft takes in nearly all of it; back gives the golden again.
{
  const [example, golden] = cases[5];
  const want = JSON.stringify(JSON.parse(readFileSync(path.join(root, "crates/sim-core/tests/golden", golden), "utf8")));
  thrown = "";
  consoleLines = [];
  await send("Page.navigate", { url: `${base}research.html?example=${example}&threads=${threads}&t=1e9` });
  const deadline = Date.now() + Number(process.env.CASE_TIMEOUT_S ?? 240) * 1000;
  const page = () => evalJs(`JSON.stringify({ clock: document.getElementById('clock').textContent, rel: ['rel-x', 'rel-y', 'rel-z'].map((i) => document.getElementById(i).value).join(','), readout: document.getElementById('plan-readout').textContent, summary: document.getElementById('summary').textContent })`).then(JSON.parse);
  // The finished run. With `prev`, the release has moved since: the run must first play from
  // the start, and is then sought to the end.
  async function settle(prev) {
    let restarted = !prev;
    while (Date.now() < deadline && !thrown) {
      await sleep(250);
      const p = await page();
      if (!restarted) {
        if (p.rel === prev.rel || !fromStart(p)) continue;
        restarted = true;
        await seekEnd();
      } else if (p.clock.includes("finished") && p.summary && p.summary !== prev?.summary) return p;
    }
    return null;
  }
  const first = await settle();
  let ok = first !== null && JSON.stringify(JSON.parse(first.summary)) === want;
  let moved = null, back = null;
  if (ok) {
    const from = await evalJs(`window.__planRelease()`);
    const to = await evalJs(`window.__planAt(0.5, 0.5)`);
    const mouse = (type, x, y) => send("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mouseReleased" ? 0 : 1, clickCount: 1 });
    await mouse("mouseMoved", from[0], from[1]);
    await mouse("mousePressed", from[0], from[1]);
    for (let k = 1; k <= 6; k++) await mouse("mouseMoved", from[0] + ((to[0] - from[0]) * k) / 6, from[1] + ((to[1] - from[1]) * k) / 6);
    await mouse("mouseReleased", to[0], to[1]);
    moved = await settle(first);
    const [x, y] = (moved?.rel ?? "").split(",").map(Number);
    ok = moved !== null && Math.abs(x - 0.5) <= 0.1 && Math.abs(y - 0.5) <= 0.1 && moved.readout === "Δx +0.5 km  Δy +0.5 km" && JSON.parse(moved.summary).frac_ingested >= 0.9;
  }
  if (ok) {
    await evalJs(`document.getElementById('rel-restore').click()`);
    back = await settle(moved);
    ok = back !== null && back.rel === first.rel && JSON.stringify(JSON.parse(back.summary)) === want;
  }
  const what = moved ? `release ${first.rel} -> ${moved.rel}, taken in ${JSON.parse(moved.summary).frac_ingested} -> ${back?.rel ?? "?"}` : thrown ? `page error: ${thrown}` : "did not move";
  console.log(`${ok ? "ok  " : "FAIL"} ${example}: drag the flare into the updraft in the top view and back (${what})`);
  if (!ok) {
    failures++;
    for (const l of consoleLines.slice(-15)) console.log(`     ${l}`);
  }
}

// One flare for A and B: dragging it in A's top view moves B's too and plays both from the
// start. A new scenario keeps the flare where it is and plays from the start; at the end the
// transport says Reset.
{
  thrown = "";
  consoleLines = [];
  await send("Page.navigate", { url: `${base}research.html?example=v1-texas&b=v1-texas-dying&threads=${threads}&t=1e9` });
  // Each wait has its own time limit: a run played to the end takes most of one.
  const limitMs = Number(process.env.CASE_TIMEOUT_S ?? 240) * 1000;
  // Null until the page has its configurations (the boxes are empty while it loads).
  const page = () =>
    evalJs(`(() => { try { return JSON.stringify({ clock: document.getElementById('clock').textContent, play: document.getElementById('play').textContent, a: JSON.parse(document.getElementById('config').value).source.position, b: JSON.parse(document.getElementById('config-b').value || 'null')?.source.position ?? null, scenario: document.getElementById('example').value }); } catch { return 'null'; } })()`).then((t) => (typeof t === "string" ? JSON.parse(t) : null));
  async function until(test, ms = limitMs) {
    const deadline = Date.now() + ms;
    while (Date.now() < deadline && !thrown) {
      await sleep(250);
      const p = await page();
      if (p && test(p)) return p;
    }
    return null;
  }
  // Both runs finished: the transport says Reset.
  const first = await until((p) => p.clock.includes("finished") && p.play === "Reset");
  let ok = first !== null;
  let moved = null, playingFromStart = null, ended = null, reset = null;
  if (ok) {
    const from = await evalJs(`window.__planRelease()`);
    const to = await evalJs(`window.__planAt(-2, 0)`);
    const mouse = (type, x, y) => send("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mouseReleased" ? 0 : 1, clickCount: 1 });
    await mouse("mouseMoved", from[0], from[1]);
    await mouse("mousePressed", from[0], from[1]);
    for (let k = 1; k <= 6; k++) await mouse("mouseMoved", from[0] + ((to[0] - from[0]) * k) / 6, from[1] + ((to[1] - from[1]) * k) / 6);
    await mouse("mouseReleased", to[0], to[1]);
    moved = await until((p) => fromStart(p) && p.play === "Pause" && JSON.stringify(p.a) !== JSON.stringify(first.a));
    ok = moved !== null && JSON.stringify(moved.a) === JSON.stringify(moved.b) && Math.abs(moved.a[0] + 2000) <= 100 && Math.abs(moved.a[1]) <= 100;
  }
  if (ok) {
    // To the end again, so that the next restart shows.
    await seekEnd();
    ok = (await until((p) => p.clock.includes("finished") && p.play === "Reset")) !== null;
  }
  if (ok) {
    await evalJs(`(() => { const s = document.getElementById('example'); s.value = 'v1-texas-modest'; s.dispatchEvent(new Event('change')); })()`);
    playingFromStart = await until((p) => p.scenario === "v1-texas-modest" && fromStart(p) && p.play === "Pause");
    ok = playingFromStart !== null && JSON.stringify(playingFromStart.a) === JSON.stringify(moved.a) && JSON.stringify(playingFromStart.b) === JSON.stringify(moved.a);
  }
  if (ok) {
    // A's clock can say finished a frame before B's run ends; the button turns to Reset
    // once both have.
    // Playing 30 model minutes of two runs takes about the limit on a CI runner; allow more.
    ended = await until((p) => p.clock.includes("finished") && p.play === "Reset", 3 * limitMs);
    ok = ended !== null;
  }
  if (ok) {
    await evalJs(`document.getElementById('play').click()`);
    reset = await until(fromStart);
    ok = reset !== null && reset.play === "Pause";
  }
  const what = !first ? (thrown ? `page error: ${thrown}` : "the transport never said Reset") : !moved ? "drag did not move the flare" : `A ${moved.a} B ${moved.b}; after the switch ${playingFromStart ? `t = ${clockTime(playingFromStart)} s, flare ${playingFromStart.a}` : "?"}; end ${ended?.play ?? "?"}; reset ${reset ? `t = ${clockTime(reset)} s` : "?"}`;
  console.log(`${ok ? "ok  " : "FAIL"} one flare for A and B, a new scenario keeps it and plays from the start, Reset at the end (${what})`);
  if (!ok) {
    failures++;
    for (const l of consoleLines.slice(-15)) console.log(`     ${l}`);
  }
}

// The drone toggle under the top view: Stationary stops the drone over the ground and plays
// the run from the start; Following brings back the example's configuration. The toolbar keeps
// its width from the start of a run to its end, and the page says what the drone does (the
// configuration changes on the click, the texts when the new run has loaded, so wait for them).
{
  const example = "v1-texas-growing";
  const motion = JSON.parse(readFileSync(path.join(root, `examples/${example}.json`), "utf8")).storm.motion;
  thrown = "";
  consoleLines = [];
  await send("Page.navigate", { url: `${base}research.html?example=${example}&threads=${threads}&particles=1000` });
  const page = () => evalJs(`(() => { const v = document.getElementById('config')?.value; return v ? JSON.stringify({ clock: document.getElementById('clock').textContent, bar: document.getElementById('transport').offsetWidth, slider: document.getElementById('scrub').offsetWidth, velocity: JSON.parse(v).source.platform_velocity, says: [document.getElementById('motion-note').textContent, ...[...document.querySelectorAll('#planbox [data-drone]')].map((b) => b.textContent + (b.getAttribute('aria-pressed') === 'true' ? ' on' : ' off'))] }) : null; })()`).then((t) => t && JSON.parse(t));
  async function until(test) {
    const deadline = Date.now() + Number(process.env.CASE_TIMEOUT_S ?? 240) * 1000;
    while (Date.now() < deadline && !thrown) {
      const p = await page();
      if (p && test(p)) return p;
      await sleep(100);
    }
    return null;
  }
  const first = await until((p) => clockTime(p) > 0 && clockTime(p) < 100);
  await seekEnd();
  const end = first && (await until((p) => p.clock.includes("finished")));
  await evalJs(`document.getElementById('drone-hold').click()`);
  const hold = end && (await until((p) => fromStart(p) && clockTime(p) > 0 && p.velocity.every((v) => v === 0) && /^Drone stationary/.test(p.says[0]) && p.says.slice(1).join() === "Following off,Stationary on"));
  await evalJs(`document.getElementById('drone-storm').click()`);
  const back = hold && (await until((p) => fromStart(p) && clockTime(p) > 0 && p.velocity[0] === motion[0] && p.velocity[1] === motion[1] && p.says.join() === first.says.join()));
  const width = !!end && first.bar === end.bar && first.slider === end.slider;
  const says = !!first && /^Drone following the storm/.test(first.says[0]) && first.says.slice(1).join() === "Following on,Stationary off";
  const ok = !!back && width && says;
  console.log(`${ok ? "ok  " : "FAIL"} ${example}: the drone is stationary or follows the storm, and the toolbar keeps its width (${first ? `${first.bar} px at "${first.clock}"` : "?"}, ${end ? `${end.bar} px at "${end.clock}"` : thrown || "timed out"}; stationary: ${hold ? `"${hold.says.join(", ")}"` : "?"}; back: ${back ? "yes" : "no"})`);
  if (!ok) {
    failures++;
    for (const l of consoleLines.slice(-15)) console.log(`     ${l}`);
  }
}

// The flare tabs: Salt swaps the source for the salt flare at the same release; Ice brings
// back the example exactly.
{
  const [example, golden] = cases[1];
  const want = JSON.stringify(JSON.parse(readFileSync(path.join(root, "crates/sim-core/tests/golden", golden), "utf8")));
  thrown = "";
  consoleLines = [];
  await send("Page.navigate", { url: `${base}research.html?example=${example}&threads=${threads}&t=1e9` });
  const deadline = Date.now() + Number(process.env.CASE_TIMEOUT_S ?? 240) * 1000;
  const page = () => evalJs(`JSON.stringify({ clock: document.getElementById('clock').textContent, summary: document.getElementById('summary').textContent, cfg: document.getElementById('config').value })`).then(JSON.parse);
  async function settle(prev) {
    while (Date.now() < deadline && !thrown) {
      await sleep(250);
      const p = await page();
      if (p.clock.includes("finished") && p.summary && (!prev || p.summary !== prev.summary)) return p;
    }
    return null;
  }
  const first = await settle();
  let ok = first !== null && JSON.stringify(JSON.parse(first.summary)) === want;
  let salt = null, ice = null;
  if (ok) {
    await evalJs(`document.getElementById('flare-salt').click()`);
    salt = await settle(first);
    const a = JSON.parse(first.cfg).source, b = salt ? JSON.parse(salt.cfg).source : null;
    ok = salt !== null && b.agent === "hygroscopic" && JSON.stringify(b.position) === JSON.stringify(a.position) && !!JSON.parse(salt.summary).ccn_increment;
  }
  if (ok) {
    await evalJs(`document.getElementById('flare-ice').click()`);
    ice = await settle(salt);
    ok = ice !== null && JSON.stringify(JSON.parse(ice.summary)) === want;
  }
  const what = salt ? `salt taken in ${JSON.parse(salt.summary).frac_ingested}, ice ${ice ? "matches the golden file" : "?"}` : thrown ? `page error: ${thrown}` : "salt run did not finish";
  console.log(`${ok ? "ok  " : "FAIL"} ${example}: the flare tabs swap the flare and come back exactly (${what})`);
  if (!ok) {
    failures++;
    for (const l of consoleLines.slice(-15)) console.log(`     ${l}`);
  }
}

// Plume 3D's main figure: the flare's average over the season's storms. The page builds the
// committed spec, its result equals the native file exactly, and the card says so while the
// one storm plays; a flare moved to the far side gets another, lower average. A real day has
// no such average.
{
  const spec = JSON.stringify(JSON.parse(readFileSync(path.join(root, "examples/flare-average-v1-texas.json"), "utf8")));
  const file = JSON.parse(readFileSync(path.join(root, "examples/maps/flare-average-v1-texas.map.json"), "utf8"));
  const whole = (m) => `${Math.round(m.metrics.frac_reached_window.mean[0] * 100)} %`;
  thrown = "";
  consoleLines = [];
  const page = async (test) => {
    for (let i = 0; i < 480 && !thrown; i++) {
      await sleep(250);
      const p = await evalJs(`(() => { const a = window.__average?.(); return a?.map ? JSON.stringify({ ...a, big: document.getElementById('average-big').textContent, desc: document.getElementById('average-desc').textContent, taken: !document.getElementById('ingested-stat').hidden, note: document.getElementById('motion-note').textContent }) : null; })()`);
      if (p && test(JSON.parse(p))) return JSON.parse(p);
    }
    return null;
  };
  await send("Page.navigate", { url: `${base}research.html?example=v1-texas&threads=${threads}` });
  const first = await page((p) => p.big.endsWith("%"));
  const few = file.member_values.frac_reached_window[0].filter((v) => v < 0.1).length;
  const same = !!first && JSON.stringify(first.spec) === spec && Object.keys(file.metrics).every((k) => JSON.stringify(first.map.metrics[k]) === JSON.stringify(file.metrics[k]));
  const says = !!first && first.big === whole(file) && first.desc.includes("36 Texas storms") && first.desc.includes(`In ${few} of them`) && !first.taken && /one example storm$/.test(first.note);
  await evalJs(`(() => { const x = document.getElementById('rel-x'); document.getElementById('rel-y').value = '-0.6'; x.value = '-0.6'; x.dispatchEvent(new Event('change')); })()`);
  const far = first && (await page((p) => p.spec.y.start < 0 && p.big === whole(p.map)));
  const lower = !!far && far.map.metrics.frac_reached_window.mean[0] < file.metrics.frac_reached_window.mean[0];
  await send("Page.navigate", { url: `${base}research.html?example=v1-maf-20250804&threads=${threads}&t=10` });
  let day = null;
  for (let i = 0; i < 240 && !day && !thrown; i++) {
    await sleep(250);
    day = await evalJs(`/t = 1\\d s/.test(document.getElementById('clock')?.textContent ?? '') ? JSON.stringify({ average: document.getElementById('average').hidden, taken: document.getElementById('ingested-stat').hidden }) : null`);
  }
  const own = day === JSON.stringify({ average: true, taken: false });
  const ok = same && says && lower && own && !thrown;
  console.log(`${ok ? "ok  " : "FAIL"} Plume 3D's average over the season's storms: ${same ? "matches the native file" : "differs"}, card "${first?.big} ${first?.desc}", far side ${far?.big}, a real day ${own ? "has none" : `says ${day}`}`);
  if (!ok) {
    failures++;
    if (thrown) console.log(`     page error: ${thrown}`);
    for (const l of consoleLines.slice(-15)) console.log(`     ${l}`);
  }
}

// The release map: the page builds the committed spec for the typical updraft, computes it
// on the worker, and gets the native map exactly; the best point opens in Plume 3D. That is
// the map in the storm's own wind (?wind=own); without it the map opens on the range of
// storms.
{
  thrown = "";
  consoleLines = [];
  const file = JSON.parse(readFileSync(path.join(root, "examples/maps/release-map-v1-texas.map.json"), "utf8"));
  await send("Page.navigate", { url: `${base}research.html?view=map&wind=own&threads=${threads}` });
  let got = null;
  for (let i = 0; i < 1200 && !got && !thrown; i++) {
    await sleep(250);
    got = await evalJs(`window.__map?.result ? JSON.stringify({ spec: window.__map.spec, map: window.__map.result }) : null`);
  }
  const page = got ? JSON.parse(got) : null;
  const sameSpec = page && JSON.stringify(page.spec) === JSON.stringify(JSON.parse(readFileSync(path.join(root, "examples/release-map-v1-texas.json"), "utf8")));
  const sameMap = page && Object.keys(file.metrics).every((k) => JSON.stringify(page.map.metrics[k]) === JSON.stringify(file.metrics[k]));
  // Clicking a square selects it: the Result card names it and gives its value.
  let picked = null;
  if (sameMap) {
    picked = await evalJs(`(() => {
      const c = document.getElementById('mapview'), r = c.getBoundingClientRect(), L = window.__map.layout;
      c.dispatchEvent(new MouseEvent('click', { clientX: r.left + L.x0 + 10.5 * L.c, clientY: r.top + L.y0 + 5.5 * L.c, bubbles: true }));
      return JSON.stringify({ sel: window.__map.selection, where: document.getElementById('map-where').textContent, v: document.getElementById('map-v1').textContent });
    })()`);
    picked = picked && JSON.parse(picked);
    // Back to the best square for the open check below.
    await evalJs(`document.getElementById('map-pick-best').click()`);
  }
  const n = file.x.length;
  const pk = picked?.sel ? picked.sel.ix + n * (picked.sel.iy + file.y.length * picked.sel.iz) : -1;
  const pickedOk = !!picked && picked.sel?.ix === 10 && picked.sel?.iy === n - 6 && picked.v === `${Math.round(file.metrics.frac_reached_window.mean[pk] * 100)} %` && /of the updraft, (at the updraft floor|[0-9,]+ m (below|above) the updraft floor)/.test(picked.where);
  let opened = null;
  if (sameMap) {
    await evalJs(`document.getElementById('map-open').click()`);
    for (let i = 0; i < 120 && !opened; i++) {
      await sleep(250);
      opened = await evalJs(`!document.getElementById('plume-panel').hidden ? JSON.stringify(JSON.parse(document.getElementById('config').value).source.position) : null`);
    }
  }
  // The best point of the reach metric, ties to the point nearest the updraft.
  const reach = file.metrics.frac_reached_window.mean;
  const [nx, ny] = [file.x.length, file.y.length];
  let bi = -1;
  reach.forEach((v, i) => {
    const d = (k) => Math.hypot(file.x[k % nx], file.y[Math.floor(k / nx) % ny]);
    if (v != null && (bi < 0 || v > reach[bi] + 1e-12 || (Math.abs(v - reach[bi]) <= 1e-12 && d(i) < d(bi)))) bi = i;
  });
  const bestPos = [file.x[bi % nx], file.y[Math.floor(bi / nx) % ny], file.z[Math.floor(bi / (nx * ny))]];
  const ok = !!sameSpec && !!sameMap && pickedOk && opened === JSON.stringify(bestPos);
  console.log(`${ok ? "ok  " : "FAIL"} release map on ${threads} thread(s): spec ${sameSpec ? "matches" : "differs"}, map ${sameMap ? "matches the native file" : "differs"}, click picked ${picked ? `${JSON.stringify(picked.sel)} "${picked.where}" ${picked.v}` : "nothing"}, best point ${JSON.stringify(bestPos)} opened at ${opened}`);
  if (!ok) {
    failures++;
    if (thrown) console.log(`     page error: ${thrown}`);
    for (const l of consoleLines.slice(-15)) console.log(`     ${l}`);
  }
}


// Without a choice the map opens on the range of storms a whole season brings: one member per storm,
// with its own wind, strength and radius, each turned so that the air at the updraft floor comes
// from the top of the map. The page builds the committed
// spec and shows the committed map, which a Rust test keeps current. Its best square is on the
// inflow side, and it opens in Plume 3D on the page's own inflow side. A real day's sounding
// keeps its own wind.
{
  const spec0 = JSON.stringify(JSON.parse(readFileSync(path.join(root, "examples/release-map-v1-texas-season.json"), "utf8")));
  const reach0 = JSON.stringify(JSON.parse(readFileSync(path.join(root, "examples/maps/release-map-v1-texas-season.map.json"), "utf8")).metrics.frac_reached_window.mean);
  thrown = "";
  consoleLines = [];
  await send("Page.navigate", { url: `${base}research.html?view=map&threads=${threads}` });
  let got = null;
  for (let i = 0; i < 1200 && !got && !thrown; i++) {
    await sleep(250);
    got = await evalJs(`window.__map?.result ? JSON.stringify({ spec: window.__map.spec, sel: window.__map.selection, where: document.getElementById('map-where').textContent, note: document.getElementById('map-wind-note').textContent, rose: document.getElementById('map-rose-words').textContent, arcs: document.querySelectorAll('#map-rose-plot path').length, tab: document.querySelector('#map-wind .tab-active')?.dataset.wind, reach: window.__map.result.metrics.frac_reached_window.mean }) : null`);
  }
  const page = got ? JSON.parse(got) : null;
  let turned = false, best = null, opened = null;
  if (page) {
    const { spec } = page, floor = spec.z.start + 10;
    turned = spec.winds.every((w) => {
      const l = w.wind.find((q) => q.z === floor), from = l && [w.motion[0] - l.u, w.motion[1] - l.v];
      return from && from[1] > 0 && Math.abs(from[0]) < 0.03 * from[1];
    });
    const step = (spec.x.stop - spec.x.start) / (spec.x.count - 1);
    best = [spec.x.start + page.sel.ix * step, spec.y.start + page.sel.iy * step];
    await evalJs(`document.getElementById('map-open').click()`);
    for (let i = 0; i < 120 && !opened; i++) {
      await sleep(250);
      opened = await evalJs(`!document.getElementById('plume-panel').hidden ? document.getElementById('config').value : null`);
    }
    opened = opened && JSON.parse(opened);
  }
  // The page's own inflow comes from ahead of its storm, so "up" on the map is along its motion.
  const [u, v] = opened?.storm.motion ?? [0, 1], sp = Math.hypot(u, v);
  const at = opened && [(opened.source.position[0] * v - opened.source.position[1] * u) / sp, (opened.source.position[0] * u + opened.source.position[1] * v) / sp];
  const openedOk = !!at && Math.hypot(at[0] - best[0], at[1] - best[1]) < 5;
  const same = !!page && JSON.stringify(page.spec) === spec0 && JSON.stringify(page.reach) === reach0;
  const eveningsOk = same && page.tab === "all" && page.spec.members === 36 && page.spec.winds.length === 36 && page.spec.perturb?.w_max.length === 2 && page.spec.perturb?.updraft_radius.length === 2 && page.spec.z.count === 1 && turned && best[1] >= 0 && /soundings with storm-supporting air/.test(page.note) && /right 49 %, left 28 %/.test(page.rose) && page.arcs === 17;
  await send("Page.navigate", { url: `${base}research.html?example=v1-maf-20250804&view=map&threads=${threads}` });
  let day = null;
  for (let i = 0; i < 240 && !day && !thrown; i++) {
    await sleep(250);
    day = await evalJs(`window.__map?.spec && document.querySelector('#map-wind .tab-active') && !document.getElementById('map-panel')?.hidden && window.__map.spec.base.thermo?.source?.startsWith('observed') ? JSON.stringify({ tab: document.querySelector('#map-wind .tab-active').dataset.wind, winds: !!window.__map.spec.winds }) : null`);
  }
  day = day && JSON.parse(day);
  const ok = eveningsOk && openedOk && day?.tab === "own" && !day.winds && !thrown;
  console.log(`${ok ? "ok  " : "FAIL"} release map opens on the range of storms: ${same ? "the committed map" : "not the committed map"}, ${page ? `tab ${page.tab}, ${page.spec.winds?.length} winds, inflow ${turned ? "at the top" : "not at the top"}, best "${page.where}" ${Math.round(Math.max(...page.reach) * 100)} %, ${page.rose}` : "no map"}; opened at ${at?.map(Math.round)}; a real day opens on ${day?.tab}`);
  if (!ok) {
    failures++;
    if (thrown) console.log(`     page error: ${thrown}`);
    for (const l of consoleLines.slice(-15)) console.log(`     ${l}`);
  }
}

// Operator page: compute each example answer in the browser and compare it with the
// committed native answer (examples/cases/answers); then the Advanced comparison table.
for (const [name, th] of [["maf-20250804", threads], ["wk82", 1]]) {
  const want = JSON.parse(readFileSync(path.join(root, "examples/cases/answers", `${name}.answer.json`), "utf8"));
  thrown = "";
  consoleLines = [];
  await send("Page.navigate", { url: `${base}?case=${name}&threads=${th}&run=1&advanced=1` });
  let state = "";
  const deadline = Date.now() + Number(process.env.CASE_TIMEOUT_S ?? 240) * 1000;
  while (!["ready", "error"].includes(state) && !thrown && Date.now() < deadline) {
    await sleep(500);
    state = await evalJs(`document.body.dataset.answer ?? ''`);
  }
  const got = state === "ready" ? await evalJs(`JSON.stringify(window.__tempestates.answer)`) : null;
  const page = state === "ready"
    ? await evalJs(`JSON.stringify({ threads: window.__tempestates.threads, decision: document.getElementById('decision').textContent, where: document.getElementById('where').textContent, plan: document.getElementById('plan').textContent, rows: document.querySelectorAll('#compare tbody tr').length, offsets: document.querySelectorAll('#offsets tbody tr').length, map: document.getElementById('map').width > 0 })`).then(JSON.parse)
    : null;
  const same = got !== null && JSON.stringify(JSON.parse(got)) === JSON.stringify(want);
  const shown = page && page.threads === th && page.decision === want.text.decision && page.where === (want.release ? want.text.location : "—") && page.plan === want.text.plan && page.rows === want.choices.length && page.offsets === (want.release ? 7 : 0) && page.map;
  const ok = same && shown;
  console.log(`${ok ? "ok  " : "FAIL"} operator answer ${name} on ${th} thread(s): ${page ? `${page.decision}, ${page.plan} ${page.rows} comparison rows` : thrown ? `page error: ${thrown}` : state === "error" ? `page error: ${await evalJs("document.getElementById('error').textContent")}` : "timed out"}${got !== null && !same ? " (differs from the native answer)" : ""}`);
  if (!ok) {
    failures++;
    for (const l of consoleLines.slice(-15)) console.log(`     ${l}`);
  }
}

// HRRR sounding on the operator page (HRRR=1; needs the network): read the Midland column
// from NOAA's archive and compare it with the column eccodes wrote.
if (process.env.HRRR === "1") {
  const want = readFileSync(path.join(root, "crates/data-prep/tests/data/hrrr-2025080400-f00-midland.tsv"), "utf8");
  thrown = "";
  consoleLines = [];
  await send("Page.navigate", { url: `${base}?hrrr=1&lat=31.9425&lon=-102.1891&at=2025-08-04T00:00:00Z` });
  let state = "";
  const deadline = Date.now() + 180_000;
  while (!["ready", "error"].includes(state) && !thrown && Date.now() < deadline) {
    await sleep(500);
    state = await evalJs(`document.body.dataset.hrrr ?? ''`);
  }
  const got = state === "ready"
    ? await evalJs(`JSON.stringify({ tsv: window.__hrrr.tsv, bytes: window.__hrrr.bytes, ms: window.__hrrr.ms, label: document.getElementById('case').selectedOptions[0].textContent, ground: document.getElementById('ground-ft').value, status: document.getElementById('hrrr-status').textContent })`).then(JSON.parse)
    : null;
  const ok = got && got.tsv === want && got.label.startsWith("HRRR analysis at 31.94° N, 102.19° W, valid 2025-08-04 00 UTC") && got.ground === "2866";
  console.log(`${ok ? "ok  " : "FAIL"} HRRR sounding on the page: ${got ? `${got.label}; ground ${got.ground} ft; ${got.status}${got.tsv === want ? " The column matches eccodes." : " The column differs from eccodes."}` : state === "error" ? `page error: ${await evalJs("document.getElementById('hrrr-status').textContent")}` : thrown ? `page error: ${thrown}` : "timed out"}`);
  if (!ok) {
    failures++;
    for (const l of consoleLines.slice(-15)) console.log(`     ${l}`);
  }
}

ws.close();
chrome.kill();
if (failures) {
  console.error("browser runs do not match the native golden files or answers");
  process.exit(1);
}
