// Operator page: a case in, where and when to light the flare out. The engine computes
// the answer in a worker (recommendworker.ts); this file fills the form from a case,
// builds the case from the form, and shows the answer. URL parameters: `case` (an example
// id), `advanced=1`, `run=1` (compute on load), `threads=N`.

import mafCase from "../../examples/cases/maf-20250804.case.json?raw";
import mafHrrrCase from "../../examples/cases/maf-20250804-hrrr.case.json?raw";
import wk82Case from "../../examples/cases/wk82.case.json?raw";
import { drawAnswerMap } from "./answermap";
import type { Case, Flare, Guidance, LatLon, Rec } from "./rectypes";
import type { FromRecommendWorker, ToRecommendWorker } from "./recommendworker";

const FT = 0.3048;
const KT = 1852 / 3600;
const DEFAULT_CEILING_FT = 18000;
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
  setNum("ceiling-ft", c.drone?.ceiling_ft_msl ?? DEFAULT_CEILING_FT);
  setNum("range-km", c.drone?.range_km, 1);
  setNum("launch-lat", c.drone?.launch?.lat, 4);
  setNum("launch-lon", c.drone?.launch?.lon, 4);
  $<HTMLSelectElement>("flare").value = c.base.source.flare ?? "";
  setNum("w-max", c.base.storm.w_max, 1);
  setNum("radius-km", c.base.storm.updraft_radius / 1000, 1);
  setNum("top-km", c.base.storm.top / 1000, 1);
  setNum("motion-err-kt", (c.perturb?.motion_offset_m_s ?? 0) / KT, 1);
  setNum("max-cape", c.severe_limits?.max_cape_j_kg);
  setNum("max-shear-kt", c.severe_limits?.max_bulk_shear_0_6km_m_s != null ? c.severe_limits.max_bulk_shear_0_6km_m_s / KT : undefined);
  $("case-source").textContent = `Case: ${c.name}. Ground elevation comes with the case.`;
}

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
  if (has("w-max") && w != null) c.base.storm.w_max = w;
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
    $("status").textContent = "Releasing the flare at every search point…";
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

const COMPASS = ["N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW", "NW", "NNW"];
const compass = (e: number, n: number) => COMPASS[Math.round(((((Math.atan2(e, n) * 180) / Math.PI + 360) % 360) / 22.5)) % 16];
const fmtFt = (m: number) => `${(Math.round(m / FT / 10) * 10).toLocaleString("en-US")} ft`;
const mins = (s: number) => `${Math.max(1, Math.round(s / 60))}`;
const minus = (x: number) => x.toFixed(0).replace("-", "−");

function where(p: [number, number, number]): string {
  const d = Math.hypot(p[0], p[1]);
  return d < 1 ? "At the updraft centre" : `${(d / 1000).toFixed(1)} km ${compass(p[0], p[1])}`;
}

function launchOffset(c: Case): [number, number] | undefined {
  const cell = c.cell.position, l = c.drone?.launch;
  if (!cell || !l) return undefined;
  const k = (Math.PI / 180) * 6371008.8;
  return [(l.lon - cell.lon) * k * Math.cos((cell.lat * Math.PI) / 180), (l.lat - cell.lat) * k];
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
  $("reason").textContent = a.text.reason;
  $("where").textContent = a.release ? a.text.location : "—";
  $("altitude").textContent = a.release ? a.text.altitude : "—";
  $("when").textContent = a.text.when;
  $("effect").textContent = a.release ? a.text.effect : "—";
  $("confidence").textContent = a.text.confidence || "—";
  $("basis").textContent = a.text.basis;
  $("why").replaceChildren(
    ...a.text.why.map((s) => {
      const li = document.createElement("li");
      li.textContent = s;
      return li;
    }),
  );
  drawMap();
  renderAdvanced();
}

function drawMap(): void {
  if (!answer) return;
  const legend = drawAnswerMap($<HTMLCanvasElement>("map"), answer, {
    advanced: advanced(),
    updraftRadius: answer.case.base.storm.updraft_radius,
    launch: launchOffset(answer.case),
  });
  $("legend").replaceChildren(
    ...legend.map((l) => {
      const [style, text] = l.split("|");
      const s = document.createElement("span");
      s.setAttribute("style", style);
      s.textContent = text;
      return s;
    }),
  );
}

function cell(text: string, sub?: string, cls?: string): HTMLTableCellElement {
  const td = document.createElement("td");
  if (cls) td.className = cls;
  td.append(text);
  if (sub) {
    const s = document.createElement("span");
    s.className = "sub";
    s.textContent = sub;
    td.append(s);
  }
  return td;
}

function compareRow(g: Guidance, limitMin: string): HTMLTableRowElement {
  const tr = document.createElement("tr");
  tr.append(cell(g.label, `${g.rule} Source: ${g.source}.`));
  if (!g.position) {
    const td = cell(g.note ?? "—");
    td.colSpan = 4;
    tr.append(td);
    return tr;
  }
  tr.append(cell(where(g.position), g.reachable ? undefined : g.note));
  tr.append(cell(fmtFt(g.position[2]), "above ground", "num"));
  const t = g.time_to_half_s;
  tr.append(
    t && 2 * t.n >= t.of
      ? cell(`${mins(t.median)} min`, `${mins(t.min)}–${mins(t.max)} min, ${t.n} of ${t.of} variations`, "num")
      : cell(`over ${limitMin} min`, t ? `${t.n} of ${t.of} variations within ${limitMin} min` : `0 of ${answer!.confidence?.members ?? "?"} variations`, "num"),
  );
  const s = g.share_reached;
  tr.append(cell(s ? `${Math.round(100 * s.median)} %` : "—", s ? `${Math.round(100 * s.min)}–${Math.round(100 * s.max)} %` : undefined, "num"));
  tr.append(cell(g.in_zone ? "Yes" : "No"));
  return tr;
}

function renderAdvanced(): void {
  const a = answer;
  if (!a) return;
  const limitMin = mins(a.case.search?.duration_s ?? 1200);
  const head = document.createElement("tr");
  for (const h of ["Source", "Where", "Altitude", "Half at the seeding level", `Share there in ${limitMin} min`, "In the zone"]) {
    const th = document.createElement("th");
    th.textContent = h;
    head.append(th);
  }
  const thead = document.createElement("thead");
  thead.append(head);
  const tbody = document.createElement("tbody");
  for (const g of a.guidance) tbody.append(compareRow(g, limitMin));
  $("compare").replaceChildren(thead, tbody);

  const s = a.setting;
  const c = a.confidence;
  const grid = a.grid;
  const rows: [string, string][] = [
    ["Storm variations", c ? `${c.members} run; ${c.members_delivering} deliver; ${c.members_in_zone} have their fastest point in the zone` : `${a.member_best.length} run; none deliver`],
    ["Cloud base", `${fmtFt(s.cloud_base_agl_m)} above ground (${Math.round(s.cloud_base_agl_m)} m)`],
    ["Drone ceiling", `${fmtFt(s.ceiling_agl_m)} above ground`],
    ["Seeding level", `${minus(s.window_c[1])} to ${minus(s.window_c[0])} °C`],
    ["CAPE", s.cape_j_kg != null ? `${Math.round(s.cape_j_kg).toLocaleString("en-US")} J/kg` : "—"],
    ["0–6 km shear", `${(s.bulk_shear_0_6km_m_s / KT).toFixed(0)} kt (${s.bulk_shear_0_6km_m_s.toFixed(1)} m/s)`],
    ["Severe-storm limits", s.severe_screen],
    ["Search", `${grid.x.length} × ${grid.y.length} points, ${(a.zone_cell_m / 1000).toFixed(1)} km apart, at ${grid.z.map((z) => fmtFt(z)).join(", ")} above ground`],
    ["Sounding", s.sounding_source ?? a.case.name],
  ];
  $("numbers").replaceChildren(
    ...rows.flatMap(([k, v]) => {
      const dt = document.createElement("dt");
      dt.className = "t-label text-ink-faint";
      dt.textContent = k;
      const dd = document.createElement("dd");
      dd.textContent = v;
      return [dt, dd];
    }),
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
  if (id === "case-file" || id === "case") return;
  if (id) edited.add(id);
  markStale();
});
input("advanced-toggle").addEventListener("change", applyAdvanced);
$("save-case").addEventListener("click", () => download("case.json", JSON.stringify(buildCase(), null, 2) + "\n"));
$("save-answer").addEventListener("click", () => answer && download("answer.json", JSON.stringify(answer, null, 2) + "\n"));
window.addEventListener("resize", drawMap);

function markStale(): void {
  if (answer) $("stale").hidden = false;
}

if (params.get("run") === "1") void run();
