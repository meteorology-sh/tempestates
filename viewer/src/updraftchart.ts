// Two charts of the updraft speed on the axis, for A (and B). Over the run: the speed at the
// height where the updraft first has its full peak (w_max, times the life-cycle factor, the
// same trapezoid as sim_core::config::Lifecycle::strength, times the pulse passing there),
// with its value at the time on the clock. By height, at the time on the clock: the measured
// profile of sim_core::flow::UpdraftProfile with the pulses running up it, over a thin line
// for the most that a pulse brings, and its value at that same height and at cloud base,
// where the flare is lit. In both, a dot moves with the clock and leaves a trace: the updraft
// over the run, and the plume through the updraft.
// Each axis carries its own title; side by side, the storms are named over their top views,
// in the colours of the lines.

import { palette, rgb } from "./palette";

/** Life-cycle factor in [0, 1] at cloud age `age` s (sim_core::config::Lifecycle::strength). */
function strength(l: { lifetime_s: number; growth_end: number; decay_start: number }, age: number): number {
  const a = age / l.lifetime_s;
  if (!(a >= 0 && a < 1)) return 0;
  if (a < l.growth_end) return a / l.growth_end;
  if (a <= l.decay_start) return 1;
  return (1 - a) / (1 - l.decay_start);
}

/** Peak updraft speed at model time `t` s, m/s: that of a pulse at its strongest. */
export function wPeak(cfg: any, t: number): number {
  const s = cfg.storm;
  return s.lifecycle ? s.w_max * strength(s.lifecycle, s.lifecycle.age_at_start_s + t) : s.w_max;
}

/** Updraft speed by height on the axis, as a share of its peak: sim_core::flow::UpdraftProfile
 * (its constants and its rules, in the same order). Null when the cloud base is not known or
 * there is no updraft. `half` is the height with half the peak, where pulses set out; `lo` and
 * `hi` bound the heights that have the full peak. */
export function updraftProfile(cfg: any, cloudBaseM?: number): { at: (z: number) => number; half: number; lo: number; hi: number } | null {
  const s = cfg.storm, base: number = s.base ?? 0, top: number = s.top;
  if (!(s.w_max > 0) || cloudBaseM == null) return null;
  const half = Math.min(Math.max(cloudBaseM, Math.min(base + 500, 0.5 * (base + top))), top);
  const scale = Math.min((top - half) / 6000, 1);
  const lo = half + scale * 4000, hi = top - scale * 2000;
  const smooth = (x: number) => x * x * (3 - 2 * x);
  const at = (z: number) => {
    if (z < base || z >= top) return 0;
    const x = (z - base) / (half - base);
    if (x < 1) return 0.5 * x * (1.5 - 0.5 * x);
    if (z < lo) return 0.5 + 0.5 * smooth((z - half) / (lo - half));
    if (z < hi) return 1;
    return smooth((top - z) / (top - hi));
  };
  return { at, half, lo, hi };
}

/** Strength of the updraft's pulses, `lull` to 1, by height and model time, for an updraft with
 * peak speed `wMax`: sim_core::flow::PulseTrain (its constants and its rules). 1 for an even
 * updraft. */
export function pulseTrain(cfg: any, cloudBaseM?: number): (z: number, t: number, wMax: number) => number {
  const p = cfg.storm.pulses, shape = updraftProfile(cfg, cloudBaseM);
  if (!p || !shape) return () => 1;
  const STEP = 50, RISE_SHARE = 0.5;
  // How long a pulse takes from cloud base, times the peak speed, m.
  const delay = [0];
  for (let z = shape.half + STEP / 2; z < cfg.storm.top + STEP; z += STEP)
    delay.push(delay.at(-1)! + STEP / (RISE_SHARE * Math.max(shape.at(z), 0.5)));
  return (z, t, wMax) => {
    const x = Math.max((z - shape.half) / STEP, 0), i = Math.min(Math.floor(x), delay.length - 2);
    const d = delay[i] + (x - i) * (delay[i + 1] - delay[i]);
    return p.lull + (1 - p.lull) * Math.sin(Math.PI * (p.phase + (t - d / wMax) / p.period_s)) ** 2;
  };
}

/** The share of the peak speed that the updraft has at cloud base, or null when the cloud
 * base is not known or there is no updraft there. */
export function cloudBaseShare(cfg: any, cloudBaseM?: number): number | null {
  return (cloudBaseM != null && updraftProfile(cfg, cloudBaseM)?.at(cloudBaseM)) || null;
}

/** Peak updraft speed of the new cell at model time `t` s, m/s (sim_core::KinematicStorm::w_peak_new_cell). */
export function wPeakNewCell(cfg: any, t: number): number {
  const c = cfg.storm.new_cell;
  return c ? c.w_max * strength(c.lifecycle, c.lifecycle.age_at_start_s + t) : 0;
}

/** `windowM`: the seeding band in the updraft, m (warm and cold edge), for an ice flare. */
export type ChartRun = {
  cfg: any;
  cloudBaseM?: number;
  windowM?: [number | null, number | null];
  /** The middle of the plume so far: model time, s; updraft speed there, m/s; height, m. */
  plume?: [number, number, number][];
};

/** Opacity of the trace a dot leaves behind it. */
const TRACE = 0.5;

const ms = (v: number) => v.toFixed(1);
const NAMES = ["A", "B"];

/** Sizes and clears the canvas; null while it is hidden. */
function begin(canvas: HTMLCanvasElement) {
  const dpr = window.devicePixelRatio || 1;
  const w = canvas.clientWidth, h = canvas.clientHeight;
  if (!w || !h) return null;
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
  }
  const ctx = canvas.getContext("2d")!;
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, w, h);
  ctx.font = `10px ${getComputedStyle(document.documentElement).getPropertyValue("--font-mono").trim() || "monospace"}`;
  return { ctx, w, h, p: palette() };
}

/** Axis titles: `x` centred under the tick labels, `y` turned along the left edge. The plot is
 * the box from (L, T) to (w - R, h - B). */
function axisTitles(c: { ctx: CanvasRenderingContext2D; w: number; h: number; p: ReturnType<typeof palette> }, box: { L: number; R: number; T: number; B: number }, x: string, y: string) {
  const { ctx, w, h, p } = c;
  ctx.save();
  ctx.fillStyle = rgb(p["ink-muted"]);
  ctx.font = `11px ${getComputedStyle(document.documentElement).getPropertyValue("--font-sans").trim() || "sans-serif"}`;
  ctx.textAlign = "center";
  ctx.fillText(x, (box.L + w - box.R) / 2, h - 4);
  ctx.translate(10, (box.T + h - box.B) / 2);
  ctx.rotate(-Math.PI / 2);
  ctx.fillText(y, 0, 0);
  ctx.restore();
}

/** Tick labels: right-aligned against the y axis, centred under the x axis. */
function tickY(ctx: CanvasRenderingContext2D, text: string, L: number, y: number) {
  ctx.fillText(text, L - 6 - ctx.measureText(text).width, y + 3);
}
function tickX(ctx: CanvasRenderingContext2D, text: string, x: number, h: number, B: number) {
  ctx.fillText(text, x - ctx.measureText(text).width / 2, h - B + 13);
}

/** The dot that moves with the clock: the run's colour, ringed so that it stands on its trace. */
function dot(ctx: CanvasRenderingContext2D, x: number, y: number, fill: string, ring: string) {
  ctx.fillStyle = fill;
  ctx.strokeStyle = ring;
  ctx.lineWidth = 1.5;
  ctx.beginPath();
  ctx.arc(x, y, 4.5, 0, 2 * Math.PI);
  ctx.fill();
  ctx.stroke();
}

/** Speed over the run at the height where the updraft first has its full peak, one line per
 * run, with the value at the time on the clock. */
export function drawUpdraftChart(canvas: HTMLCanvasElement, runs: ChartRun[], tNow: number): void {
  const c = begin(canvas);
  if (!c) return;
  const { ctx, w, h, p } = c;
  const live = runs.filter((r) => r.cfg);
  if (!live.length) return;
  const tMax = Math.max(...live.map((r) => r.cfg.duration));
  const wTop = Math.max(5, ...live.map((r) => Math.max(r.cfg.storm.w_max, r.cfg.storm.new_cell?.w_max ?? 0))) * 1.2; // room for the value over the line
  const L = 40, R = 12, T = 6, B = 34;
  const px = (t: number) => L + (t / tMax) * (w - L - R);
  const py = (v: number) => h - B - (v / wTop) * (h - T - B);

  // Axes: m/s on the left, minutes along the bottom.
  ctx.strokeStyle = rgb(p.hairline);
  ctx.fillStyle = rgb(p["ink-faint"]);
  ctx.lineWidth = 1;
  const vStep = wTop > 30 ? 10 : 5;
  for (let v = 0; v <= wTop; v += vStep) {
    ctx.beginPath();
    ctx.moveTo(L, py(v));
    ctx.lineTo(w - R, py(v));
    ctx.stroke();
    tickY(ctx, `${v}`, L, py(v));
  }
  // Every 5 min, or 10 min where there is no room.
  const mStep = px(300) - px(0) < 22 ? 10 : 5;
  for (let m = 0; m * 60 <= tMax; m += mStep) tickX(ctx, `${m}`, px(m * 60), h, B);
  const height = updraftProfile(live[0].cfg, live[0].cloudBaseM)?.lo;
  axisTitles(c, { L, R, T, B }, "Time (min)", height == null ? "Updraft (m/s)" : `Updraft ${Math.round(height / 1000)} km up (m/s)`);

  // One line per run: A solid, B dashed; a new cell as a thinner line in the run's colour,
  // labelled part-way along.
  const curve = (cfg: any, f: (cfg: any, t: number) => number, until = cfg.duration) => {
    ctx.beginPath();
    const n = 200;
    for (let i = 0; i <= n; i++) {
      const t = (i / n) * until;
      if (i === 0) ctx.moveTo(px(t), py(f(cfg, t)));
      else ctx.lineTo(px(t), py(f(cfg, t)));
    }
    ctx.stroke();
  };
  /** The part of a line up to the time on the clock, as the dot's trace. */
  const trace = (cfg: any, f: (cfg: any, t: number) => number) => {
    ctx.save();
    ctx.setLineDash([]);
    ctx.lineWidth = 6;
    ctx.lineCap = "round";
    ctx.strokeStyle = rgb(p.ink, TRACE);
    curve(cfg, f, Math.min(tNow, cfg.duration));
    ctx.restore();
  };
  /** The updraft of a run, and of its new cell, by time. */
  const speeds = live.map((r) => {
    const pulse = pulseTrain(r.cfg, r.cloudBaseM), z = updraftProfile(r.cfg, r.cloudBaseM)?.lo ?? 0;
    const s = r.cfg.storm;
    return {
      main: (cfg: any, t: number) => wPeak(cfg, t) * pulse(z, t, s.w_max),
      fresh: (cfg: any, t: number) => wPeakNewCell(cfg, t) * pulse(z, t, s.new_cell?.w_max),
    };
  });
  live.forEach((r, k) => {
    const colour = rgb(k === 0 ? p.accent : p.secondary);
    const { main, fresh } = speeds[k];
    ctx.strokeStyle = colour;
    ctx.setLineDash(k === 0 ? [] : [5, 4]);
    ctx.lineWidth = 2;
    curve(r.cfg, main);
    if (tNow > 0) trace(r.cfg, main);
    if (r.cfg.storm.new_cell) {
      ctx.lineWidth = 1;
      curve(r.cfg, fresh);
      if (tNow > 0) trace(r.cfg, fresh);
      dot(ctx, px(tNow), py(fresh(r.cfg, tNow)), colour, rgb(p.ink));
      ctx.fillStyle = colour;
      // Labelled on its way up, under the line.
      const tl = 0.2 * r.cfg.duration;
      ctx.fillText("new cell", px(tl) + 8, py(fresh(r.cfg, tl)) + 10);
    }
    ctx.setLineDash([]);
  });

  // The time on the clock, and each run's speed then.
  ctx.strokeStyle = rgb(p.ink, 0.25);
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(px(tNow), T);
  ctx.lineTo(px(tNow), h - B);
  ctx.stroke();
  let last = Infinity;
  live
    .map((r, k) => ({ k, v: speeds[k].main(r.cfg, tNow) }))
    .sort((a, b) => a.v - b.v)
    .forEach(({ k, v }) => {
      dot(ctx, px(tNow), py(v), rgb(k === 0 ? p.accent : p.secondary), rgb(p.ink));
      const text = `${live.length > 1 ? `${NAMES[k]} ` : ""}${ms(v)}`;
      const tw = ctx.measureText(text).width;
      // Above the line, and above the other run's value when they are close.
      const y = Math.min(py(v) - 7, last - 12);
      last = y;
      const x = px(tNow) + 6 + tw > w - R ? px(tNow) - 6 - tw : px(tNow) + 6;
      ctx.fillStyle = rgb(p.surface, 0.85);
      ctx.fillRect(x - 2, y - 9, tw + 4, 12);
      ctx.fillStyle = rgb(p.ink);
      ctx.fillText(text, x, y);
    });
}

/** Speed by height on the axis at the time on the clock, one curve per run (a new cell, which
 * has the same base and top, as a thinner one). The speed axis
 * is fixed over the run, so a growing or dying cell's curve swells or shrinks. Pulses run up
 * the curve, inside a thin line for the most that a pulse brings. */
export function drawUpdraftProfile(canvas: HTMLCanvasElement, runs: ChartRun[], tNow: number): void {
  const c = begin(canvas);
  if (!c) return;
  const { ctx, w, h, p } = c;
  const live = runs.filter((r) => r.cfg);
  if (!live.length) return;
  const zTop = Math.max(...live.map((r) => r.cfg.storm.top));
  const wTop = Math.max(5, ...live.map((r) => Math.max(r.cfg.storm.w_max, r.cfg.storm.new_cell?.w_max ?? 0))) * 1.3; // room for the value by the curve
  const L = 40, R = 52, T = 6, B = 34;
  const px = (v: number) => L + (v / wTop) * (w - L - R);
  const py = (z: number) => h - B - (z / zTop) * (h - T - B);
  /** A height named in two words on the right, off the plot. */
  const side = (over: string, under: string, y: number) => {
    ctx.fillStyle = rgb(p["ink-muted"]);
    ctx.fillText(over, w - R + 6, y - 3);
    ctx.fillText(under, w - R + 6, y + 9);
  };

  // The seeding band (A's), behind everything.
  const band = live[0].windowM;
  if (band && band[0] != null && band[1] != null) {
    const [z0, z1] = [Math.min(band[0], band[1]), Math.max(band[0], band[1])];
    ctx.fillStyle = rgb(p.primary, 0.3);
    ctx.fillRect(L, py(z1), w - L - R, py(z0) - py(z1));
    side("seeding", "band", (py(z0) + py(z1)) / 2);
  }

  // Axes: km up the side, m/s along the bottom.
  ctx.strokeStyle = rgb(p.hairline);
  ctx.fillStyle = rgb(p["ink-faint"]);
  ctx.lineWidth = 1;
  for (let z = 0; z <= zTop; z += 3000) {
    ctx.beginPath();
    ctx.moveTo(L, py(z));
    ctx.lineTo(w - R, py(z));
    ctx.stroke();
    tickY(ctx, `${z / 1000}`, L, py(z));
  }
  const vStep = wTop > 30 ? 10 : 5;
  for (let v = 0; v <= wTop; v += vStep) tickX(ctx, `${v}`, px(v), h, B);
  axisTitles(c, { L, R, T, B }, "Updraft now (m/s)", "Height (km)");

  // Cloud base, one line for each height.
  const bases = [...new Set(live.filter((r) => r.cloudBaseM != null).map((r) => Math.round(r.cloudBaseM! / 100) * 100))];
  for (const z of bases) {
    ctx.strokeStyle = rgb(p["ink-muted"], 0.6);
    ctx.setLineDash([2, 3]);
    ctx.beginPath();
    ctx.moveTo(L, py(z));
    ctx.lineTo(w - R, py(z));
    ctx.stroke();
    ctx.setLineDash([]);
  }
  if (bases.length) side("cloud", "base", py(Math.max(...bases)));

  const mark = (x: number, y: number, colour: string) => {
    ctx.fillStyle = colour;
    ctx.beginPath();
    ctx.arc(x, y, 3, 0, 2 * Math.PI);
    ctx.fill();
  };
  /** Text right of (x, y), else left of it, else against the right edge; on a dark ground,
   * so that a curve behind it does not cross the figures. */
  const label = (text: string, x: number, y: number) => {
    const tw = ctx.measureText(text).width;
    let at = x + 7;
    if (at + tw > w - R) at = x - 7 - tw >= L ? x - 7 - tw : Math.max(L + 2, w - R - tw);
    ctx.fillStyle = rgb(p.surface, 0.85);
    ctx.fillRect(at - 2, y - 9, tw + 4, 12);
    ctx.fillStyle = rgb(p.ink);
    ctx.fillText(text, at, y);
  };
  const two = live.length > 1;
  const atBase: { x: number; y: number; text: string }[] = [];
  live.forEach((r, k) => {
    const s = r.cfg.storm, base = s.base ?? 0, peak = wPeak(r.cfg, tNow);
    const shape = updraftProfile(r.cfg, r.cloudBaseM);
    if (!shape) return;
    const colour = rgb(k === 0 ? p.accent : p.secondary);
    ctx.strokeStyle = colour;
    ctx.lineWidth = 2;
    ctx.setLineDash(k === 0 ? [] : [5, 4]);
    const zPeak = shape.lo, pulse = pulseTrain(r.cfg, r.cloudBaseM);
    const curve = (speed: (z: number) => number) => {
      ctx.beginPath();
      for (let i = 0; i <= 200; i++) {
        const z = base + ((s.top - base) * i) / 200;
        ctx.lineTo(px(speed(z)), py(z));
      }
      ctx.stroke();
    };
    if (s.pulses && peak > 0) {
      ctx.save();
      ctx.lineWidth = 1;
      ctx.setLineDash([]);
      ctx.globalAlpha = 0.45;
      curve((z) => peak * shape.at(z));
      ctx.restore();
    }
    curve((z) => peak * shape.at(z) * pulse(z, tNow, s.w_max));
    if (s.new_cell) {
      const freshPeak = wPeakNewCell(r.cfg, tNow), fresh = freshPeak * pulse(zPeak, tNow, s.new_cell.w_max);
      ctx.lineWidth = 1;
      curve((z) => freshPeak * shape.at(z) * pulse(z, tNow, s.new_cell.w_max));
      ctx.setLineDash([]);
      mark(px(fresh), py(zPeak), colour);
      label(`new cell ${ms(fresh)}`, px(fresh), py(zPeak) + 22);
    }
    ctx.setLineDash([]);
    const name = two ? `${NAMES[k]} ` : "";
    const now = peak * pulse(zPeak, tNow, s.w_max);
    mark(px(now), py(zPeak), colour);
    // A above its mark, B below: they can be close.
    label(`${name}${ms(now)}`, px(now), py(zPeak) + (k === 0 ? -8 : 14));
    const share = cloudBaseShare(r.cfg, r.cloudBaseM);
    if (share != null) {
      const v = share * peak * pulse(r.cloudBaseM!, tNow, s.w_max);
      mark(px(v), py(r.cloudBaseM!), colour);
      atBase.push({ x: px(v), y: py(r.cloudBaseM!), text: `${name}${ms(v)}` });
    }
  });
  // One label for both when they share a cloud base.
  if (atBase.length === 2 && Math.abs(atBase[0].y - atBase[1].y) < 12)
    label(`${atBase[0].text}, ${atBase[1].text}`, Math.max(atBase[0].x, atBase[1].x), atBase[0].y - 5);
  else for (const b of atBase) label(b.text, b.x, b.y - 5);

  // The plume: a dot at its middle height and the updraft speed there, which is below the
  // curve's when the plume is off the axis, and its trace since the flare was lit.
  live.forEach((r, k) => {
    const path = r.plume ?? [];
    if (!path.length) return;
    ctx.strokeStyle = rgb(p.ink, TRACE);
    ctx.lineWidth = 3;
    ctx.lineJoin = "round";
    ctx.beginPath();
    for (const [, v, z] of path) ctx.lineTo(px(Math.min(v, wTop)), py(Math.min(z, zTop)));
    ctx.stroke();
    const [, v, z] = path[path.length - 1];
    const x = px(Math.min(v, wTop)), y = py(Math.min(z, zTop));
    dot(ctx, x, y, rgb(k === 0 ? p.accent : p.secondary), rgb(p.ink));
    // Left of the dot, away from the curve, or above it where there is no room.
    const text = two ? `plume ${NAMES[k]}` : "plume";
    const tw = ctx.measureText(text).width;
    const room = x - 9 - tw >= L;
    const [lx, ly] = room ? [x - 9 - tw, y + 3] : [Math.max(L, x - tw / 2), y - 9];
    ctx.fillStyle = rgb(p.surface, 0.7);
    ctx.fillRect(lx - 2, ly - 9, tw + 4, 12);
    ctx.fillStyle = rgb(p.ink);
    ctx.fillText(text, lx, ly);
  });
}
