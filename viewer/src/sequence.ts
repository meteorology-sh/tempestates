// Several flares: the current storm and flare, lit several times at the plume view's flare
// point (relative to the updraft each time), and where the agent is, seen from above, as
// time goes on. Computed in the browser as a dose field (`tempestates dose`) of the storm
// the plume view shows.

import { palette, rampAt, rampCss, rgb } from "./palette";
import { relWords } from "./releasemap";
import type { JobKind } from "./simprotocol";

export const SEQ_PARTICLES = 3000;
const CELL_M = 500;
const HALF_M = 12000;
const EVERY_S = 60;

interface DoseResult {
  grid_first_center_m: number;
  grid_cell_m: number;
  grid_side: number;
  times_s: number[];
  cell_fields: string[];
  released_g: number;
  spec: { releases: { t_s: number; position: number[]; mass_g: number }[] };
  members: { frames: { t_s: number; emitted_g: number; cells: number[][] }[] }[];
}

type Show = { id: string; field: string; label: string; unit: string; log: boolean };

function showsFor(cfg: any, fields: string[]): Show[] {
  const [cold, warm] = cfg.thermo?.window_c ?? [-15, -5];
  const win = `${`${warm}`.replace("-", "−")} to ${`${cold}`.replace("-", "−")} °C`;
  const all: Show[] =
    cfg.source.agent === "hygroscopic"
      ? [
          { id: "cloud", field: "in_cloud_g_m2", label: "Salt in cloud", unit: "g/m²", log: true },
          { id: "all", field: "agent_g_m2", label: "All salt", unit: "g/m²", log: true },
          { id: "particles", field: "particles_peak_per_cm3", label: "Salt particles, densest layer", unit: "/cm³", log: true },
        ]
      : [
          { id: "window", field: "in_window_g_m2", label: `Agent at ${win}`, unit: "g/m²", log: true },
          { id: "cloud", field: "in_cloud_g_m2", label: "Agent in cloud", unit: "g/m²", log: true },
          { id: "all", field: "agent_g_m2", label: "All agent", unit: "g/m²", log: true },
          { id: "ice", field: "ice_nuclei_peak_per_l", label: "Ice nuclei, densest layer", unit: "/L", log: true },
        ];
  return all.filter((s) => fields.includes(s.field));
}

/** The dose spec: `n` flares, `everyS` apart, each lit at the plume view's flare point
 * relative to the updraft at that moment (the drone keeps station on the cell). */
export function sequenceSpec(cfg: any, n: number, everyS: number): any {
  const base = structuredClone(cfg);
  base.particles = SEQ_PARTICLES;
  const last = (n - 1) * everyS;
  // Twenty minutes after the last flare is lit, at least the plume view's run.
  base.duration = Math.max(cfg.duration, Math.ceil((last + 1200) / EVERY_S) * EVERY_S);
  const src = cfg.source;
  return {
    base,
    releases: Array.from({ length: n }, (_, k) => ({ t_s: k * everyS, position: [...src.position], mass_g: src.mass_g, burn_duration: src.burn_duration })),
    grid: { cell_m: CELL_M, half_width_m: HALF_M },
    output_every_s: EVERY_S,
    members: 1,
  };
}

export interface SequenceDeps {
  current(): { cfg: any; cloudBase: number } | null;
  runJob(kind: JobKind, spec: string, progress: (share: number) => void): Promise<string>;
  setBadge(text: string): void;
  badge(): string;
}

const fmt = (v: number) => (v >= 100 ? Math.round(v).toLocaleString("en-US") : v >= 1 ? v.toFixed(1) : v >= 0.01 ? v.toFixed(2) : v.toExponential(1));

export class Sequence {
  private cache = new Map<string, DoseResult>();
  private key = "";
  private dose: DoseResult | null = null;
  private cfg: any = null;
  private visible = false;
  private frame = 0;
  private playing = true;
  private show = "";
  private lastTick = 0;
  private hover: [number, number] | null = null;
  private computing = false;
  private layout: { x0: number; y0: number; s: number; half: number; cx: number; cy: number } | null = null;
  private $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

  constructor(private canvas: HTMLCanvasElement, private deps: SequenceDeps) {
    for (const id of ["seq-count", "seq-every"]) this.$(id).addEventListener("change", () => void this.update());
    this.$("seq-play").addEventListener("click", () => {
      if (!this.dose) return;
      if (this.frame >= this.dose.times_s.length - 1) this.frame = 0, (this.playing = true);
      else this.playing = !this.playing;
      this.transport();
    });
    this.$<HTMLInputElement>("seq-time").addEventListener("input", (e) => {
      this.frame = Number((e.target as HTMLInputElement).value);
      this.playing = false;
      this.transport();
      this.refresh();
    });
    this.$<HTMLSelectElement>("seq-show").addEventListener("change", (e) => {
      this.show = (e.target as HTMLSelectElement).value;
      this.refresh();
    });
    canvas.addEventListener("pointermove", (e) => {
      const L = this.layout;
      if (!L) return;
      const r = canvas.getBoundingClientRect();
      this.hover = [((e.clientX - r.left - L.cx) / L.s) * 1000, (-(e.clientY - r.top - L.cy) / L.s) * 1000];
      this.readout();
    });
    canvas.addEventListener("pointerleave", () => {
      this.hover = null;
      this.readout();
    });
    new ResizeObserver(() => this.draw()).observe(canvas);
    requestAnimationFrame((t) => this.tick(t));
  }

  get result(): DoseResult | null {
    return this.dose;
  }

  get spec(): any {
    const cur = this.deps.current();
    return cur ? sequenceSpec(cur.cfg, this.count(), this.every()) : null;
  }

  private count = () => Math.max(1, Math.min(6, Math.round(Number(this.$<HTMLInputElement>("seq-count").value) || 3)));
  private every = () => Number(this.$<HTMLSelectElement>("seq-every").value) || 300;

  setVisible(on: boolean) {
    this.visible = on;
    this.canvas.hidden = !on;
    if (on) void this.update();
  }

  async update(): Promise<void> {
    if (!this.visible) return;
    const cur = this.deps.current();
    if (!cur) return;
    this.cfg = cur.cfg;
    const spec = sequenceSpec(cur.cfg, this.count(), this.every());
    const key = JSON.stringify(spec);
    this.deps.setBadge(`${this.deps.badge()} · several flares: ${this.count()} flares, ${SEQ_PARTICLES.toLocaleString("en-US")} particles each`);
    if (key === this.key && (this.dose || this.computing)) {
      if (this.dose) this.refresh();
      return;
    }
    this.key = key;
    const hit = this.cache.get(key);
    if (hit) return this.setDose(hit);
    this.dose = null;
    this.computing = true;
    this.$("seq-status").textContent = `Lighting ${this.count()} flares…`;
    this.draw();
    try {
      const text = await this.deps.runJob("dose", key, () => {});
      const d = JSON.parse(text) as DoseResult;
      this.cache.set(key, d);
      if (key === this.key) this.setDose(d);
    } catch (e) {
      if (key === this.key) this.$("seq-status").textContent = e instanceof Error ? e.message : String(e);
    } finally {
      if (key === this.key) this.computing = false;
    }
  }

  private setDose(d: DoseResult) {
    this.dose = d;
    this.$("seq-status").textContent = "";
    const shows = showsFor(this.cfg, d.cell_fields);
    if (!shows.some((s) => s.id === this.show)) this.show = shows[0].id;
    const sel = this.$<HTMLSelectElement>("seq-show");
    sel.replaceChildren(...shows.map((s) => new Option(s.label, s.id, false, s.id === this.show)));
    const t = this.$<HTMLInputElement>("seq-time");
    t.max = String(d.times_s.length - 1);
    this.frame = 0;
    this.playing = true;
    this.transport();
    this.refresh();
  }

  private current(): Show | null {
    if (!this.dose) return null;
    const shows = showsFor(this.cfg, this.dose.cell_fields);
    return shows.find((s) => s.id === this.show) ?? shows[0];
  }

  /** Colour range of a field over every time, so frames compare: four decades below the peak. */
  private range(s: Show): [number, number] {
    const k = this.dose!.cell_fields.indexOf(s.field) + 2;
    let hi = 0;
    for (const f of this.dose!.members[0].frames) for (const c of f.cells) hi = Math.max(hi, c[k] ?? 0);
    return [hi / 1e4, hi || 1];
  }

  private tick(t: number) {
    if (this.visible && this.dose && this.playing && t - this.lastTick > 180) {
      this.lastTick = t;
      if (this.frame < this.dose.times_s.length - 1) this.frame++;
      else this.playing = false;
      this.transport();
      this.refresh();
    }
    requestAnimationFrame((u) => this.tick(u));
  }

  private transport() {
    const d = this.dose;
    const end = !d || this.frame >= d.times_s.length - 1;
    this.$("seq-play").textContent = this.playing && !end ? "Pause" : end ? "Reset" : "Play";
    this.$<HTMLInputElement>("seq-time").value = String(this.frame);
    this.$("seq-clock").textContent = d ? `${Math.round(d.times_s[this.frame] / 60)} min after the first flare` : "";
  }

  private refresh() {
    this.legend();
    this.figures();
    this.readout();
    this.draw();
  }

  private legend() {
    const s = this.current();
    if (!s) return;
    const [lo, hi] = this.range(s);
    this.$("seq-ramp-title").textContent = `${s.label}, ${s.unit}, log scale`;
    this.$("seq-ramp").style.background = rampCss();
    this.$("seq-ramp-lo").textContent = `≤ ${fmt(lo)}`;
    this.$("seq-ramp-hi").textContent = fmt(hi);
  }

  private figures() {
    const d = this.dose;
    if (!d) return;
    const f = d.members[0].frames[this.frame];
    const lit = d.spec.releases.filter((r) => r.t_s <= f.t_s).length;
    this.$("seq-lit").textContent = `${lit} of ${d.spec.releases.length}`;
    this.$("seq-lit-desc").textContent = `flares lit, ${Math.round(f.emitted_g)} of ${Math.round(d.released_g)} g out`;
    const area = d.grid_cell_m ** 2;
    const sum = (field: string) => {
      const k = d.cell_fields.indexOf(field) + 2;
      return k < 2 ? 0 : f.cells.reduce((a, c) => a + (c[k] ?? 0) * area, 0);
    };
    const peak = (field: string) => {
      const k = d.cell_fields.indexOf(field) + 2;
      return k < 2 ? null : f.cells.reduce((a, c) => Math.max(a, c[k] ?? 0), 0);
    };
    const salty = this.cfg.source.agent === "hygroscopic";
    const share = f.emitted_g > 0 ? sum(salty ? "in_cloud_g_m2" : "in_window_g_m2") / f.emitted_g : 0;
    const [cold, warm] = this.cfg.thermo?.window_c ?? [-15, -5];
    this.$("seq-share").textContent = `${Math.round(share * 100)} %`;
    this.$("seq-share-desc").textContent = salty ? "of the salt out so far is in cloud" : `of the agent out so far is at ${`${warm}`.replace("-", "−")} to ${`${cold}`.replace("-", "−")} °C`;
    const pk = peak(salty ? "particles_peak_per_cm3" : "ice_nuclei_peak_per_l");
    this.$("seq-peak").textContent = pk == null ? "—" : `${fmt(pk)} ${salty ? "/cm³" : "/L"}`;
    this.$("seq-peak-desc").textContent = pk == null ? "no particle yield for this flare" : salty ? "salt particles, densest 500 m layer" : "ice nuclei, densest 500 m layer (upper bound)";
  }

  private cellValue(field: string, x: number, y: number): number | null {
    const d = this.dose;
    if (!d) return null;
    const k = d.cell_fields.indexOf(field) + 2;
    const ix = Math.floor((x - d.grid_first_center_m) / d.grid_cell_m + 0.5);
    const iy = Math.floor((y - d.grid_first_center_m) / d.grid_cell_m + 0.5);
    const c = d.members[0].frames[this.frame].cells.find((c) => c[0] === ix && c[1] === iy);
    return c ? (c[k] ?? 0) : 0;
  }

  private readout() {
    const el = this.$("seq-readout");
    const s = this.current();
    if (!this.dose || !s || !this.hover) {
      el.textContent = this.dose ? "Point at the map." : "";
      return;
    }
    const [x, y] = this.hover;
    const v = this.cellValue(s.field, x, y) ?? 0;
    const where = relWords(x, y, this.cfg.storm.motion ?? [0, 0]);
    el.textContent = `${where[0].toUpperCase()}${where.slice(1)}: ${s.label} ${v > 0 ? fmt(v) : "0"} ${s.unit}`;
  }

  draw() {
    if (!this.visible) return;
    const cv = this.canvas;
    const dpr = window.devicePixelRatio || 1;
    const w = cv.clientWidth, h = cv.clientHeight;
    if (!w || !h) return;
    if (cv.width !== Math.round(w * dpr) || cv.height !== Math.round(h * dpr)) {
      cv.width = Math.round(w * dpr);
      cv.height = Math.round(h * dpr);
    }
    const ctx = cv.getContext("2d")!;
    const p = palette();
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.fillStyle = rgb(p.ground);
    ctx.fillRect(0, 0, w, h);
    const mono = getComputedStyle(document.documentElement).getPropertyValue("--font-mono").trim() || "monospace";
    const font = (px: number) => `${px}px ${mono}`;
    const d = this.dose, s = this.current();
    ctx.font = font(12);
    ctx.fillStyle = rgb(p.ink);
    if (!d || !s) {
      ctx.fillText(this.$("seq-status").textContent ?? "", 40, 40);
      return;
    }
    // Fit every cell the plume reaches at any time, the updraft and the flare.
    const st = this.cfg.storm;
    let half = Math.max(st.w_max > 0 ? st.updraft_radius + 1000 : 3000, Math.abs(this.cfg.source.position[0]) + 1500, Math.abs(this.cfg.source.position[1]) + 1500);
    const k0 = d.cell_fields.indexOf("agent_g_m2") + 2;
    for (const f of d.members[0].frames)
      for (const c of f.cells)
        if ((c[k0] ?? 0) > 0) {
          const x = d.grid_first_center_m + c[0] * d.grid_cell_m, y = d.grid_first_center_m + c[1] * d.grid_cell_m;
          half = Math.max(half, Math.abs(x) + d.grid_cell_m, Math.abs(y) + d.grid_cell_m);
        }
    half = Math.min(HALF_M, Math.ceil(half / 1000) * 1000);
    const size = Math.min(w - 120, h - 90);
    const sc = size / (2 * half / 1000); // px per km
    const cx = Math.round(w / 2), cy = Math.round(36 + size / 2);
    this.layout = { x0: cx - size / 2, y0: cy - size / 2, s: sc, half, cx, cy };
    const X = (m: number) => cx + (m / 1000) * sc, Y = (m: number) => cy - (m / 1000) * sc;
    ctx.fillText(`${s.label} · ${Math.round(d.times_s[this.frame] / 60)} min after the first flare`, cx - size / 2, 22);
    ctx.fillStyle = rgb(p.surface);
    ctx.fillRect(cx - size / 2, cy - size / 2, size, size);
    // Cells, log scale over four decades.
    const [lo, hi] = this.range(s);
    const k = d.cell_fields.indexOf(s.field) + 2;
    const cs = (d.grid_cell_m / 1000) * sc;
    for (const c of d.members[0].frames[this.frame].cells) {
      const v = c[k] ?? 0;
      if (!(v > 0)) continue;
      const t = Math.log10(Math.max(v, lo) / lo) / Math.log10(hi / lo);
      const x = d.grid_first_center_m + c[0] * d.grid_cell_m, y = d.grid_first_center_m + c[1] * d.grid_cell_m;
      if (Math.abs(x) > half || Math.abs(y) > half) continue;
      ctx.fillStyle = rgb(rampAt(t));
      ctx.fillRect(X(x) - cs / 2, Y(y) - cs / 2, cs + 0.5, cs + 0.5);
    }
    // 2 km grid.
    ctx.strokeStyle = rgb(p.hairline);
    ctx.lineWidth = 1;
    ctx.font = font(10);
    ctx.fillStyle = rgb(p["ink-muted"]);
    const step = half > 8000 ? 4000 : 2000;
    for (let m = -Math.floor(half / step) * step; m <= half; m += step) {
      ctx.beginPath();
      ctx.moveTo(X(m), cy - size / 2);
      ctx.lineTo(X(m), cy + size / 2);
      ctx.moveTo(cx - size / 2, Y(m));
      ctx.lineTo(cx + size / 2, Y(m));
      ctx.stroke();
      ctx.textAlign = "center";
      ctx.fillText(`${m / 1000}`, X(m), cy + size / 2 + 14);
      ctx.textAlign = "right";
      ctx.fillText(`${m / 1000}`, cx - size / 2 - 6, Y(m) + 3);
    }
    ctx.textAlign = "center";
    ctx.fillText("km east of the updraft", cx, cy + size / 2 + 28);
    ctx.save();
    ctx.translate(cx - size / 2 - 28, cy);
    ctx.rotate(-Math.PI / 2);
    ctx.fillText("km north of the updraft", 0, 0);
    ctx.restore();
    ctx.textAlign = "left";
    // Updraft, new cell, downdraft, motion; each label sits on a dark box so it reads on any colour.
    const halo = (t: string, x: number, y: number, colour = rgb(p.ink)) => {
      ctx.font = font(10);
      const tw = ctx.measureText(t).width;
      ctx.fillStyle = rgb(p.ground, 0.72);
      ctx.fillRect(x - 2, y - 9, tw + 4, 12);
      ctx.fillStyle = colour;
      ctx.fillText(t, x, y);
    };
    const ring = (x: number, y: number, r: number, colour: string, label: string) => {
      ctx.setLineDash([4, 4]);
      ctx.strokeStyle = colour;
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.arc(X(x), Y(y), (r / 1000) * sc, 0, 2 * Math.PI);
      ctx.stroke();
      ctx.setLineDash([]);
      halo(label, X(x) - (r / 1000) * sc * 0.7, Y(y) - (r / 1000) * sc * 0.72, colour);
    };
    if (st.w_max > 0) ring(0, 0, st.updraft_radius, rgb(p.ink, 0.85), "updraft");
    if (st.new_cell) ring(st.new_cell.offset[0], st.new_cell.offset[1], st.new_cell.updraft_radius, rgb(p.ink, 0.85), "new cell");
    if (st.downdraft) ring(st.downdraft.offset[0], st.downdraft.offset[1], st.downdraft.radius, rgb(p.secondary), "downdraft");
    const [u, v] = st.motion ?? [0, 0];
    const sp = Math.hypot(u, v);
    if (sp > 0.05) {
      const L = 2 * sc;
      const bx = X(0) + (u / sp) * L, by = Y(0) - (v / sp) * L;
      ctx.strokeStyle = rgb(p.ink);
      ctx.beginPath();
      ctx.moveTo(X(0), Y(0));
      ctx.lineTo(bx, by);
      const a = Math.atan2(by - Y(0), bx - X(0));
      ctx.lineTo(bx - 7 * Math.cos(a - 0.4), by - 7 * Math.sin(a - 0.4));
      ctx.moveTo(bx, by);
      ctx.lineTo(bx - 7 * Math.cos(a + 0.4), by - 7 * Math.sin(a + 0.4));
      ctx.stroke();
      halo(`storm moves ${Math.round(sp * 1.943844)} kt`, bx + 4, by - 4);
    }
    // The flare point, with how many are lit.
    const [fx, fy] = this.cfg.source.position;
    const t = d.times_s[this.frame];
    const lit = d.spec.releases.filter((r) => r.t_s <= t).length;
    const tx = X(fx), ty = Y(fy);
    ctx.fillStyle = rgb(p.ink);
    ctx.strokeStyle = rgb(p.ground);
    ctx.beginPath();
    ctx.moveTo(tx, ty - 7);
    ctx.lineTo(tx + 6, ty + 5);
    ctx.lineTo(tx - 6, ty + 5);
    ctx.closePath();
    ctx.fill();
    ctx.stroke();
    halo(`flares: ${lit} of ${d.spec.releases.length} lit`, tx + 9, ty + 4);
  }
}
