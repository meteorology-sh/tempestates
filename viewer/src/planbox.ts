// The top view: the storm seen from above, moving with the storm, so the updraft stays in
// the middle. Drag the flare (or click) to set where it is lit, relative to the updraft.
// Particles are drawn in the colour of the 3D view.

import { palette, rampAt, rgb } from "./palette";

export type PlanStorm = {
  radiusKm: number;
  /** Storm motion over the ground, m/s east and north. */
  motion: [number, number];
  /** Unit vector from the updraft toward the side its low-level air comes from. */
  inflow?: [number, number];
  downdraft?: { offsetKm: [number, number]; radiusKm: number };
  /** A second updraft cell, storm-relative. */
  newCell?: { offsetKm: [number, number]; radiusKm: number };
  /** The drone while the flare burns: its velocity relative to the storm, km/s east and
   * north, for `burnS` seconds. */
  drone: { velocity: [number, number]; burnS: number };
};

export class PlanBox {
  /** Called while dragging (`done` false) and on release (`done` true), km east and north of the updraft. */
  onRelease: ((xyKm: [number, number], done: boolean) => void) | null = null;
  private storm: PlanStorm | null = null;
  private release: [number, number] = [0, 0];
  /** Model time, s. */
  private t = 0;
  private pos: Float32Array = new Float32Array(0);
  private values: Float32Array = new Float32Array(0);
  private range: [number, number] = [0, 1];
  /** Half-width of the view, km. */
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
        this.half = Math.min(40, Math.max(2, this.half * Math.exp(e.deltaY * 0.001)));
        this.dirty = true;
      },
      { passive: false },
    );
  }

  /** A new run: the view fits the updraft and the release. */
  setStorm(s: PlanStorm, releaseKm: [number, number]) {
    this.storm = s;
    this.release = releaseKm;
    const reach = (f?: { offsetKm: [number, number]; radiusKm: number }, margin = 1) =>
      f ? Math.max(Math.abs(f.offsetKm[0]), Math.abs(f.offsetKm[1])) + f.radiusKm + margin : 0;
    const end = this.droneAt(s.drone.burnS);
    this.half = Math.max(s.radiusKm + 3, ...[...releaseKm, ...end].map((v) => Math.abs(v) + 2), reach(s.newCell), reach(s.downdraft, 2), 6);
    this.pos = new Float32Array(0);
    this.t = 0;
    this.dirty = true;
    this.updateReadout();
  }

  setRelease(xyKm: [number, number]) {
    this.release = xyKm;
    this.dirty = true;
    this.updateReadout();
  }

  /** Where the drone is `t` seconds into the burn, km east and north of the updraft. */
  private droneAt(t: number): [number, number] {
    const d = this.storm?.drone;
    const s = d ? Math.min(t, d.burnS) : 0;
    return [this.release[0] + (d?.velocity[0] ?? 0) * s, this.release[1] + (d?.velocity[1] ?? 0) * s];
  }

  /** The model time, s: the drone is drawn where it is then. */
  setTime(t: number) {
    this.t = t;
    this.dirty = true;
  }

  /** Storm-relative positions in metres (flat x, y, z). */
  setParticles(posM: Float32Array, values: Float32Array, range: [number, number]) {
    this.pos = posM;
    this.values = values;
    this.range = range;
    this.dirty = true;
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
      px: (x: number) => w / 2 + x * s,
      py: (y: number) => h / 2 - y * s,
      kx: (px: number) => (px - w / 2) / s,
      ky: (py: number) => -(py - h / 2) / s,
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
    const km = (v: number) => `${Math.abs(v) < 0.05 ? "" : v < 0 ? "−" : "+"}${Math.abs(v).toFixed(1)} km`;
    this.readout.textContent = `Δx ${km(this.release[0])}  Δy ${km(this.release[1])}`;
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

    // 1 km grid lines (coarser when zoomed out).
    ctx.strokeStyle = rgb(p.hairline);
    ctx.lineWidth = 1;
    const step = [1, 2, 5, 10].find((k) => (2 * this.half) / k <= 12) ?? 20;
    const lim = Math.ceil(this.half / step) * step;
    for (let k = -lim; k <= lim; k += step) {
      ctx.beginPath();
      ctx.moveTo(g.px(k), 0);
      ctx.lineTo(g.px(k), g.h);
      ctx.moveTo(0, g.py(k));
      ctx.lineTo(g.w, g.py(k));
      ctx.stroke();
    }

    if (this.storm) {
      const s = this.storm;
      if (s.downdraft) {
        const d = s.downdraft;
        ctx.strokeStyle = rgb(p.secondary);
        ctx.setLineDash([2, 3]);
        ctx.beginPath();
        ctx.arc(g.px(d.offsetKm[0]), g.py(d.offsetKm[1]), d.radiusKm * g.s, 0, 2 * Math.PI);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.fillStyle = rgb(p.secondary);
        ctx.fillText("downdraft", Math.min(g.px(d.offsetKm[0]) - d.radiusKm * g.s, g.w - ctx.measureText("downdraft").width - 4), g.py(d.offsetKm[1]) + d.radiusKm * g.s + 12);
      }
      if (s.radiusKm > 0) {
        ctx.strokeStyle = rgb(p.primary);
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.arc(g.px(0), g.py(0), s.radiusKm * g.s, 0, 2 * Math.PI);
        ctx.stroke();
        ctx.fillStyle = rgb(p.primary);
        ctx.fillText("updraft", g.px(0) - s.radiusKm * g.s, g.py(0) - s.radiusKm * g.s - 4);
      }
      if (s.newCell) {
        const n = s.newCell;
        ctx.strokeStyle = rgb(p.primary);
        ctx.lineWidth = 2;
        ctx.setLineDash([6, 4]);
        ctx.beginPath();
        ctx.arc(g.px(n.offsetKm[0]), g.py(n.offsetKm[1]), n.radiusKm * g.s, 0, 2 * Math.PI);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.fillStyle = rgb(p.primary);
        ctx.fillText("new cell", g.px(n.offsetKm[0]) - n.radiusKm * g.s, g.py(n.offsetKm[1]) - n.radiusKm * g.s - 4);
      }
      const [lo, hi] = this.range;
      const n = Math.min(this.pos.length / 3, this.values.length);
      for (let i = 0; i < n; i++) {
        const v = this.values[i];
        ctx.fillStyle = Number.isFinite(v) ? rgb(rampAt((v - lo) / (hi - lo || 1)), 0.8) : rgb(p["ink-muted"], 0.8);
        ctx.fillRect(g.px(this.pos[3 * i] / 1000) - 1, g.py(this.pos[3 * i + 1] / 1000) - 1, 2, 2);
      }
      // The side the low-level air comes from: an arrow at the edge of the view, toward the updraft.
      if (s.inflow) {
        const [ux, uy] = s.inflow;
        const R = Math.min(g.w, g.h) / 2 / Math.max(Math.abs(ux), Math.abs(uy));
        const at = (d: number): [number, number] => [g.w / 2 + ux * d, g.h / 2 - uy * d];
        const [tx, ty] = at(R - 16), [hx, hy] = at(R - 38);
        const ang = Math.atan2(hy - ty, hx - tx);
        ctx.strokeStyle = rgb(p.ink, 0.8);
        ctx.fillStyle = rgb(p.ink, 0.8);
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.moveTo(tx, ty);
        ctx.lineTo(hx, hy);
        ctx.stroke();
        ctx.beginPath();
        ctx.moveTo(hx, hy);
        ctx.lineTo(hx - 7 * Math.cos(ang - 0.4), hy - 7 * Math.sin(ang - 0.4));
        ctx.lineTo(hx - 7 * Math.cos(ang + 0.4), hy - 7 * Math.sin(ang + 0.4));
        ctx.closePath();
        ctx.fill();
        const lw = ctx.measureText("inflow").width;
        ctx.fillText("inflow", Math.min(Math.max(tx - lw / 2, 4), g.w - lw - 4), Math.min(Math.max(ty + (uy > 0 ? -5 : 13), 11), g.h - 6));
      }
      // Which way the storm moves.
      const sp = Math.hypot(s.motion[0], s.motion[1]);
      if (sp > 0.1) {
        const ux = s.motion[0] / sp, uy = s.motion[1] / sp;
        // In the bottom right corner, clear of the flare, which is often lit ahead of the updraft.
        const L = 24;
        const cx = g.w - 6 - L / 2, cy = g.h - 6 - L / 2;
        const bx = cx - (ux * L) / 2, by = cy + (uy * L) / 2;
        const ax = cx + (ux * L) / 2, ay = cy - (uy * L) / 2;
        ctx.strokeStyle = rgb(p.accent);
        ctx.fillStyle = rgb(p.accent);
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.moveTo(bx, by);
        ctx.lineTo(ax, ay);
        ctx.stroke();
        const ang = Math.atan2(-uy, ux);
        ctx.beginPath();
        ctx.moveTo(ax, ay);
        ctx.lineTo(ax - 7 * Math.cos(ang - 0.4), ay - 7 * Math.sin(ang - 0.4));
        ctx.lineTo(ax - 7 * Math.cos(ang + 0.4), ay - 7 * Math.sin(ang + 0.4));
        ctx.closePath();
        ctx.fill();
        const label = "storm";
        ctx.fillText(label, g.w - 12 - L - ctx.measureText(label).width, g.h - 6);
      }
    }

    // The flare, where it is lit. A drone that does not keep up with the storm moves relative
    // to the updraft while the flare burns: its track, and a ring where it is now.
    const rx = g.px(this.release[0]), ry = g.py(this.release[1]);
    const d = this.storm?.drone;
    if (d && Math.hypot(d.velocity[0], d.velocity[1]) * d.burnS > 0.05) {
      const [ex, ey] = this.droneAt(d.burnS);
      const [qx, qy] = [g.px(ex), g.py(ey)];
      const a = Math.atan2(qy - ry, qx - rx);
      ctx.strokeStyle = rgb(p.ink, 0.5);
      ctx.fillStyle = rgb(p.ink, 0.5);
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.moveTo(rx, ry);
      ctx.lineTo(qx, qy);
      ctx.stroke();
      ctx.beginPath();
      ctx.moveTo(qx, qy);
      ctx.lineTo(qx - 7 * Math.cos(a - 0.4), qy - 7 * Math.sin(a - 0.4));
      ctx.lineTo(qx - 7 * Math.cos(a + 0.4), qy - 7 * Math.sin(a + 0.4));
      ctx.closePath();
      ctx.fill();
      if (this.t > 0 && this.t < d.burnS) {
        const [nx, ny] = this.droneAt(this.t);
        ctx.strokeStyle = rgb(p.ink);
        ctx.beginPath();
        ctx.arc(g.px(nx), g.py(ny), 4, 0, 2 * Math.PI);
        ctx.stroke();
      }
    }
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
    // On the side away from the updraft, so it clears the labels inside it.
    const fw = ctx.measureText("flare").width;
    const left = rx < g.px(0) && rx - 8 - fw >= 2;
    ctx.fillText("flare", left ? rx - 8 - fw : rx + 8, ry + 4);

    // Scale and north.
    ctx.fillStyle = rgb(p["ink-faint"]);
    ctx.fillText(`grid ${step} km · N ↑`, 6, g.h - 6);
  }

  /** Screen position of a point km east and north of the updraft, for the browser check. */
  screenOf(xKm: number, yKm: number): [number, number] {
    const g = this.geom();
    const r = this.canvas.getBoundingClientRect();
    return [r.left + g.px(xKm), r.top + g.py(yKm)];
  }

  /** Screen position of the flare marker, for the browser check. */
  releaseScreen(): [number, number] {
    return this.screenOf(this.release[0], this.release[1]);
  }

  /** Mark for redraw (after a resize or a theme change). */
  invalidate() {
    this.dirty = true;
  }
}
