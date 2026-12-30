// The release map: the current storm and flare, lit from every point of a grid around the
// updraft. One run per point, computed in the browser for whatever storm and flare the
// page shows, so a square here is the plume you get by lighting the flare there.

import { palette, rampAt, rampCss, rgb } from "./palette";
import type { JobKind } from "./simprotocol";
import { inflowSide, relWords, updraftFloor } from "./scenarios";
import { inflowRose, isSeason, seasonWords, sideWords, stormCount, windCases, type MapWind } from "./evenings";

/** Grid: 13 × 13 points around the updraft, at three heights: 1 km apart, or 500 m around an
 * updraft of up to 1 km radius that is the storm's only draft. */
export const MAP_COUNT = 13;
export const mapHalfM = (cfg: any) => (cfg.storm.updraft_radius <= 1000 && !cfg.storm.new_cell && !cfg.storm.downdraft ? 3000 : 6000);
export const MAP_PARTICLES = 400;
/** Runs per point for an updraft that comes in pulses, each lit at another moment of a pulse;
 * they share the particles. */
const PULSE_MOMENTS = 4;
/** Particles per storm, and one height: the average over storms needs fewer of each. */
const STORM_PARTICLES = 75;
/** What a typical Texas updraft has, and the range around it (docs/research/PARAMETERS.md, Texas
 * updrafts). In the average over storms, whatever the page's storm leaves at the typical value
 * takes all of its range; a storm chosen for its strength or its width keeps that. */
const TYPICAL = { w: 12, r: 800 }, RANGE = { w: [8, 20], r: [600, 1000] };
const LOWEST_M = 200;
/** Particles per storm for one flare's average, where a storm's own share is also counted. */
const FLARE_PARTICLES = 200;

export interface MapResult {
  x: number[];
  y: number[];
  z: number[];
  metrics: Record<string, { mean: (number | null)[]; min: (number | null)[]; max: (number | null)[] }>;
  /** Every member's value of the delivery objectives: name, point, member. */
  member_values?: Record<string, (number | null)[][]>;
}

type Show = { id: string; metric: string; label: string; desc: string; unit: "%" | "min"; higherIsBetter: boolean };

/** What the colour shows, per flare. The first is the one the figures use. */
export function showsFor(cfg: any): Show[] {
  if (cfg.source.agent === "hygroscopic")
    return [
      { id: "share", metric: "ccn.frac_entered_cloud", label: "Enters cloud base in the updraft", desc: "enters cloud base in the updraft", unit: "%", higherIsBetter: true },
      { id: "taken", metric: "frac_ingested", label: "Taken in by the updraft", desc: "taken in by the updraft", unit: "%", higherIsBetter: true },
    ];
  return [
    { id: "share", metric: "frac_reached_window", label: "Reaches the seeding band", desc: "reaches the seeding band", unit: "%", higherIsBetter: true },
    { id: "fast", metric: "time_to_half_in_window_s", label: "Minutes until half is in the seeding band", desc: "until half is there", unit: "min", higherIsBetter: false },
    { id: "taken", metric: "frac_ingested", label: "Taken in by the updraft", desc: "taken in by the updraft", unit: "%", higherIsBetter: true },
  ];
}

const cap = (t: string) => t[0].toUpperCase() + t.slice(1);
/** A height from the updraft floor, in words; within 25 m (half the map's rounding) is "at". */
const fromFloor = (dz: number) =>
  Math.abs(dz) < 25 ? "at the updraft floor" : `${Math.round(Math.abs(dz)).toLocaleString("en-US")} m ${dz < 0 ? "below" : "above"} the updraft floor`;
/** A height from the updraft floor as a signed number of metres. */
const signedM = (dz: number) => (Math.abs(dz) < 25 ? "0 m" : `${dz < 0 ? "−" : "+"}${Math.round(Math.abs(dz)).toLocaleString("en-US")} m`);
/** How far off a release can land, for the worst-case figure: the radar core sits about
 * 1 km from the updraft (szumowski1997rainband), at least the map's spacing. */
const MISS_M = 1000;
const fmtVal = (s: Show, v: number | null) => (v == null ? "—" : s.unit === "%" ? `${Math.round(v * 100)} %` : `${Math.round(v / 60)} min`);

type XY = [number, number];

/** The map's storms until some are picked: the whole season's range, or the page's own storm when
 * the configuration has a real day's sounding. */
export const defaultWind = (cfg: any): MapWind => (/^(observed|model)/.test(cfg.thermo?.source ?? "") ? "own" : "all");

/** Factors on the storm's strength and radius for the average over storms (sweep.rs,
 * Perturbations), and in words. */
function spreadOf(cfg: any): { perturb?: Record<string, [number, number]>; words: string } {
  const { w_max, updraft_radius, new_cell } = cfg.storm;
  const w = w_max === TYPICAL.w && !new_cell, r = updraft_radius === TYPICAL.r && w_max > 0 && !new_cell;
  const perturb = { ...(w && { w_max: RANGE.w.map((v) => v / TYPICAL.w) }), ...(r && { updraft_radius: RANGE.r.map((v) => v / TYPICAL.r) }) } as Record<string, [number, number]>;
  const words = [w ? `updrafts that peak at ${RANGE.w.join(" to ")} m/s` : "", r ? `${w ? "" : "updraft "}radii of ${RANGE.r.map((v) => v / 1000).join(" to ")} km` : ""].filter(Boolean);
  return { ...(words.length && { perturb }), words: words.map((t) => `${t}, `).join("") + (words.length ? "and " : "") };
}

/** From the page's east and north to the map's across and up, and back. With a season
 * the inflow side is up, so the page's own inflow side (or its storm's track) turns there; with
 * the storm's own wind the two are the same. */
export function mapFrame(cfg: any, floorM: number, wind: MapWind): { toMap(v: XY): XY; toPage(v: XY): XY } {
  if (!isSeason(wind)) return { toMap: (v) => v, toPage: (v) => v };
  const [u, v] = cfg.storm.motion ?? [0, 0], sp = Math.hypot(u, v);
  const [e, n] = inflowSide(cfg, floorM)?.from ?? (sp > 0.05 ? [u / sp, v / sp] : [0, 1]);
  return { toMap: ([x, y]) => [x * n - y * e, x * e + y * n], toPage: ([x, y]) => [x * n + y * e, y * n - x * e] };
}

/** A point of the map in words when the inflow side is up. */
function inflowPoint(x: number, y: number): string {
  if (Math.hypot(x, y) < 50) return "at the updraft";
  const km = (d: number) => `${(Math.abs(d) / 1000).toFixed(1).replace(/\.0$/, "")} km`;
  const out = Math.abs(y) < 50 ? "" : `${km(y)} out on the ${y > 0 ? "inflow" : "far"} side`;
  const across = Math.abs(x) < 50 ? "" : `${km(x)} to the ${x > 0 ? "right" : "left"}`;
  return out && across ? `${out}, ${across}` : out || `${across} of the updraft, facing the inflow`;
}

/** The page's downdraft and new cell, turned to the frame of the season's storms. */
function turnDrafts(storm: any, toMap: (v: XY) => XY) {
  for (const part of [storm.downdraft, storm.new_cell]) if (part) part.offset = toMap(part.offset).map(Math.round);
}

/** The sweep spec of the map for a run configuration. Heights run from 200 m to cloud base
 * (or the updraft base, when it is higher). Base storm only, the storm the plume view shows:
 * one run per point, or one for each of a few moments of a pulse. With a season, the flare is
 * lit at the updraft floor in each of its storms instead, one member per storm, with the inflow
 * side up (mapFrame). */
export function mapSpec(cfg: any, cloudBaseM: number, wind: MapWind = "own"): any {
  const base = structuredClone(cfg);
  base.particles = MAP_PARTICLES;
  const top = Math.max(Number.isFinite(cloudBaseM) && cloudBaseM > 0 ? cloudBaseM : 1000, cfg.storm.base ?? 0);
  const stop = Math.max(LOWEST_M + 100, Math.round(top / 50) * 50);
  const half = mapHalfM(cfg);
  if (isSeason(wind)) {
    base.particles = STORM_PARTICLES;
    const floor = updraftFloor(cfg, cloudBaseM);
    const { toMap } = mapFrame(cfg, floor, wind);
    const { perturb } = spreadOf(cfg);
    turnDrafts(base.storm, toMap);
    return {
      base,
      x: { start: -half, stop: half, count: MAP_COUNT },
      y: { start: -half, stop: half, count: MAP_COUNT },
      z: { start: Math.max(LOWEST_M, floor - 10), stop: Math.max(LOWEST_M, floor - 10), count: 1 },
      members: stormCount(wind),
      winds: windCases(wind, floor),
      ...(perturb && { perturb }),
    };
  }
  const members = cfg.storm.pulses ? PULSE_MOMENTS : 1;
  base.particles = MAP_PARTICLES / members;
  return {
    base,
    x: { start: -half, stop: half, count: MAP_COUNT },
    y: { start: -half, stop: half, count: MAP_COUNT },
    z: { start: LOWEST_M, stop, count: 3 },
    members,
  };
}

/** Whether the storm stands for a season's storms: a real day has its own wind, and without a
 * sounding there is no seeding band. */
export const hasSeason = (cfg: any): boolean => !!cfg.thermo && defaultWind(cfg) === "all";

/** One flare in every storm of the season: the page's own storm and release point, in each
 * storm's wind and motion. Unlike in the season's map, all have the page's strength and radius,
 * so the average stands beside the storm that the plume view shows. */
export function flareSpec(cfg: any, cloudBaseM: number): any {
  const floor = updraftFloor(cfg, cloudBaseM);
  const { toMap } = mapFrame(cfg, floor, "all");
  const base = structuredClone(cfg);
  base.particles = FLARE_PARTICLES;
  turnDrafts(base.storm, toMap);
  const [px, py, z] = base.source.position;
  const [x, y] = toMap([px, py]).map(Math.round);
  base.source.position = [x, y, z];
  const at = (v: number) => ({ start: v, stop: v, count: 1 });
  return { base, x: at(x), y: at(y), z: at(z), members: stormCount("all"), winds: windCases("all", floor) };
}

/** What flareSpec's average says: the mean share, and how many storms leave under a tenth. */
export function flareAverage(cfg: any, m: MapResult): { share: number; desc: string; storms: number; few?: number } {
  const s = showsFor(cfg)[0];
  const each = m.member_values?.[s.metric]?.[0];
  return { share: m.metrics[s.metric]?.mean[0] ?? 0, desc: s.desc, storms: stormCount("all"), few: each?.filter((v) => (v ?? 0) < 0.1).length };
}

/** What the map depends on: the spec without the release point, which the grid replaces. */
function keyOf(spec: any): string {
  const k = structuredClone(spec);
  k.base.source.position = [0, 0, 0];
  return JSON.stringify(k);
}

/** The map the view opens on takes a minute or more to compute, so it comes with the page: the
 * command line's map of the same spec, equal to what the page would compute. A test keeps it
 * current with the engine (sweep::committed_example_maps_are_current). */
async function committedMap(key: string): Promise<MapResult | null> {
  const spec = await import("../../examples/release-map-v1-texas-season.json?raw");
  if (keyOf(JSON.parse(spec.default)) !== key) return null;
  return JSON.parse((await import("../../examples/maps/release-map-v1-texas-season.map.json?raw")).default) as MapResult;
}

export interface ReleaseMapDeps {
  /** The plume view's run: configuration (with the chosen flare) and cloud base. */
  current(): { cfg: any; cloudBase: number } | null;
  runJob(kind: JobKind, spec: string, progress: (share: number) => void): Promise<string>;
  cancelJobs(): void;
  /** Light the flare at this point in the plume view. */
  openPoint(pos: [number, number, number]): void;
}

/** A square of the top view; `iz` is set when it was picked in the side view. */
type Cell = { ix: number; iy: number; iz?: number };

export class ReleaseMap {
  private cache = new Map<string, MapResult>();
  private key = "";
  private map: MapResult | null = null;
  private cfg: any = null;
  /** The updraft floor of the shown storm, m above ground; heights are shown from it. */
  private floor = 0;
  private visible = false;
  private iz = 0;
  private show = "share";
  /** The storms picked on the page; null until some are. */
  private picked: MapWind | null = null;
  private selected: Cell | null = null;
  private hover: Cell | null = null;
  private layout: { x0: number; y0: number; c: number; sy0: number; sh: number; left: number; right: number } | null = null;
  private computing = false;
  private $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

  constructor(private canvas: HTMLCanvasElement, private deps: ReleaseMapDeps) {
    canvas.addEventListener("pointermove", (e) => {
      const c = this.cellAt(e);
      if (c?.ix !== this.hover?.ix || c?.iy !== this.hover?.iy || c?.iz !== this.hover?.iz) {
        this.hover = c;
        this.draw();
      }
      canvas.style.cursor = c ? "pointer" : "";
    });
    canvas.addEventListener("pointerleave", () => {
      this.hover = null;
      this.draw();
    });
    canvas.addEventListener("click", (e) => {
      const c = this.cellAt(e);
      if (c) this.select(c.ix, c.iy, c.iz ?? this.iz);
    });
    canvas.addEventListener("dblclick", (e) => {
      const c = this.cellAt(e);
      if (c) this.open(c);
    });
    this.$("map-open").addEventListener("click", () => this.selected && this.open(this.selected));
    this.$("map-pick-best").addEventListener("click", () => {
      const b = this.best();
      if (b) this.select(b.ix, b.iy, b.iz);
    });
    this.$("map-pick-flare").addEventListener("click", () => {
      const f = this.flareCell();
      if (f) this.select(f.ix, f.iy, f.iz);
    });
    for (const b of document.querySelectorAll<HTMLElement>("#map-wind [data-wind]"))
      b.addEventListener("click", () => this.setWind(b.dataset.wind as MapWind));
    this.windControls();
    new ResizeObserver(() => this.draw()).observe(canvas);
  }

  private get wind(): MapWind {
    return this.picked ?? (this.cfg ? defaultWind(this.cfg) : "all");
  }

  private get frame() {
    return mapFrame(this.cfg, this.floor, this.wind);
  }

  /** The page's own storm, or the average over a season's range of storms. */
  setWind(w: MapWind) {
    const same = w === this.wind;
    this.picked = w;
    if (same) return;
    if (this.computing) {
      this.deps.cancelJobs();
      this.computing = false;
    }
    this.windControls();
    void this.update();
  }

  private windControls() {
    for (const b of document.querySelectorAll<HTMLElement>("#map-wind [data-wind]")) {
      const on = b.dataset.wind === this.wind;
      b.classList.toggle("tab-active", on);
      b.setAttribute("aria-selected", String(on));
    }
    this.$("map-wind-note").textContent = isSeason(this.wind) ? `${seasonWords(this.wind, this.cfg ? spreadOf(this.cfg).words : "")} Plume 3D shows one storm, in a typical wind.` : `The storm that Plume 3D shows: in a typical wind, which blows in one direction at every height, or in the day's own wind with a real sounding.${this.cfg?.storm?.pulses ? ` Average over ${PULSE_MOMENTS} moments of a pulse.` : ""}`;
    this.$("map-height-box").hidden = isSeason(this.wind);
    this.rose();
  }

  /** How often the inflow comes from each side of the storm's track, as a ring around an arrow
   * that shows the way the storm moves. The map has the inflow at the top; this tells which side
   * that usually is. */
  private rose() {
    const box = this.$("map-rose");
    box.hidden = !isSeason(this.wind);
    if (!isSeason(this.wind)) return;
    const p = palette(), rose = inflowRose(this.wind), top = Math.max(...rose.map((r) => r.share));
    const at = (a: number, R: number) => `${(-R * Math.sin(a)).toFixed(2)} ${(-R * Math.cos(a)).toFixed(2)}`;
    const arcs = rose
      .map((r) => {
        const [a, b] = [r.angle - r.width / 2 + 0.02, r.angle + r.width / 2 - 0.02];
        return `<path d="M${at(a, 34)}A34 34 0 0 0 ${at(b, 34)}" fill="none" stroke-width="11" stroke="${rgb(p.secondary, 0.12 + 0.88 * (r.share / top))}"/>`;
      })
      .join("");
    const words = sideWords(this.wind);
    this.$("map-rose-plot").innerHTML = `<svg viewBox="-42 -42 84 84" class="size-24" role="img" aria-label="Inflow side, seen along the storm's motion: ${words}">${arcs}<path d="M0 17V-17M-5 -10L0 -17L5 -10" fill="none" stroke-width="1.5" stroke="${rgb(p.ink)}"/></svg>`;
    this.$("map-rose-words").textContent = `Which side the inflow comes from, when the storm moves along the arrow: ${words}.`;
  }

  /** The map's result, for checks. */
  get result(): MapResult | null {
    return this.map;
  }

  get spec(): any {
    const cur = this.deps.current();
    return cur ? mapSpec(cur.cfg, cur.cloudBase, this.picked ?? defaultWind(cur.cfg)) : null;
  }

  setVisible(on: boolean) {
    this.visible = on;
    this.canvas.hidden = !on;
    if (on) void this.update();
    else if (this.computing) {
      // Leave a half-done map: it resumes from the start when the tab opens again.
      this.deps.cancelJobs();
      this.computing = false;
      this.key = "";
    }
  }

  /** The plume view changed its run: recompute if the storm or flare changed. */
  async update(): Promise<void> {
    if (!this.visible) return;
    const cur = this.deps.current();
    if (!cur) return;
    this.cfg = cur.cfg;
    this.floor = updraftFloor(cur.cfg, cur.cloudBase);
    const spec = mapSpec(cur.cfg, cur.cloudBase, this.wind);
    // The release point does not change the map; the rest of the configuration does.
    const key = keyOf(spec);
    this.controls();
    this.windControls();
    if (key === this.key && (this.map || this.computing)) {
      if (this.map) this.showResult(), this.draw();
      return;
    }
    this.key = key;
    const hit = this.cache.get(key);
    if (hit) return this.setMap(hit);
    this.map = null;
    this.iz = 0;
    this.computing = true;
    this.progress(0);
    try {
      const ready = isSeason(this.wind) ? await committedMap(key).catch(() => null) : null;
      if (key !== this.key) return;
      if (ready) {
        this.cache.set(key, ready);
        this.setMap(ready);
        return;
      }
      const text = await this.deps.runJob("map", JSON.stringify(spec), (s) => key === this.key && this.progress(s));
      const m = JSON.parse(text) as MapResult;
      this.cache.set(key, m);
      if (key === this.key) this.setMap(m);
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      if (key === this.key && msg !== "cancelled") this.$("map-status").textContent = msg;
    } finally {
      if (key === this.key) this.computing = false;
    }
  }

  private setMap(m: MapResult) {
    this.map = m;
    this.$("map-status").textContent = "";
    this.$("map-progress").hidden = true;
    const best = this.best();
    if (best) this.iz = best.iz;
    this.selected = best ? { ix: best.ix, iy: best.iy } : null;
    this.controls();
    this.showResult();
    this.draw();
  }

  /** Select a square at a height: the Result card and the side view follow it. */
  select(ix: number, iy: number, iz: number) {
    this.selected = { ix, iy };
    this.iz = iz;
    this.controls();
    this.showResult();
    this.draw();
  }

  /** The selected square and height, for checks. */
  get selection(): { ix: number; iy: number; iz: number } | null {
    return this.selected ? { ix: this.selected.ix, iy: this.selected.iy, iz: this.iz } : null;
  }

  private progress(share: number) {
    const bar = this.$<HTMLProgressElement>("map-progress");
    bar.hidden = false;
    bar.value = share;
    this.$("map-status").textContent = `Lighting the flare at ${isSeason(this.wind) ? `${MAP_COUNT * MAP_COUNT} points in ${stormCount(this.wind)} storms` : `${MAP_COUNT * MAP_COUNT * 3} points`}: ${Math.round(share * 100)} %`;
    this.draw();
  }

  private shows(): Show[] {
    // A time averaged over the storms that have one would hide the others.
    return this.cfg ? showsFor(this.cfg).filter((s) => !isSeason(this.wind) || s.unit === "%") : [];
  }

  private current(): Show {
    const all = this.shows();
    return all.find((s) => s.id === this.show) ?? all[0];
  }

  /** Height buttons and the colour choice. */
  private controls() {
    const heights = this.$("map-heights");
    const z = this.map?.z ?? [];
    heights.replaceChildren(
      ...z.map((h, k) => {
        const b = document.createElement("button");
        b.className = `tab ${k === this.iz ? "tab-active" : ""}`;
        b.setAttribute("role", "tab");
        b.setAttribute("aria-selected", String(k === this.iz));
        b.textContent = Math.abs(h - this.floor) < 25 ? "at the floor" : signedM(h - this.floor);
        b.addEventListener("click", () => (this.selected ? this.select(this.selected.ix, this.selected.iy, k) : ((this.iz = k), this.controls(), this.draw())));
        return b;
      }),
    );
    const shows = this.shows();
    if (!shows.some((s) => s.id === this.show)) this.show = "share";
    const sel = this.$<HTMLSelectElement>("map-show");
    sel.replaceChildren(...shows.map((s) => new Option(s.label, s.id, false, s.id === this.show)));
    sel.onchange = () => {
      this.show = sel.value;
      this.legend();
      this.draw();
    };
    this.legend();
  }

  private range(s: Show): [number, number] {
    if (s.unit === "%") return [0, 1];
    const vals = (this.map?.metrics[s.metric]?.mean ?? []).filter((v): v is number => v != null);
    return vals.length ? [Math.min(...vals), Math.max(...vals)] : [0, 1];
  }

  private legend() {
    const s = this.current();
    if (!s) return;
    const [lo, hi] = this.range(s);
    this.$("map-ramp-title").textContent = s.label;
    this.$("map-ramp").style.background = rampCss();
    this.$("map-ramp-lo").textContent = s.unit === "%" ? "0 %" : `${Math.round((s.higherIsBetter ? lo : hi) / 60)} min`;
    this.$("map-ramp-hi").textContent = s.unit === "%" ? "100 %" : `${Math.round((s.higherIsBetter ? hi : lo) / 60)} min`;
    this.$("map-blank").hidden = s.unit !== "min";
  }

  private idx(ix: number, iy: number, iz: number): number {
    const m = this.map!;
    return ix + m.x.length * (iy + m.y.length * iz);
  }

  /** The mean over the runs at a point; for a time, only when every run has one, because the
   * mean over the others would hide those that never get there. */
  private value(metric: string, ix: number, iy: number, iz: number): number | null {
    const i = this.idx(ix, iy, iz);
    if (this.map?.member_values?.[metric]?.[i].some((v) => v == null)) return null;
    return this.map?.metrics[metric]?.mean[i] ?? null;
  }

  /** The best point for the flare's main measure, over every height. */
  private best(): { ix: number; iy: number; iz: number; v: number } | null {
    const m = this.map;
    const s = this.shows()[0];
    if (!m || !s) return null;
    let best: { ix: number; iy: number; iz: number; v: number } | null = null;
    for (let iz = 0; iz < m.z.length; iz++)
      for (let iy = 0; iy < m.y.length; iy++)
        for (let ix = 0; ix < m.x.length; ix++) {
          const v = this.value(s.metric, ix, iy, iz);
          // Ties go to the point nearest the updraft.
          if (v != null && (!best || v > best.v + 1e-12 || (Math.abs(v - best.v) <= 1e-12 && Math.hypot(m.x[ix], m.y[iy]) < Math.hypot(m.x[best.ix], m.y[best.iy]))))
            best = { ix, iy, iz, v };
        }
    return best && best.v > 0 ? best : null;
  }

  /** The nearest grid point to the plume view's flare. */
  private flareCell(): { ix: number; iy: number; iz: number } | null {
    const m = this.map;
    if (!m || !this.cfg) return null;
    const [px, py, z] = this.cfg.source.position;
    const [x, y] = this.frame.toMap([px, py]);
    const near = (a: number[], v: number) => a.reduce((b, w, k) => (Math.abs(w - v) < Math.abs(a[b] - v) ? k : b), 0);
    return { ix: near(m.x, x), iy: near(m.y, y), iz: near(m.z, z) };
  }

  /** The lowest share of the main measure within MISS_M of a square, at its height: the
   * square itself and the squares up to 1 km away. */
  private worst(ix: number, iy: number, iz: number): number | null {
    const m = this.map!;
    const s = this.shows()[0];
    let lo: number | null = null;
    for (let jy = 0; jy < m.y.length; jy++)
      for (let jx = 0; jx < m.x.length; jx++) {
        if (Math.hypot(m.x[jx] - m.x[ix], m.y[jy] - m.y[iy]) > MISS_M + 1) continue;
        const v = this.value(s.metric, jx, jy, iz) ?? 0;
        lo = lo == null ? v : Math.min(lo, v);
      }
    return lo;
  }

  /** The Result card: the selected square's figures. */
  private showResult() {
    const m = this.map;
    const c = this.selected;
    const shows = this.shows();
    this.$<HTMLButtonElement>("map-open").disabled = !m || !c;
    this.$<HTMLButtonElement>("map-pick-best").disabled = !m || !this.best();
    this.$<HTMLButtonElement>("map-pick-flare").disabled = !m;
    const set = (k: number, v: string, d: string) => {
      this.$(`map-v${k}`).textContent = v;
      this.$(`map-v${k}-desc`).textContent = d;
    };
    if (!m || !c || shows.length < 2) {
      this.$("map-where").textContent = m ? "Click a square." : "";
      for (const k of [1, 2, 3]) set(k, "—", "");
      return;
    }
    const motion = (this.cfg?.storm?.motion ?? [0, 0]) as [number, number];
    const b = this.best();
    const f = this.flareCell();
    const tags = [
      b && b.ix === c.ix && b.iy === c.iy && b.iz === this.iz ? "best square" : "",
      f && f.ix === c.ix && f.iy === c.iy && f.iz === this.iz ? "your flare" : "",
    ].filter(Boolean);
    const height = fromFloor(m.z[this.iz] - this.floor);
    const place = isSeason(this.wind) ? inflowPoint(m.x[c.ix], m.y[c.iy]) : relWords(m.x[c.ix], m.y[c.iy], motion);
    this.$("map-where").textContent = `${cap(place)}, ${height}${tags.length ? ` · ${tags.join(", ")}` : ""}`;
    const [main, second] = shows;
    set(1, fmtVal(main, this.value(main.metric, c.ix, c.iy, this.iz)), main.desc);
    const v2 = this.value(second.metric, c.ix, c.iy, this.iz);
    const each = isSeason(this.wind) ? m.member_values?.[main.metric]?.[this.idx(c.ix, c.iy, this.iz)] : undefined;
    if (each) set(2, `${each.filter((v) => (v ?? 0) >= 0.5).length} of ${each.length}`, "storms in which at least half does");
    else set(2, fmtVal(second, v2), v2 == null && second.unit === "min" ? "less than half gets there" : second.desc);
    set(3, fmtVal(main, this.worst(c.ix, c.iy, this.iz)), "worst case if you miss by 1 km");
  }

  private open(c: Cell) {
    const m = this.map;
    if (!m) return;
    const [x, y] = this.frame.toPage([m.x[c.ix], m.y[c.iy]]);
    this.deps.openPoint([isSeason(this.wind) ? Math.round(x) : x, isSeason(this.wind) ? Math.round(y) : y, m.z[this.iz]]);
  }

  private cellAt(e: PointerEvent | MouseEvent): Cell | null {
    const L = this.layout, m = this.map;
    if (!L || !m) return null;
    const r = this.canvas.getBoundingClientRect();
    const px = e.clientX - r.left, py = e.clientY - r.top;
    const ix = Math.floor((px - L.x0) / L.c);
    if (ix < 0 || ix >= m.x.length) return null;
    // Top view rows run north up; the side view's columns line up with the top view's.
    const iy = m.y.length - 1 - Math.floor((py - L.y0) / L.c);
    if (iy >= 0 && iy < m.y.length && py >= L.y0) return { ix, iy };
    if (L.sh > 0 && py >= L.sy0 && py < L.sy0 + L.sh && ix >= L.left && ix <= L.right) {
      const iz = m.z.length - 1 - Math.floor(((py - L.sy0) / L.sh) * m.z.length);
      return { ix, iy: this.selected?.iy ?? Math.floor(m.y.length / 2), iz };
    }
    return null;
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
    const m = this.map;
    const n = MAP_COUNT;
    // Top view (n × n), and under it the side view (3 rows) on the same eastings.
    const sideRows = m && m.z.length === 1 ? 0 : 3;
    const c = Math.max(8, Math.floor(Math.min((w - 140) / n, (h - 150) / (n + sideRows * 1.4 + 2.2))));
    const x0 = Math.round((w - n * c) / 2), y0 = 34;
    const sy0 = y0 + n * c + Math.round(2.2 * c), sh = Math.round(sideRows * 1.4 * c);
    // The side view is centred on the selected square, its columns under the top view's.
    const half = (n - 1) / 2;
    const selIx = this.selected?.ix ?? half;
    const left = selIx - half, right = selIx + half;
    this.layout = { x0, y0, c, sy0, sh, left, right };
    const s = this.current();
    ctx.font = font(12);
    ctx.fillStyle = rgb(p.ink);
    ctx.textBaseline = "alphabetic";
    ctx.fillText(m && s ? `${s.label} · flare lit ${fromFloor(m.z[this.iz] - this.floor)}` : "Release map", x0, y0 - 12);
    if (!m || !s) {
      ctx.fillStyle = rgb(p["ink-muted"]);
      ctx.fillText(this.computing ? "Computing…" : "", x0, y0 + 20);
      return;
    }
    const [lo, hi] = this.range(s);
    const colour = (v: number | null) => {
      if (v == null) return null;
      let t = hi > lo ? (v - lo) / (hi - lo) : 1;
      if (!s.higherIsBetter) t = 1 - t;
      return rgb(rampAt(t));
    };
    // The half-width of the grid and its spacing, m.
    const halfM = m.x[n - 1], stepM = m.x[1] - m.x[0];
    const kmX = (xm: number) => x0 + ((xm + halfM) / stepM) * c + c / 2;
    const kmY = (ym: number) => y0 + ((halfM - ym) / stepM) * c + c / 2;
    // Cells.
    for (let iy = 0; iy < n; iy++)
      for (let ix = 0; ix < n; ix++) {
        const fill = colour(this.value(s.metric, ix, iy, this.iz));
        const px = x0 + ix * c, py = y0 + (n - 1 - iy) * c;
        ctx.fillStyle = fill ?? rgb(p.surface);
        ctx.fillRect(px, py, c, c);
      }
    ctx.strokeStyle = rgb(p.ground, 0.6);
    ctx.lineWidth = 1;
    for (let k = 0; k <= n; k++) {
      ctx.beginPath();
      ctx.moveTo(x0 + k * c + 0.5, y0);
      ctx.lineTo(x0 + k * c + 0.5, y0 + n * c);
      ctx.moveTo(x0, y0 + k * c + 0.5);
      ctx.lineTo(x0 + n * c, y0 + k * c + 0.5);
      ctx.stroke();
    }
    // Storm features, relative to the updraft when the flare is lit, clipped to the grid.
    ctx.save();
    ctx.beginPath();
    ctx.rect(x0, y0, n * c, n * c);
    ctx.clip();
    const st = this.cfg.storm;
    const scale = c / stepM;
    // Marks sit on any colour: a dark outline under each line, a dark box under each label.
    const label = (t: string, x: number, y: number, colourRgb = rgb(p.ink)) => {
      ctx.font = font(10);
      const tw = ctx.measureText(t).width;
      x = Math.min(Math.max(x, x0 + 3), x0 + n * c - tw - 3);
      y = Math.min(Math.max(y, y0 + 12), y0 + n * c - 4);
      ctx.fillStyle = rgb(p.ground, 0.72);
      ctx.fillRect(x - 2, y - 9, tw + 4, 12);
      ctx.fillStyle = colourRgb;
      ctx.fillText(t, x, y);
    };
    const ring = (cx: number, cy: number, r: number, colourRgb: string, name: string) => {
      ctx.beginPath();
      ctx.arc(kmX(cx), kmY(cy), r * scale, 0, 2 * Math.PI);
      ctx.strokeStyle = rgb(p.ground, 0.8);
      ctx.lineWidth = 3.5;
      ctx.stroke();
      ctx.setLineDash([5, 4]);
      ctx.strokeStyle = colourRgb;
      ctx.lineWidth = 1.5;
      ctx.stroke();
      ctx.setLineDash([]);
      label(name, kmX(cx) - r * scale * 0.7, kmY(cy) - r * scale * 0.72, colourRgb);
    };
    if (st.w_max > 0) ring(0, 0, st.updraft_radius, rgb(p.ink), "updraft");
    const { toMap } = this.frame;
    if (st.new_cell) ring(...toMap(st.new_cell.offset), st.new_cell.updraft_radius, rgb(p.ink), "new cell");
    if (st.downdraft) ring(...toMap(st.downdraft.offset), st.downdraft.radius, rgb(p.secondary), "downdraft");
    // An arrow with a dark outline, from one screen point to another.
    const arrow = (ax: number, ay: number, bx: number, by: number) => {
      const a = Math.atan2(by - ay, bx - ax);
      ctx.beginPath();
      ctx.moveTo(ax, ay);
      ctx.lineTo(bx, by);
      ctx.lineTo(bx - 7 * Math.cos(a - 0.4), by - 7 * Math.sin(a - 0.4));
      ctx.moveTo(bx, by);
      ctx.lineTo(bx - 7 * Math.cos(a + 0.4), by - 7 * Math.sin(a + 0.4));
      ctx.strokeStyle = rgb(p.ground, 0.8);
      ctx.lineWidth = 4;
      ctx.stroke();
      ctx.strokeStyle = rgb(p.ink);
      ctx.lineWidth = 1.5;
      ctx.stroke();
    };
    // Which way the storm moves, in the corner, clear of the flare (a season's storms each have
    // their own); and the side the low-level air comes from, at the edge.
    const [u, v] = st.motion ?? [0, 0];
    const sp = Math.hypot(u, v);
    if (sp > 0.05 && !isSeason(this.wind)) {
      const L = 1.4 * c, cx = x0 + n * c - 10 - L / 2, cy = y0 + n * c - 10 - L / 2;
      const [dx, dy] = [(u / sp) * (L / 2), -(v / sp) * (L / 2)];
      arrow(cx - dx, cy - dy, cx + dx, cy + dy);
      const text = `storm moves ${Math.round(sp * 1.943844)} kt`;
      ctx.font = font(10);
      label(text, cx - L / 2 - 8 - ctx.measureText(text).width, y0 + n * c - 8);
    }
    const inflow: XY | undefined = isSeason(this.wind) ? [0, 1] : inflowSide(this.cfg, this.floor)?.from;
    if (inflow) {
      const [ix, iy] = inflow;
      const R = ((n * c) / 2 - 6) / Math.max(Math.abs(ix), Math.abs(iy));
      const at = (d: number): [number, number] => [x0 + (n * c) / 2 + ix * d, y0 + (n * c) / 2 - iy * d];
      const [tx, ty] = at(R), [hx, hy] = at(R - 1.4 * c);
      arrow(tx, ty, hx, hy);
      label("inflow", tx + (ix > 0 ? -58 : 14), ty + (iy > 0 ? 8 : -2));
    }
    // Best point, your flare, the selected and hovered squares.
    const b = this.best();
    // A light line inside a dark one, so a square reads as picked on any colour.
    const box = (x: number, y: number, bw: number, bh: number, width: number, alpha = 1) => {
      ctx.strokeStyle = rgb(p.ground, 0.9 * alpha);
      ctx.lineWidth = width + 2;
      ctx.strokeRect(x + (width + 2) / 2, y + (width + 2) / 2, bw - width - 2, bh - width - 2);
      ctx.strokeStyle = rgb(p.ink, alpha);
      ctx.lineWidth = width;
      ctx.strokeRect(x + width + 2.5, y + width + 2.5, bw - 2 * width - 5, bh - 2 * width - 5);
    };
    const outline = (cell: Cell, width: number) => box(x0 + cell.ix * c, y0 + (n - 1 - cell.iy) * c, c, c, width, width > 2 ? 1 : 0.6);
    if (this.selected) outline(this.selected, 2.5);
    if (this.hover && this.hover.iz === undefined) outline(this.hover, 1.5);
    if (b && b.iz === this.iz) {
      ctx.beginPath();
      ctx.arc(x0 + b.ix * c + c / 2, y0 + (n - 1 - b.iy) * c + c / 2, c * 0.28, 0, 2 * Math.PI);
      ctx.strokeStyle = rgb(p.ground, 0.85);
      ctx.lineWidth = 4;
      ctx.stroke();
      ctx.strokeStyle = rgb(p.ink);
      ctx.lineWidth = 2;
      ctx.stroke();
      label("best", x0 + b.ix * c + c * 0.8, y0 + (n - 1 - b.iy) * c + c * 0.25);
    }
    const [fx, fy] = toMap([this.cfg.source.position[0], this.cfg.source.position[1]]);
    if (Math.abs(fx) <= halfM + stepM / 2 && Math.abs(fy) <= halfM + stepM / 2) {
      const tx = kmX(fx), ty = kmY(fy);
      ctx.fillStyle = rgb(p.ink);
      ctx.strokeStyle = rgb(p.ground);
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.moveTo(tx, ty - 7);
      ctx.lineTo(tx + 6, ty + 5);
      ctx.lineTo(tx - 6, ty + 5);
      ctx.closePath();
      ctx.fill();
      ctx.stroke();
      label("your flare", tx + 8, ty + 4);
    }
    ctx.restore();
    // Axes.
    ctx.font = font(10);
    ctx.fillStyle = rgb(p["ink-muted"]);
    ctx.textAlign = "center";
    for (let k = -half; k <= half; k += 2) ctx.fillText(`${(k * stepM) / 1000}`, kmX(k * stepM), y0 + n * c + 14);
    ctx.fillText(isSeason(this.wind) ? "km to the right, facing the inflow" : "km east of the updraft", x0 + (n * c) / 2, y0 + n * c + 28);
    ctx.textAlign = "right";
    for (let k = -half; k <= half; k += 2) ctx.fillText(`${(k * stepM) / 1000}`, x0 - 6, kmY(k * stepM) + 3);
    ctx.save();
    ctx.translate(x0 - 26, y0 + (n * c) / 2);
    ctx.rotate(-Math.PI / 2);
    ctx.textAlign = "center";
    ctx.fillText(isSeason(this.wind) ? "km toward the inflow side" : "km north of the updraft", 0, 0);
    ctx.restore();
    if (!sideRows) {
      ctx.textAlign = "left";
      return;
    }
    // Side view through the selected square, centred under it: the same columns as the top view, and the heights of the map.
    const row = this.selected?.iy ?? half;
    const colX = (ix: number) => x0 + ix * c;
    const sx0 = Math.max(48, colX(left)), sx1 = Math.min(w - 4, colX(right + 1));
    ctx.textAlign = "left";
    ctx.font = font(12);
    ctx.fillStyle = rgb(p.ink);
    ctx.fillText("Side view through the selected square", sx0, sy0 - 10);
    ctx.save();
    ctx.beginPath();
    ctx.rect(sx0, sy0 - 8, sx1 - sx0, sh + 40);
    ctx.clip();
    const rh = sh / m.z.length;
    for (let iz = 0; iz < m.z.length; iz++)
      for (let ix = left; ix <= right; ix++) {
        const on = ix >= 0 && ix < n;
        const fill = on ? colour(this.value(s.metric, ix, row, iz)) : null;
        ctx.fillStyle = fill ?? rgb(p.surface, on ? 1 : 0.5);
        ctx.fillRect(colX(ix), sy0 + (m.z.length - 1 - iz) * rh, c, rh);
      }
    ctx.strokeStyle = rgb(p.ground, 0.6);
    ctx.lineWidth = 1;
    for (let iz = 0; iz <= m.z.length; iz++) {
      ctx.beginPath();
      ctx.moveTo(colX(left), sy0 + iz * rh + 0.5);
      ctx.lineTo(colX(right + 1), sy0 + iz * rh + 0.5);
      ctx.stroke();
    }
    for (let ix = left; ix <= right + 1; ix++) {
      ctx.beginPath();
      ctx.moveTo(colX(ix) + 0.5, sy0);
      ctx.lineTo(colX(ix) + 0.5, sy0 + sh);
      ctx.stroke();
    }
    if (this.selected) {
      box(colX(this.selected.ix), sy0 + (m.z.length - 1 - this.iz) * rh, c, rh, 2.5);
    }
    if (this.hover?.iz !== undefined) {
      box(colX(this.hover.ix), sy0 + (m.z.length - 1 - this.hover.iz) * rh, c, rh, 1.5, 0.6);
    }
    // Distance from the selected square along the row.
    ctx.font = font(10);
    ctx.fillStyle = rgb(p["ink-muted"]);
    ctx.textAlign = "center";
    for (let k = -half; k <= half; k += 2) ctx.fillText(`${k > 0 ? "+" : k < 0 ? "−" : ""}${(Math.abs(k) * stepM) / 1000}`, colX(selIx + k) + c / 2, sy0 + sh + 14);
    ctx.restore();
    ctx.textAlign = "center";
    ctx.fillText("km east of the selected square", (sx0 + sx1) / 2, sy0 + sh + 28);
    ctx.textAlign = "right";
    for (let iz = 0; iz < m.z.length; iz++) ctx.fillText(signedM(m.z[iz] - this.floor), sx0 - 6, sy0 + (m.z.length - 1 - iz + 0.5) * rh + 3);
    ctx.textAlign = "left";
  }
}
