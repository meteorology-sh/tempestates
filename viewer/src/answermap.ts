// Plan view of the operator's answer: the cell's updraft and motion, the release point and
// its zone, and, in Advanced mode, the other sources' points, each storm variation's
// fastest point, and the median time at every searched point. East is right, north is up,
// the origin is the updraft centre now.

import { palette, rampAt, rgb } from "./palette";
import type { Rec } from "./rectypes";

const KT = 1852 / 3600;

export interface MapExtras {
  advanced: boolean;
  /** Updraft e-folding radius, m. */
  updraftRadius: number;
  /** Launch point, east and north of the updraft centre, m. */
  launch?: [number, number];
}

export function drawAnswerMap(canvas: HTMLCanvasElement, rec: Rec, extras: MapExtras): string[] {
  const p = palette();
  const dpr = window.devicePixelRatio || 1;
  const css = canvas.clientWidth || 480;
  canvas.width = Math.round(css * dpr);
  canvas.height = Math.round(css * dpr);
  const g = canvas.getContext("2d")!;
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.fillStyle = rgb(p.surface);
  g.fillRect(0, 0, css, css);

  const grid = rec.grid;
  const half = Math.max(...grid.x.map(Math.abs)) + rec.zone_cell_m;
  let reach = half;
  for (const gd of rec.guidance) if (gd.position) reach = Math.max(reach, Math.abs(gd.position[0]) + 500, Math.abs(gd.position[1]) + 500);
  if (extras.launch && Math.hypot(...extras.launch) < 3 * half) reach = Math.max(reach, Math.abs(extras.launch[0]) + 500, Math.abs(extras.launch[1]) + 500);
  const pad = 18;
  const scale = (css / 2 - pad) / reach;
  const X = (e: number) => css / 2 + e * scale;
  const Y = (n: number) => css / 2 - n * scale;
  const cell = rec.zone_cell_m * scale;
  const legend: string[] = [];
  const nx = grid.x.length;

  // Median time at each searched point (Advanced): brighter is faster.
  if (extras.advanced) {
    const times = grid.median_time_s.filter((t): t is number => t != null);
    if (times.length) {
      const lo = Math.min(...times), hi = Math.max(...times);
      grid.median_time_s.forEach((t, i) => {
        if (t == null) return;
        const f = hi > lo ? 1 - (t - lo) / (hi - lo) : 1;
        g.fillStyle = rgb(rampAt(0.15 + 0.6 * f), 0.55);
        const e = grid.x[i % nx], n = grid.y[Math.floor(i / nx)];
        g.fillRect(X(e) - cell / 2, Y(n) - cell / 2, cell, cell);
      });
      legend.push(`--swatch:${rgb(rampAt(0.75))}|Searched points (brighter: faster)`);
    }
  }

  // Zone.
  g.fillStyle = rgb(p.accent, extras.advanced ? 0.28 : 0.35);
  g.strokeStyle = rgb(p.accent, 0.9);
  g.lineWidth = 1;
  for (const [e, n] of rec.zone) {
    g.fillRect(X(e) - cell / 2, Y(n) - cell / 2, cell, cell);
    g.strokeRect(X(e) - cell / 2 + 0.5, Y(n) - cell / 2 + 0.5, cell - 1, cell - 1);
  }
  if (rec.zone.length) legend.push(`--swatch:${rgb(p.accent, 0.6)}|Zone`);

  // Updraft: the e-folding radius.
  g.setLineDash([4, 4]);
  g.strokeStyle = rgb(p["ink-muted"]);
  g.beginPath();
  g.arc(X(0), Y(0), extras.updraftRadius * scale, 0, 2 * Math.PI);
  g.stroke();
  g.setLineDash([]);
  g.fillStyle = rgb(p["ink-muted"]);
  g.beginPath();
  g.arc(X(0), Y(0), 3, 0, 2 * Math.PI);
  g.fill();
  label(g, "Updraft", X(0) + 6, Y(0) - 6, rgb(p["ink-muted"]));

  // Cell motion: 10 minutes of travel.
  const [mu, mv] = rec.case.cell.motion_m_s;
  const speed = Math.hypot(mu, mv);
  if (speed > 0) {
    const L = Math.min(600 * speed, reach * 0.8);
    const ex = X((mu / speed) * L), ey = Y((mv / speed) * L);
    arrow(g, X(0), Y(0), ex, ey, rgb(p.secondary));
    label(g, `Cell motion ${(speed / KT).toFixed(0)} kt`, ex + 6, ey + 4, rgb(p.secondary));
  }

  if (extras.advanced) {
    // Each storm variation's fastest point.
    g.fillStyle = rgb(p.ink, 0.7);
    for (const b of rec.member_best) {
      if (!b) continue;
      g.beginPath();
      g.arc(X(b[0]) + 3, Y(b[1]) + 3, 2.2, 0, 2 * Math.PI);
      g.fill();
    }
    legend.push(`--swatch:${rgb(p.ink, 0.7)};--shape:50%|Fastest point per storm variation`);
    // The independent rules.
    for (const gd of rec.guidance.slice(1)) {
      if (!gd.position) continue;
      const x = X(gd.position[0]), y = Y(gd.position[1]);
      g.strokeStyle = rgb(p.secondary);
      g.lineWidth = 2;
      g.beginPath();
      if (gd.id === "leading_edge_rule") {
        g.moveTo(x, y - 7);
        g.lineTo(x + 6, y + 5);
        g.lineTo(x - 6, y + 5);
        g.closePath();
      } else g.rect(x - 5, y - 5, 10, 10);
      g.stroke();
      label(g, gd.label, x + 9, y + 4, rgb(p.secondary));
    }
    g.lineWidth = 1;
  }

  // Launch point.
  if (extras.launch) {
    const [le, ln] = extras.launch;
    if (Math.abs(le) <= reach && Math.abs(ln) <= reach) {
      g.strokeStyle = rgb(p.ink);
      g.beginPath();
      g.arc(X(le), Y(ln), 5, 0, 2 * Math.PI);
      g.stroke();
      label(g, "Launch", X(le) + 8, Y(ln) + 4, rgb(p.ink));
    }
  }

  // Release point.
  if (rec.release) {
    const x = X(rec.release.east_m), y = Y(rec.release.north_m);
    g.strokeStyle = rgb(p.ground);
    g.lineWidth = 4;
    cross(g, x, y, 8);
    g.strokeStyle = rgb(p.ink);
    g.lineWidth = 2;
    cross(g, x, y, 8);
    g.lineWidth = 1;
    label(g, "Release", x + 10, y - 8, rgb(p.ink), true);
  }

  // North arrow and 1 km scale bar.
  arrow(g, css - 20, 46, css - 20, 18, rgb(p["ink-faint"]));
  label(g, "N", css - 24, 60, rgb(p["ink-faint"]));
  const km = 1000 * scale;
  g.strokeStyle = rgb(p["ink-faint"]);
  g.beginPath();
  g.moveTo(14, css - 14);
  g.lineTo(14 + km, css - 14);
  g.moveTo(14, css - 18);
  g.lineTo(14, css - 10);
  g.moveTo(14 + km, css - 18);
  g.lineTo(14 + km, css - 10);
  g.stroke();
  label(g, "1 km", 14 + km + 6, css - 10, rgb(p["ink-faint"]));
  return legend;
}

function label(g: CanvasRenderingContext2D, text: string, x: number, y: number, color: string, bold = false): void {
  g.font = `${bold ? "600 " : ""}12px ${getComputedStyle(document.body).fontFamily}`;
  g.lineWidth = 3;
  g.strokeStyle = "rgba(0,0,0,0.85)";
  g.strokeText(text, x, y);
  g.fillStyle = color;
  g.fillText(text, x, y);
  g.lineWidth = 1;
}

function cross(g: CanvasRenderingContext2D, x: number, y: number, r: number): void {
  g.beginPath();
  g.moveTo(x - r, y);
  g.lineTo(x + r, y);
  g.moveTo(x, y - r);
  g.lineTo(x, y + r);
  g.stroke();
}

function arrow(g: CanvasRenderingContext2D, x0: number, y0: number, x1: number, y1: number, color: string): void {
  const a = Math.atan2(y1 - y0, x1 - x0);
  g.strokeStyle = color;
  g.fillStyle = color;
  g.lineWidth = 1.5;
  g.beginPath();
  g.moveTo(x0, y0);
  g.lineTo(x1, y1);
  g.stroke();
  g.beginPath();
  g.moveTo(x1, y1);
  g.lineTo(x1 - 9 * Math.cos(a - 0.4), y1 - 9 * Math.sin(a - 0.4));
  g.lineTo(x1 - 9 * Math.cos(a + 0.4), y1 - 9 * Math.sin(a + 0.4));
  g.closePath();
  g.fill();
  g.lineWidth = 1;
}
