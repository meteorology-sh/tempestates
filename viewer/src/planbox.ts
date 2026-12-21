// The plan view: a 2D box over fixed ground, labelled in latitude and longitude, in which
// the flare's release point is dragged (or placed with a click). The storm moves across
// it at its motion; the particles are drawn at their ground positions in the colour of the
// 3D view. Positions are converted with a local equirectangular projection about the
// updraft centre at t = 0 (the anchor), accurate to well under 0.1 % over the box.

import { palette, rampAt, rgb } from "./palette";

export type LatLon = { lat: number; lon: number };

/** Kilometres per degree of latitude (mean Earth radius 6371.0088 km). */
const KM_PER_DEG = (Math.PI * 6371.0088) / 180;
const COMPASS = ["N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW", "NW", "NNW"];

export function toLatLon(a: LatLon, xKm: number, yKm: number): LatLon {
  return { lat: a.lat + yKm / KM_PER_DEG, lon: a.lon + xKm / (KM_PER_DEG * Math.cos((a.lat * Math.PI) / 180)) };
}

export function fromLatLon(a: LatLon, p: LatLon): [number, number] {
  return [(p.lon - a.lon) * KM_PER_DEG * Math.cos((a.lat * Math.PI) / 180), (p.lat - a.lat) * KM_PER_DEG];
}

const hemi = (v: number, pos: string, neg: string, d: number) => `${Math.abs(v).toFixed(d)}° ${v < 0 ? neg : pos}`;

export function latLonText(p: LatLon, d = 4): string {
  return `${hemi(p.lat, "N", "S", d)}, ${hemi(p.lon, "E", "W", d)}`;
}

export type PlanStorm = {
  radiusKm: number;
  /** Storm motion over the ground, m/s east and north. */
  motion: [number, number];
  durationS: number;
  downdraft?: { offsetKm: [number, number]; radiusKm: number };
};

export class PlanBox {
  /** Called while dragging (`done` false) and on release (`done` true), km east and north. */
  onRelease: ((xyKm: [number, number], done: boolean) => void) | null = null;
  private anchor: LatLon | null = null;
  private storm: PlanStorm | null = null;
  private release: [number, number] = [0, 0];
  private pos: Float32Array = new Float32Array(0);
  private values: Float32Array = new Float32Array(0);
  private range: [number, number] = [0, 1];
  private timeS = 0;
  /** View: centre (km) and half-width (km). */
  private centre: [number, number] = [0, 0];
  private half = 8;
  private dragging = false;
  private dirty = true;

  constructor(private canvas: HTMLCanvasElement, private readout: HTMLElement) {
    canvas.addEventListener("pointerdown", (e) => {
      if (!this.onRelease || !this.storm) return;
      this.dragging = true;
      canvas.setPointerCapture(e.pointerId);
      this.moveTo(e, false);
    });
    canvas.addEventListener("pointermove", (e) => {
      if (this.dragging) this.moveTo(e, false);
      else canvas.style.cursor = this.onRelease ? "crosshair" : "";
    });
    const end = (e: PointerEvent) => {
      if (!this.dragging) return;
      this.dragging = false;
      this.moveTo(e, true);
    };
    canvas.addEventListener("pointerup", end);
    canvas.addEventListener("pointercancel", () => (this.dragging = false));
    canvas.addEventListener(
      "wheel",
      (e) => {
        e.preventDefault();
        this.half = Math.min(60, Math.max(2, this.half * Math.exp(e.deltaY * 0.001)));
        this.dirty = true;
      },
      { passive: false },
    );
  }

  setAnchor(a: LatLon | null) {
    this.anchor = a;
    this.dirty = true;
    this.updateReadout();
  }

  getAnchor(): LatLon | null {
    return this.anchor;
  }

  /** A new run: the box frames the release, the updraft at the start and at the end. */
  setStorm(s: PlanStorm, releaseKm: [number, number]) {
    this.storm = s;
    this.release = releaseKm;
    const end: [number, number] = [(s.motion[0] * s.durationS) / 1000, (s.motion[1] * s.durationS) / 1000];
    const xs = [0, end[0], releaseKm[0]], ys = [0, end[1], releaseKm[1]];
    const pad = s.radiusKm + 2;
    const [x0, x1] = [Math.min(...xs) - pad, Math.max(...xs) + pad];
    const [y0, y1] = [Math.min(...ys) - pad, Math.max(...ys) + pad];
    this.centre = [(x0 + x1) / 2, (y0 + y1) / 2];
    this.half = Math.max(x1 - x0, y1 - y0) / 2;
    this.pos = new Float32Array(0);
    this.timeS = 0;
    this.dirty = true;
    this.updateReadout();
  }

  setRelease(xyKm: [number, number]) {
    this.release = xyKm;
    this.dirty = true;
    this.updateReadout();
  }

  /** Storm-relative positions in metres (flat x, y, z) at model time `timeS`. */
  setParticles(posM: Float32Array, values: Float32Array, range: [number, number], timeS: number) {
    this.pos = posM;
    this.values = values;
    this.range = range;
    this.timeS = timeS;
    this.dirty = true;
  }

  private stormAt(t: number): [number, number] {
    const m = this.storm?.motion ?? [0, 0];
    return [(m[0] * t) / 1000, (m[1] * t) / 1000];
  }

  private geom() {
    const dpr = window.devicePixelRatio || 1;
    const w = this.canvas.clientWidth, h = this.canvas.clientHeight;
    const s = Math.min(w, h) / (2 * this.half);
    return {
      dpr,
      w,
      h,
      s,
      px: (x: number) => w / 2 + (x - this.centre[0]) * s,
      py: (y: number) => h / 2 - (y - this.centre[1]) * s,
      kx: (px: number) => this.centre[0] + (px - w / 2) / s,
      ky: (py: number) => this.centre[1] - (py - h / 2) / s,
    };
  }

  private moveTo(e: PointerEvent, done: boolean) {
    const r = this.canvas.getBoundingClientRect();
    const g = this.geom();
    const xy: [number, number] = [g.kx(e.clientX - r.left), g.ky(e.clientY - r.top)];
    this.setRelease(xy);
    this.onRelease?.(xy, done);
  }

  private updateReadout() {
    const [x, y] = this.release;
    const d = Math.hypot(x, y);
    const bearing = ((Math.atan2(x, y) * 180) / Math.PI + 360) % 360;
    const rel = d < 0.05 ? "at the updraft centre" : `${d.toFixed(1)} km ${COMPASS[Math.round(bearing / 22.5) % 16]} of the updraft centre`;
    const m = this.storm?.motion ?? [0, 0];
    const speed = Math.hypot(m[0], m[1]);
    let along = "";
    if (speed > 0.1 && d >= 0.05) {
      const ahead = (x * m[0] + y * m[1]) / speed;
      const left = (-x * m[1] + y * m[0]) / speed;
      const part = (v: number, pos: string, neg: string) => (Math.abs(v) < 0.05 ? "" : `${Math.abs(v).toFixed(1)} km ${v > 0 ? pos : neg}`);
      along = ` (${[part(ahead, "ahead", "behind"), part(left, "left", "right")].filter(Boolean).join(", ")})`;
    }
    const where = this.anchor ? `${latLonText(toLatLon(this.anchor, x, y))} · ` : "";
    this.readout.textContent = `Release ${where}${rel}${along}, at t = 0.`;
  }

  draw() {
    if (!this.dirty) return;
    this.dirty = false;
    const g = this.geom();
    const c = this.canvas;
    if (c.width !== Math.round(g.w * g.dpr) || c.height !== Math.round(g.h * g.dpr)) {
      c.width = Math.round(g.w * g.dpr);
      c.height = Math.round(g.h * g.dpr);
    }
    const ctx = c.getContext("2d")!;
    const p = palette();
    ctx.setTransform(g.dpr, 0, 0, g.dpr, 0, 0);
    ctx.fillStyle = rgb(p.ground);
    ctx.fillRect(0, 0, g.w, g.h);
    ctx.font = `10px ${getComputedStyle(document.documentElement).getPropertyValue("--font-mono").trim() || "monospace"}`;

    // Graticule: degrees with an anchor, km without.
    ctx.strokeStyle = rgb(p.hairline);
    ctx.fillStyle = rgb(p["ink-faint"]);
    ctx.lineWidth = 1;
    const x0 = g.kx(0), x1 = g.kx(g.w), y0 = g.ky(g.h), y1 = g.ky(0);
    if (this.anchor) {
      const a = this.anchor;
      const lo = toLatLon(a, x0, y0), hi = toLatLon(a, x1, y1);
      const span = Math.max(hi.lat - lo.lat, hi.lon - lo.lon);
      const step = [0.005, 0.01, 0.02, 0.05, 0.1, 0.2, 0.5].find((s) => span / s <= 6) ?? 1;
      const digits = step < 0.01 ? 3 : step < 0.1 ? 2 : 1;
      for (let lat = Math.ceil(lo.lat / step) * step; lat <= hi.lat; lat += step) {
        const y = g.py(fromLatLon(a, { lat, lon: a.lon })[1]);
        ctx.beginPath();
        ctx.moveTo(0, y);
        ctx.lineTo(g.w, y);
        ctx.stroke();
        ctx.fillText(hemi(lat, "N", "S", digits), 4, y - 3);
      }
      let lastLabel = -Infinity;
      for (let lon = Math.ceil(lo.lon / step) * step; lon <= hi.lon; lon += step) {
        const x = g.px(fromLatLon(a, { lat: a.lat, lon })[0]);
        ctx.beginPath();
        ctx.moveTo(x, 0);
        ctx.lineTo(x, g.h);
        ctx.stroke();
        const text = hemi(lon, "E", "W", digits);
        const w = ctx.measureText(text).width;
        if (x + 3 > lastLabel && x + 3 + w < g.w) {
          ctx.fillText(text, x + 3, g.h - 4);
          lastLabel = x + 3 + w + 6;
        }
      }
    } else {
      const step = [1, 2, 5, 10, 20].find((s) => (x1 - x0) / s <= 8) ?? 50;
      for (let x = Math.ceil(x0 / step) * step; x <= x1; x += step) {
        ctx.beginPath();
        ctx.moveTo(g.px(x), 0);
        ctx.lineTo(g.px(x), g.h);
        ctx.stroke();
        ctx.fillText(`${x} km`, g.px(x) + 3, g.h - 4);
      }
      for (let y = Math.ceil(y0 / step) * step; y <= y1; y += step) {
        ctx.beginPath();
        ctx.moveTo(0, g.py(y));
        ctx.lineTo(g.w, g.py(y));
        ctx.stroke();
        ctx.fillText(`${y} km`, 4, g.py(y) - 3);
      }
    }

    if (this.storm) {
      const s = this.storm;
      // The storm's track over the run, and where its centre is now.
      const end = this.stormAt(s.durationS);
      ctx.strokeStyle = rgb(p["ink-muted"], 0.6);
      ctx.setLineDash([4, 4]);
      ctx.beginPath();
      ctx.moveTo(g.px(0), g.py(0));
      ctx.lineTo(g.px(end[0]), g.py(end[1]));
      ctx.stroke();
      ctx.setLineDash([]);
      const now = this.stormAt(this.timeS);
      // The updraft centre at t = 0 (the anchor), and the updraft now.
      ctx.strokeStyle = rgb(p["ink-muted"]);
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(g.px(0) - 4, g.py(0) - 4);
      ctx.lineTo(g.px(0) + 4, g.py(0) + 4);
      ctx.moveTo(g.px(0) + 4, g.py(0) - 4);
      ctx.lineTo(g.px(0) - 4, g.py(0) + 4);
      ctx.stroke();
      if (s.radiusKm > 0) {
        ctx.strokeStyle = rgb(p.primary);
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.arc(g.px(now[0]), g.py(now[1]), s.radiusKm * g.s, 0, 2 * Math.PI);
        ctx.stroke();
        ctx.fillStyle = rgb(p.ink);
        ctx.fillText(`updraft, t = ${Math.round(this.timeS)} s`, g.px(now[0]) - s.radiusKm * g.s, g.py(now[1]) - s.radiusKm * g.s - 4);
      }
      if (s.downdraft) {
        const d = s.downdraft;
        ctx.strokeStyle = rgb(p.secondary);
        ctx.setLineDash([2, 3]);
        ctx.beginPath();
        ctx.arc(g.px(now[0] + d.offsetKm[0]), g.py(now[1] + d.offsetKm[1]), d.radiusKm * g.s, 0, 2 * Math.PI);
        ctx.stroke();
        ctx.setLineDash([]);
      }
      // Particles at their ground positions.
      const [lo, hi] = this.range;
      const n = Math.min(this.pos.length / 3, this.values.length);
      for (let i = 0; i < n; i++) {
        const x = this.pos[3 * i] / 1000 + now[0], y = this.pos[3 * i + 1] / 1000 + now[1];
        const v = this.values[i];
        ctx.fillStyle = Number.isFinite(v) ? rgb(rampAt((v - lo) / (hi - lo || 1)), 0.8) : rgb(p["ink-muted"], 0.8);
        ctx.fillRect(g.px(x) - 1, g.py(y) - 1, 2, 2);
      }
      // Motion arrow at the start.
      const sp = Math.hypot(s.motion[0], s.motion[1]);
      if (sp > 0.1) {
        const L = Math.min(2.5, s.radiusKm + 1);
        const ux = s.motion[0] / sp, uy = s.motion[1] / sp;
        const ax = g.px(ux * L), ay = g.py(uy * L);
        ctx.strokeStyle = rgb(p.accent);
        ctx.fillStyle = rgb(p.accent);
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.moveTo(g.px(0), g.py(0));
        ctx.lineTo(ax, ay);
        ctx.stroke();
        const ang = Math.atan2(-(uy), ux);
        ctx.beginPath();
        ctx.moveTo(ax, ay);
        ctx.lineTo(ax - 7 * Math.cos(ang - 0.4), ay - 7 * Math.sin(ang - 0.4));
        ctx.lineTo(ax - 7 * Math.cos(ang + 0.4), ay - 7 * Math.sin(ang + 0.4));
        ctx.closePath();
        ctx.fill();
      }
    }

    // The release point at t = 0.
    const rx = g.px(this.release[0]), ry = g.py(this.release[1]);
    ctx.strokeStyle = rgb(p.ground);
    ctx.fillStyle = rgb(p.ink);
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(rx, ry - 7);
    ctx.lineTo(rx + 6, ry + 5);
    ctx.lineTo(rx - 6, ry + 5);
    ctx.closePath();
    ctx.stroke();
    ctx.fill();
    ctx.fillText("flare", rx + 8, ry + 4);

    // Scale and north.
    const bar = [0.5, 1, 2, 5, 10, 20].find((k) => k * g.s >= 50) ?? 50;
    ctx.strokeStyle = rgb(p.ink);
    ctx.fillStyle = rgb(p.ink);
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(g.w - 12 - bar * g.s, 14);
    ctx.lineTo(g.w - 12, 14);
    ctx.stroke();
    ctx.fillText(`${bar} km   N ↑`, g.w - 12 - bar * g.s, 26);
  }

  /** Screen position of the release marker, for the browser check. */
  releaseScreen(): [number, number] {
    const g = this.geom();
    const r = this.canvas.getBoundingClientRect();
    return [r.left + g.px(this.release[0]), r.top + g.py(this.release[1])];
  }

  /** Mark for redraw (after a resize or a theme change). */
  invalidate() {
    this.dirty = true;
  }
}
