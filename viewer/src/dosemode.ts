// Dose-field mode: reads a `tempestates-dose-field` file (docs/ARCHITECTURE.md, "Dose field")
// and draws one field at one output time in plan view, for the ensemble or one member.
// The file is the interface to the attribution epic; this view is for inspecting it.

import exampleDoseUrl from "../../examples/dose/dose-v1-wk82.dose.json?url";
import mafHrrrDoseUrl from "../../examples/dose/dose-v1-maf-20250804-hrrr.dose.json?url";
import { soundingKind } from "./mapview";
import { markOn, palette, rampCss, rgb } from "./palette";
import { compose, downloadPng } from "./snapshot";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

export const DOSE_EXAMPLES: Record<string, string> = {
  "dose-v1-wk82": exampleDoseUrl,
  "dose-v1-maf-20250804-hrrr": mafHrrrDoseUrl,
};

const DOSE_LABELS: Record<string, string> = {
  "dose-v1-wk82": "V1 · standard storm, three Zeus MK2 flares",
  "dose-v1-maf-20250804-hrrr": "V1 · West Texas summer, HRRR model sounding: three Texas silver iodide flares at cloud base",
};

interface DoseFrame {
  t_s: number;
  center_m: [number, number];
  emitted_g: number;
  outside_g: number;
  cells: number[][];
}

interface MemberDose {
  member: number;
  draw: Record<string, any>;
  motion_m_s: [number, number];
  seeds: number[];
  release_metrics: (number | null)[][];
  frames: DoseFrame[];
}

export interface DoseField {
  format: string;
  version: number;
  engine_version: string;
  fidelity: string;
  agent: string;
  flare: string | null;
  notes: string[];
  spec: any;
  frame: string;
  grid_first_center_m: number;
  grid_cell_m: number;
  grid_side: number;
  times_s: number[];
  cell_fields: string[];
  metrics: string[];
  released_g: number;
  members: MemberDose[];
}

interface FieldInfo {
  label: string;
  unit: string;
  /** Mass-like fields are drawn on a log scale; a height is linear. */
  log: boolean;
}

const FIELD_INFO: Record<string, FieldInfo> = {
  agent_g_m2: { label: "Agent column", unit: "g/m²", log: true },
  in_cloud_g_m2: { label: "Agent in cloud", unit: "g/m²", log: true },
  in_window_g_m2: { label: "Agent in the window", unit: "g/m²", log: true },
  ice_nuclei_m2: { label: "Ice nuclei (ICE yield, upper bound)", unit: "per m²", log: true },
  activated_o24_g_m2: { label: "Activated agent, O24 (lab)", unit: "g/m²", log: true },
  activated_m25_g_m2: { label: "Activated agent, M25 (field)", unit: "g/m²", log: true },
  mean_height_m: { label: "Mean height of the agent", unit: "m", log: false },
  particles_m2: { label: "Flare particles", unit: "per m²", log: true },
  ice_nuclei_peak_per_l: { label: "Ice nuclei, densest layer", unit: "per litre", log: true },
  particles_peak_per_cm3: { label: "Flare particles, densest layer", unit: "per cm³", log: true },
};
const fieldInfo = (f: string): FieldInfo => FIELD_INFO[f] ?? { label: f, unit: "", log: true };

/** Colour range spans this many decades below the largest value on a log scale. */
const DECADES = 4;

function check(d: any): DoseField {
  if (d?.format !== "tempestates-dose-field") throw new Error("expected a tempestates dose field");
  if (d.version !== 1) throw new Error(`dose format version ${d.version} is outside the versions this viewer reads (1)`);
  return d as DoseField;
}

function rampColour(t: number): string {
  const ramp = palette().ramp;
  const u = Math.min(1, Math.max(0, t)) * (ramp.length - 1);
  const i = Math.min(ramp.length - 2, Math.floor(u));
  const f = u - i;
  const c = ramp[i].map((a, k) => Math.round(255 * (a + f * (ramp[i + 1][k] - a))));
  return `rgb(${c[0]},${c[1]},${c[2]})`;
}

function sci(v: number): string {
  if (v === 0) return "0";
  const a = Math.abs(v);
  if (a >= 0.01 && a < 1e5) return String(Number(v.toPrecision(3)));
  const e = Math.floor(Math.log10(a));
  return `${(v / 10 ** e).toFixed(2)}×10${superscript(e)}`;
}
const SUP: Record<string, string> = { "-": "⁻", "0": "⁰", "1": "¹", "2": "²", "3": "³", "4": "⁴", "5": "⁵", "6": "⁶", "7": "⁷", "8": "⁸", "9": "⁹" };
const superscript = (n: number) => String(n).split("").map((c) => SUP[c]).join("");

/** One member's value at every cell of one frame, by `ix * side + iy`; 0 where empty. */
function frameGrid(d: DoseField, f: DoseFrame, k: number): Float64Array {
  const n = d.grid_side;
  const out = new Float64Array(n * n);
  for (const c of f.cells) out[c[0] * n + c[1]] = c[2 + k];
  return out;
}

export type Stat = "mean" | "share" | number;

export interface DoseModeHost {
  badgeFor: (fidelity: string, agent: string, lifecycle: boolean, downdraft: boolean, sounding: string | null) => string;
  setBadge: (text: string) => void;
}

export class DoseMode {
  private d: DoseField | null = null;
  private active = false;
  private canvas = $<HTMLCanvasElement>("doseview");
  private ctx = this.canvas.getContext("2d")!;
  private fieldSel = $<HTMLSelectElement>("dose-field");
  private statSel = $<HTMLSelectElement>("dose-stat");
  private timeIn = $<HTMLInputElement>("dose-time");
  private cache = new Map<string, Float64Array>();
  private box = { x: 0, y: 0, cell: 1 };
  /** Shown part of the grid: first column and row, and cells per side. */
  private win = { i0: 0, j0: 0, k: 1 };
  private whole = $<HTMLInputElement>("dose-whole");
  private hover: [number, number] | null = null;
  private selected: [number, number] | null = null;
  private name = "";

  constructor(
    private host: DoseModeHost,
    private initial: URLSearchParams | null,
  ) {
    const src = $<HTMLSelectElement>("dose-source");
    for (const [k, label] of Object.entries(DOSE_LABELS)) src.add(new Option(label, k));
    src.addEventListener("change", () => this.loadUrl(DOSE_EXAMPLES[src.value], src.value));
    for (const el of [this.fieldSel, this.statSel, this.whole]) el.addEventListener("change", () => this.redraw());
    this.timeIn.addEventListener("input", () => this.redraw());
    $<HTMLInputElement>("dose-file").addEventListener("change", async (e) => {
      const file = (e.target as HTMLInputElement).files?.[0];
      if (!file) return;
      try {
        this.set(check(JSON.parse(await file.text())), file.name);
      } catch (err) {
        this.error(err);
      }
    });
    $("dose-export-image").addEventListener("click", () => void this.exportImage());
    this.canvas.addEventListener("pointermove", (e) => {
      this.hover = this.pick(e.clientX, e.clientY);
      this.redraw();
    });
    this.canvas.addEventListener("pointerleave", () => {
      this.hover = null;
      this.redraw();
    });
    this.canvas.addEventListener("click", (e) => {
      this.selected = this.pick(e.clientX, e.clientY);
      this.redraw();
    });
    window.addEventListener("resize", () => this.redraw());
  }

  private error(e: unknown) {
    const box = $("dose-error");
    box.textContent = e instanceof Error ? e.message : String(e);
    box.hidden = false;
  }

  async loadUrl(url: string, name: string) {
    try {
      const r = await fetch(url);
      if (!r.ok) throw new Error(`could not load the dose field (${r.status})`);
      this.set(check(await r.json()), name);
    } catch (e) {
      this.error(e);
    }
  }

  /** The loaded dose field (for tests driving the page). */
  get field(): DoseField | null {
    return this.d;
  }

  private set(d: DoseField, name: string) {
    this.d = d;
    this.name = name;
    this.cache.clear();
    this.hover = this.selected = null;
    $("dose-error").hidden = true;
    const p = this.initial;
    this.initial = null;
    this.fieldSel.innerHTML = "";
    for (const f of d.cell_fields) this.fieldSel.add(new Option(`${fieldInfo(f).label} (${fieldInfo(f).unit})`, f));
    const wantField = p?.get("field");
    this.fieldSel.value = wantField && d.cell_fields.includes(wantField) ? wantField : d.cell_fields.includes("ice_nuclei_m2") && d.agent === "agi" && d.spec.base.thermo ? "ice_nuclei_m2" : "agent_g_m2";
    this.statSel.innerHTML = "";
    this.statSel.add(new Option("Ensemble mean (dots: spread)", "mean"));
    this.statSel.add(new Option("Share of members with any", "share"));
    for (const m of d.members) this.statSel.add(new Option(`Member ${m.member + 1}`, String(m.member)));
    const wantStat = p?.get("stat");
    this.statSel.value = wantStat && Array.from(this.statSel.options).some((o) => o.value === wantStat) ? wantStat : "mean";
    this.timeIn.max = String(d.times_s.length - 1);
    // Without `t`, the last output time.
    const tParam = p?.get("t");
    const wantT = tParam ? Number(tParam) : NaN;
    const ti = d.times_s.findIndex((t) => t >= wantT);
    this.timeIn.value = String(Number.isFinite(wantT) && ti >= 0 ? ti : d.times_s.length - 1);
    this.details();
    this.redraw();
  }

  show(on: boolean) {
    this.active = on;
    if (on && !this.d) {
      const want = this.initial?.get("dose");
      const name = want && DOSE_EXAMPLES[want] ? want : Object.keys(DOSE_EXAMPLES)[0];
      $<HTMLSelectElement>("dose-source").value = name;
      void this.loadUrl(DOSE_EXAMPLES[name], name);
    }
    if (on) this.redraw();
  }

  private get stat(): Stat {
    const v = this.statSel.value;
    return v === "mean" || v === "share" ? v : Number(v);
  }

  /** Per-member grids of the chosen field at time index `ti`. */
  private grids(ti: number): Float64Array[] {
    const d = this.d!;
    const k = d.cell_fields.indexOf(this.fieldSel.value);
    return d.members.map((m) => {
      const key = `${m.member}:${ti}:${k}`;
      let g = this.cache.get(key);
      if (!g) this.cache.set(key, (g = frameGrid(d, m.frames[ti], k)));
      return g;
    });
  }

  /** The statistic and its ensemble spread (sd) at every cell, at time index `ti`. */
  private statGrid(ti: number): { v: Float64Array; sd: Float64Array | null; any: Uint16Array } {
    const d = this.d!;
    const gs = this.grids(ti);
    const n = d.grid_side * d.grid_side;
    const s = this.stat;
    const v = new Float64Array(n);
    const any = new Uint16Array(n);
    const height = this.fieldSel.value === "mean_height_m";
    for (let i = 0; i < n; i++) for (const g of gs) if (g[i] > 0) any[i]++;
    if (typeof s === "number") return { v: gs[s], sd: null, any };
    if (s === "share") {
      for (let i = 0; i < n; i++) v[i] = any[i] / gs.length;
      return { v, sd: null, any };
    }
    const sd = new Float64Array(n);
    for (let i = 0; i < n; i++) {
      // A mean height is defined only where a member has agent: average over those members.
      const xs = height ? gs.map((g) => g[i]).filter((x) => x > 0) : gs.map((g) => g[i]);
      if (!xs.length) continue;
      const mu = xs.reduce((a, b) => a + b, 0) / xs.length;
      v[i] = mu;
      sd[i] = xs.length > 1 ? Math.sqrt(xs.reduce((a, b) => a + (b - mu) ** 2, 0) / (xs.length - 1)) : 0;
    }
    return { v, sd, any };
  }

  /** Colour range of the chosen field and statistic over every output time, so frames compare. */
  private range(): [number, number] {
    const d = this.d!;
    if (this.stat === "share") return [0, 1];
    const key = `range:${this.fieldSel.value}:${this.statSel.value}`;
    const hit = this.cache.get(key);
    if (hit) return [hit[0], hit[1]];
    let lo = Infinity;
    let hi = 0;
    for (let ti = 0; ti < d.times_s.length; ti++) {
      const { v } = this.statGrid(ti);
      for (const x of v)
        if (x > 0) {
          hi = Math.max(hi, x);
          lo = Math.min(lo, x);
        }
    }
    if (!(hi > 0)) hi = lo = 1;
    const r: [number, number] = fieldInfo(this.fieldSel.value).log ? [Math.max(lo, hi / 10 ** DECADES), hi] : [lo, hi];
    this.cache.set(key, Float64Array.from(r));
    return r;
  }

  /** The square part of the grid to draw: the whole grid, or every cell any member reaches at
   * any time, with the storm centre and the release starts, plus a margin. */
  private window(): { i0: number; j0: number; k: number } {
    const d = this.d!;
    const n = d.grid_side;
    if (this.whole.checked) return { i0: 0, j0: 0, k: n };
    const key = "window";
    const hit = this.cache.get(key);
    if (hit) return { i0: hit[0], j0: hit[1], k: hit[2] };
    const idx = (x: number) => Math.floor((x - d.grid_first_center_m) / d.grid_cell_m + 0.5);
    let [a, b, c, e] = [idx(0), idx(0), idx(0), idx(0)];
    const add = (i: number, j: number) => {
      a = Math.min(a, i);
      b = Math.max(b, i);
      c = Math.min(c, j);
      e = Math.max(e, j);
    };
    for (const r of d.spec.releases) add(idx(r.position[0]), idx(r.position[1]));
    for (const m of d.members) for (const f of m.frames) for (const cell of f.cells) add(cell[0], cell[1]);
    const k = Math.min(n, Math.max(b - a, e - c) + 1 + 4);
    const clamp = (lo: number) => Math.max(0, Math.min(n - k, lo));
    const w = { i0: clamp(Math.floor((a + b + 1 - k) / 2)), j0: clamp(Math.floor((c + e + 1 - k) / 2)), k };
    this.cache.set(key, Float64Array.from([w.i0, w.j0, w.k]));
    return w;
  }

  private scale(x: number, r: [number, number]): number {
    if (this.stat === "share") return x;
    if (fieldInfo(this.fieldSel.value).log) return Math.log10(x / r[0]) / Math.log10(r[1] / r[0] || 10);
    return (x - r[0]) / (r[1] - r[0] || 1);
  }

  private pick(clientX: number, clientY: number): [number, number] | null {
    if (!this.d) return null;
    const rect = this.canvas.getBoundingClientRect();
    const { i0, j0, k } = this.win;
    const col = Math.floor((clientX - rect.left - this.box.x) / this.box.cell);
    const rowFromTop = Math.floor((clientY - rect.top - this.box.y) / this.box.cell);
    const row = k - 1 - rowFromTop;
    return col >= 0 && row >= 0 && col < k && row < k ? [i0 + col, j0 + row] : null;
  }

  private resize(): [number, number] {
    const dpr = window.devicePixelRatio || 1;
    const { clientWidth: w, clientHeight: h } = this.canvas;
    if (this.canvas.width !== Math.round(w * dpr) || this.canvas.height !== Math.round(h * dpr)) {
      this.canvas.width = Math.round(w * dpr);
      this.canvas.height = Math.round(h * dpr);
    }
    this.ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    return [w, h];
  }

  redraw() {
    if (!this.active || !this.d) return;
    const d = this.d;
    const ti = Number(this.timeIn.value);
    const t = d.times_s[ti];
    $("dose-clock").textContent = `t = ${(t / 60).toFixed(0)} min after the first release`;
    const base = d.spec.base;
    this.host.setBadge(
      `${this.host.badgeFor(d.fidelity, d.agent, !!base.storm.lifecycle, !!base.storm.downdraft, soundingKind(base.thermo?.source))} · dose field, ${d.members.length} storm realisations · spread shown as dots`,
    );
    const r = this.range();
    this.legend(r);
    this.draw(ti, r);
    this.readout(ti);
  }

  private legend(r: [number, number]) {
    const f = fieldInfo(this.fieldSel.value);
    $("dose-ramp").style.background = rampCss();
    const share = this.stat === "share";
    $("dose-ramp-title").textContent = share ? "Share of members with any of this field" : `${f.label}${f.log ? ", log scale" : ""}`;
    $("dose-ramp-lo").textContent = share ? "0" : `${f.log ? "≤ " : ""}${sci(r[0])} ${f.unit}`;
    $("dose-ramp-hi").textContent = share ? "all members" : `${sci(r[1])} ${f.unit}`;
  }

  private draw(ti: number, r: [number, number]) {
    const d = this.d!;
    const [W, H] = this.resize();
    const ctx = this.ctx;
    const t = palette();
    ctx.fillStyle = rgb(t.ground);
    ctx.fillRect(0, 0, W, H);
    const n = d.grid_side;
    this.win = this.window();
    const { i0, j0, k: kk } = this.win;
    const pad = { l: 56, r: 16, t: 34, b: 44 };
    const cell = Math.max(1, Math.min((W - pad.l - pad.r) / kk, (H - pad.t - pad.b) / kk));
    const side = cell * kk;
    const x0 = pad.l + Math.max(0, (W - pad.l - pad.r - side) / 2);
    const y0 = pad.t;
    this.box = { x: x0, y: y0, cell };
    const { v, sd } = this.statGrid(ti);
    const f = fieldInfo(this.fieldSel.value);
    const stat = this.stat;
    ctx.font = "12px system-ui, sans-serif";
    ctx.fillStyle = rgb(t.ink);
    ctx.textAlign = "left";
    const statLabel = stat === "mean" ? "ensemble mean" : stat === "share" ? "share of members with any" : `member ${stat + 1}`;
    ctx.fillText(`${f.label} · ${statLabel} · ${(d.times_s[ti] / 60).toFixed(0)} min after the first release`, x0, y0 - 12);
    ctx.fillStyle = rgb(t.surface);
    ctx.fillRect(x0, y0, side, side);
    for (let ix = i0; ix < i0 + kk; ix++)
      for (let iy = j0; iy < j0 + kk; iy++) {
        const i = ix * n + iy;
        if (!(v[i] > 0)) continue;
        const x = x0 + (ix - i0) * cell;
        const y = y0 + (kk - 1 - (iy - j0)) * cell;
        const u = this.scale(v[i], r);
        ctx.fillStyle = rampColour(u);
        ctx.fillRect(x, y, Math.max(1, cell - (cell > 6 ? 1 : 0)), Math.max(1, cell - (cell > 6 ? 1 : 0)));
        // Spread: dot diameter is the coefficient of variation over members (sd / mean), a full
        // cell at 1 or more. A log colour scale has no "share of the range" to measure sd by.
        if (sd && cell >= 6) {
          const cv = Math.min(1, sd[i] / v[i]);
          const dd = cv * cell * 0.85;
          if (dd > 0.8) {
            ctx.beginPath();
            ctx.arc(x + cell / 2, y + cell / 2, dd / 2, 0, 2 * Math.PI);
            const mark = markOn(u);
            ctx.fillStyle = rgb(mark.fill, 0.9);
            ctx.fill();
            ctx.strokeStyle = rgb(mark.stroke, 0.55);
            ctx.stroke();
          }
        }
      }
    this.overlays(ti);
    this.axes();
    for (const [hit, colour, width] of [
      [this.hover, rgb(t.ink), 1.5],
      [this.selected, rgb(t.accent), 2.5],
    ] as [[number, number] | null, string, number][]) {
      if (!hit || hit[0] < i0 || hit[1] < j0 || hit[0] >= i0 + kk || hit[1] >= j0 + kk) continue;
      const x = x0 + (hit[0] - i0) * cell;
      const y = y0 + (kk - 1 - (hit[1] - j0)) * cell;
      ctx.lineWidth = width + 2;
      ctx.strokeStyle = rgb(t.ground, 0.8);
      ctx.strokeRect(x, y, cell, cell);
      ctx.lineWidth = width;
      ctx.strokeStyle = colour;
      ctx.strokeRect(x, y, cell, cell);
      ctx.lineWidth = 1;
    }
  }

  /** Storm-relative metres to canvas pixels. */
  private px(x: number, y: number): [number, number] {
    const d = this.d!;
    const { i0, j0, k: kk } = this.win;
    // West and south edges of the shown window, in storm-relative metres.
    const w = d.grid_first_center_m - 0.5 * d.grid_cell_m + i0 * d.grid_cell_m;
    const s = d.grid_first_center_m - 0.5 * d.grid_cell_m + j0 * d.grid_cell_m;
    const k = this.box.cell / d.grid_cell_m;
    return [this.box.x + (x - w) * k, this.box.y + (kk * d.grid_cell_m - (y - s)) * k];
  }

  private overlays(ti: number) {
    const d = this.d!;
    const ctx = this.ctx;
    const p = palette();
    const storm = d.spec.base.storm;
    const k = this.box.cell / d.grid_cell_m;
    const side = this.win.k * this.box.cell;
    ctx.save();
    ctx.beginPath();
    ctx.rect(this.box.x, this.box.y, side, side);
    ctx.clip();
    const [cx, cy] = this.px(0, 0);
    // The prescribed updraft (dashed) and downdraft (secondary), at their base sizes.
    ctx.setLineDash([5, 4]);
    ctx.strokeStyle = rgb(p.primary);
    ctx.beginPath();
    ctx.arc(cx, cy, storm.updraft_radius * k, 0, 2 * Math.PI);
    ctx.stroke();
    if (storm.downdraft) {
      const [dx, dy] = this.px(storm.downdraft.offset[0], storm.downdraft.offset[1]);
      ctx.strokeStyle = rgb(p.secondary);
      ctx.beginPath();
      ctx.arc(dx, dy, storm.downdraft.radius * k, 0, 2 * Math.PI);
      ctx.stroke();
    }
    ctx.setLineDash([]);
    ctx.strokeStyle = rgb(p.ink);
    ctx.beginPath();
    ctx.moveTo(cx - 6, cy);
    ctx.lineTo(cx + 6, cy);
    ctx.moveTo(cx, cy - 6);
    ctx.lineTo(cx, cy + 6);
    ctx.stroke();
    // Release starts, relative to the storm centre at each release's start. Releases not yet
    // lit at this time are drawn hollow.
    const t = d.times_s[ti];
    ctx.font = "11px system-ui, sans-serif";
    // Releases at the same storm-relative start share one ring, labelled with all of them.
    const groups = new Map<string, { x: number; y: number; ids: number[]; lit: boolean }>();
    d.spec.releases.forEach((rel: any, j: number) => {
      const key = `${rel.position[0]},${rel.position[1]}`;
      const g = groups.get(key) ?? { x: rel.position[0], y: rel.position[1], ids: [] as number[], lit: false };
      g.ids.push(j + 1);
      g.lit ||= rel.t_s < t;
      groups.set(key, g);
    });
    for (const g of groups.values()) {
      const [x, y] = this.px(g.x, g.y);
      ctx.beginPath();
      ctx.arc(x, y, 5, 0, 2 * Math.PI);
      ctx.strokeStyle = rgb(p.ink);
      ctx.lineWidth = 2;
      ctx.stroke();
      if (g.lit) {
        ctx.fillStyle = rgb(p.ink);
        ctx.fill();
      }
      ctx.lineWidth = 1;
      ctx.fillStyle = rgb(p.ink);
      ctx.textAlign = "left";
      ctx.fillText(g.ids.length > 2 ? `${g.ids[0]}–${g.ids[g.ids.length - 1]}` : g.ids.join(", "), x + 8, y - 6);
    }
    ctx.restore();
  }

  private axes() {
    const d = this.d!;
    const ctx = this.ctx;
    const t = palette();
    const { i0, j0, k } = this.win;
    const side = k * this.box.cell;
    const edge = (i: number) => d.grid_first_center_m - 0.5 * d.grid_cell_m + i * d.grid_cell_m;
    const spanKm = (k * d.grid_cell_m) / 1000;
    const stepKm = [0.5, 1, 2, 5, 10, 20, 50].find((s) => spanKm / s <= 8) ?? 100;
    ctx.fillStyle = rgb(t["ink-muted"]);
    ctx.font = "11px system-ui, sans-serif";
    const ticks = (lo: number, draw: (km: number) => void) => {
      for (let km = Math.ceil(lo / 1000 / stepKm) * stepKm; km <= lo / 1000 + spanKm + 1e-9; km += stepKm) draw(km);
    };
    ticks(edge(i0), (km) => {
      const [x] = this.px(km * 1000, 0);
      ctx.textAlign = "center";
      ctx.fillText(String(+km.toFixed(1)), x, this.box.y + side + 14);
    });
    ticks(edge(j0), (km) => {
      const [, y] = this.px(0, km * 1000);
      ctx.textAlign = "right";
      ctx.fillText(String(+km.toFixed(1)), this.box.x - 6, y + 4);
    });
    ctx.textAlign = "center";
    ctx.fillText(
      `km east of the storm centre${k < d.grid_side ? ` (zoomed to the plume; the grid is ${(d.grid_side * d.grid_cell_m) / 1000} km wide)` : ""}`,
      this.box.x + side / 2,
      this.box.y + side + 32,
    );
    ctx.save();
    ctx.translate(14, this.box.y + side / 2);
    ctx.rotate(-Math.PI / 2);
    ctx.fillText("km north", 0, 0);
    ctx.restore();
  }

  private readout(ti: number) {
    const d = this.d!;
    const box = $("dose-readout");
    box.innerHTML = "";
    const say = (t: string, cls = "where") => {
      const el = document.createElement("div");
      el.className = cls;
      el.textContent = t;
      box.appendChild(el);
      return el;
    };
    const frames = d.members.map((m) => m.frames[ti]);
    const mean = (xs: number[]) => xs.reduce((a, b) => a + b, 0) / xs.length;
    const emitted = mean(frames.map((f) => f.emitted_g));
    const outside = mean(frames.map((f) => f.outside_g));
    say(`Emitted ${emitted.toFixed(0)} g of ${d.released_g.toFixed(0)} g; ${outside > 0 ? `${((100 * outside) / Math.max(emitted, 1e-12)).toFixed(1)} % off the grid (member mean)` : "all on the grid"}.`);
    const hit = this.hover ?? this.selected;
    if (!hit) {
      say("Point at a cell to read every member; click to keep it.");
      return;
    }
    const n = d.grid_side;
    const [ix, iy] = hit;
    const xc = d.grid_first_center_m + ix * d.grid_cell_m;
    const yc = d.grid_first_center_m + iy * d.grid_cell_m;
    say(`${hit === this.selected && !this.hover ? "Selected" : "Pointer"}: cell centred ${(xc / 1000).toFixed(1)} km east, ${(yc / 1000).toFixed(1)} km north of the storm centre`);
    const table = document.createElement("table");
    const row = (cells: string[], head = false) => {
      const tr = table.insertRow();
      for (const c of cells) {
        const td = document.createElement(head ? "th" : "td");
        td.textContent = c;
        tr.appendChild(td);
      }
    };
    const fields = d.cell_fields;
    row(["member", ...fields.map((f) => fieldInfo(f).label.split(" (")[0])], true);
    for (const m of d.members) {
      const c = m.frames[ti].cells.find((c) => c[0] === ix && c[1] === iy);
      row([String(m.member + 1), ...fields.map((_, k) => (c ? sci(c[2 + k]) : "—"))]);
    }
    const units = document.createElement("div");
    units.className = "text-xs text-ink-faint";
    units.textContent = `Units: ${fields.map((f) => `${fieldInfo(f).label.split(" (")[0]} ${fieldInfo(f).unit}`).join("; ")}. — marks a cell with zero agent.`;
    box.appendChild(table);
    box.appendChild(units);
    void n;
  }

  private details() {
    const d = this.d!;
    const notes = $("dose-notes");
    notes.innerHTML = "";
    for (const t of d.notes) {
      const li = document.createElement("li");
      li.textContent = t;
      notes.appendChild(li);
    }
    // Releases and each member's draw, with each release's run metrics at the end.
    const rel = $("dose-releases");
    rel.innerHTML = "";
    const table = document.createElement("table");
    const row = (cells: string[], head = false) => {
      const tr = table.insertRow();
      for (const c of cells) {
        const td = document.createElement(head ? "th" : "td");
        td.textContent = c;
        tr.appendChild(td);
      }
    };
    const mi = d.metrics.indexOf("frac_ingested");
    const wi = d.metrics.indexOf("frac_reached_window");
    const pct = (x: number | null | undefined) => (x === null || x === undefined ? "—" : `${(100 * x).toFixed(0)} %`);
    row(["release", "start", "east, north, height", "agent", "ingested (members)", ...(wi >= 0 ? ["reached the window"] : [])], true);
    d.spec.releases.forEach((r: any, j: number) => {
      const ing = d.members.map((m) => m.release_metrics[j][mi]).filter((x): x is number => x !== null);
      const win = wi >= 0 ? d.members.map((m) => m.release_metrics[j][wi]).filter((x): x is number => x !== null) : [];
      const span = (xs: number[]) => (xs.length ? `${pct(Math.min(...xs))} … ${pct(Math.max(...xs))}` : "—");
      row([
        String(j + 1),
        `${(r.t_s / 60).toFixed(0)} min`,
        `${(r.position[0] / 1000).toFixed(1)} km, ${(r.position[1] / 1000).toFixed(1)} km, ${r.position[2].toFixed(0)} m`,
        `${r.mass_g} g over ${r.burn_duration} s`,
        span(ing),
        ...(wi >= 0 ? [span(win)] : []),
      ]);
    });
    rel.appendChild(table);
    const draws = $("dose-draws");
    draws.textContent = d.members
      .map((m) => {
        const w = m.draw.wind_offset_m_s as [number, number];
        const o = m.draw.release_offset_m as [number, number, number];
        return `member ${m.member + 1}: w_max ×${m.draw.w_max.toFixed(2)}, radius ×${m.draw.updraft_radius.toFixed(2)}, wind ×${m.draw.wind.toFixed(2)}, diffusion ×${m.draw.diffusion.toFixed(2)}, wind offset (${w[0].toFixed(2)}, ${w[1].toFixed(2)}) m/s, release offset (${o.map((x) => x.toFixed(0)).join(", ")}) m`;
      })
      .join("\n");
    const { members, spec, ...header } = d;
    void members;
    $("dose-header").textContent = JSON.stringify({ ...header, spec: { ...spec, base: "(the storm and environment of the run)" } }, null, 1);
  }

  private async exportImage() {
    if (!this.d) return;
    const d = this.d;
    const f = fieldInfo(this.fieldSel.value);
    const share = this.stat === "share";
    const r = this.range();
    const out = compose({
      canvas: this.canvas,
      badge: $("badge").textContent ?? "",
      ramps: [
        {
          title: share ? "Share of members with any of this field" : `${f.label}${f.log ? ", log scale" : ""}`,
          lo: share ? "0" : `${f.log ? "≤ " : ""}${sci(r[0])} ${f.unit}`,
          hi: share ? "all members" : `${sci(r[1])} ${f.unit}`,
        },
      ],
      spreadDots: this.stat === "mean",
      spreadKey: ["coefficient of variation:", "1 or more (sd ≥ mean)"],
      lines: [`${this.name} · ${d.members.length} members · engine ${d.engine_version}`, ...d.notes],
    });
    await downloadPng(out, `${this.name.replace(/\.json$/, "")}-${this.fieldSel.value}-t${d.times_s[Number(this.timeIn.value)]}.png`);
  }
}
