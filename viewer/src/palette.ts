// Brand palette, read from theme.css at runtime.
//
// Petrichor tokens.json v2 has five colours -- ground #000000, ink #ecf9ff,
// primary #365b4e, accent #74c9a0, secondary #c8b78f -- and surfaces mixed from
// ink into ground. theme.css is the single source: the 2D canvases and the WebGL
// shader read the same custom properties the page paints with, so a canvas cannot
// drift from the chrome. The fallbacks are the brand values themselves, for the
// moment before CSS has loaded (a canvas can be sized and drawn before first
// paint, and a shader needs a colour even if the probe below fails).

export type RGB = [number, number, number];

type Hue = "ground" | "ink" | "primary" | "accent" | "secondary" | "surface";

export interface Brand {
  ground: RGB;
  ink: RGB;
  primary: RGB;
  accent: RGB;
  secondary: RGB;
  surface: RGB;
  "surface-raised": RGB;
  hairline: RGB;
  border: RGB;
  "ink-faint": RGB;
  "ink-muted": RGB;
}

export interface Palette extends Brand {
  /** Sequential data scale: near ground through primary and accent to ink. */
  ramp: RGB[];
  /** Diverging scale for a difference (A minus B), secondary against accent. */
  diverging: RGB[];
}

const BRAND_HEX: Record<Exclude<Hue, "surface">, string> = {
  ground: "#000000",
  ink: "#ecf9ff",
  primary: "#365b4e",
  accent: "#74c9a0",
  secondary: "#c8b78f",
};

/** How much ink goes into ground for each derived token: tokens.json v2. */
const MIX: Record<string, number> = {
  surface: 0.04,
  "surface-raised": 0.09,
  hairline: 0.14,
  border: 0.38,
  "ink-faint": 0.52,
  "ink-muted": 0.62,
};

/** Ramp stops as brand components: [colour, share]. Derived from the brand hues. */
const RAMP_STOPS: [Hue, number][][] = [
  [["primary", 0.55], ["ground", 0.45]], // near ground
  [["primary", 1]],
  [["accent", 1]],
  [["ink", 0.55], ["accent", 0.45]],
  [["ink", 1]],
];

/** Diverging stops: secondary on one side, accent on the other, neutral in the middle. */
const DIV_STOPS: [Hue, number][][] = [
  [["secondary", 1]],
  [["secondary", 0.5], ["surface", 0.5]],
  [["surface", 1]],
  [["accent", 0.5], ["surface", 0.5]],
  [["accent", 1]],
];

function hex(value: string): RGB {
  const h = value.replace("#", "");
  const full = h.length === 3 ? h.split("").map((c) => c + c).join("") : h;
  return [
    parseInt(full.slice(0, 2), 16) / 255,
    parseInt(full.slice(2, 4), 16) / 255,
    parseInt(full.slice(4, 6), 16) / 255,
  ];
}

/** Mix fg into bg; t is the fg share, the same as color-mix(in srgb, fg t%, bg). */
function mix(fg: RGB, bg: RGB, t: number): RGB {
  return fg.map((c, i) => c * t + bg[i] * (1 - t)) as RGB;
}

function resolveStop(parts: [Hue, number][], brand: Brand): RGB {
  const out: RGB = [0, 0, 0];
  let total = 0;
  for (const [hue, share] of parts) {
    const c = hue === "surface" ? brand.surface : brand[hue];
    for (let i = 0; i < 3; i++) out[i] += c[i] * share;
    total += share;
  }
  return out.map((v) => v / (total || 1)) as RGB;
}

let probe: HTMLDivElement | null = null;

/** The resolved colour of a custom property, or null when it is absent or transparent. */
function cssValue(name: string): string | null {
  if (typeof document === "undefined" || !document.body) return null;
  try {
    if (!probe) {
      probe = document.createElement("div");
      probe.setAttribute("aria-hidden", "true");
      probe.style.cssText =
        "position:absolute;left:-10000px;top:0;width:1px;height:1px;overflow:hidden;pointer-events:none;";
      document.body.appendChild(probe);
    }
    // A custom property keeps its color-mix() unparsed, so apply it to a real
    // property and read the computed colour back.
    probe.style.backgroundColor = `var(${name})`;
    const value = getComputedStyle(probe).backgroundColor;
    return value && value !== "transparent" && value !== "rgba(0, 0, 0, 0)" ? value : null;
  } catch {
    return null;
  }
}

function parseRgb(value: string): RGB | null {
  let m = value.match(/rgba?\(([^)]+)\)/);
  if (m) {
    const p = m[1].split(/[,\s/]+/).filter(Boolean).map(Number);
    if (p.length >= 3 && p.slice(0, 3).every((n) => !Number.isNaN(n))) return [p[0] / 255, p[1] / 255, p[2] / 255];
    return null;
  }
  m = value.match(/color\(srgb\s+([^)]+)\)/);
  if (m) {
    const p = m[1].split(/\s+/).map(Number);
    if (p.length >= 3 && p.slice(0, 3).every((n) => !Number.isNaN(n))) return [p[0], p[1], p[2]];
  }
  return null;
}

function read(name: string, fallback: RGB): RGB {
  const raw = cssValue(name);
  const parsed = raw ? parseRgb(raw) : null;
  return parsed ?? fallback;
}

let cached: Palette | null = null;

/** The brand, the sequential scale and the diverging scale, from theme.css. */
export function palette(): Palette {
  if (cached) return cached;

  const fb: Brand = (() => {
    const ground = hex(BRAND_HEX.ground);
    const ink = hex(BRAND_HEX.ink);
    const primary = hex(BRAND_HEX.primary);
    const accent = hex(BRAND_HEX.accent);
    const secondary = hex(BRAND_HEX.secondary);
    return {
      ground,
      ink,
      primary,
      accent,
      secondary,
      surface: mix(ink, ground, MIX.surface),
      "surface-raised": mix(ink, ground, MIX["surface-raised"]),
      hairline: mix(ink, ground, MIX.hairline),
      border: mix(ink, ground, MIX.border),
      "ink-faint": mix(ink, ground, MIX["ink-faint"]),
      "ink-muted": mix(ink, ground, MIX["ink-muted"]),
    };
  })();

  const brand: Brand = {
    ground: read("--color-ground", fb.ground),
    ink: read("--color-ink", fb.ink),
    primary: read("--color-primary", fb.primary),
    accent: read("--color-accent", fb.accent),
    secondary: read("--color-secondary", fb.secondary),
    surface: read("--color-surface", fb.surface),
    "surface-raised": read("--color-surface-raised", fb["surface-raised"]),
    hairline: read("--color-hairline", fb.hairline),
    border: read("--color-border", fb.border),
    "ink-faint": read("--color-ink-faint", fb["ink-faint"]),
    "ink-muted": read("--color-ink-muted", fb["ink-muted"]),
  };

  const ramp = RAMP_STOPS.map((parts, i) => {
    const raw = cssValue(`--ramp-${i}`);
    const parsed = raw ? parseRgb(raw) : null;
    return parsed ?? resolveStop(parts, brand);
  });
  const diverging = DIV_STOPS.map((parts, i) => {
    const raw = cssValue(`--div-${i}`);
    const parsed = raw ? parseRgb(raw) : null;
    return parsed ?? resolveStop(parts, brand);
  });

  cached = { ...brand, ramp, diverging };
  return cached;
}

/** An rgb() string for a canvas or shader colour, with an optional alpha. */
export function rgb(c: RGB, alpha = 1): string {
  const r = Math.round(c[0] * 255);
  const g = Math.round(c[1] * 255);
  const b = Math.round(c[2] * 255);
  return alpha >= 1 ? `rgb(${r},${g},${b})` : `rgba(${r},${g},${b},${alpha})`;
}

/** The sequential scale as a CSS gradient, for the DOM legends. */
export function rampCss(stops: RGB[] = palette().ramp): string {
  return `linear-gradient(to right, ${stops
    .map((c, i) => `${rgb(c)} ${((i / (stops.length - 1)) * 100).toFixed(2)}%`)
    .join(", ")})`;
}
/** The sequential scale at position t in [0, 1], linearly between stops. */
export function rampAt(t: number): RGB {
  const ramp = palette().ramp;
  const u = Math.min(1, Math.max(0, t)) * (ramp.length - 1);
  const i = Math.min(ramp.length - 2, Math.floor(u));
  const f = u - i;
  return ramp[i].map((a, k) => a + f * (ramp[i + 1][k] - a)) as RGB;
}

/** Fill and outline for a mark drawn on a ramp cell at position t: ink on the dark
 *  end, ground on the light end, so the mark keeps contrast with its cell. */
export function markOn(t: number): { fill: RGB; stroke: RGB } {
  const lin = (c: number) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  const [r, g, b] = rampAt(t).map(lin);
  const light = 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.18;
  const p = palette();
  return light ? { fill: p.ground, stroke: p.ink } : { fill: p.ink, stroke: p.ground };
}
