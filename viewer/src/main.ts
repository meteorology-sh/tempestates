import init from "./wasm/sim_wasm.js";
import type { FromWorker, JobKind, Slot, ToWorker } from "./simprotocol";
import v0Baseline from "../../examples/v0-baseline.json?raw";
import v0Cloudlab from "../../examples/v0-cloudlab-hover.json?raw";
import v1Wk82 from "../../examples/v1-wk82.json?raw";
import v1Wk82Hygro from "../../examples/v1-wk82-hygroscopic.json?raw";
import v1Wk82Lifecycle from "../../examples/v1-wk82-lifecycle.json?raw";
import v1Wk82Downdraft from "../../examples/v1-wk82-downdraft.json?raw";
import v1Texas from "../../examples/v1-texas.json?raw";
import v1TexasStrong from "../../examples/v1-texas-strong.json?raw";
import v1TexasNarrow from "../../examples/v1-texas-narrow.json?raw";
import v1TexasDowndraft from "../../examples/v1-texas-downdraft.json?raw";
import v1TexasGrowing from "../../examples/v1-texas-growing.json?raw";
import v1TexasDying from "../../examples/v1-texas-dying.json?raw";
import v1TexasElevated from "../../examples/v1-texas-elevated.json?raw";
import v1TexasNoUpdraft from "../../examples/v1-texas-no-updraft.json?raw";
import v1TexasModest from "../../examples/v1-texas-modest.json?raw";
import v1TexasNewCell from "../../examples/v1-texas-new-cell.json?raw";
import v1Maf20250804 from "../../examples/v1-maf-20250804.json?raw";
import v1Maf20250804Hrrr from "../../examples/v1-maf-20250804-hrrr.json?raw";
import { Orbit, Renderer } from "./render";
import { palette, rampCss, rgb } from "./palette";
import { compose, downloadPng } from "./snapshot";
import { isSeason } from "./evenings";
import { flareAverage, flareSpec, hasSeason, ReleaseMap, showsFor, type MapResult } from "./releasemap";
import { PlanBox } from "./planbox";
import { SCENARIOS, describe, droneOf, droneVelocity, droneWords, flareOf, inflowSide, renderTable, updraftFloor, withDrone, withFlare, type DroneMotion, type FlareKind } from "./scenarios";
import { drawUpdraftChart, drawUpdraftProfile, type ChartRun } from "./updraftchart";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

const EXAMPLES: Record<string, string> = {
  "v1-wk82": v1Wk82,
  "v1-wk82-hygroscopic": v1Wk82Hygro,
  "v1-wk82-lifecycle": v1Wk82Lifecycle,
  "v1-wk82-downdraft": v1Wk82Downdraft,
  "v1-texas": v1Texas,
  "v1-texas-strong": v1TexasStrong,
  "v1-texas-narrow": v1TexasNarrow,
  "v1-texas-downdraft": v1TexasDowndraft,
  "v1-texas-growing": v1TexasGrowing,
  "v1-texas-dying": v1TexasDying,
  "v1-texas-elevated": v1TexasElevated,
  "v1-texas-no-updraft": v1TexasNoUpdraft,
  "v1-texas-modest": v1TexasModest,
  "v1-texas-new-cell": v1TexasNewCell,
  "v1-maf-20250804": v1Maf20250804,
  "v1-maf-20250804-hrrr": v1Maf20250804Hrrr,
  "v0-baseline": v0Baseline,
  "v0-cloudlab-hover": v0Cloudlab,
};

interface ColourMode {
  label: string;
  v1Only: boolean;
  /** Meaningful for the ice (silver iodide) flare only. */
  iceOnly?: boolean;
  range: (cfg: any) => [number, number];
  unit: string;
}

const MODES: Record<string, ColourMode> = {
  height: { label: "height", v1Only: false, range: (c) => [0, c.storm.top], unit: "m" },
  age: { label: "age since emission", v1Only: false, range: (c) => [0, c.duration], unit: "s" },
  ingested: { label: "ever ingested (0/1)", v1Only: false, range: () => [0, 1], unit: "" },
  temperature: { label: "temperature", v1Only: true, range: () => [-50, 30], unit: "°C" },
  window_time: { label: "time in the seeding band", v1Only: true, iceOnly: true, range: () => [0, 240], unit: "s" },
  activated_o24: { label: "AgI frozen fraction, O24 (lab)", v1Only: true, iceOnly: true, range: () => [0, 0.97], unit: "" },
};

const pct = (x: number) => `${(100 * x).toFixed(1)} %`;
const pct2 = (x: number) => `${(100 * x).toFixed(2)} %`;
const min = (s: number) => `${(s / 60).toFixed(1)} min`;

function metrics(s: any): string {
  const f = s.fate;
  const lines = [
    `ingested            ${pct(s.frac_ingested)}`,
    `cloud base          ${s.cloud_base_m.toFixed(0)} m`,
    `fate now: in updraft ${pct(f.in_updraft)}, detrained aloft ${pct(f.detrained_aloft)},`,
    `  missed below base ${pct(f.missed_below_base)}, missed aloft ${pct(f.missed_aloft)}`,
  ];
  const k = s.sinks;
  if (k) {
    lines.push(`sinks now: anvil ${pct(k.anvil)} (above ${(k.anvil_base_m / 1000).toFixed(1)} km), flank ${pct(k.flank)}` + (k.downdraft !== undefined && k.downdraft !== null ? `,` : ""));
    if (k.downdraft !== undefined && k.downdraft !== null)
      lines.push(`  downdraft ${pct(k.downdraft)}, outflow ${pct(k.outflow)}; ever in the downdraft ${pct(k.ever_in_downdraft)}`);
  }
  const v = s.v1;
  if (v) {
    lines.push(`reached band        ${pct(v.frac_reached_window)}`);
    if (v.time_to_window_s) {
      const q = v.time_to_window_s;
      lines.push(`time to band        ${min(q.p50)} (p10 ${min(q.p10)}, p90 ${min(q.p90)})`);
      lines.push(`time in band p50    ${v.time_in_window_s.p50.toFixed(0)} s`);
    }
    lines.push(`updraft at release  ${s.w_at_release_m_s.toFixed(1)} m/s (${(s.w_at_release_m_s * 196.85).toFixed(0)} ft/min)`);
    lines.push(`half in the band    ${v.time_to_half_in_window_s != null ? `after ${min(v.time_to_half_in_window_s)}` : "fewer than half arrived"}`);
    if (v.agi) {
      const a = v.agi;
      lines.push(`AgI activated (all in-cloud exposure):`);
      lines.push(`  O24 lab ${pct2(a.activated_total.o24)}  vs  M25 field ${pct2(a.activated_total.m25)}`);
      lines.push(`  ${pct(a.frac_total_extrapolated)} of it outside the measured ${a.measured_range_c[0]}…${a.measured_range_c[1]} °C`);
      const n = a.ice_nuclei;
      if (n) {
        lines.push(`ice nuclei (ICE chamber yield, another formulation):`);
        lines.push(`  ${n.per_gram_emitted.toExponential(2)} per gram emitted, ${pct(n.frac_held_at_cold_limit)} held at the −10.5 °C value`);
        lines.push(`  peak ${n.peak_per_litre.toFixed(0)} /L in a ${n.cell_m} m cell (${n.particles_in_peak_cell} particles), mean ${n.mean_per_litre.toFixed(0)} /L`);
        lines.push(`  growth, fallout, and activation time set to zero: an upper bound`);
      }
    }
  }
  const ae = s.aerosol;
  if (ae) {
    lines.push(`flare particles (${ae.flare}, ${ae.particles_per_g.toExponential(1)} per g, dry, passive):`);
    lines.push(`  peak ${ae.peak_per_cm3.toFixed(2)} /cm³ in a ${ae.cell_m} m cell (${ae.particles_in_peak_cell} particles), mean ${ae.mean_per_cm3.toFixed(2)} /cm³`);
    if (ae.peak_larger_than_1um_per_cm3 !== undefined && ae.peak_larger_than_1um_per_cm3 !== null)
      lines.push(`  larger than 1 µm: peak ${ae.peak_larger_than_1um_per_cm3.toFixed(3)} /cm³, mean ${ae.mean_larger_than_1um_per_cm3.toFixed(3)} /cm³`);
  }
  const lc = s.lifecycle;
  if (lc) {
    lines.push(`cloud age ${min(lc.age_now_s)} of a ${min(lc.lifetime_s)} life (prescribed); updraft at ${pct(lc.strength_now)} of peak`);
    lines.push(`ingested in the cloud's first half-life: ${pct(lc.frac_ingested_first_half_life)} of emitted, ${pct(lc.share_of_ingested_in_first_half_life)} of ingested`);
    if (lc.age_at_ingestion_s) lines.push(`  cloud age at ingestion: median ${min(lc.age_at_ingestion_s.p50)} (p10 ${min(lc.age_at_ingestion_s.p10)}, p90 ${min(lc.age_at_ingestion_s.p90)})`);
  }
  const cc = s.ccn_increment;
  if (cc) {
    lines.push(`entering cloud base in the updraft: ${(cc.frac_entered_cloud * 100).toFixed(1)} %`);
    const q = cc.at_entry_per_cm3;
    if (q) {
      lines.push(`  at entry (${cc.cell_m} m cube): p10 ${q.p10.toFixed(2)}, median ${q.p50.toFixed(2)}, p90 ${q.p90.toFixed(2)} /cm³`);
      const q1 = cc.at_entry_larger_than_1um_per_cm3, q2 = cc.at_entry_larger_than_2um_per_cm3;
      if (q1) lines.push(`  larger than 1 µm: median ${q1.p50.toFixed(3)} /cm³${q2 ? `; larger than 2 µm: ${(q2.p50 * 1000).toFixed(1)} /L` : ""}`);
    }
    const b = cc.background;
    if (b && q) {
      const pct = b.upper_bound_ratio_p50.map((r: number) => (r * 100).toFixed(1));
      lines.push(`  vs ${b.id} CCN (roberts2026ccn) at ${b.supersaturation_pct.join(" / ")} % SS: at most ${pct.join(" / ")} % (every flare particle counted as a CCN)`);
    }
  }
  return lines.join("\n");
}

// Where the released particles are now: the sink partition (plan §1, §4). Every emitted
// particle is in exactly one row, so the rows add up to 100 %. The downdraft rows exist
// only when the storm has a prescribed downdraft.
function renderSinks(k: any, box: HTMLElement) {
  if (!k) {
    box.innerHTML = "";
    return;
  }
  const anvil = `${(k.anvil_base_m / 1000).toFixed(1)} km`;
  const rows: [string, string, string][] = [
    ["in_updraft", "In the updraft", "inside the updraft now"],
    ["downdraft", "In the downdraft", "inside the prescribed downdraft now"],
    ["outflow", "Outflow pool", "has been in the downdraft; now below cloud base and in neither draft"],
    ["anvil", `Anvil level, above ${anvil}`, `taken in earlier; now out of the updraft at or above ${anvil}, half the storm top`],
    ["detrained_mid_level", "Mid-level", `taken in earlier; now out of the updraft between cloud base and ${anvil}`],
    ["detrained_below_base", "Below base, after", "taken in earlier; now out of the updraft below cloud base"],
    ["flank", "Flank", "above cloud base, outside the updraft: it passed the updraft on the side"],
    ["not_ingested_below_base", "Below base", "below cloud base: on its way in, or passed underneath"],
  ];
  box.innerHTML = rows
    .filter(([key]) => typeof k[key] === "number")
    .map(([key, label, def]) => {
      const value = Math.max(0, Math.min(100, k[key] * 100));
      const style = key === "in_updraft" ? "progress progress-accent" : "progress";
      return `<div class="fate-row" title="${label}: ${def}">
        <span class="fate-label">${label}</span>
        <progress class="fate-progress ${style}" value="${value.toFixed(1)}" max="100" aria-label="${label}"></progress>
        <span class="fate-value">${value.toFixed(1)}%</span>
      </div>`;
    })
    .join("");
}

const minus = (x: number | string) => String(x).replace("-", "−");
/** The configuration with its release at `pos` (m); the same text when it is there already. */
function withPosition(json: string, pos: number[]): string {
  const c = JSON.parse(json);
  if (JSON.stringify(c.source.position) === JSON.stringify(pos)) return json;
  c.source.position = pos;
  return JSON.stringify(c, null, 2);
}
/** The release start of a configuration, for labels and exports. */
const releaseText = (cfg: any) => {
  const p = cfg?.source?.position;
  return p ? `release ${minus((p[0] / 1000).toFixed(1))}, ${minus((p[1] / 1000).toFixed(1))} km, ${Math.round(p[2])} m` : "";
};

/** The flare-specific result: how much reached where the flare seeds, and what it put
 * there. Ice (silver iodide) seeds in the seeding band in the updraft; salt at cloud base. */
function seeding(s: any): { big: string; desc: string; effBig: string; effDesc: string } {
  const cc = s.ccn_increment;
  if (cc) {
    const q = cc.at_entry_per_cm3, b = cc.background;
    return {
      big: pct(cc.frac_entered_cloud),
      desc: `entered cloud base in the updraft${cc.time_to_entry_s ? `, median after ${min(cc.time_to_entry_s.p50)}` : ""}`,
      effBig: q ? `${q.p50.toFixed(1)} /cm³` : "—",
      effDesc: q && b ? `salt particles at cloud base, at most ${(b.upper_bound_ratio_p50[1] * 100).toFixed(1)} % of the cloud's own CCN` : "salt particles at cloud base",
    };
  }
  const v = s.v1;
  if (!v) return { big: "—", desc: "seeding level: needs a sounding", effBig: "—", effDesc: "seeding effect: needs a sounding" };
  const n = v.agi?.ice_nuclei;
  return {
    big: pct(v.frac_reached_window),
    desc: `reached the seeding band${v.time_to_window_s ? `, median after ${min(v.time_to_window_s.p50)}` : ""}`,
    effBig: n ? `${Math.round(n.peak_per_litre).toLocaleString("en-US")} /L` : "—",
    effDesc: n ? `ice nuclei in the densest ${n.cell_m} m cell, an upper bound` : "ice nuclei: no yield for this flare",
  };
}

function renderSummary(s: any) {
  $<HTMLElement>("ingested-big").textContent = pct(s.frac_ingested);
  const k = seeding(s);
  $("seed-big").textContent = k.big;
  $("seed-desc").textContent = k.desc;
  $("effect-big").textContent = k.effBig;
  $("effect-desc").textContent = k.effDesc;
  renderSinks(s.sinks, $("fate-bars"));
}

function renderB(s: any, cfg: any, average = "") {
  const k = seeding(s);
  const bits = [releaseText(cfg), average || `taken in ${pct(s.frac_ingested)}`, `${average ? "in this storm " : ""}${k.big} ${k.desc.split(",")[0]}`, `${k.effBig} ${k.effDesc.split(",")[0]}`];
  $("compare-stats").textContent = bits.join(" · ");
}

function resetReadout() {
  for (const id of ["ingested-big", "seed-big", "effect-big"]) $<HTMLElement>(id).textContent = "—";
  for (const id of ["seed-desc", "effect-desc"]) $<HTMLElement>(id).textContent = "";
  $("fate-bars").innerHTML = "";
}

/** One line on what the flare is and where it seeds. */
function flareNote(cfg: any): string {
  const src = cfg.source;
  const burn = `burns ${(src.burn_duration / 60).toFixed(1).replace(/\.0$/, "")} min`;
  return src.agent === "hygroscopic"
    ? `${(src.mass_g / 1000).toLocaleString("en-US")} kg of salt, ${burn}. It seeds where the plume enters cloud base in the updraft.`
    : `${src.mass_g.toLocaleString("en-US")} g of silver iodide, ${burn}. It seeds where the plume reaches the seeding band in the updraft.`;
}

type Frame = Extract<FromWorker, { type: "frame" }>;

// One run in the plume view. A is always there; B is the optional comparison run, drawn
// beside A with the same camera and A's colour scale.
type Run = {
  slot: Slot;
  gen: number;
  cfg: any;
  cur: { fidelity: string; time: number; finished: boolean; summary: string } | null;
  renderer: Renderer;
  pending: boolean; // a step request is out
  /** Cloud base of the loaded run, m above ground (V1). */
  cloudBase?: number;
  /** The seeding band in the updraft, m above ground (V1, ice flare). */
  windowM?: [number | null, number | null];
  /** Its flare's average over the season's storms, in words. */
  average?: string;
};

async function main() {
  // The main thread keeps the single-threaded module for the map view's run rebuilds;
  // runs themselves step in the simulation worker.
  await init();

  const orbit = new Orbit();
  const plan = new PlanBox($("plan") as HTMLCanvasElement, $("plan-readout"));
  const planB = new PlanBox($("plan-b") as HTMLCanvasElement, $("plan-b-readout"));
  window.addEventListener("resize", () => {
    plan.invalidate();
    planB.invalidate();
  });
  const runs: Record<Slot, Run> = {
    a: { slot: "a", gen: 0, cfg: null, cur: null, renderer: new Renderer($("view") as HTMLCanvasElement, orbit), pending: false },
    b: { slot: "b", gen: 0, cfg: null, cur: null, renderer: new Renderer($("view-b") as HTMLCanvasElement, orbit), pending: false },
  };
  const A = runs.a, B = runs.b;
  let chartKey = "";
  const renderer = A.renderer;
  const configBox = $<HTMLTextAreaElement>("config");
  const configBoxB = $<HTMLTextAreaElement>("config-b");
  const exampleSel = $<HTMLSelectElement>("example");
  const compareSel = $<HTMLSelectElement>("compare-b");
  const colourSel = $<HTMLSelectElement>("colour");
  // The updraft scenarios, the first the one to start from. The other examples stay
  // reachable by ?example= (hidden), for the checks and the response map.
  for (const sel of [exampleSel, compareSel]) {
    for (const [id, sc] of Object.entries(SCENARIOS)) if (EXAMPLES[id]) sel.add(new Option(sc.label, id));
    for (const id of Object.keys(EXAMPLES))
      if (!SCENARIOS[id]) {
        const o = new Option(id, id);
        o.hidden = true;
        sel.add(o);
      }
  }
  const updateExampleNote = () => {
    $("example-note").textContent = SCENARIOS[exampleSel.value]?.note ?? "";
    // Comparisons that change one thing.
    const hints = $("compare-hints");
    hints.replaceChildren();
    for (const c of SCENARIOS[exampleSel.value]?.compare ?? []) {
      const b = document.createElement("button");
      b.className = "btn btn-outline btn-xs normal-case";
      b.textContent = c.why;
      b.title = `Compare with: ${SCENARIOS[c.id].label}`;
      b.addEventListener("click", () => {
        compareSel.value = c.id;
        compareSel.dispatchEvent(new Event("change"));
      });
      hints.append(b);
    }
  };
  for (const [key, m] of Object.entries(MODES)) colourSel.add(new Option(m.label, key));
  // URL parameters open a view directly: ?example=v1-texas&colour=temperature&t=900, with
  // &b=v1-texas-downdraft for a side-by-side run, or
  // ?view=map&metric=frac_ingested&z=0&y=4&point=42&compare=A:agi.activated_total.m25
  const params = new URLSearchParams(location.search);
  if (params.get("example") && EXAMPLES[params.get("example")!]) exampleSel.value = params.get("example")!;
  updateExampleNote();
  if (params.get("colour") && MODES[params.get("colour")!]) colourSel.value = params.get("colour")!;
  const frameSel = $<HTMLSelectElement>("frame");
  if (params.get("frame") === "ground") frameSel.value = "ground";
  // The flare: ?flare=ice|salt, else the example's own.
  let flare: FlareKind = params.get("flare") === "salt" || params.get("flare") === "ice" ? (params.get("flare") as FlareKind) : flareOf(JSON.parse(EXAMPLES[exampleSel.value]));
  // What the drone does during the burn: ?drone=storm|hold, else the example's own; null for
  // another velocity in an edited configuration.
  let drone: DroneMotion | null = params.get("drone") === "storm" || params.get("drone") === "hold" ? (params.get("drone") as DroneMotion) : droneOf(JSON.parse(EXAMPLES[exampleSel.value]));
  const flared = (json: string) => withDrone(withFlare(json, flare, v1Wk82, v1Wk82Hygro), drone);
  const showFlare = () => {
    for (const k of ["ice", "salt"] as FlareKind[]) {
      $(`flare-${k}`).classList.toggle("tab-active", flare === k);
      $(`flare-${k}`).setAttribute("aria-selected", String(flare === k));
    }
  };
  showFlare();
  // One toggle under each top view: A and B share the drone.
  const droneButtons = [...document.querySelectorAll<HTMLButtonElement>("[data-drone]")];
  const showDrone = (cfg: any) => {
    for (const b of droneButtons) b.setAttribute("aria-pressed", String(drone === b.dataset.drone));
    for (const g of document.querySelectorAll<HTMLElement>(".drone-toggle")) g.title = droneWords(cfg).long;
  };
  configBox.value = flared(EXAMPLES[exampleSel.value]);
  const releaseOf = (json: string): number[] => JSON.parse(json).source.position;
  let comparing = false;
  // The scenario each slot was opened with (an example or a map point), so a moved
  // release can go back to it.
  const origin: Record<Slot, string> = { a: configBox.value, b: "" };
  if (params.get("b") && EXAMPLES[params.get("b")!]) {
    compareSel.value = params.get("b")!;
    // A and B share one flare: B starts at A's release.
    origin.b = flared(EXAMPLES[compareSel.value]);
    configBoxB.value = withPosition(origin.b, releaseOf(configBox.value));
    comparing = true;
    $<HTMLDetailsElement>("compare-details").open = true;
  }
  // ?particles=N overrides the examples' particle count (used to measure the budget).
  const nParam = Number(params.get("particles"));
  if (nParam > 0) {
    for (const box of [configBox, configBoxB]) {
      if (!box.value) continue;
      const c = JSON.parse(box.value);
      c.particles = Math.round(nParam);
      box.value = JSON.stringify(c, null, 2);
    }
  }

  // The simulation worker. ?threads=N sets the pool size (default: all logical cores);
  // ?threads=1 forces the single-threaded build.
  const worker = new Worker(new URL("./simworker.ts", import.meta.url), { type: "module" });
  const send = (m: ToWorker) => worker.postMessage(m);
  const wantThreads = Math.max(1, Math.round(Number(params.get("threads")) || navigator.hardwareConcurrency || 1));
  let engine = { threaded: false, threads: 1, note: "" };
  let refresh = false; // the next request should come back even with no steps (colour change)
  let waiters: ((m: FromWorker) => void)[] = [];
  const reply = () => new Promise<FromWorker>((resolve) => waiters.push(resolve));

  let playing = true;
  type Mode = "plume" | "map";
  let mode: Mode = "plume";
  const speed = $<HTMLInputElement>("speed");
  let lastSummary = 0;
  const active = (): Run[] => (comparing && B.cur ? [A, B] : [A]);
  const chosen = (id: string) => {
    const sel = $<HTMLSelectElement>(id);
    return sel.selectedOptions[0]?.text ?? sel.value;
  };


  function scenarioTable() {
    if (!A.cfg) return;
    const two = comparing && B.cfg;
    const table = $("scenario-table") as HTMLTableElement;
    renderTable(table, describe(A.cfg, A.cloudBase), two ? describe(B.cfg, B.cloudBase) : undefined);
    if (two) ($("scenario-details") as HTMLDetailsElement).open = true;
  }


  function layout() {
    scenarioTable();
    const split = comparing && mode === "plume";
    const inPlume = mode === "plume";
    $("stage").classList.toggle("split", split);
    $("stage").classList.toggle("with-strip", inPlume);
    $("planbox-b").hidden = !split;
    planB.invalidate();
    // Side by side, each top view is headed by its storm.
    $("plan-title").textContent = split ? `A · ${chosen("example")}` : "Top view";
    $("plan-title").classList.toggle("is-run", split);
    $("plan-b-title").textContent = `B · ${chosen("compare-b")}`;
    $("plan-b-title").classList.add("is-run");
    $("view-b").hidden = !split;
    $("clock-b").hidden = !comparing;
    $("compare-strip").hidden = !comparing;
    $("b-advanced").hidden = !comparing;
  }

  // Jobs on the worker: the release map.
  let jobId = 0;
  const jobs = new Map<number, { resolve: (r: string) => void; reject: (e: Error) => void; progress: (s: number) => void }>();
  const runJob = (kind: JobKind, spec: string, progress: (share: number) => void) =>
    new Promise<string>((resolve, reject) => {
      const id = ++jobId;
      jobs.set(id, { resolve, reject, progress });
      send({ type: "job", id, kind, spec });
    });
  const cancelJobs = () => {
    for (const [id, j] of jobs) {
      send({ type: "cancel", id });
      j.reject(new Error("cancelled"));
    }
    jobs.clear();
  };
  const current = () => (A.cfg && A.cur ? { cfg: A.cfg, cloudBase: A.cloudBase ?? NaN } : null);
  // The flare's average over the season's storms: the Result card's main figure, because the
  // storm in the view is one example and a flare's share differs widely from storm to storm.
  let averageRun = 0;
  const averages = new Map<string, MapResult>();
  function showAverage(r: Run, m: MapResult | null, failed = "") {
    const a = m && flareAverage(r.cfg, m);
    // Whole percent: which particles a run draws moves it by half a point.
    const share = a ? `${Math.round(a.share * 100)} %` : "";
    r.average = a ? `${share} on average over ${a.storms} storms` : failed ? "no average" : "averaging over the season's storms …";
    if (r.slot === "b") {
      if (B.cur?.summary) renderB(JSON.parse(B.cur.summary), B.cfg, r.average);
      return;
    }
    const w = r.cfg.storm.w_max;
    const storms = `Texas storms with this updraft${w > 0 ? ` (${w} m/s)` : ""}`;
    $("average-big").textContent = a ? share : failed ? "—" : "…";
    $("average-desc").textContent = a
      ? `${a.desc}, averaged over ${a.storms} ${storms}.${a.few === undefined ? "" : ` In ${a.few} of them less than 10 % does.`}`
      : failed || `Lighting the flare in the winds of ${storms}.`;
  }
  /** Computes it for the shown runs, or shows what was computed before. */
  async function updateAverages() {
    const run = ++averageRun;
    const spec = (r: Run) => (r.cur && hasSeason(r.cfg) ? flareSpec(r.cfg, r.cloudBase ?? NaN) : undefined);
    const own = !spec(A);
    $("average").hidden = own;
    $("ingested-stat").hidden = !own;
    if (mode !== "plume" || benchSeconds > 0) return;
    cancelJobs();
    for (const r of active()) {
      const s = spec(r);
      if (!s) {
        r.average = "";
        continue;
      }
      const key = JSON.stringify(s);
      if (!averages.has(key)) {
        showAverage(r, null);
        try {
          averages.set(key, JSON.parse(await runJob("average", key, () => {})) as MapResult);
        } catch (e) {
          if (run === averageRun) showAverage(r, null, e instanceof Error ? e.message : String(e));
        }
        if (run !== averageRun) return;
      }
      if (averages.has(key)) showAverage(r, averages.get(key)!);
    }
  }
  // For the browser check: the sweep behind A's average, and its result.
  (window as any).__average = () => {
    const s = A.cur && hasSeason(A.cfg) ? flareSpec(A.cfg, A.cloudBase ?? NaN) : null;
    return s ? { spec: s, map: averages.get(JSON.stringify(s)) ?? null } : null;
  };
  const releaseMap = new ReleaseMap($<HTMLCanvasElement>("mapview"), {
    current,
    runJob,
    cancelJobs,
    openPoint: (pos) => {
      configBox.value = withPosition(configBox.value, pos);
      if (comparing) configBoxB.value = withPosition(configBoxB.value, pos);
      setMode("plume");
      restart();
    },
  });
  (window as any).__map = releaseMap;

  const HEADINGS: Record<Mode, [string, string]> = {
    plume: ["Where does the flare go?", "Drag the flare in the top view."],
    map: ["Where should I light it?", "Each square is one flare, lit there relative to the updraft. Click a square to read it; double-click to watch it in Plume 3D."],
  };
  const showHelp = () => {
    const say = !A.cfg
      ? ""
      : mode === "map"
        ? ` The drone is ${droneWords(A.cfg).short}.`
        : hasSeason(A.cfg)
          ? ` The big number is the share that ${showsFor(A.cfg)[0].desc}, averaged over a season's storms; the 3D view shows one example.`
          : " The big number is how much of it the updraft takes in.";
    $("view-help").textContent = HEADINGS[mode][1] + say;
  };

  function setMode(m: Mode) {
    mode = m;
    for (const k of ["plume", "map"] as Mode[]) {
      $(`tab-${k}`).classList.toggle("tab-active", m === k);
      $(`tab-${k}`).setAttribute("aria-selected", String(m === k));
      $(`${k}-panel`).classList.toggle("hidden", m !== k);
      $(`${k}-panel`).hidden = m !== k;
    }
    $("transport").hidden = m !== "plume";
    $("strip").hidden = m !== "plume";
    $("motion-note").hidden = m !== "plume";
    plan.invalidate();
    $("view").hidden = m !== "plume";
    $("view-title").textContent = HEADINGS[m][0];
    showHelp();
    for (const el of document.querySelectorAll<HTMLElement>("[data-plume-only]")) el.hidden = m !== "plume";
    if (m === "map") {
      averageRun++;
      cancelJobs();
    }
    releaseMap.setVisible(m === "map");
    if (m === "plume") void updateAverages();
    layout();
  }
  $("tab-plume").addEventListener("click", () => setMode("plume"));
  $("tab-map").addEventListener("click", () => setMode("map"));

  // One colour scale for A and B, from A's configuration.
  const colourRange = (): [number, number] => (A.cfg ? MODES[colourSel.value].range(A.cfg) : [0, 1]);
  function legend() {
    const m = MODES[colourSel.value];
    const [lo, hi] = colourRange();
    $("ramp").style.background = rampCss();
    $("ramp-lo").textContent = `${lo} ${m.unit}`;
    $("ramp-hi").textContent = `${hi} ${m.unit}${comparing ? " (A and B on one scale)" : ""}`;
  }

  // ?bench=SECONDS measures the particle budget (docs/research/BUDGET.md); see benchDone.
  const benchSeconds = Number(params.get("bench"));
  type Bench = {
    until: number;
    last: number;
    frame: number[];
    draw: number[];
    update: number[];
    step: number[];
    upload: number[];
    summary: number[];
    lastUpdate: number;
  };
  let bench: Bench | null = null;
  let benchShown = false;
  const median = (v: number[]) => [...v].sort((a, b) => a - b)[Math.floor(v.length / 2)] ?? NaN;

  // Ground frame: storm-relative positions plus the storm's displacement since t = 0.
  function placeFrame(r: Run) {
    const t = r.cur?.time ?? 0;
    const m = r.cfg?.storm.motion ?? [0, 0];
    const ground = frameSel.value === "ground";
    if (ground) r.renderer.setOffset((m[0] * t) / 1000, (m[1] * t) / 1000);
    else r.renderer.setOffset(0, 0);
    if (!r.cfg) return;
    const v = droneVelocity(r.cfg);
    r.renderer.setDrone([(v[0] - (ground ? 0 : m[0])) / 1000, (v[1] - (ground ? 0 : m[1])) / 1000], r.cfg.source.burn_duration, t);
    (r.slot === "a" ? plan : planB).setTime(t);
    if (r.slot === "a") $("motion-note").textContent = `Drone ${droneWords(r.cfg).short} · view ${ground ? "fixed to the ground" : "moves with the storm"}${hasSeason(r.cfg) ? " · one example storm" : ""}`;
  }
  frameSel.addEventListener("change", () => {
    placeFrame(A);
    placeFrame(B);
  });

  function onFrame(r: Run, f: Frame) {
    const t0 = performance.now();
    r.renderer.setParticles(f.positions, f.values, colourRange());
    (r.slot === "a" ? plan : planB).setParticles(f.positions, f.values, colourRange());
    const upload = performance.now() - t0;
    r.cur = { fidelity: r.cur?.fidelity ?? "", time: f.time, finished: f.finished, summary: f.summary ?? r.cur?.summary ?? "" };
    placeFrame(r);
    const lc = r.cfg.storm.lifecycle;
    const age = lc ? ` · cloud ${min(lc.age_at_start_s + f.time)} old` : "";
    const who = comparing ? `${r.slot.toUpperCase()}: ` : "";
    $(r.slot === "a" ? "clock" : "clock-b").textContent = `${who}t = ${f.time.toFixed(0)} s${age}${f.finished ? " (finished)" : ""}`;
    if (r.slot === "a" && !scrubbing) {
      scrub.value = String(f.time);
      scrubLabel(f.time);
    }
    transportLabel();
    if (f.summary) {
      const s = JSON.parse(f.summary);
      if (r.slot === "a") {
        if (!bench && !benchShown) $("metrics").textContent = (comparing ? "A\n" : "") + metrics(s);
        $("summary").textContent = f.summary;
        renderSummary(s);
      } else {
        $("metrics-b").textContent = "B\n" + metrics(s);
        $("summary-b").textContent = f.summary;
        renderB(s, B.cfg, B.average);
      }
    }
    if (r.slot !== "a") return;
    if (bench && bench.until > 0 && t0 > bench.until - benchSeconds * 1000) {
      if (bench.lastUpdate > 0) bench.update.push(t0 - bench.lastUpdate);
      bench.step.push(f.stepMs);
      bench.upload.push(upload);
      if (f.summary) bench.summary.push(f.summaryMs);
    }
    if (bench) bench.lastUpdate = t0;
  }

  worker.onmessage = (e: MessageEvent<FromWorker>) => {
    const m = e.data;
    if (m.type === "job-progress" || m.type === "job-done" || m.type === "job-error") {
      const j = jobs.get(m.id);
      if (!j) return;
      if (m.type === "job-progress") j.progress(m.share);
      else {
        jobs.delete(m.id);
        if (m.type === "job-done") j.resolve(m.result);
        else j.reject(new Error(m.message));
      }
      return;
    }
    if (m.type === "frame" || m.type === "error") {
      const r = runs[m.slot];
      // A reply from a run that has since been replaced is dropped.
      if (m.gen === r.gen) {
        r.pending = false;
        if (m.type === "frame") onFrame(r, m);
        else $("error").textContent = `${comparing ? `${m.slot.toUpperCase()}: ` : ""}${m.message}`;
      }
    }
    const w = waiters;
    waiters = [];
    for (const r of w) r(m);
  };

  send({ type: "init", threads: wantThreads });
  const ready = await reply();
  if (ready.type === "ready") engine = ready;
  $("engine").textContent =
    `engine: WebAssembly, ${engine.threaded ? `${engine.threads} threads` : "1 thread"}` +
    (engine.note ? ` (${engine.note})` : "") +
    (self.crossOriginIsolated ? "" : " · cross-origin isolation unavailable");

  /** Load one configuration into a slot of the worker. Resolves once it is set up. */
  async function load(r: Run, text: string): Promise<boolean> {
    try {
      r.cfg = JSON.parse(text);
    } catch (e) {
      $("error").textContent = `${r.slot === "b" ? "B: " : ""}${e instanceof Error ? e.message : e}`;
      r.cur = null;
      return false;
    }
    const g = ++r.gen;
    r.pending = false;
    send({ type: "load", slot: r.slot, gen: g, config: text });
    let m: FromWorker;
    do m = await reply();
    while (!((m.type === "loaded" || m.type === "error") && m.slot === r.slot && m.gen === g));
    if (m.type === "error" || g !== r.gen) {
      r.cur = null;
      return false;
    }
    const cfg = r.cfg;
    r.cur = { fidelity: m.fidelity, time: 0, finished: false, summary: m.summary };
    const v1 = JSON.parse(m.summary).v1;
    const salty = cfg.source.agent === "hygroscopic";
    const nc = cfg.storm.new_cell;
    const newCell = nc ? { offsetKm: [nc.offset[0] / 1000, nc.offset[1] / 1000] as [number, number], radiusKm: nc.updraft_radius / 1000 } : undefined;
    r.windowM = v1 && !salty ? v1.window_core_m : undefined;
    r.renderer.setStorm({
      radiusKm: cfg.storm.w_max > 0 ? cfg.storm.updraft_radius / 1000 : 0,
      cloudBaseKm: (r.cloudBase = m.cloudBase) / 1000,
      topKm: cfg.storm.top / 1000,
      baseKm: (cfg.storm.base ?? 0) / 1000,
      // The seeding window matters for the ice flare; the salt flare seeds at cloud base.
      windowKm: v1 && !salty ? (v1.window_core_m.map((z: number | null) => (z === null ? null : z / 1000)) as [number | null, number | null]) : undefined,
      downdraft: cfg.storm.downdraft
        ? {
            offsetKm: [cfg.storm.downdraft.offset[0] / 1000, cfg.storm.downdraft.offset[1] / 1000],
            radiusKm: cfg.storm.downdraft.radius / 1000,
            topKm: cfg.storm.downdraft.top / 1000,
          }
        : undefined,
      newCell,
    });
    r.renderer.setRelease(cfg.source.position.map((m: number) => m / 1000) as [number, number, number]);
    (r.slot === "a" ? plan : planB).setStorm(
        {
          radiusKm: cfg.storm.w_max > 0 ? cfg.storm.updraft_radius / 1000 : 0,
          motion: cfg.storm.motion ?? [0, 0],
          inflow: inflowSide(cfg, updraftFloor(cfg, m.cloudBase))?.from,
          downdraft: cfg.storm.downdraft
            ? { offsetKm: [cfg.storm.downdraft.offset[0] / 1000, cfg.storm.downdraft.offset[1] / 1000], radiusKm: cfg.storm.downdraft.radius / 1000 }
            : undefined,
          newCell,
          drone: {
            velocity: droneVelocity(cfg).map((v, k) => (v - (cfg.storm.motion?.[k] ?? 0)) / 1000) as [number, number],
            burnS: cfg.source.burn_duration,
          },
        },
        [cfg.source.position[0] / 1000, cfg.source.position[1] / 1000],
      );
    placeFrame(r);
    if (r.slot === "a") {
      // An edited configuration can move the drone in its own way: the toggle follows it.
      if (droneOf(cfg) !== drone && Math.hypot(...((cfg.storm.motion ?? [0, 0]) as [number, number])) > 0.05) drone = droneOf(cfg);
      showDrone(cfg);
      showHelp();
      clockWidth(cfg);
      showRelease(cfg.source.position);
      $("flare-note").textContent = flareNote(cfg);
      void releaseMap.update();
    }
    if (r.slot === "a")
      $("window-note").textContent = salty
        ? `The salt flare seeds where the plume enters cloud base (${(m.cloudBase / 1000).toFixed(1)} km) inside the updraft.`
        : v1
        ? `Green rings: the seeding band on the updraft axis (${(v1.window_core_m[0] / 1000).toFixed(1)}–${(v1.window_core_m[1] / 1000).toFixed(1)} km); in the environment it is lower (${(v1.window_env_m[0] / 1000).toFixed(1)}–${(v1.window_env_m[1] / 1000).toFixed(1)} km).`
        : "";
    if (r.slot === "a" && cfg.thermo?.source) $("window-note").textContent += ` Sounding: ${cfg.thermo.source}.`;
    return true;
  }

  // The release start: the inputs show A's; dragging a marker in either view moves that
  // run's release at its height. A move restarts the shown runs and plays them from t = 0.
  const relInputs = ["rel-x", "rel-y", "rel-z"].map((id) => $<HTMLInputElement>(id));
  // The height input is from A's updraft floor; the configuration holds height above ground.
  const floorOfA = () => (A.cfg ? updraftFloor(A.cfg, A.cloudBase) : 0);
  const samePosition = (a: string, b: any) => {
    try {
      return JSON.stringify(JSON.parse(a).source.position) === JSON.stringify(b);
    } catch {
      return true;
    }
  };
  function showRelease(m: number[]) {
    relInputs[0].value = (m[0] / 1000).toFixed(1);
    relInputs[1].value = (m[1] / 1000).toFixed(1);
    relInputs[2].value = String(Math.round(m[2] - floorOfA()));
    plan.setRelease([m[0] / 1000, m[1] / 1000]);
    // A and B share one flare: both views show it where it is.
    if (comparing) {
      planB.setRelease([m[0] / 1000, m[1] / 1000]);
      B.renderer.setRelease([m[0] / 1000, m[1] / 1000, m[2] / 1000]);
    }
    A.renderer.setRelease([m[0] / 1000, m[1] / 1000, m[2] / 1000]);
    $("rel-restore").hidden = !A.cfg || samePosition(origin.a, A.cfg.source.position);
  }
  let moves = Promise.resolve();
  /** Moves the flare: A's and, when comparing, B's (they share one flare). */
  function moveRelease(m: number[], exact = false) {
    // Metres, to 10 m in the horizontal: finer than a drag can place it.
    // Going back restores the scenario's own numbers.
    const p = exact ? m : [Math.round(m[0] / 10) * 10, Math.round(m[1] / 10) * 10, Math.max(0, Math.round(m[2]))];
    configBox.value = withPosition(configBox.value, p);
    if (comparing) configBoxB.value = withPosition(configBoxB.value, p);
    restart();
  }
  /** Room for the longest text the clock shows in this run, so the toolbar keeps its width. */
  function clockWidth(cfg: any) {
    const lc = cfg.storm.lifecycle;
    const end = `${comparing ? "A: " : ""}t = ${cfg.duration.toFixed(0)} s${lc ? ` · cloud ${min(lc.age_at_start_s + cfg.duration)} old` : ""} (finished)`;
    $("clock").style.minWidth = `${Math.max(end.length, `A: running to t = ${cfg.duration.toFixed(0)} s …`.length)}ch`;
  }
  const finishedAll = () => active().length > 0 && active().every((r) => r.cur?.finished);
  function transportLabel() {
    $("play").textContent = finishedAll() ? "Reset" : playing ? "Pause" : "Play";
  }
  /** Runs the configurations from the start and plays them. */
  function restart() {
    moves = moves.then(async () => {
      playing = true;
      const none = new Float32Array(0);
      for (const r of [A, B]) r.renderer.setParticles(none, none, colourRange());
      plan.setParticles(none, none, colourRange());
      planB.setParticles(none, none, colourRange());
      scrub.value = "0";
      scrubLabel(0);
      await start();
      transportLabel();
    });
  }
  /** Runs the configurations again and returns to the time on the clock. */
  function rerunAtSameTime() {
    const t = A.cur?.time ?? 0;
    moves = moves.then(async () => {
      if ((await start()) && t > 0) {
        await skipTo(t);
        scrub.value = String(t);
        scrubLabel(t);
      }
    });
  }
  // For the browser check: where each run's release marker is on the page.
  (window as any).__releaseScreen = (slot: Slot) => {
    const q = runs[slot].renderer.releaseScreen();
    const box = $(slot === "a" ? "view" : "view-b").getBoundingClientRect();
    return q ? [box.left + q[0], box.top + q[1]] : null;
  };
  // Dragging the flare in either top view moves the one flare A and B share.
  for (const box of [plan, planB])
    box.onRelease = (xy, done) => {
      if (!A.cfg) return;
      const m = [xy[0] * 1000, xy[1] * 1000, A.cfg.source.position[2]];
      showRelease(m);
      if (done) moveRelease(m);
    };
  // For the browser check: where the flare is in the plan view.
  (window as any).__planRelease = () => plan.releaseScreen();
  (window as any).__planAt = (x: number, y: number) => plan.screenOf(x, y);
  for (const r of [A, B])
    r.renderer.onRelease = (p, done) => {
      const m = p.map((k) => k * 1000);
      showRelease(m);
      if (done) moveRelease(m);
    };
  for (const input of relInputs)
    input.addEventListener("change", () => {
      const v = relInputs.map((i) => Number(i.value));
      const z = v[2] + floorOfA();
      if (!v.every(Number.isFinite) || z < 0) return showRelease(A.cfg.source.position);
      moveRelease([v[0] * 1000, v[1] * 1000, z]);
    });
  $("rel-restore").addEventListener("click", () => moveRelease(JSON.parse(origin.a).source.position, true));

  function stopB() {
    comparing = false;
    B.gen++;
    B.cur = null;
    B.pending = false;
    send({ type: "unload", slot: "b" });
    $("metrics-b").textContent = "";
    $("summary-b").textContent = "";
    $("compare-stats").textContent = "";
    compareSel.value = "";
    $<HTMLDetailsElement>("compare-details").open = false;
    $("clock").textContent = $("clock").textContent!.replace(/^A: /, "");
    if (A.cfg) clockWidth(A.cfg);
    legend();
    layout();
  }

  /** (Re)start A, and B when comparing, both from t = 0 so their clocks agree. */
  async function start(): Promise<boolean> {
    $("error").textContent = "";
    resetReadout();
    $("compare-stats").textContent = "";
    if (!(await load(A, configBox.value))) {
      layout();
      return false;
    }
    if (comparing && !(await load(B, configBoxB.value))) B.cur = null;
    // V1-only colourings need every run shown to be V1.
    const allV1 = active().every((r) => r.cur?.fidelity === "V1");
    const salt = active().some((r) => r.cfg?.source?.agent === "hygroscopic");
    for (const opt of Array.from(colourSel.options)) {
      opt.disabled = (MODES[opt.value].v1Only && !allV1) || (!!MODES[opt.value].iceOnly && salt);
      opt.hidden = !!MODES[opt.value].iceOnly && salt;
    }
    if (colourSel.selectedOptions[0]?.disabled) colourSel.value = "height";
    legend();
    layout();
    scrubRange();
    refresh = true;
    void updateAverages();
    return true;
  }

  /** Step the shown runs to model time `until` (untimed), and wait for their frames. */
  async function skipTo(until: number) {
    const need = new Set<Slot>();
    for (const r of active()) {
      // Until its frame arrives, the clock says the run is on its way rather than showing
      // the time of the run it replaced.
      $(r.slot === "a" ? "clock" : "clock-b").textContent = `${comparing ? `${r.slot.toUpperCase()}: ` : ""}running to t = ${Math.min(until, r.cfg.duration).toFixed(0)} s …`;
      r.pending = true;
      need.add(r.slot);
      send({ type: "step", slot: r.slot, gen: r.gen, steps: 0, until, attr: colourSel.value, summary: true });
    }
    // A step sent before this one may answer first; wait for the frame that got there.
    while (need.size) {
      const m = await reply();
      if (m.type !== "frame" && m.type !== "error") continue;
      if (!need.has(m.slot) || m.gen !== runs[m.slot].gen) continue;
      if (m.type === "error" || m.finished || m.time >= until) need.delete(m.slot);
    }
  }

  // The time slider. A run is reproducible from its configuration and seed, so going back
  // re-runs from t = 0 to the chosen time; going forward steps on.
  const scrub = $<HTMLInputElement>("scrub");
  let scrubbing = false;
  const scrubLabel = (t: number) => ($("scrub-t").textContent = `${t.toFixed(0)} s`);
  function scrubRange() {
    scrub.max = String(A.cfg?.duration ?? 1);
    scrub.step = String(A.cfg?.dt ?? 1);
  }
  scrub.addEventListener("input", () => {
    scrubbing = true;
    scrubLabel(Number(scrub.value));
  });
  scrub.addEventListener("change", async () => {
    const target = Number(scrub.value);
    playing = false;
    transportLabel();
    const ahead = active().every((r) => r.cur && r.cur.time <= target);
    if (ahead || (await start())) await skipTo(target);
    scrubbing = false;
  });

  // A new scenario keeps the flare where it is and plays from the start.
  exampleSel.addEventListener("change", () => {
    if (!EXAMPLES[exampleSel.value]) return;
    updateExampleNote();
    const keep = A.cfg ? A.cfg.source.position : null;
    origin.a = flared(EXAMPLES[exampleSel.value]);
    configBox.value = keep ? withPosition(origin.a, keep) : origin.a;
    restart();
  });
  // The flare tabs: the same storm (and release) with the other flare, for A and B.
  for (const k of ["ice", "salt"] as FlareKind[])
    $(`flare-${k}`).addEventListener("click", () => {
      if (flare === k) return;
      flare = k;
      showFlare();
      if (EXAMPLES[exampleSel.value]) origin.a = flared(EXAMPLES[exampleSel.value]);
      configBox.value = flared(configBox.value);
      if (comparing) {
        if (EXAMPLES[compareSel.value]) origin.b = flared(EXAMPLES[compareSel.value]);
        configBoxB.value = flared(configBoxB.value);
      }
      rerunAtSameTime();
    });
  // What the drone does during the burn, for A and B: both play again from the start.
  for (const b of droneButtons)
    b.addEventListener("click", () => {
      const k = b.dataset.drone as DroneMotion;
      if (drone === k) return;
      drone = k;
      configBox.value = withDrone(configBox.value, k);
      if (comparing) configBoxB.value = withDrone(configBoxB.value, k);
      restart();
    });
  compareSel.addEventListener("change", () => {
    if (!compareSel.value) return stopB();
    $<HTMLDetailsElement>("compare-details").open = true;
    if (EXAMPLES[compareSel.value]) {
      origin.b = flared(EXAMPLES[compareSel.value]);
      configBoxB.value = withPosition(origin.b, releaseOf(configBox.value));
    }
    comparing = true;
    restart();
  });
  $("remove-comparison").addEventListener("click", () => stopB());
  colourSel.addEventListener("change", () => {
    legend();
    refresh = true;
  });
  // The transport button: Play, Pause, and Reset once every shown run has finished.
  $("play").addEventListener("click", () => {
    if (finishedAll()) return restart();
    playing = !playing;
    transportLabel();
  });
  $("apply").addEventListener("click", () => restart());
  $("export").addEventListener("click", () => {
    if (!A.cur?.summary) return;
    // An export is the configuration (with its seed) plus the summary, which carries the
    // layer and its own model time; with B shown, B's too.
    const summary = JSON.parse(A.cur.summary);
    const out: any = { config: JSON.parse(configBox.value), summary };
    if (comparing && B.cur?.summary) out.b = { config: JSON.parse(configBoxB.value), summary: JSON.parse(B.cur.summary) };
    const blob = new Blob([JSON.stringify(out, null, 2)], { type: "application/json" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = `tempestates-${summary.fidelity}-seed${A.cfg.seed}${out.b ? `-vs-seed${B.cfg.seed}` : ""}-t${Number(summary.time_s).toFixed(0)}.json`;
    a.click();
    URL.revokeObjectURL(a.href);
  });

  // Image export: the view plus everything the panel says about it (snapshot.ts).
  const text = (id: string) => ($(id).textContent ?? "").trim();
  const stamp = () => `exported ${new Date().toISOString().slice(0, 16).replace("T", " ")} UTC from tempestates`;
  $("export-image").addEventListener("click", () => {
    if (!A.cur?.summary || !A.cfg) return;
    const summary = JSON.parse(A.cur.summary);
    const viewA = $<HTMLCanvasElement>("view");
    let canvas = viewA;
    let scale: number | undefined;
    const two = comparing && !!B.cur;
    if (two) {
      // Both halves on one canvas, each with its label as on the page.
      const t = palette();
      const viewB = $<HTMLCanvasElement>("view-b");
      scale = viewA.width / Math.max(1, viewA.clientWidth);
      canvas = document.createElement("canvas");
      canvas.width = viewA.width + viewB.width;
      canvas.height = Math.max(viewA.height, viewB.height);
      const c = canvas.getContext("2d")!;
      c.drawImage(viewA, 0, 0);
      c.drawImage(viewB, viewA.width, 0);
      c.strokeStyle = rgb(t.border);
      c.lineWidth = scale;
      c.beginPath();
      c.moveTo(viewA.width, 0);
      c.lineTo(viewA.width, canvas.height);
      c.stroke();
      c.font = `${12 * scale}px system-ui, sans-serif`;
      c.textBaseline = "bottom";
      const labelA = `A · ${chosen("example")} · ${releaseText(A.cfg)}`;
      const labelB = `B · ${chosen("compare-b")} · ${releaseText(B.cfg)}`;
      for (const [x, label] of [[0, labelA], [viewA.width, labelB]] as [number, string][]) {
        const w = c.measureText(label).width + 14 * scale;
        c.fillStyle = rgb(t.surface);
        c.fillRect(x + 10 * scale, canvas.height - 34 * scale, w, 22 * scale);
        c.fillStyle = rgb(t.ink);
        c.fillText(label, x + 17 * scale, canvas.height - 16 * scale);
      }
    }
    const lines = [
      `${two ? "A: " : ""}${chosen("example")} · ${releaseText(A.cfg)} · seed ${A.cfg.seed} · ${text("clock").replace(/^A: /, "")} · ${chosen("frame")} frame · drone ${droneWords(A.cfg).short}`,
      two ? `B: ${chosen("compare-b")} · ${releaseText(B.cfg)} · seed ${B.cfg.seed} · ${text("clock-b").replace(/^B: /, "")}` : "",
      $("average").hidden ? "" : `${two ? "A: " : ""}${text("average-big")} ${text("average-desc")}${two ? ` B: ${B.average}.` : ""}`,
      two
        ? "Two single runs, same camera, one colour scale (from A's configuration). A response map carries the spread over storm realisations."
        : "Single run: one seed. A response map carries the spread over storm realisations.",
      text("window-note") ? `${two ? "A: " : ""}${text("window-note")}` : "",
      "Model output from prescribed fields. Outputs: agent transport and ice-nucleation activation. Release-point ranking is provisional until it is checked against real storms.",
      stamp(),
    ].filter(Boolean);
    const png = compose({
      canvas,
      scale,
      ramps: [{ title: `colour: ${chosen("colour")}`, lo: text("ramp-lo"), hi: text("ramp-hi") }],
      spreadDots: false,
      lines,
    });
    void downloadPng(png, `tempestates-${summary.fidelity}-seed${A.cfg.seed}${two ? `-vs-seed${B.cfg.seed}` : ""}-t${Number(summary.time_s).toFixed(0)}.png`);
  });
  const exportView = (canvasId: string, rampPrefix: string, lines: string[], name: string) => {
    const png = compose({
      canvas: $<HTMLCanvasElement>(canvasId),
      ramps: [{ title: text(`${rampPrefix}-ramp-title`), lo: text(`${rampPrefix}-ramp-lo`), hi: text(`${rampPrefix}-ramp-hi`) }],
      spreadDots: false,
      spreadKey: ["Spread: none shown", "one run per point, the base storm"],
      lines: [...lines, stamp()],
    });
    void downloadPng(png, name);
  };
  const saveJson = (data: unknown, name: string) => {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([JSON.stringify(data)], { type: "application/json" }));
    a.download = name;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  };
  const scenarioName = () => (SCENARIOS[exampleSel.value]?.label ?? "your run").toLowerCase().replace(/[^a-z0-9]+/g, "-");
  $("map-export-image").addEventListener("click", () => {
    if (!releaseMap.result) return;
    exportView("mapview", "map", [`${chosen("example")}, ${flareOf(A.cfg) === "salt" ? "salt" : "ice"} flare.`, text("map-where"), `${text("map-v1")} ${text("map-v1-desc")} · ${text("map-v3")} ${text("map-v3-desc")}`], `tempestates-release-map-${scenarioName()}.png`);
  });
  $("map-export").addEventListener("click", () => releaseMap.result && saveJson(releaseMap.result, `tempestates-release-map-${scenarioName()}.map.json`));

  // Open playing from the start. ?t= jumps exactly where asked and leaves the view paused.
  const requested = params.has("t") ? Number(params.get("t")) : -1;
  if (requested >= 0) playing = false;
  const started = await start();
  if (started && A.cfg && requested >= 0) {
    await skipTo(requested);
    scrub.value = String(requested);
    scrubLabel(requested);
  }
  transportLabel();
  const mapWind = params.get("wind");
  if (mapWind === "own" || isSeason(mapWind)) releaseMap.setWind(mapWind);
  if (params.get("view") === "map") setMode("map");

  // Benchmark: skip to the end of the burn untimed, then play `?steps=N` steps per update
  // (default 1) for SECONDS after 1.5 s of warm-up. Drawing and stepping are separate:
  // frame_ms is the display interval, update_ms the interval between new particle states.
  if (benchSeconds > 0 && started) {
    await skipTo(A.cfg.source.burn_duration + A.cfg.dt);
    speed.value = String(Number(params.get("steps")) || 1);
    playing = true;
    bench = { until: 0, last: 0, frame: [], draw: [], update: [], step: [], upload: [], summary: [], lastUpdate: 0 };
  }
  function benchDone(b: Bench) {
    const canvas = $("view") as HTMLCanvasElement;
    const result = {
      particles: A.cfg.particles,
      fidelity: A.cur?.fidelity,
      threads: engine.threads,
      threaded: engine.threaded,
      cross_origin_isolated: self.crossOriginIsolated,
      steps_per_update: Number(speed.value),
      frames: b.frame.length,
      updates: b.update.length,
      frame_ms: median(b.frame),
      draw_ms: median(b.draw),
      update_ms: median(b.update),
      step_ms: median(b.step),
      upload_ms: median(b.upload),
      summary_ms: median(b.summary),
      renderer: renderer.glRenderer(),
      user_agent: navigator.userAgent,
      device_pixel_ratio: window.devicePixelRatio,
      canvas: [canvas.width, canvas.height],
    };
    (window as any).__bench = result;
    benchShown = true;
    $("metrics").textContent = `benchmark\n${JSON.stringify(result, null, 2)}`;
  }

  function frame(now: number) {
    if (mode !== "plume") {
      requestAnimationFrame(frame);
      return;
    }
    // A and B step in lockstep: a new request goes out only when both have answered.
    const shown = active();
    if (shown.every((r) => r.cur && !r.pending)) {
      const running = shown.some((r) => !r.cur!.finished);
      const steps = playing && running ? Number(speed.value) : 0;
      if (steps > 0 || refresh) {
        const summary = now - lastSummary > 250;
        if (summary) lastSummary = now;
        for (const r of shown) {
          send({ type: "step", slot: r.slot, gen: r.gen, steps: r.cur!.finished ? 0 : steps, attr: colourSel.value, summary });
          r.pending = true;
        }
        refresh = false;
      }
    }
    const t0 = performance.now();
    renderer.draw();
    if (comparing && B.cur) B.renderer.draw();
    plan.draw();
    if (comparing) planB.draw();
    if (mode === "plume") {
      const key = `${A.gen}|${B.gen}|${comparing}|${A.cur?.time}|${$("updraft-chart").clientWidth}`;
      if (key !== chartKey) {
        chartKey = key;
        const chartRun = (r: Run): ChartRun => ({
          cfg: r.cfg,
          cloudBaseM: r.cloudBase,
          windowM: r.windowM,
        });
        const shownRuns = [chartRun(A), ...(comparing ? [chartRun(B)] : [])];
        drawUpdraftChart($("updraft-chart") as HTMLCanvasElement, shownRuns, A.cur?.time ?? 0);
        drawUpdraftProfile($("updraft-profile") as HTMLCanvasElement, shownRuns, A.cur?.time ?? 0);
      }
    }
    if (bench) {
      renderer.finish();
      const t1 = performance.now();
      // The first 1.5 s are not timed: the untimed skip-ahead leaves garbage and caches cold.
      if (bench.until === 0) bench.until = now + 1500 + benchSeconds * 1000;
      else if (now > bench.until - benchSeconds * 1000) {
        bench.frame.push(now - bench.last);
        bench.draw.push(t1 - t0);
        if (now >= bench.until || A.cur?.finished) {
          benchDone(bench);
          bench = null;
        }
      }
      if (bench) bench.last = now;
    }
    requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);
}

main().catch((e) => {
  document.body.textContent = `failed to start: ${e instanceof Error ? e.message : e}`;
});
