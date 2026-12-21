// Response-map views (plan §7, WP 7): plan view at one release height and a
// vertical slice at one northing, with the ensemble spread drawn on every cell.
// The browser only slices the static map file; it never recomputes it (plan §4).

import { markOn, palette, rgb } from "./palette";

export interface MetricField {
  mean: (number | null)[];
  sd: (number | null)[];
  min: (number | null)[];
  max: (number | null)[];
  n: number[];
}

export interface ResponseMap {
  format: string;
  version: number;
  engine_version: string;
  fidelity: string;
  spread: string;
  notes: string[];
  spec: any;
  environment: { bulk_shear_0_6km_m_s: number; cape_j_kg: number | null; lcl_m: number | null; severe_screen: string };
  x: number[];
  y: number[];
  z: number[];
  /** Cloud ages at release start, s (map version 2). */
  cloud_age_s?: number[];
  below_uav_ignition_limit: boolean[];
  metrics: Record<string, MetricField>;
}

export interface MetricInfo {
  label: string;
  unit: string;
  /** Multiplier from file units to display units. */
  k: number;
  /** Fixed display range, or undefined to use the data (from 0). */
  range?: [number, number];
  digits: number;
  /** Format in scientific notation. */
  sci?: boolean;
}

const FRACTION = (label: string): MetricInfo => ({ label, unit: "%", k: 100, range: [0, 100], digits: 1 });

const NEAR = (what: string): MetricInfo => ({
  label: `near the best release for ${what} (share of storm realisations)`,
  unit: "%",
  k: 100,
  range: [0, 100],
  digits: 0,
});

export const METRIC_INFO: Record<string, MetricInfo> = {
  "near_best.time_to_half_in_window_s": NEAR("half the flare in the window soonest"),
  "near_best.frac_reached_window": NEAR("share reaching the window"),
  "near_best.frac_ingested": NEAR("ingestion"),
  "near_best.lifecycle.frac_ingested_first_half_life": NEAR("ingestion in the cloud's first half-life"),
  time_to_half_in_window_s: { label: "time until half the flare is in the window", unit: "min", k: 1 / 60, digits: 1 },
  w_at_release_m_s: { label: "updraft at the release point when the burn starts", unit: "m/s", k: 1, digits: 1 },
  frac_ingested: FRACTION("ingested by the updraft"),
  frac_reached_window: FRACTION("reached the window in cloud"),
  time_to_window_p50_s: { label: "time to the window, median", unit: "min", k: 1 / 60, digits: 1 },
  time_in_window_p50_s: { label: "time in the window, median", unit: "s", k: 1, digits: 0 },
  "agi.activated_total.o24": { label: "AgI activated, O24 lab scheme", unit: "%", k: 100, digits: 2 },
  "agi.activated_total.m25": { label: "AgI activated, M25 field scheme", unit: "%", k: 100, digits: 2 },
  "agi.activated_in_window.o24": { label: "AgI activated in window, O24", unit: "%", k: 100, digits: 2 },
  "agi.activated_in_window.m25": { label: "AgI activated in window, M25", unit: "%", k: 100, digits: 2 },
  "agi.frac_total_extrapolated": FRACTION("activation outside the measured −8.3…−5.1 °C"),
  "agi.ice_nuclei.peak_per_litre": { label: "ice nuclei, peak cell (ICE yield)", unit: "/L", k: 1, digits: 0 },
  "agi.ice_nuclei.mean_per_litre": { label: "ice nuclei, nucleus-weighted mean (ICE yield)", unit: "/L", k: 1, digits: 0 },
  "aerosol.peak_per_cm3": { label: "flare particles, peak cell", unit: "/cm³", k: 1, digits: 2 },
  "aerosol.mean_per_cm3": { label: "flare particles, particle-weighted mean", unit: "/cm³", k: 1, digits: 2 },
  "ccn.frac_entered_cloud": FRACTION("flare particles entering cloud base in the updraft"),
  "ccn.at_entry_p50_per_cm3": { label: "flare particles at cloud-base entry, median", unit: "/cm³", k: 1, digits: 2 },
  "ccn.at_entry_p90_per_cm3": { label: "flare particles at cloud-base entry, p90", unit: "/cm³", k: 1, digits: 2 },
  "lifecycle.frac_ingested_first_half_life": FRACTION("ingested in the cloud's first half-life (of emitted)"),
  "lifecycle.share_of_ingested_in_first_half_life": FRACTION("share of ingested taken in the first half-life"),
  "sinks.anvil": FRACTION("sink at end: anvil (detrained above half the updraft depth)"),
  "sinks.flank": FRACTION("sink at end: flank (above cloud base, outside the updraft)"),
  "sinks.downdraft": FRACTION("sink at end: in the downdraft"),
  "sinks.outflow": FRACTION("sink at end: outflow (was in the downdraft, now below base)"),
  "sinks.ever_in_downdraft": FRACTION("passed through the downdraft"),
  "agi.ice_nuclei.per_gram_emitted": { label: "ice nuclei per gram emitted (ICE yield)", unit: "/g", k: 1, digits: 2, sci: true },
  "fate.in_updraft": FRACTION("fate at end: in updraft"),
  "fate.detrained_aloft": FRACTION("fate at end: detrained aloft"),
  "fate.detrained_below_base": FRACTION("fate at end: detrained below base"),
  "fate.missed_below_base": FRACTION("fate at end: below base, outside the updraft"),
  "fate.missed_aloft": FRACTION("fate at end: aloft, outside the updraft"),
};

export const info = (name: string): MetricInfo =>
  METRIC_INFO[name] ?? { label: name, unit: "", k: 1, digits: 3 };

/** A number in a metric's display units, without the unit. */
export function num(m: MetricInfo, x: number): string {
  return m.sci ? x.toExponential(m.digits) : x.toFixed(m.digits);
}

export function fmt(name: string, v: number | null): string {
  if (v === null) return "—";
  const m = info(name);
  return `${num(m, v * m.k)}${m.unit ? " " + m.unit : ""}`;
}

/** Display range of a metric over the whole map (all heights), in display units. */
export function rangeOf(map: ResponseMap, name: string): [number, number] {
  const m = info(name);
  if (m.range) return m.range;
  let hi = 0;
  for (const v of map.metrics[name].mean) if (v !== null) hi = Math.max(hi, v * m.k);
  return [0, hi > 0 ? hi : 1];
}

export const pointIndex = (map: ResponseMap, ix: number, iy: number, iz: number, ia = 0) =>
  ((ia * map.z.length + iz) * map.y.length + iy) * map.x.length + ix;

/** Grid indices of point `i`: [ix, iy, iz, ia]. */
export function pointAxes(map: ResponseMap, i: number): [number, number, number, number] {
  const [nx, ny, nz] = [map.x.length, map.y.length, map.z.length];
  return [i % nx, Math.floor(i / nx) % ny, Math.floor(i / (nx * ny)) % nz, Math.floor(i / (nx * ny * nz))];
}

/** Label for a cloud age, with its share of the lifetime when the map has a life cycle. */
export function ageLabel(map: ResponseMap, ia: number): string {
  const a = map.cloud_age_s?.[ia];
  if (a === undefined) return "";
  const life = map.spec?.base?.storm?.lifecycle?.lifetime_s;
  return `${(a / 60).toFixed(1)} min${life ? ` (${Math.round((100 * a) / life)} % of the cloud's life)` : ""}`;
}

export function severeExceeded(map: ResponseMap): boolean {
  return map.environment.severe_screen.startsWith("exceeded");
}

function rampColour(t: number): string {
  const ramp = palette().ramp;
  const u = Math.min(1, Math.max(0, t)) * (ramp.length - 1);
  const i = Math.min(ramp.length - 2, Math.floor(u));
  const f = u - i;
  const c = ramp[i].map((a, k) => Math.round(255 * (a + f * (ramp[i + 1][k] - a))));
  return `rgb(${c[0]},${c[1]},${c[2]})`;
}

export interface PanelSpec {
  map: ResponseMap;
  metric: string;
  range: [number, number];
  /** Plan view at height index `iz`, or vertical slice at northing index `iy`. */
  kind: "plan" | "slice";
  index: number;
  /** Cloud-age index (0 for a map without an age axis). */
  age: number;
  title: string;
  /** Draw the fields; false when the severe screen withholds them. */
  showValues: boolean;
  stamp?: string;
}

export interface Hit {
  map: ResponseMap;
  i: number;
}

interface PanelBox {
  x: number;
  y: number;
  w: number;
  h: number;
  spec: PanelSpec;
  nCols: number;
  nRows: number;
  /** Room for the title before the next panel or the canvas edge, px. */
  titleW: number;
}

/** Draws a grid of panels on a 2D canvas and maps the pointer back to a release point. */
export class MapView {
  private ctx: CanvasRenderingContext2D;
  private boxes: PanelBox[] = [];
  hover: Hit | null = null;
  selected: Hit | null = null;

  constructor(private canvas: HTMLCanvasElement) {
    this.ctx = canvas.getContext("2d")!;
  }

  private resize() {
    const dpr = window.devicePixelRatio || 1;
    const { clientWidth: w, clientHeight: h } = this.canvas;
    if (this.canvas.width !== Math.round(w * dpr) || this.canvas.height !== Math.round(h * dpr)) {
      this.canvas.width = Math.round(w * dpr);
      this.canvas.height = Math.round(h * dpr);
    }
    this.ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    return [w, h];
  }

  /** `rows` of panels; each row's panels share its height. */
  draw(rows: PanelSpec[][]) {
    const [W, H] = this.resize();
    const ctx = this.ctx;
    const t = palette();
    ctx.fillStyle = rgb(t.ground);
    ctx.fillRect(0, 0, W, H);
    this.boxes = [];
    const top = 8; // the badge is a bar above the canvas
    const pad = { l: 56, r: 16, t: 26, b: 40 };
    // Plan rows get most of the height; slice rows are flatter.
    const weights = rows.map((r) => (r[0]?.kind === "plan" ? 3 : 1.4));
    const total = weights.reduce((a, b) => a + b, 0);
    let y0 = top;
    rows.forEach((row, ri) => {
      const rowH = ((H - top - 8) * weights[ri]) / total;
      const colW = W / row.length;
      row.forEach((spec, ci) => {
        const nCols = spec.map.x.length;
        const nRows = spec.kind === "plan" ? spec.map.y.length : spec.map.z.length;
        let w = colW - pad.l - pad.r;
        let h = rowH - pad.t - pad.b;
        if (spec.kind === "plan") {
          // Square cells in the plan view: x and y share a scale.
          const cell = Math.min(w / nCols, h / nRows);
          w = cell * nCols;
          h = cell * nRows;
        }
        const titleW = colW - pad.l - 8;
        const box = { x: ci * colW + pad.l, y: y0 + pad.t, w, h, spec, nCols, nRows, titleW };
        this.boxes.push(box);
        this.drawPanel(box);
      });
      y0 += rowH;
    });
  }

  private cellRect(b: PanelBox, col: number, row: number) {
    const cw = b.w / b.nCols;
    const ch = b.h / b.nRows;
    // Row 0 is the lowest y (plan) or lowest z (slice): drawn at the bottom.
    return { x: b.x + col * cw, y: b.y + (b.nRows - 1 - row) * ch, w: cw, h: ch };
  }

  private indexOf(b: PanelBox, col: number, row: number): number {
    const { map, kind, index, age } = b.spec;
    return kind === "plan" ? pointIndex(map, col, row, index, age) : pointIndex(map, col, index, row, age);
  }

  private drawPanel(b: PanelBox) {
    const ctx = this.ctx;
    const t = palette();
    const { map, metric, range, title } = b.spec;
    const field = map.metrics[metric];
    const m = info(metric);
    const span = range[1] - range[0] || 1;
    ctx.font = "12px system-ui, sans-serif";
    ctx.fillStyle = rgb(t.ink);
    ctx.textAlign = "left";
    ctx.fillText(fitText(ctx, title, b.titleW), b.x, b.y - 8);

    for (let row = 0; row < b.nRows; row++) {
      for (let col = 0; col < b.nCols; col++) {
        const i = this.indexOf(b, col, row);
        const r = this.cellRect(b, col, row);
        const mean = field?.mean[i] ?? null;
        if (!b.spec.showValues) {
          ctx.fillStyle = rgb(t.surface);
          ctx.fillRect(r.x, r.y, r.w - 1, r.h - 1);
          continue;
        }
        if (mean === null) {
          // Undefined for every member (for example, nothing reached the window): hatched.
          ctx.fillStyle = rgb(t.surface);
          ctx.fillRect(r.x, r.y, r.w - 1, r.h - 1);
          ctx.strokeStyle = rgb(t.border);
          ctx.beginPath();
          ctx.moveTo(r.x + 2, r.y + r.h - 3);
          ctx.lineTo(r.x + r.w - 3, r.y + 2);
          ctx.stroke();
          continue;
        }
        const u = (mean * m.k - range[0]) / span;
        ctx.fillStyle = rampColour(u);
        ctx.fillRect(r.x, r.y, r.w - 1, r.h - 1);
        // Spread layer: a dot whose diameter is the ensemble sd as a share of the colour
        // range (full cell width = sd equal to half the range).
        const sd = field.sd[i] ?? 0;
        const d = Math.min(1, (2 * sd * m.k) / span) * Math.min(r.w, r.h) * 0.9;
        if (d > 0.5) {
          ctx.beginPath();
          ctx.arc(r.x + r.w / 2, r.y + r.h / 2, d / 2, 0, 2 * Math.PI);
          const mark = markOn(u);
          ctx.fillStyle = rgb(mark.fill, 0.9);
          ctx.fill();
          ctx.strokeStyle = rgb(mark.stroke, 0.6);
          ctx.stroke();
        }
        // Members for which the metric was undefined: a small notch in the corner.
        if (field.n[i] < map.spec.members) {
          ctx.fillStyle = rgb(t.ground);
          ctx.beginPath();
          ctx.moveTo(r.x + r.w - 1, r.y);
          ctx.lineTo(r.x + r.w - 1 - Math.min(10, r.w / 4), r.y);
          ctx.lineTo(r.x + r.w - 1, r.y + Math.min(10, r.h / 4));
          ctx.fill();
        }
        if (map.below_uav_ignition_limit[i]) {
          ctx.strokeStyle = rgb(t.secondary);
          ctx.strokeRect(r.x + 1.5, r.y + 1.5, r.w - 4, r.h - 4);
        }
      }
    }
    this.drawAxes(b);
    this.drawOverlays(b);
    for (const [hit, colour, width] of [
      [this.hover, rgb(t.ink), 1.5],
      [this.selected, rgb(t.accent), 2.5],
    ] as [Hit | null, string, number][]) {
      if (!hit || hit.map !== map) continue;
      const cr = this.locate(b, hit.i);
      if (!cr) continue;
      // Dark outer and coloured inner outline, visible on any ramp colour.
      ctx.strokeStyle = rgb(t.ground);
      ctx.lineWidth = width + 2;
      ctx.strokeRect(cr.x + 1, cr.y + 1, cr.w - 3, cr.h - 3);
      ctx.strokeStyle = colour;
      ctx.lineWidth = width;
      ctx.strokeRect(cr.x + 1, cr.y + 1, cr.w - 3, cr.h - 3);
      ctx.lineWidth = 1;
    }
    if (b.spec.stamp) {
      ctx.save();
      ctx.font = "bold 13px system-ui, sans-serif";
      ctx.textAlign = "center";
      ctx.lineWidth = 4;
      ctx.strokeStyle = rgb(t.ground, 0.9);
      ctx.strokeText(b.spec.stamp, b.x + b.w / 2, b.y + b.h / 2);
      ctx.fillStyle = rgb(t.secondary);
      ctx.fillText(b.spec.stamp, b.x + b.w / 2, b.y + b.h / 2);
      ctx.restore();
    }
  }

  private locate(b: PanelBox, i: number) {
    const { map, kind, index, age } = b.spec;
    const [ix, iy, iz, ia] = pointAxes(map, i);
    if (ia !== age) return null;
    if (kind === "plan" && iz === index) return this.cellRect(b, ix, iy);
    if (kind === "slice" && iy === index) return this.cellRect(b, ix, iz);
    return null;
  }

  private drawAxes(b: PanelBox) {
    const ctx = this.ctx;
    const t = palette();
    const { map, kind } = b.spec;
    ctx.fillStyle = rgb(t["ink-muted"]);
    ctx.font = "11px system-ui, sans-serif";
    ctx.textAlign = "center";
    const xs = map.x;
    const every = Math.ceil(xs.length / 9);
    xs.forEach((x, k) => {
      if (k % every) return;
      const r = this.cellRect(b, k, 0);
      ctx.fillText(`${(x / 1000).toFixed(xs.length > 1 && Math.abs(xs[1] - xs[0]) < 1000 ? 1 : 0)}`, r.x + r.w / 2, b.y + b.h + 14);
    });
    ctx.fillText("km east of the storm centre at release start", b.x + b.w / 2, b.y + b.h + 30);
    ctx.textAlign = "right";
    const yDigits = map.y.length > 1 && Math.abs(map.y[1] - map.y[0]) < 1000 ? 1 : 0;
    const rows = kind === "plan" ? map.y.map((v) => `${(v / 1000).toFixed(yDigits)}`) : map.z.map((v) => `${v.toFixed(0)}`);
    rows.forEach((t, k) => {
      const r = this.cellRect(b, 0, k);
      ctx.fillText(t, b.x - 6, r.y + r.h / 2 + 4);
    });
    ctx.save();
    ctx.translate(b.x - 40, b.y + b.h / 2);
    ctx.rotate(-Math.PI / 2);
    ctx.textAlign = "center";
    ctx.fillText(kind === "plan" ? "km north" : "release height, m", 0, 0);
    ctx.restore();
  }

  /** Map a storm-relative coordinate to the panel, interpolating between cell centres. */
  private toPanel(b: PanelBox, x: number, v: number): [number, number] {
    const { map, kind } = b.spec;
    const lin = (vals: number[], q: number, n: number, px0: number, len: number, flip: boolean) => {
      const step = vals.length > 1 ? vals[1] - vals[0] : 1;
      const f = (q - vals[0]) / step + 0.5;
      return flip ? px0 + len - (f / n) * len : px0 + (f / n) * len;
    };
    const px = lin(map.x, x, b.nCols, b.x, b.w, false);
    const py = lin(kind === "plan" ? map.y : map.z, v, b.nRows, b.y, b.h, true);
    return [px, py];
  }

  private drawOverlays(b: PanelBox) {
    const ctx = this.ctx;
    const t = palette();
    const { map, kind } = b.spec;
    const storm = map.spec.base.storm;
    ctx.save();
    ctx.beginPath();
    ctx.rect(b.x, b.y, b.w, b.h);
    ctx.clip();
    ctx.shadowColor = rgb(t.ground, 0.9);
    ctx.shadowBlur = 3;
    if (kind === "plan") {
      // Updraft radius at t = 0 (prescribed), and the storm motion.
      const [cx, cy] = this.toPanel(b, 0, 0);
      const [ex] = this.toPanel(b, storm.updraft_radius, 0);
      ctx.strokeStyle = rgb(t.primary);
      ctx.setLineDash([5, 4]);
      ctx.beginPath();
      ctx.arc(cx, cy, Math.abs(ex - cx), 0, 2 * Math.PI);
      ctx.stroke();
      ctx.setLineDash([]);
      if (storm.downdraft) {
        // Prescribed downdraft radius at t = 0, in secondary.
        const d = storm.downdraft;
        const [dx, dy] = this.toPanel(b, d.offset[0], d.offset[1]);
        const [dex] = this.toPanel(b, d.offset[0] + d.radius, d.offset[1]);
        ctx.strokeStyle = rgb(t.secondary);
        ctx.setLineDash([5, 4]);
        ctx.beginPath();
        ctx.arc(dx, dy, Math.abs(dex - dx), 0, 2 * Math.PI);
        ctx.stroke();
        ctx.setLineDash([]);
      }
      const [mx, my] = storm.motion;
      const sp = Math.hypot(mx, my) || 1;
      const len = Math.min(b.w, b.h) * 0.18;
      const tx = cx + (mx / sp) * len;
      const ty = cy - (my / sp) * len;
      ctx.beginPath();
      ctx.moveTo(cx, cy);
      ctx.lineTo(tx, ty);
      const a = Math.atan2(ty - cy, tx - cx);
      ctx.lineTo(tx - 8 * Math.cos(a - 0.4), ty - 8 * Math.sin(a - 0.4));
      ctx.moveTo(tx, ty);
      ctx.lineTo(tx - 8 * Math.cos(a + 0.4), ty - 8 * Math.sin(a + 0.4));
      ctx.stroke();
      label(ctx, `storm motion ${sp.toFixed(1)} m/s`, tx + 4, ty - 4);
    } else if (map.environment.lcl_m !== null) {
      // Cloud base (the sounding's LCL), where it falls inside the release heights.
      const [, py] = this.toPanel(b, 0, map.environment.lcl_m);
      ctx.strokeStyle = rgb(t.ink);
      ctx.setLineDash([6, 4]);
      ctx.beginPath();
      ctx.moveTo(b.x, py);
      ctx.lineTo(b.x + b.w, py);
      ctx.stroke();
      ctx.setLineDash([]);
      label(ctx, `cloud base ${map.environment.lcl_m.toFixed(0)} m`, b.x + 4, py - 4);
    }
    ctx.restore();
  }

  /** The release point under a canvas position, if any. */
  pick(clientX: number, clientY: number): Hit | null {
    const rect = this.canvas.getBoundingClientRect();
    const px = clientX - rect.left;
    const py = clientY - rect.top;
    for (const b of this.boxes) {
      if (px < b.x || px >= b.x + b.w || py < b.y || py >= b.y + b.h) continue;
      const col = Math.floor(((px - b.x) / b.w) * b.nCols);
      const row = b.nRows - 1 - Math.floor(((py - b.y) / b.h) * b.nRows);
      return { map: b.spec.map, i: this.indexOf(b, col, row) };
    }
    return null;
  }
}

/** Ink text with a ground halo, readable over any ramp colour. */
function label(ctx: CanvasRenderingContext2D, text: string, x: number, y: number) {
  const t = palette();
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "left";
  ctx.lineWidth = 3;
  ctx.strokeStyle = rgb(t.ground, 0.85);
  ctx.strokeText(text, x, y);
  ctx.fillStyle = rgb(t.ink);
  ctx.fillText(text, x, y);
  ctx.lineWidth = 1;
}

/** Ramp and spread legend as HTML: colour stops plus reference dot sizes. */

/** Where a configuration's sounding came from, by its provenance note (`thermo.source`). */
export function soundingKind(source: string | undefined): string | null {
  if (!source) return null;
  if (source.startsWith("observed:")) return "observed";
  if (source.startsWith("model: HRRR")) return "HRRR model";
  return "external";
}

/** `text`, cut with an ellipsis to fit `maxW` px in the current font. */
function fitText(ctx: CanvasRenderingContext2D, text: string, maxW: number): string {
  if (ctx.measureText(text).width <= maxW) return text;
  let n = text.length;
  while (n > 1 && ctx.measureText(text.slice(0, n) + "…").width > maxW) n--;
  return text.slice(0, n) + "…";
}
