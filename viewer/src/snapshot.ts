// Image export. A picture leaves the page without the panel around it, so the PNG carries
// what the panel shows next to the view: the fidelity badge, the colour scale, the spread
// (or the fact that a single run has none), and the caveats (docs/research/PLAN.md §9: every
// screenshot carries the layer badge and the ensemble spread).

import { palette, rgb } from "./palette";

export type Ramp = { title: string; lo: string; hi: string };

export type Snapshot = {
  canvas: HTMLCanvasElement;
  // Device pixels per CSS pixel of the canvas; read from the canvas when it is on the page.
  scale?: number;
  badge: string;
  ramps: Ramp[];
  // Draw the spread key: by default, dot diameter is the member sd as a share of the colour range.
  spreadDots: boolean;
  // The key's lead-in and the label of its largest dot, when the dots mean something else.
  spreadKey?: [string, string];
  lines: string[];
};

function wrap(c: CanvasRenderingContext2D, text: string, width: number): string[] {
  const out: string[] = [];
  for (const para of text.split("\n")) {
    let line = "";
    for (const word of para.split(/\s+/).filter(Boolean)) {
      const next = line ? `${line} ${word}` : word;
      if (line && c.measureText(next).width > width) {
        out.push(line);
        line = word;
      } else line = next;
    }
    out.push(line);
  }
  return out;
}

/** Composes the view and its legend into one canvas. */
export function compose(s: Snapshot): HTMLCanvasElement {
  const t = palette();
  const W = s.canvas.width;
  const k = s.scale ?? W / Math.max(1, s.canvas.clientWidth || W);
  const pad = 12 * k;
  const lh = 16 * k;
  const font = `${12 * k}px system-ui, sans-serif`;
  const small = `${11 * k}px system-ui, sans-serif`;

  const out = document.createElement("canvas");
  const c = out.getContext("2d")!;
  c.font = small;
  const lines = s.lines.flatMap((l) => wrap(c, l, W - 2 * pad));
  c.font = font;
  const badgeWidth = Math.min(W - 2 * pad, 0.7 * W);
  const badge = wrap(c, s.badge, badgeWidth - 16 * k);

  const rampBlock = 2 * lh + 16 * k;
  const footer = pad + s.ramps.length * rampBlock + (s.spreadDots ? 2 * lh : 0) + lines.length * lh + pad;
  out.width = W;
  out.height = s.canvas.height + Math.ceil(footer);

  c.fillStyle = rgb(t.ground);
  c.fillRect(0, 0, out.width, out.height);
  c.drawImage(s.canvas, 0, 0);

  // The badge, drawn where the page draws it.
  c.font = font;
  c.textBaseline = "top";
  const bw = Math.max(...badge.map((l) => c.measureText(l).width)) + 16 * k;
  const bh = badge.length * lh + 12 * k;
  c.fillStyle = rgb(t["surface-raised"]);
  c.strokeStyle = rgb(t.border);
  c.lineWidth = Math.max(1, k);
  c.fillRect(pad, pad, bw, bh);
  c.strokeRect(pad, pad, bw, bh);
  c.fillStyle = rgb(t.accent);
  badge.forEach((l, i) => c.fillText(l, pad + 8 * k, pad + 6 * k + i * lh));

  let y = s.canvas.height + pad;
  const rampW = Math.min(W - 2 * pad, 360 * k);
  for (const r of s.ramps) {
    c.font = small;
    c.fillStyle = rgb(t["ink-muted"]);
    c.fillText(r.title, pad, y);
    y += lh;
    const g = c.createLinearGradient(pad, 0, pad + rampW, 0);
    const ramp = t.ramp;
    ramp.forEach(([R, G, B], i) =>
      g.addColorStop(i / (ramp.length - 1), `rgb(${Math.round(R * 255)},${Math.round(G * 255)},${Math.round(B * 255)})`),
    );
    c.fillStyle = g;
    c.fillRect(pad, y, rampW, 10 * k);
    y += 10 * k + 2 * k;
    c.fillStyle = rgb(t.ink);
    c.textAlign = "left";
    c.fillText(r.lo, pad, y);
    c.textAlign = "right";
    c.fillText(r.hi, pad + rampW, y);
    c.textAlign = "left";
    y += lh + 4 * k;
  }
  if (s.spreadDots) {
    c.font = small;
    c.fillStyle = rgb(t["ink-muted"]);
    let x = pad;
    const [lead, big] = s.spreadKey ?? ["ensemble sd:", "half the colour range"];
    c.fillText(lead, x, y + 2 * k);
    x += c.measureText(lead).width + 10 * k;
    for (const [d, label] of [[4, "small"], [10, ""], [18, big]] as [number, string][]) {
      c.beginPath();
      c.arc(x + (d / 2) * k, y + 8 * k, (d / 2) * k, 0, 2 * Math.PI);
      c.fillStyle = rgb(t.ink, 0.9);
      c.fill();
      x += d * k + 4 * k;
      if (label) {
        c.fillStyle = rgb(t["ink-muted"]);
        c.fillText(label, x, y + 2 * k);
        x += c.measureText(label).width + 12 * k;
      } else x += 8 * k;
    }
    y += 2 * lh;
  }
  c.font = small;
  c.fillStyle = rgb(t.ink);
  for (const l of lines) {
    c.fillText(l, pad, y);
    y += lh;
  }
  return out;
}

export function downloadPng(canvas: HTMLCanvasElement, filename: string): Promise<void> {
  return new Promise((resolve) =>
    canvas.toBlob((blob) => {
      if (blob) {
        const a = document.createElement("a");
        a.href = URL.createObjectURL(blob);
        a.download = filename;
        a.click();
        setTimeout(() => URL.revokeObjectURL(a.href), 1000);
      }
      resolve();
    }, "image/png"),
  );
}
