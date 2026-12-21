// The operator's "if you're off" map: the share of the flare that reaches the seeding level
// for a release at each point around the cell, at the aim's height, in the frame of the
// updraft centre at the moment of lighting. The cell's motion points up: ahead is up, left
// is left. Drawn on it: the aim, the position-error circle, the line where the share falls
// to half the aim's, the updraft, and the best point ahead of the cell. In Advanced mode the
// independent rules and each storm variation's best point are added, and the shading can
// show the expected share with the position error instead.

import { palette, rampAt, rampCss, rgb } from "./palette";
import type { Rec } from "./rectypes";

const KT = 1852 / 3600;

export interface MapExtras {
  advanced: boolean;
  /** Shade the expected share with the position error instead of the exact share. */
  withError: boolean;
  /** Launch point, east and north of the updraft centre, m. */
  launch?: [number, number];
}

export interface LegendItem {
  /** CSS custom properties for the swatch. */
  style: string;
  text: string;
}

export function drawAnswerMap(canvas: HTMLCanvasElement, rec: Rec, extras: MapExtras): LegendItem[] {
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
  const { along, across } = grid;
  const na = along.length, nc = across.length;
  const da = na > 1 ? along[1] - along[0] : 1000;
  const dc = nc > 1 ? across[1] - across[0] : 1000;
  const heading = (grid.heading_deg * Math.PI) / 180;
  const ux = Math.sin(heading), uy = Math.cos(heading);
  const toAC = (e: number, n: number): [number, number] => [e * ux + n * uy, -e * uy + n * ux];

  const reach = Math.max(along[na - 1] + da / 2, -along[0] + da / 2, across[nc - 1] + dc / 2, -across[0] + dc / 2);
  const pad = 26;
  const scale = (css / 2 - pad) / reach;
  // Screen: ahead up, left left.
  const X = (c: number) => css / 2 - c * scale;
  const Y = (a: number) => css / 2 - a * scale;
  const legend: LegendItem[] = [];

  // Shading: one pixel per grid point, smoothed between them.
  const level = grid.level;
  const field = extras.withError ? grid.expected : grid.share;
  const at = (ia: number, ic: number) => field[ia + na * (ic + nc * level)];
  const img = document.createElement("canvas");
  img.width = nc;
  img.height = na;
  const ig = img.getContext("2d")!;
  const data = ig.createImageData(nc, na);
  for (let ia = 0; ia < na; ia++) {
    for (let ic = 0; ic < nc; ic++) {
      const v = at(ia, ic);
      const c = rampAt(v);
      const o = 4 * ((na - 1 - ia) * nc + (nc - 1 - ic));
      data.data[o] = Math.round(c[0] * 255);
      data.data[o + 1] = Math.round(c[1] * 255);
      data.data[o + 2] = Math.round(c[2] * 255);
      data.data[o + 3] = Math.round(255 * Math.min(1, 0.15 + 1.2 * v));
    }
  }
  ig.putImageData(data, 0, 0);
  g.imageSmoothingEnabled = true;
  g.drawImage(img, X(across[nc - 1] + dc / 2), Y(along[na - 1] + da / 2), nc * dc * scale, na * da * scale);
  legend.push({
    style: `--swatch:${rampCss()};--wide:24px`,
    text: extras.withError ? "Expected share with your position error, 0 to 100 %" : "Share reaching the seeding level, 0 to 100 %",
  });

  // Where the share falls to half the aim's (on the exact field), by marching squares.
  const r = rec.release;
  if (r) {
    const ia0 = along.indexOf(r.ahead_m), ic0 = across.indexOf(r.left_m);
    const share = (ia: number, ic: number) => grid.share[ia + na * (ic + nc * level)];
    if (ia0 >= 0 && ic0 >= 0) {
      const floor = 0.5 * share(ia0, ic0);
      g.strokeStyle = rgb(p.ink);
      g.lineWidth = 1.5;
      g.beginPath();
      for (let ia = 0; ia + 1 < na; ia++) {
        for (let ic = 0; ic + 1 < nc; ic++) {
          contourCell(g, floor, along[ia], along[ia + 1], across[ic], across[ic + 1], share(ia, ic), share(ia + 1, ic), share(ia + 1, ic + 1), share(ia, ic + 1), X, Y);
        }
      }
      g.stroke();
      g.lineWidth = 1;
      legend.push({ style: `--swatch:${rgb(p.ink)};--tall:2px`, text: "Half the plan's share" });
    }
  }

  // Updraft at lighting.
  const R = rec.case.base.storm.updraft_radius;
  g.setLineDash([4, 4]);
  g.strokeStyle = rgb(p["ink-muted"]);
  g.beginPath();
  g.arc(X(0), Y(0), R * scale, 0, 2 * Math.PI);
  g.stroke();
  g.setLineDash([]);
  g.fillStyle = rgb(p["ink-muted"]);
  g.beginPath();
  g.arc(X(0), Y(0), 3, 0, 2 * Math.PI);
  g.fill();
  label(g, "Updraft", X(0) + 6, Y(0) + 14, rgb(p["ink-muted"]));

  // Best point ahead of the cell, when it is not the plan.
  const ahead = rec.choices.find((c) => c.id === "ahead");
  const aim = rec.choices[0];
  if (ahead?.position && (!r || !aim.position || ahead.position.join() !== aim.position.join())) {
    const [a, c] = toAC(ahead.position[0], ahead.position[1]);
    const x = X(c), y = Y(a);
    g.strokeStyle = rgb(p.secondary);
    g.lineWidth = 2;
    g.beginPath();
    g.moveTo(x, y - 7);
    g.lineTo(x + 6, y + 5);
    g.lineTo(x - 6, y + 5);
    g.closePath();
    g.stroke();
    g.lineWidth = 1;
    label(g, "Get ahead", x + 9, y + 4, rgb(p.secondary));
  }

  if (extras.advanced) {
    g.fillStyle = rgb(p.ink, 0.75);
    for (const b of rec.member_best) {
      if (!b) continue;
      const [a, c] = toAC(b[0], b[1]);
      g.beginPath();
      g.arc(X(c) + 3, Y(a) + 3, 2.2, 0, 2 * Math.PI);
      g.fill();
    }
    legend.push({ style: `--swatch:${rgb(p.ink, 0.75)};--shape:50%`, text: "Best point per storm variation" });
    for (const ch of rec.choices) {
      if (!ch.id.endsWith("_rule") || !ch.position) continue;
      const [a, c] = toAC(ch.position[0], ch.position[1]);
      const x = X(c), y = Y(a);
      g.strokeStyle = rgb(p.secondary);
      g.lineWidth = 2;
      g.strokeRect(x - 5, y - 5, 10, 10);
      g.lineWidth = 1;
      label(g, ch.label, x + 9, y + 4, rgb(p.secondary));
    }
  }

  // Launch point.
  if (extras.launch) {
    const [a, c] = toAC(extras.launch[0], extras.launch[1]);
    if (Math.abs(a) <= reach && Math.abs(c) <= reach) {
      g.strokeStyle = rgb(p.ink);
      g.beginPath();
      g.arc(X(c), Y(a), 5, 0, 2 * Math.PI);
      g.stroke();
      label(g, "Launch", X(c) + 8, Y(a) + 4, rgb(p.ink));
    }
  }

  // The plan and the position-error circle.
  if (r) {
    const x = X(r.left_m), y = Y(r.ahead_m);
    const err = rec.case.cell.position_error_m ?? 1000;
    if (err > 0) {
      g.setLineDash([2, 3]);
      g.strokeStyle = rgb(p.ink);
      g.beginPath();
      g.arc(x, y, err * scale, 0, 2 * Math.PI);
      g.stroke();
      g.setLineDash([]);
      legend.push({ style: `--swatch:transparent;--ring:${rgb(p.ink)};--shape:50%`, text: `Your position error, ${err >= 1000 ? `${(err / 1000).toFixed(1)} km` : `${Math.round(err)} m`}` });
    }
    g.strokeStyle = rgb(p.ground);
    g.lineWidth = 4;
    cross(g, x, y, 8);
    g.strokeStyle = rgb(p.ink);
    g.lineWidth = 2;
    cross(g, x, y, 8);
    g.lineWidth = 1;
    label(g, "Plan", x + 10, y - 8, rgb(p.ink), true);
  }

  // Frame labels, the cell's motion, north, and a 1 km bar.
  const faint = rgb(p["ink-faint"]);
  const [mu, mv] = rec.case.cell.motion_m_s;
  const speed = Math.hypot(mu, mv);
  if (speed > 0) {
    centred(g, `AHEAD · cell moving toward ${Math.round(grid.heading_deg)}° at ${(speed / KT).toFixed(0)} kt`, css / 2, 16, rgb(p.secondary));
    centred(g, "BEHIND", css / 2, css - 8, faint);
    for (const [text, x, turn] of [["LEFT", 12, -1], ["RIGHT", css - 12, 1]] as const) {
      g.save();
      g.translate(x, css / 2);
      g.rotate((turn * Math.PI) / 2);
      centred(g, text, 0, 4, faint);
      g.restore();
    }
  }
  // North: east/north (0, 1) in the screen frame.
  const [nAlong, nAcross] = toAC(0, 1);
  const nx = -nAcross, ny = -nAlong;
  const ax = css - 40, ay = 50;
  arrow(g, ax - 14 * nx, ay - 14 * ny, ax + 14 * nx, ay + 14 * ny, faint);
  label(g, "N", ax + 22 * nx - 4, ay + 22 * ny + 4, faint);
  const km = 1000 * scale;
  g.strokeStyle = faint;
  g.beginPath();
  g.moveTo(28, css - 24);
  g.lineTo(28 + km, css - 24);
  g.moveTo(28, css - 28);
  g.lineTo(28, css - 20);
  g.moveTo(28 + km, css - 28);
  g.lineTo(28 + km, css - 20);
  g.stroke();
  label(g, "1 km", 28 + km + 6, css - 20, faint);
  return legend;
}

/** One marching-squares cell: corners (a0,c0) (a1,c0) (a1,c1) (a0,c1). */
function contourCell(
  g: CanvasRenderingContext2D,
  t: number,
  a0: number,
  a1: number,
  c0: number,
  c1: number,
  v00: number,
  v10: number,
  v11: number,
  v01: number,
  X: (c: number) => number,
  Y: (a: number) => number,
): void {
  const pts: [number, number][] = [];
  const edge = (va: number, vb: number, pa: [number, number], pb: [number, number]) => {
    if (va < t !== vb < t) {
      const f = (t - va) / (vb - va);
      pts.push([pa[0] + f * (pb[0] - pa[0]), pa[1] + f * (pb[1] - pa[1])]);
    }
  };
  edge(v00, v10, [a0, c0], [a1, c0]);
  edge(v10, v11, [a1, c0], [a1, c1]);
  edge(v11, v01, [a1, c1], [a0, c1]);
  edge(v01, v00, [a0, c1], [a0, c0]);
  for (let k = 0; k + 1 < pts.length; k += 2) {
    g.moveTo(X(pts[k][1]), Y(pts[k][0]));
    g.lineTo(X(pts[k + 1][1]), Y(pts[k + 1][0]));
  }
}

function font(bold: boolean, size = 12): string {
  return `${bold ? "600 " : ""}${size}px ${getComputedStyle(document.body).fontFamily}`;
}

function label(g: CanvasRenderingContext2D, text: string, x: number, y: number, color: string, bold = false): void {
  g.font = font(bold);
  g.lineWidth = 3;
  g.strokeStyle = "rgba(0,0,0,0.85)";
  g.strokeText(text, x, y);
  g.fillStyle = color;
  g.fillText(text, x, y);
  g.lineWidth = 1;
}

function centred(g: CanvasRenderingContext2D, text: string, x: number, y: number, color: string): void {
  g.font = font(true, 11);
  label(g, text, x - g.measureText(text).width / 2, y, color, true);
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
  g.lineTo(x1 - 8 * Math.cos(a - 0.4), y1 - 8 * Math.sin(a - 0.4));
  g.lineTo(x1 - 8 * Math.cos(a + 0.4), y1 - 8 * Math.sin(a + 0.4));
  g.closePath();
  g.fill();
  g.lineWidth = 1;
}
