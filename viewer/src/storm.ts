// A storm from radar, for the operator page: the frames of one storm (as weatherman's
// replay returns them), its motion and growth fitted over the last scans, and a radar
// picture with the release plan on it. Prototype: one hard-coded storm.

import type { Case } from "./rectypes";
import { palette, rgb } from "./palette";

export interface Frame {
  time: string;
  /** Strongest pixel, [lat, lon]. Taken as the updraft. */
  core: [number, number];
  /** Centre of the echo area, [lat, lon]. */
  centroid: [number, number];
  area_km2: number;
  max_dbz: number;
  /** weatherman's motion from one scan to the next. */
  weatherman_motion: { toward_deg: number; kmh: number } | null;
  /** Echo outline, [lon, lat] (GeoJSON order). */
  outline: [number, number][];
}

export interface StormReplay {
  format: "tempestates-storm-replay";
  version: 1;
  name: string;
  radar: string;
  frames: Frame[];
  /** HRRR cases by hour, "YYYY-MM-DDTHH". */
  soundings: Record<string, Case>;
}

export interface Track {
  /** Motion, m/s east and north. */
  u: number;
  v: number;
  towardDeg: number;
  speedKt: number;
  /** Scans in the fit and the minutes they span. */
  scans: number;
  minutes: number;
  /** Area change, km² per minute, and peak reflectivity change, dBZ per minute. */
  areaRate: number;
  dbzRate: number;
}

const KM_PER_DEG = (Math.PI * 6371.0088) / 180;
const KT = 1852 / 3600;
export const FIT_MINUTES = 20;

const t = (f: Frame) => Date.parse(f.time) / 1000;

/** Least-squares fit of the echo centre's position, area and peak over the scans in the
 * `FIT_MINUTES` up to frame `i`. */
export function fitTrack(frames: Frame[], i: number): Track | null {
  const end = t(frames[i]);
  const pts = frames.slice(0, i + 1).filter((f) => end - t(f) <= FIT_MINUTES * 60);
  if (pts.length < 3) return null;
  const n = pts.length;
  const ts = pts.map(t);
  const tm = ts.reduce((a, b) => a + b, 0) / n;
  const sxx = ts.reduce((a, x) => a + (x - tm) ** 2, 0);
  const slope = (ys: number[]) => {
    const ym = ys.reduce((a, b) => a + b, 0) / n;
    return ys.reduce((a, y, k) => a + (ts[k] - tm) * (y - ym), 0) / sxx;
  };
  const lat0 = pts[n - 1].centroid[0];
  const v = slope(pts.map((f) => f.centroid[0])) * KM_PER_DEG * 1000;
  const u = slope(pts.map((f) => f.centroid[1])) * KM_PER_DEG * Math.cos((lat0 * Math.PI) / 180) * 1000;
  return {
    u,
    v,
    towardDeg: ((Math.atan2(u, v) * 180) / Math.PI + 360) % 360,
    speedKt: Math.hypot(u, v) / KT,
    scans: n,
    minutes: (ts[n - 1] - ts[0]) / 60,
    areaRate: slope(pts.map((f) => f.area_km2)) * 60,
    dbzRate: slope(pts.map((f) => f.max_dbz)) * 60,
  };
}

/** Growing while the echo area grows; decaying while it shrinks. Prototype rule. */
export function stageOf(tr: Track): Case["cell"]["stage"] {
  return tr.areaRate >= 0 ? "growing" : "decaying";
}

/** The HRRR case for the hour nearest the scan. */
export function soundingFor(s: StormReplay, f: Frame): { hour: string; c: Case } | null {
  const ms = Date.parse(f.time);
  let best: { hour: string; c: Case; d: number } | null = null;
  for (const [hour, c] of Object.entries(s.soundings)) {
    const d = Math.abs(Date.parse(`${hour}:00:00Z`) - ms);
    if (!best || d < best.d) best = { hour, c, d };
  }
  return best && best.d <= 45 * 60 * 1000 ? { hour: best.hour, c: best.c } : null;
}

const COMPASS = ["N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW", "NW", "NNW"];
export const compass = (deg: number) => COMPASS[Math.round(deg / 22.5) % 16];

/** Radar picture: outlines over the fit window (older fainter), the echo-centre track,
 * the fitted motion from the core, the core with the position error, and the release. */
export function drawRadar(
  canvas: HTMLCanvasElement,
  frames: Frame[],
  i: number,
  tr: Track | null,
  errorM: number,
  release?: { east_m: number; north_m: number } | null,
): void {
  const dpr = window.devicePixelRatio || 1;
  const w = canvas.clientWidth, h = canvas.clientHeight;
  if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
  }
  const ctx = canvas.getContext("2d")!;
  const p = palette();
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.fillStyle = rgb(p.ground);
  ctx.fillRect(0, 0, w, h);
  ctx.font = `10px ${getComputedStyle(document.documentElement).getPropertyValue("--font-mono").trim() || "monospace"}`;

  const f = frames[i];
  const [lat0, lon0] = f.core;
  const kx = KM_PER_DEG * Math.cos((lat0 * Math.PI) / 180);
  const xy = (lat: number, lon: number): [number, number] => [(lon - lon0) * kx, (lat - lat0) * KM_PER_DEG];
  const recent = frames.slice(0, i + 1).filter((g) => t(f) - t(g) <= FIT_MINUTES * 60);
  // Fit the current outline and the track, with room around them.
  const pts: [number, number][] = [[0, 0]];
  for (const [lon, lat] of f.outline) pts.push(xy(lat, lon));
  for (const g of recent) pts.push(xy(g.centroid[0], g.centroid[1]));
  const half = Math.max(8, ...pts.map(([x, y]) => Math.max(Math.abs(x), Math.abs(y)) + 3));
  const s = Math.min(w, h) / (2 * half);
  const px = (x: number) => w / 2 + x * s, py = (y: number) => h / 2 - y * s;

  // 5 km grid.
  ctx.strokeStyle = rgb(p.hairline);
  ctx.lineWidth = 1;
  for (let k = -Math.ceil(half / 5) * 5; k <= half; k += 5) {
    ctx.beginPath();
    ctx.moveTo(px(k), 0);
    ctx.lineTo(px(k), h);
    ctx.moveTo(0, py(k));
    ctx.lineTo(w, py(k));
    ctx.stroke();
  }
  // Outlines, oldest faintest.
  recent.forEach((g, k) => {
    const last = k === recent.length - 1;
    ctx.strokeStyle = rgb(p.primary, last ? 1 : 0.12 + (0.4 * k) / recent.length);
    ctx.fillStyle = rgb(p.primary, 0.1);
    ctx.lineWidth = last ? 1.5 : 1;
    ctx.beginPath();
    g.outline.forEach(([lon, lat], j) => {
      const [x, y] = xy(lat, lon);
      if (j === 0) ctx.moveTo(px(x), py(y));
      else ctx.lineTo(px(x), py(y));
    });
    ctx.closePath();
    if (last) ctx.fill();
    ctx.stroke();
  });
  // Echo-centre track.
  ctx.fillStyle = rgb(p["ink-muted"]);
  for (const g of recent) {
    const [x, y] = xy(g.centroid[0], g.centroid[1]);
    ctx.fillRect(px(x) - 1.5, py(y) - 1.5, 3, 3);
  }
  // Core (taken as the updraft) and the position error.
  ctx.strokeStyle = rgb(p.ink, 0.6);
  ctx.setLineDash([3, 3]);
  ctx.beginPath();
  ctx.arc(px(0), py(0), (errorM / 1000) * s, 0, 2 * Math.PI);
  ctx.stroke();
  ctx.setLineDash([]);
  ctx.fillStyle = rgb(p.ink);
  ctx.beginPath();
  ctx.arc(px(0), py(0), 3, 0, 2 * Math.PI);
  ctx.fill();
  ctx.fillText("updraft", px(0) + 6, py(0) - 6);
  // Motion: where the core will be in 10 min.
  if (tr) {
    const L = (Math.hypot(tr.u, tr.v) * 600) / 1000;
    const ux = tr.u / Math.hypot(tr.u, tr.v), uy = tr.v / Math.hypot(tr.u, tr.v);
    const ax = px(ux * L), ay = py(uy * L);
    ctx.strokeStyle = rgb(p.accent);
    ctx.fillStyle = rgb(p.accent);
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(px(0), py(0));
    ctx.lineTo(ax, ay);
    ctx.stroke();
    const ang = Math.atan2(-uy, ux);
    ctx.beginPath();
    ctx.moveTo(ax, ay);
    ctx.lineTo(ax - 8 * Math.cos(ang - 0.4), ay - 8 * Math.sin(ang - 0.4));
    ctx.lineTo(ax - 8 * Math.cos(ang + 0.4), ay - 8 * Math.sin(ang + 0.4));
    ctx.closePath();
    ctx.fill();
    ctx.fillText("in 10 min", ax + 6, ay + 4);
  }
  // Release.
  if (release) {
    const rx = px(release.east_m / 1000), ry = py(release.north_m / 1000);
    ctx.strokeStyle = rgb(p.ground);
    ctx.fillStyle = rgb(p.secondary);
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(rx, ry - 8);
    ctx.lineTo(rx + 7, ry + 6);
    ctx.lineTo(rx - 7, ry + 6);
    ctx.closePath();
    ctx.stroke();
    ctx.fill();
    ctx.fillText("light here", rx + 9, ry + 4);
  }
  ctx.fillStyle = rgb(p["ink-faint"]);
  ctx.fillText(`grid 5 km · N ↑ · outlines: last ${FIT_MINUTES} min`, 6, h - 6);
}
