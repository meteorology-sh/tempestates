// Operator page: a case in, where and when to light the flare out. The engine computes
// the answer in a worker (recommendworker.ts); this file fills the form from a case,
// builds the case from the form, and shows the answer; hrrrworker.ts reads an HRRR
// sounding from NOAA's archive. URL parameters: `case` (an example id), `advanced=1`,
// `run=1` (compute on load), `threads=N`, and `hrrr=1` to fetch the HRRR sounding on load
// at `lat`, `lon` and `at` (an ISO time; default now). Prototype: `storm` (a storm id)
// opens a storm from radar at the scan nearest `at`; the cell and sounding come from it.

import mafCase from "../../examples/cases/maf-20250804.case.json?raw";
import mafHrrrCase from "../../examples/cases/maf-20250804-hrrr.case.json?raw";
import wk82Case from "../../examples/cases/wk82.case.json?raw";
import austinDec from "../../examples/storms/austin-20261213.storm.json?raw";
import austinSep from "../../examples/storms/austin-20260923.storm.json?raw";
import { compass, drawRadar, fitTrack, growthOf, soundingFor, FIT_MINUTES, type StormReplay } from "./storm";
import { drawAnswerMap } from "./answermap";
import type { Case, Choice, Direction, Flare, LatLon, Rec } from "./rectypes";
import type { FromHrrrWorker, ToHrrrWorker } from "./hrrrworker";
import type { FromRecommendWorker, ToRecommendWorker } from "./recommendworker";

const FT = 0.3048;
const KT = 1852 / 3600;
const DEFAULT_CEILING_FT = 18000;
/** The engine's defaults for a case that leaves these out (sim_core::recommend). */
const DEFAULT_POSITION_ERROR_M = 1000;
const DEFAULT_GO_MIN_SHARE = 0.25;
/** Burn time used for a flare whose catalogue entry gives none, s (the example cases' value). */
const FALLBACK_BURN_S = 60;

const EXAMPLES: { id: string; label: string; json: string }[] = [
  { id: "maf-20250804", label: "Midland radiosonde, 2025-08-04 00 UTC", json: mafCase },
  { id: "maf-20250804-hrrr", label: "HRRR analysis at Midland, 2025-08-04 00 UTC", json: mafHrrrCase },
  { id: "wk82", label: "Textbook sounding (Weisman–Klemp), placeholder storm", json: wk82Case },
];

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const input = (id: string) => $<HTMLInputElement>(id);
const num = (id: string): number | undefined => {
  const v = input(id).value.trim();
  return v === "" ? undefined : Number(v);
};
const setNum = (id: string, v: number | undefined, digits = 0) => {
  input(id).value = v == null || !Number.isFinite(v) ? "" : v.toFixed(digits);
};

const params = new URLSearchParams(location.search);
let baseCase: Case;
let flares: Flare[] = [];
let answer: Rec | null = null;
let runId = 0;
let threadsUsed = 1;
/** Fields the operator changed since the case was loaded. Only these are applied, so an
 * unedited case runs exactly as written (the form rounds what it shows). */
const edited = new Set<string>();

// ---- worker ---------------------------------------------------------------------------

const worker = new Worker(new URL("./recommendworker.ts", import.meta.url), { type: "module" });
const send = (m: ToRecommendWorker) => worker.postMessage(m);
const wantThreads = Number(params.get("threads")) || Math.min(navigator.hardwareConcurrency || 1, 8);
let ready: () => void;
const workerReady = new Promise<void>((r) => (ready = r));

worker.onmessage = (e: MessageEvent<FromRecommendWorker>) => {
  const m = e.data;
  switch (m.type) {
    case "ready":
      threadsUsed = m.threads;
      flares = (JSON.parse(m.flares) as Flare[]).filter((f) => f.agent === "agi");
      fillFlares();
      ready();
      break;
    case "progress":
      if (m.id === runId) ($<HTMLProgressElement>("progress").value = m.share);
      break;
    case "done":
      if (m.id !== runId) break;
      busy(false);
      answer = JSON.parse(m.result) as Rec;
      $("status").textContent = `Computed in ${(m.ms / 1000).toFixed(1)} s on ${threadsUsed} thread${threadsUsed === 1 ? "" : "s"}.`;
      render();
      (window as unknown as { __tempestates: unknown }).__tempestates = { answer, ms: m.ms, threads: threadsUsed };
      document.body.dataset.answer = "ready";
      break;
    case "error":
      if (m.id !== runId) break;
      busy(false);
      showError(m.message);
      break;
  }
};
send({ type: "init", threads: wantThreads });

// ---- form <-> case --------------------------------------------------------------------

function fillExamples(): void {
  const sel = $<HTMLSelectElement>("case");
  for (const ex of EXAMPLES) sel.add(new Option(ex.label, ex.id));
  sel.add(new Option("Opened file", "file"));
  sel.options[sel.options.length - 1].hidden = true;
  sel.add(new Option("HRRR sounding", "hrrr"));
  sel.options[sel.options.length - 1].hidden = true;
}

function fillFlares(): void {
  const sel = $<HTMLSelectElement>("flare");
  sel.replaceChildren(
    ...flares.map((f) => {
      const o = new Option(`${f.label.split(/[,(]/)[0].trim()}, ${f.mass_g} g`, f.id);
      o.title = f.label;
      return o;
    }),
  );
  if (baseCase) sel.value = baseCase.base.source.flare ?? "";
}

function loadCase(c: Case): void {
  baseCase = c;
  edited.clear();
  const m = c.cell.motion_m_s;
  setNum("ground-ft", c.ground_elevation_m / FT);
  setNum("motion-dir", ((Math.atan2(m[0], m[1]) * 180) / Math.PI + 360) % 360);
  setNum("motion-kt", Math.hypot(m[0], m[1]) / KT, 1);
  for (const r of document.querySelectorAll<HTMLInputElement>("input[name=stage]")) r.checked = r.value === c.cell.stage;
  setNum("cell-lat", c.cell.position?.lat, 4);
  setNum("cell-lon", c.cell.position?.lon, 4);
  setNum("pos-err", c.cell.position_error_m ?? DEFAULT_POSITION_ERROR_M);
  setNum("go-min", 100 * (c.go_min_share ?? DEFAULT_GO_MIN_SHARE));
  setNum("ceiling-ft", c.drone?.ceiling_ft_msl ?? DEFAULT_CEILING_FT);
  setNum("range-km", c.drone?.range_km, 1);
  setNum("launch-lat", c.drone?.launch?.lat, 4);
  setNum("launch-lon", c.drone?.launch?.lon, 4);
  $<HTMLSelectElement>("flare").value = c.base.source.flare ?? "";
  setNum("w-max", c.updraft_from_cape ? undefined : c.base.storm.w_max, 1);
  input("w-max").placeholder = c.updraft_from_cape ? "from CAPE" : "";
  setNum("radius-km", c.base.storm.updraft_radius / 1000, 1);
  setNum("top-km", c.base.storm.top / 1000, 1);
  setNum("motion-err-kt", (c.perturb?.motion_offset_m_s ?? 0) / KT, 1);
  setNum("max-cape", c.severe_limits?.max_cape_j_kg);
  setNum("max-shear-kt", c.severe_limits?.max_bulk_shear_0_6km_m_s != null ? c.severe_limits.max_bulk_shear_0_6km_m_s / KT : undefined);
  $("case-source").textContent = `Case: ${c.name}. Ground elevation comes with the case.`;
}

// ---- HRRR sounding ----------------------------------------------------------------------

const hrrrWorker = new Worker(new URL("./hrrrworker.ts", import.meta.url), { type: "module" });
let hrrrId = 0;
/** The radar motion and updraft position the operator entered before the fetch: the
 * fetched case keeps them (otherwise its motion is the model's mean 0–6 km wind). */
let hrrrKeep: { motion?: [number, number]; position?: LatLon } = {};
const mb = (n: number) => `${(n / 1e6).toFixed(0)} MB`;

function hrrrBusy(on: boolean): void {
  $<HTMLButtonElement>("hrrr-fetch").disabled = on;
  $<HTMLButtonElement>("hrrr-fetch").textContent = on ? "Fetching…" : "Fetch the HRRR sounding";
  $<HTMLProgressElement>("hrrr-progress").hidden = !on;
}

function hrrrStatus(text: string, error = false): void {
  const p = $("hrrr-status");
  p.textContent = text;
  p.classList.toggle("text-error", error);
  p.setAttribute("role", error ? "alert" : "status");
}

function fetchHrrr(): void {
  const lat = num("hrrr-lat") ?? num("cell-lat");
  const lon = num("hrrr-lon") ?? num("cell-lon");
  if (lat == null || lon == null) {
    hrrrStatus("Enter a latitude and longitude, or the updraft's under Cell.", true);
    return;
  }
  const t = input("hrrr-time").value;
  const valid = t ? new Date(t) : new Date();
  if (Number.isNaN(valid.getTime())) {
    hrrrStatus("The time is not a date and time.", true);
    return;
  }
  const template = buildCase();
  const has = (...ids: string[]) => ids.some((id) => edited.has(id));
  hrrrKeep = {
    motion: has("motion-dir", "motion-kt") ? template.cell.motion_m_s : undefined,
    position: has("cell-lat", "cell-lon") ? template.cell.position : undefined,
  };
  hrrrBusy(true);
  $<HTMLProgressElement>("hrrr-progress").value = 0;
  hrrrStatus("Finding the newest model run…");
  const m: ToHrrrWorker = { type: "fetch", id: ++hrrrId, lat, lon, valid: valid.getTime(), template: JSON.stringify(template) };
  hrrrWorker.postMessage(m);
}

hrrrWorker.onmessage = (e: MessageEvent<FromHrrrWorker>) => {
  const m = e.data;
  if (m.id !== hrrrId) return;
  switch (m.type) {
    case "cycle":
      hrrrStatus(`Model run ${m.label.replace("T", " ")} UTC, ${m.fhour === 0 ? "analysis" : `${m.fhour} h forecast`}: reading…`);
      break;
    case "progress":
      $<HTMLProgressElement>("hrrr-progress").value = m.records / m.of;
      hrrrStatus(`${m.records} of ${m.of} records, ${mb(m.bytes)}`);
      break;
    case "done": {
      hrrrBusy(false);
      const c = JSON.parse(m.caseJson) as Case;
      if (hrrrKeep.motion) c.cell.motion_m_s = hrrrKeep.motion;
      if (hrrrKeep.position) c.cell.position = hrrrKeep.position;
      loadCase(c);
      const sel = $<HTMLSelectElement>("case");
      const opt = [...sel.options].find((o) => o.value === "hrrr")!;
      opt.textContent = c.name;
      sel.value = "hrrr";
      hrrrStatus(`Read ${mb(m.bytes)} in ${(m.ms / 1000).toFixed(0)} s.`);
      if (!hrrrKeep.motion) $("case-source").textContent += " Cell motion is the model's mean 0–6 km wind: enter the radar track.";
      $("error").hidden = true;
      markStale();
      (window as unknown as { __hrrr: unknown }).__hrrr = { tsv: m.tsv, cycle: m.cycle, bytes: m.bytes, ms: m.ms };
      document.body.dataset.hrrr = "ready";
      if (params.get("hrrr") === "1" && params.get("run") === "1" && !answer) void run();
      break;
    }
    case "error":
      hrrrBusy(false);
      hrrrStatus(m.message, true);
      document.body.dataset.hrrr = "error";
      break;
  }
};

function latLon(latId: string, lonId: string): LatLon | undefined {
  const lat = num(latId), lon = num(lonId);
  return lat != null && lon != null ? { lat, lon } : undefined;
}

function buildCase(): Case {
  const c = structuredClone(baseCase);
  const has = (...ids: string[]) => ids.some((id) => edited.has(id));
  if (has("ground-ft")) c.ground_elevation_m = (num("ground-ft") ?? 0) * FT;
  if (has("motion-dir", "motion-kt")) {
    const dir = ((num("motion-dir") ?? 0) * Math.PI) / 180;
    const speed = (num("motion-kt") ?? 0) * KT;
    c.cell.motion_m_s = [speed * Math.sin(dir), speed * Math.cos(dir)];
  }
  c.cell.stage = (document.querySelector<HTMLInputElement>("input[name=stage]:checked")?.value ?? "growing") as Case["cell"]["stage"];
  if (has("cell-lat", "cell-lon")) {
    const pos = latLon("cell-lat", "cell-lon");
    if (pos) c.cell.position = pos;
    else delete c.cell.position;
  }
  if (has("pos-err")) c.cell.position_error_m = Math.max(0, num("pos-err") ?? DEFAULT_POSITION_ERROR_M);
  if (has("go-min")) c.go_min_share = Math.min(1, Math.max(0, (num("go-min") ?? 100 * DEFAULT_GO_MIN_SHARE) / 100));
  c.drone = { ...(c.drone ?? {}) };
  if (has("ceiling-ft")) c.drone.ceiling_ft_msl = num("ceiling-ft") ?? DEFAULT_CEILING_FT;
  if (has("range-km")) {
    const range = num("range-km");
    if (range != null && range > 0) c.drone.range_km = range;
    else delete c.drone.range_km;
  }
  if (has("launch-lat", "launch-lon")) {
    const launch = latLon("launch-lat", "launch-lon");
    if (launch) c.drone.launch = launch;
    else delete c.drone.launch;
  }
  const f = flares.find((x) => x.id === $<HTMLSelectElement>("flare").value);
  if (has("flare") && f && f.id !== baseCase.base.source.flare) {
    c.base.source.flare = f.id;
    c.base.source.agent = f.agent;
    c.base.source.mass_g = f.mass_g;
    c.base.source.burn_duration = f.burn_s ? (f.burn_s[0] + f.burn_s[1]) / 2 : FALLBACK_BURN_S;
  }
  const w = num("w-max"), r = num("radius-km"), top = num("top-km");
  if (has("w-max") && w != null) {
    c.base.storm.w_max = w;
    delete c.updraft_from_cape;
  }
  if (has("radius-km") && r != null) c.base.storm.updraft_radius = r * 1000;
  if (has("top-km") && top != null) c.base.storm.top = top * 1000;
  if (has("motion-err-kt")) {
    const err = num("motion-err-kt");
    c.perturb = { ...(c.perturb ?? {}) };
    if (err != null && err > 0) c.perturb.motion_offset_m_s = err * KT;
    else delete c.perturb.motion_offset_m_s;
  }
  if (has("max-cape", "max-shear-kt")) {
    const cape = num("max-cape"), shear = num("max-shear-kt");
    if (cape != null || shear != null) {
      c.severe_limits = {};
      if (cape != null) c.severe_limits.max_cape_j_kg = cape;
      if (shear != null) c.severe_limits.max_bulk_shear_0_6km_m_s = shear * KT;
    } else delete c.severe_limits;
  }
  return c;
}

// ---- running ----------------------------------------------------------------------------

function busy(on: boolean): void {
  $<HTMLButtonElement>("go").disabled = on;
  $<HTMLProgressElement>("progress").hidden = !on;
  if (on) {
    $<HTMLProgressElement>("progress").value = 0;
    $("status").textContent = "Lighting the flare at every search point…";
    document.body.dataset.answer = "running";
  }
}

function showError(msg: string): void {
  const el = $("error");
  el.textContent = msg.replace(/^invalid config: /, "");
  el.hidden = false;
  $("status").textContent = "";
  document.body.dataset.answer = "error";
}

async function run(): Promise<void> {
  $("error").hidden = true;
  let c: Case;
  try {
    c = buildCase();
  } catch (e) {
    showError(e instanceof Error ? e.message : String(e));
    return;
  }
  await workerReady;
  runId++;
  busy(true);
  send({ type: "run", id: runId, caseJson: JSON.stringify(c) });
}

// ---- the answer -------------------------------------------------------------------------

const fmtFt = (m: number) => `${(Math.round(m / FT / 10) * 10).toLocaleString("en-US")} ft`;
const mins = (s: number) => `${Math.max(1, Math.round(s / 60))}`;
const minus = (x: number) => x.toFixed(0).replace("-", "−");
const pct = (x: number) => `${Math.round(100 * x)} %`;
const dist = (m: number) => (m < 950 ? `${Math.round(m / 50) * 50} m` : `${(m / 1000).toFixed(1)} km`);

/** Along the motion and across it (left positive), m, of a point east and north of the updraft. */
function alongAcross(a: Rec, e: number, n: number): [number, number] {
  const h = (a.grid.heading_deg * Math.PI) / 180;
  const ux = Math.sin(h), uy = Math.cos(h);
  return [e * ux + n * uy, -e * uy + n * ux];
}

function relative(a: Rec, p: [number, number, number]): string {
  const [al, ac] = alongAcross(a, p[0], p[1]);
  const parts: string[] = [];
  if (Math.abs(al) >= 50) parts.push(`${dist(Math.abs(al))} ${al > 0 ? "ahead" : "behind"}`);
  if (Math.abs(ac) >= 50) parts.push(`${dist(Math.abs(ac))} ${ac > 0 ? "left" : "right"}`);
  return parts.length ? parts.join(", ") : "At the updraft centre";
}

function launchOffset(c: Case): [number, number] | undefined {
  const cell = c.cell.position, l = c.drone?.launch;
  if (!cell || !l) return undefined;
  const k = (Math.PI / 180) * 6371008.8;
  return [(l.lon - cell.lon) * k * Math.cos((cell.lat * Math.PI) / 180), (l.lat - cell.lat) * k];
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string, cls?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (text != null) e.textContent = text;
  if (cls) e.className = cls;
  return e;
}

function render(): void {
  const a = answer;
  if (!a) return;
  $("empty").hidden = true;
  $("answer").hidden = false;
  $("stale").hidden = true;
  const box = document.querySelector<HTMLElement>(".op-decision")!;
  box.dataset.decision = a.decision;
  $("decision").textContent = a.text.decision;
  // On a storm from radar the stage is the growth check's, not the operator's.
  $("reason").textContent = storm
    ? a.text.reason.replace("You marked the cell as decaying.", "Radar shows the cell decaying: its echo top and echo area both fell over the last 10 min.")
    : a.text.reason;
  $("plan").textContent = a.text.plan;
  $("where").textContent = a.release ? a.text.location : "—";
  $("altitude").textContent = a.release ? a.text.altitude : "—";
  $("when").textContent = a.text.when;
  $("effect").textContent = a.release ? a.text.effect : "—";
  $("margin").textContent = a.release ? a.text.margin : "—";
  renderOptions(a);
  $("confidence").textContent = a.text.confidence || "—";
  $("basis").textContent = a.text.basis;
  $("why").replaceChildren(...a.text.why.map((s) => el("li", s)));
  const u = a.setting.updraft, uf = document.getElementById("updraft-fact");
  if (u && uf)
    uf.textContent = `${Math.round(u.w_max_m_s[0])}–${Math.round(u.w_max_m_s[1])} m/s at its peak: ${Math.round(100 * u.factor[0])}–${Math.round(100 * u.factor[1])} % of the ${Math.round(u.parcel_w_m_s)} m/s a parcel gets from the sounding's CAPE (${Math.round(u.cape_j_kg).toLocaleString("en-US")} J/kg), the range measured in supercells`;
  renderOffsets(a);
  drawMap();
  renderAdvanced();
  drawStorm();
}

/** The plan, getting ahead, and under the updraft: expected share with the position error. */
function renderOptions(a: Rec): void {
  const rows: HTMLTableRowElement[] = [];
  const planPos = a.release ? a.choices[0].position?.join() : undefined;
  for (const id of ["aim", "ahead", "under"] as const) {
    const ch = a.choices.find((c) => c.id === id);
    if (!ch || !ch.position) continue;
    if (id === "aim" && !a.release) continue;
    const same = id !== "aim" && ch.position.join() === planPos;
    if (same && id === "ahead") continue;
    const tr = el("tr");
    if (same) tr.dataset.plan = "";
    tr.append(el("td", id === "aim" ? "This plan" : ch.label));
    tr.append(el("td", !ch.reachable ? "out of reach" : ch.expected ? pct(ch.expected.mean) : "—", "num"));
    rows.push(tr);
  }
  $("options").replaceChildren(...rows);
}

const DIRS: Direction[] = ["ahead", "behind", "left", "right", "lower", "higher"];

function renderOffsets(a: Rec): void {
  $("off").hidden = !a.release;
  if (!a.release) {
    $("offsets").replaceChildren();
    $("column").replaceChildren();
    return;
  }
  const g = a.grid;
  const na = g.along.length, nc = g.across.length;
  const ia = g.along.indexOf(a.release.ahead_m), ic = g.across.indexOf(a.release.left_m);
  const here = g.share[ia + na * (ic + nc * g.level)];
  $("off-here").textContent = pct(here);
  const horiz = [...new Set(a.offsets.filter((o) => o.direction === "ahead").map((o) => o.distance_m))];
  const vert = [...new Set(a.offsets.filter((o) => o.direction === "lower").map((o) => o.distance_m))];
  const header = (cols: string[]) => {
    const tr = el("tr");
    tr.append(el("th", "Off by"), ...cols.map((c) => el("th", c, "num")));
    return tr;
  };
  const thead = el("thead");
  thead.append(header(horiz.map(dist)));
  const tbody = el("tbody");
  for (const d of DIRS) {
    const vertical = d === "lower" || d === "higher";
    if (d === "lower") tbody.append(header(vert.map(fmtFt)));
    const tr = el("tr");
    tr.append(el("td", `${d[0].toUpperCase()}${d.slice(1)}`));
    for (const dm of vertical ? vert : horiz) {
      const o = a.offsets.find((x) => x.direction === d && x.distance_m === dm);
      const v = o?.share;
      const td = el("td", v == null ? (vertical ? (d === "higher" ? "in cloud" : "below search") : "outside search") : pct(v), "num");
      if (v != null && v < 0.5 * here) td.classList.add("text-ink-faint");
      tr.append(td);
    }
    tbody.append(tr);
  }
  $("offsets").replaceChildren(thead, tbody);
  // The share at each searched height straight above or below the plan.
  const rows: HTMLElement[] = [];
  for (let k = g.z.length - 1; k >= 0; k--) {
    const v = g.share[ia + na * (ic + nc * k)];
    const row = el("div", undefined, "row");
    if (k === g.level) row.dataset.plan = "";
    const bar = el("div", undefined, "bar");
    const fill = el("span");
    fill.style.width = `${Math.round(100 * v)}%`;
    bar.append(fill);
    row.append(el("span", fmtFt(g.z[k]), "label"), bar, el("span", pct(v), "val"));
    rows.push(row);
  }
  $("column").replaceChildren(...rows);
}

function drawMap(): void {
  if (!answer) return;
  const r = answer.release;
  $("map-title").textContent = r
    ? `Share reaching the seeding level, released at ${fmtFt(r.agl_m)} above ground`
    : `Share reaching the seeding level, released at ${fmtFt(answer.grid.z[answer.grid.level])} above ground`;
  const legend = drawAnswerMap($<HTMLCanvasElement>("map"), answer, {
    advanced: advanced(),
    withError: advanced() && input("map-error").checked,
    launch: launchOffset(answer.case),
  });
  $("legend").replaceChildren(
    ...legend.map((l) => {
      const s = el("span", l.text);
      s.setAttribute("style", l.style);
      return s;
    }),
  );
}

function cell(text: string, sub?: string, cls?: string): HTMLTableCellElement {
  const td = el("td", undefined, cls);
  td.append(text);
  if (sub) td.append(el("span", sub, "sub"));
  return td;
}

function compareRow(a: Rec, ch: Choice, limitMin: string): HTMLTableRowElement {
  const tr = el("tr");
  tr.append(cell(ch.id === "aim" ? "This plan" : ch.label, `${ch.rule} Source: ${ch.source}.`));
  if (!ch.position) {
    const td = cell(ch.note ?? "—");
    td.colSpan = 5;
    tr.append(td);
    return tr;
  }
  tr.append(cell(relative(a, ch.position), ch.reachable ? undefined : ch.note));
  tr.append(cell(fmtFt(ch.position[2]), "above ground", "num"));
  const e = ch.expected;
  tr.append(cell(e ? pct(e.mean) : "—", e ? `${pct(e.min)}–${pct(e.max)}` : "not on a searched height", "num"));
  const s = ch.share_on_point;
  tr.append(cell(s ? pct(s.mean) : "—", s ? `${pct(s.min)}–${pct(s.max)}` : undefined, "num"));
  const t = ch.time_to_half_s;
  tr.append(
    t && 2 * t.n >= t.of
      ? cell(`${mins(t.median)} min`, `${mins(t.min)}–${mins(t.max)} min, ${t.n} of ${t.of} variations`, "num")
      : cell(`over ${limitMin} min`, t ? `${t.n} of ${t.of} variations within ${limitMin} min` : `in none of ${a.case.search?.members ?? 4} variations`, "num"),
  );
  return tr;
}

function renderAdvanced(): void {
  const a = answer;
  if (!a) return;
  const limitMin = mins(a.case.search?.duration_s ?? 1200);
  const head = el("tr");
  for (const h of ["Point", "Where", "Altitude", "Expected, with your error", `On the point, in ${limitMin} min`, "Half at the seeding level"]) head.append(el("th", h));
  const thead = el("thead");
  thead.append(head);
  const tbody = el("tbody");
  for (const ch of a.choices) tbody.append(compareRow(a, ch, limitMin));
  $("compare").replaceChildren(thead, tbody);

  const s = a.setting;
  const c = a.confidence;
  const g = a.grid;
  const spacing = g.along.length > 1 ? g.along[1] - g.along[0] : 0;
  const err = a.case.cell.position_error_m ?? DEFAULT_POSITION_ERROR_M;
  const rows: [string, string][] = [
    ["Storm variations", c ? `${c.members} run; in ${c.members_agreeing} the plan does at least 80 % as well as their own best point` : `${a.member_best.length} run`],
    ["Position error", `${dist(err)}: the expected share averages every release within this distance of a point`],
    ["Go threshold", `${pct(a.case.go_min_share ?? DEFAULT_GO_MIN_SHARE)} expected at the seeding level`],
    ["Cloud base", `${fmtFt(s.cloud_base_agl_m)} above ground (${Math.round(s.cloud_base_agl_m)} m)`],
    ["Drone ceiling", `${fmtFt(s.ceiling_agl_m)} above ground`],
    ["Seeding level", `${minus(s.window_c[1])} to ${minus(s.window_c[0])} °C`],
    ["CAPE", s.cape_j_kg != null ? `${Math.round(s.cape_j_kg).toLocaleString("en-US")} J/kg` : "—"],
    ["0–6 km shear", `${(s.bulk_shear_0_6km_m_s / KT).toFixed(0)} kt (${s.bulk_shear_0_6km_m_s.toFixed(1)} m/s)`],
    ["Severe-storm limits", s.severe_screen],
    ["Search", `${g.along.length} × ${g.across.length} points along and across the cell's track, ${dist(spacing)} apart, at ${g.z.map((z) => fmtFt(z)).join(", ")} above ground; the drone hovers`],
    ["Sounding", s.sounding_source ?? a.case.name],
  ];
  if (s.updraft)
    rows.splice(7, 0, ["Peak updraft", `${s.updraft.w_max_m_s.map((w) => w.toFixed(0)).join("–")} m/s across the storm variations: ${s.updraft.factor.map((f) => Math.round(100 * f)).join("–")} % of √(2·CAPE) = ${s.updraft.parcel_w_m_s.toFixed(0)} m/s (marinescu2020updraft, supercells)`]);
  $("numbers").replaceChildren(
    ...rows.flatMap(([k, v]) => [el("dt", k, "t-label text-ink-faint"), el("dd", v)]),
  );
}

// ---- Advanced, saving, events ---------------------------------------------------------

const advanced = () => input("advanced-toggle").checked;

function applyAdvanced(): void {
  const on = advanced();
  $("advanced").hidden = !on;
  $("storm-settings").hidden = !on;
  localStorage.setItem("tempestates.advanced", on ? "1" : "0");
  drawMap();
}

function download(name: string, text: string): void {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([text], { type: "application/json" }));
  a.download = name;
  a.click();
  URL.revokeObjectURL(a.href);
}

function selectExample(id: string): void {
  const ex = EXAMPLES.find((e) => e.id === id) ?? EXAMPLES[0];
  $<HTMLSelectElement>("case").value = ex.id;
  loadCase(JSON.parse(ex.json) as Case);
}

fillExamples();
selectExample(params.get("case") ?? EXAMPLES[0].id);
input("advanced-toggle").checked = params.get("advanced") === "1" || localStorage.getItem("tempestates.advanced") === "1";
applyAdvanced();

$<HTMLSelectElement>("case").addEventListener("change", (e) => {
  const v = (e.target as HTMLSelectElement).value;
  if (v !== "file") selectExample(v);
  markStale();
});
input("case-file").addEventListener("change", async () => {
  const f = input("case-file").files?.[0];
  if (!f) return;
  try {
    const c = JSON.parse(await f.text()) as Case;
    if (c.format !== "tempestates-case") throw new Error("This file is not a tempestates case.");
    loadCase(c);
    $<HTMLSelectElement>("case").value = "file";
    $("error").hidden = true;
    markStale();
  } catch (e) {
    showError(e instanceof Error ? e.message : String(e));
  }
});
$("inputs").addEventListener("submit", (e) => {
  e.preventDefault();
  void run();
});
$("inputs").addEventListener("input", (e) => {
  const id = (e.target as HTMLElement).id;
  if (id === "case-file" || id === "case" || id.startsWith("hrrr-")) return;
  if (id) edited.add(id);
  markStale();
});
input("advanced-toggle").addEventListener("change", applyAdvanced);
$("hrrr-fetch").addEventListener("click", fetchHrrr);
{
  // The current hour, on this computer's clock.
  const at = params.get("at") ? new Date(params.get("at")!) : new Date();
  const t = Number.isNaN(at.getTime()) ? new Date() : at;
  const p = (n: number) => String(n).padStart(2, "0");
  input("hrrr-time").value = `${t.getFullYear()}-${p(t.getMonth() + 1)}-${p(t.getDate())}T${p(t.getHours())}:00`;
  for (const k of ["lat", "lon"] as const) {
    const v = params.get(k);
    if (v) input(`hrrr-${k}`).value = v;
  }
}
input("map-error").addEventListener("change", drawMap);
$("save-case").addEventListener("click", () => download("case.json", JSON.stringify(buildCase(), null, 2) + "\n"));
$("save-answer").addEventListener("click", () => answer && download("answer.json", JSON.stringify(answer, null, 2) + "\n"));
window.addEventListener("resize", drawMap);

// ---- storm from radar (prototype) ------------------------------------------------------

const STORMS: Record<string, string> = { "austin-20260923": austinSep, "austin-20261213": austinDec };
let storm: StormReplay | null = null;
let scan = 0;
/** Drone and flare inputs, kept when the scan changes. */
const KEEP = ["ceiling-ft", "range-km", "launch-lat", "launch-lon", "flare", "pos-err", "go-min"];

function hhmm(iso: string): string {
  return iso.slice(11, 16);
}

function dd(dt: string, d: string): HTMLElement[] {
  const v = el("dd", d);
  if (dt === "Strength") v.id = "updraft-fact";
  return [el("dt", dt, "t-label text-ink-faint"), v];
}

const signed = (x: number, digits: number) => `${x >= 0 ? "+" : "−"}${Math.abs(x).toFixed(digits)}`;

/** The growth check: echo-top ascent and echo area over the last minutes. */
function stageText(stage: Case["cell"]["stage"], gr: ReturnType<typeof growthOf>, f: StormReplay["frames"][number]): string {
  const top = f.echo_top_ft != null ? `echo top ${(Math.round(f.echo_top_ft / 100) * 100).toLocaleString("en-US")} ft` : "no echo top";
  if (!gr) return `${stage}: echo area ${Math.round(f.area_km2)} km²; ${top}`;
  const rise = gr.topRate != null ? `echo top ${signed(gr.topRate, 1)} m/s` : "no echo-top trend";
  return `${stage}: ${rise}, echo area ${signed(gr.areaRate, 0)} km²/min over ${Math.round(gr.minutes)} min; now ${top.replace("echo top ", "")}, ${Math.round(f.area_km2)} km², ${f.max_dbz.toFixed(0)} dBZ`;
}

function openStorm(id: string): void {
  const json = STORMS[id];
  if (!json) return;
  storm = JSON.parse(json) as StormReplay;
  $("storm-panel").hidden = false;
  for (const sid of ["no-storm", "sounding-panel", "cell-panel"]) $(sid).hidden = true;
  $("storm-name").textContent = storm.name;
  const sel = $<HTMLSelectElement>("storm-scan");
  sel.replaceChildren(...storm.frames.map((f, k) => new Option(hhmm(f.time), String(k))));
  const at = Date.parse(params.get("at") ?? "");
  let k = storm.frames.length - 1;
  if (Number.isFinite(at))
    k = storm.frames.reduce((b, f, j) => (Math.abs(Date.parse(f.time) - at) < Math.abs(Date.parse(storm!.frames[b].time) - at) ? j : b), 0);
  sel.value = String(k);
  selectScan(k);
}

function selectScan(k: number): void {
  if (!storm) return;
  scan = k;
  const f = storm.frames[k];
  const tr = fitTrack(storm.frames, k);
  const snd = soundingFor(storm, f);
  const facts = $("storm-facts");
  answer = null;
  $("answer").hidden = true;
  $("empty").hidden = false;
  if (!tr || !snd) {
    facts.replaceChildren(...dd("Track", !tr ? `Fewer than 3 scans in the last ${FIT_MINUTES} min. Pick a later scan.` : "No HRRR sounding within 45 min of this scan."));
    drawStorm();
    return;
  }
  const keep = new Map([...edited].filter((id) => KEEP.includes(id)).map((id) => [id, ($(id) as HTMLInputElement).value]));
  const c = structuredClone(snd.c);
  c.name = `${storm.name}, radar ${hhmm(f.time)} UTC, HRRR ${snd.hour.slice(11)} UTC`;
  c.cell.position = { lat: f.core[0], lon: f.core[1] };
  c.cell.motion_m_s = [Math.round(tr.u * 100) / 100, Math.round(tr.v * 100) / 100];
  const gr = growthOf(storm.frames, k);
  c.cell.stage = gr?.stage ?? (tr.areaRate >= 0 ? "growing" : "decaying");
  // Updraft strength from the sounding's CAPE (marinescu2020updraft), for every storm.
  c.updraft_from_cape = { factor: [0.42, 0.89] };
  loadCase(c);
  for (const [id, v] of keep) {
    ($(id) as HTMLInputElement).value = v;
    edited.add(id);
  }
  const wm = f.weatherman_motion;
  // HRRR's mean 0-6 km wind (the case's default motion), against the radar fit.
  const [hu, hv] = snd.c.cell.motion_m_s;
  const gap = Math.hypot(tr.u - hu, tr.v - hv) / KT;
  const hrrrDir = ((Math.atan2(hu, hv) * 180) / Math.PI + 360) % 360;
  facts.replaceChildren(
    ...dd("Moving", `toward ${compass(tr.towardDeg)} (${Math.round(tr.towardDeg)}°) at ${Math.round(tr.speedKt)} kt, fitted to ${tr.scans} scans over ${Math.round(tr.minutes)} min${wm ? ` (scan to scan: ${wm.toward_deg}° at ${Math.round(wm.kmh / 1.852)} kt)` : ""}`),
    ...dd("Steering wind", `HRRR mean 0–6 km wind: toward ${compass(hrrrDir)} at ${Math.round(Math.hypot(hu, hv) / KT)} kt${gap >= 10 ? `, ${Math.round(gap)} kt from the radar fit` : ""}`),
    ...dd("Stage", stageText(c.cell.stage, gr, f)),
    ...dd("Updraft", `at the strongest echo, ${f.core[0].toFixed(2)}° N, ${Math.abs(f.core[1]).toFixed(2)}° W`),
    ...dd("Strength", "42–89 % of the parcel speed from the sounding's CAPE, the range measured in supercells"),
    ...dd("Sounding", `HRRR analysis ${snd.hour.slice(11)} UTC at the storm`),
  );
  drawStorm();
  void run();
}

function drawStorm(): void {
  if (!storm) return;
  const tr = fitTrack(storm.frames, scan);
  const r = answer?.release;
  drawRadar($<HTMLCanvasElement>("radar"), storm.frames, scan, tr, num("pos-err") ?? DEFAULT_POSITION_ERROR_M, r && answer?.decision === "go" ? r : null);
}

$<HTMLSelectElement>("storm-scan").addEventListener("change", (e) => selectScan(Number((e.target as HTMLSelectElement).value)));
window.addEventListener("resize", drawStorm);

function markStale(): void {
  if (answer) $("stale").hidden = false;
}

if (params.get("storm")) openStorm(params.get("storm")!);
else if (params.get("hrrr") === "1") fetchHrrr();
else if (params.get("run") === "1") void run();
