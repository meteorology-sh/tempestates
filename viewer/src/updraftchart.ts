// Updraft speed on the axis over the run, for A (and B): the peak, in the middle of the
// storm (w_max times the life-cycle factor, the same trapezoid as
// sim_core::config::Lifecycle::strength), and the speed at cloud base, where the flare is
// lit. A line at the time on the clock.

import { palette, rgb } from "./palette";

/** Life-cycle factor in [0, 1] at cloud age `age` s (sim_core::config::Lifecycle::strength). */
function strength(l: { lifetime_s: number; growth_end: number; decay_start: number }, age: number): number {
  const a = age / l.lifetime_s;
  if (!(a >= 0 && a < 1)) return 0;
  if (a < l.growth_end) return a / l.growth_end;
  if (a <= l.decay_start) return 1;
  return (1 - a) / (1 - l.decay_start);
}

/** Peak updraft speed at model time `t` s, m/s. */
export function wPeak(cfg: any, t: number): number {
  const s = cfg.storm;
  return s.lifecycle ? s.w_max * strength(s.lifecycle, s.lifecycle.age_at_start_s + t) : s.w_max;
}

/** The share of the peak speed that the updraft has at cloud base (sim_core::flow's sine
 * profile), or null when the cloud base is not known or there is no updraft there. */
export function cloudBaseShare(cfg: any, cloudBaseM?: number): number | null {
  const s = cfg.storm, base = s.base ?? 0;
  if (!(s.w_max > 0) || cloudBaseM == null || !(cloudBaseM > base && cloudBaseM < s.top)) return null;
  return Math.sin((Math.PI * (cloudBaseM - base)) / (s.top - base));
}

/** Peak updraft speed of the new cell at model time `t` s, m/s (sim_core::KinematicStorm::w_peak_new_cell). */
export function wPeakNewCell(cfg: any, t: number): number {
  const c = cfg.storm.new_cell;
  return c ? c.w_max * strength(c.lifecycle, c.lifecycle.age_at_start_s + t) : 0;
}

export type ChartRun = { cfg: any; cloudBaseM?: number; label: string };

export function drawUpdraftChart(canvas: HTMLCanvasElement, runs: ChartRun[], tNow: number): void {
  const dpr = window.devicePixelRatio || 1;
  const w = canvas.clientWidth, h = canvas.clientHeight;
  if (!w || !h) return;
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
  }
  const ctx = canvas.getContext("2d")!;
  const p = palette();
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, w, h);
  ctx.font = `10px ${getComputedStyle(document.documentElement).getPropertyValue("--font-mono").trim() || "monospace"}`;
  const live = runs.filter((r) => r.cfg);
  if (!live.length) return;
  const tMax = Math.max(...live.map((r) => r.cfg.duration));
  const wTop = Math.max(5, ...live.map((r) => Math.max(r.cfg.storm.w_max, r.cfg.storm.new_cell?.w_max ?? 0))) * 1.1;
  const L = 34, R = 10, T = 8, B = 18;
  const px = (t: number) => L + (t / tMax) * (w - L - R);
  const py = (v: number) => h - B - (v / wTop) * (h - T - B);

  // Axes: m/s on the left (the unit is in the chart's title), minutes along the bottom.
  ctx.strokeStyle = rgb(p.hairline);
  ctx.fillStyle = rgb(p["ink-faint"]);
  ctx.lineWidth = 1;
  const vStep = wTop > 30 ? 10 : 5;
  for (let v = 0; v <= wTop; v += vStep) {
    ctx.beginPath();
    ctx.moveTo(L, py(v));
    ctx.lineTo(w - R, py(v));
    ctx.stroke();
    ctx.fillText(`${v}`, 4, py(v) + 3);
  }
  for (let m = 0; m <= tMax / 60; m += 5) {
    const label = m + 5 > tMax / 60 ? `${m} min` : `${m}`;
    ctx.fillText(label, Math.min(px(m * 60) - 3, w - R - ctx.measureText(label).width), h - 5);
  }

  // One line per run: A solid, B dashed; the speed at cloud base and a new cell as thinner
  // lines in the run's colour, labelled.
  const curve = (cfg: any, f: (cfg: any, t: number) => number) => {
    ctx.beginPath();
    const n = 200;
    for (let i = 0; i <= n; i++) {
      const t = (i / n) * cfg.duration;
      if (i === 0) ctx.moveTo(px(t), py(f(cfg, t)));
      else ctx.lineTo(px(t), py(f(cfg, t)));
    }
    ctx.stroke();
  };
  live.forEach((r, k) => {
    const colour = rgb(k === 0 ? p.accent : p.secondary);
    ctx.strokeStyle = colour;
    ctx.setLineDash(k === 0 ? [] : [5, 4]);
    ctx.lineWidth = 2;
    curve(r.cfg, wPeak);
    const share = cloudBaseShare(r.cfg, r.cloudBaseM);
    if (share != null) {
      ctx.lineWidth = 1;
      curve(r.cfg, (c, t) => share * wPeak(c, t));
      if (k === 0) {
        ctx.fillStyle = colour;
        // Late in the run, where a growing or a dying cell's line is level.
        const tl = 0.7 * r.cfg.duration;
        ctx.fillText("at cloud base", px(tl), py(share * wPeak(r.cfg, tl)) - 5);
      }
    }
    if (r.cfg.storm.new_cell) {
      ctx.lineWidth = 1;
      curve(r.cfg, wPeakNewCell);
      ctx.fillStyle = colour;
      // Labelled part-way along, clear of the key in the top right.
      const tl = 0.55 * r.cfg.duration;
      ctx.fillText("new cell", px(tl), py(wPeakNewCell(r.cfg, tl)) - 5);
    }
    ctx.setLineDash([]);
  });

  // Key, top right: a line sample and the run's name for each.
  live.forEach((r, k) => {
    const base = r.cfg.storm.base;
    const text = `${r.label}${base ? ` · starts ${(base / 1000).toFixed(1)} km up` : ""}`;
    const tw = ctx.measureText(text).width;
    const y = T + 10 + k * 14;
    const x = w - R - tw;
    ctx.fillStyle = rgb(p.surface, 0.85);
    ctx.fillRect(x - 30, y - 9, tw + 32, 13);
    ctx.strokeStyle = rgb(k === 0 ? p.accent : p.secondary);
    ctx.lineWidth = 2;
    ctx.setLineDash(k === 0 ? [] : [5, 4]);
    ctx.beginPath();
    ctx.moveTo(x - 26, y - 3);
    ctx.lineTo(x - 6, y - 3);
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.fillStyle = rgb(p.ink);
    ctx.fillText(text, x, y);
  });

  // The time on the clock.
  ctx.strokeStyle = rgb(p.ink, 0.6);
  ctx.beginPath();
  ctx.moveTo(px(tNow), T);
  ctx.lineTo(px(tNow), h - B);
  ctx.stroke();
}
