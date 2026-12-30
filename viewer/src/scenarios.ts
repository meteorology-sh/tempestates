// The research view's scenarios: updraft scenarios in one sounding, each with a one-line
// note and the comparisons that change one thing; the flare (ice or salt) is chosen
// separately; and a settings table read from each run's configuration (rows where B
// differs from A are marked).

import { cloudBaseShare } from "./updraftchart";

export type Scenario = {
  label: string;
  /** One line. */
  note: string;
  /** Scenarios to compare with, and what differs. */
  compare: { id: string; why: string }[];
};

/** Updraft scenarios, in menu order. Speeds, radii, wind speeds and storm motion come from
 * measurements of Texas storms (docs/research/PARAMETERS.md, "Texas updrafts"). The wind stands
 * for all of them: at each height it is as strong, seen from the storm, as on an average storm
 * evening, and it does not turn with height, because which way it turns differs from day to day. The sounding is still the Weisman–Klemp (1982) example's. */
export const SCENARIOS: Record<string, Scenario> = {
  "v1-texas": {
    label: "Typical updraft",
    note: "Speeds and width measured in Texas storms, spring to fall. The updraft comes in pulses, one every 5 min: 12 m/s at the peak of a pulse and 6 m/s at cloud base, falling to half of that between two pulses. The wind is as strong as on a typical storm evening and blows in one direction at every height. The release map averages over the range of Texas storms.",
    compare: [
      { id: "v1-texas-modest", why: "modest" },
      { id: "v1-texas-strong", why: "strong" },
      { id: "v1-texas-narrow", why: "narrow" },
      { id: "v1-texas-growing", why: "growing cell" },
      { id: "v1-texas-dying", why: "dying cell" },
      { id: "v1-texas-downdraft", why: "with a downdraft" },
      { id: "v1-texas-elevated", why: "elevated" },
    ],
  },
  "v1-texas-modest": {
    label: "Modest updraft",
    note: "An average cell of a Texas storm rather than its strongest one: pulses of 8 m/s, and 4 m/s at cloud base.",
    compare: [{ id: "v1-texas", why: "typical updraft" }, { id: "v1-texas-strong", why: "strong updraft" }],
  },
  "v1-texas-strong": {
    label: "Strong updraft",
    note: "Near the top of what aircraft and radar measure in ordinary Texas storms: pulses of 20 m/s, and 10 m/s at cloud base. Supercells are stronger still.",
    compare: [{ id: "v1-texas", why: "typical updraft" }, { id: "v1-texas-modest", why: "modest updraft" }],
  },
  "v1-texas-narrow": {
    label: "Narrow updraft",
    note: "Typical speed, but a radius of 0.6 km instead of 0.8 km: the median that radar measured in Texas storms.",
    compare: [{ id: "v1-texas", why: "typical updraft" }],
  },
  "v1-texas-growing": {
    label: "Growing cell",
    note: "The cell is born when the flare is lit: its updraft builds to the typical speed over the first 17 min.",
    compare: [{ id: "v1-texas", why: "typical updraft" }, { id: "v1-texas-dying", why: "dying cell" }],
  },
  "v1-texas-dying": {
    label: "Dying cell",
    note: "The cell is 26 min old when the flare is lit: its updraft fades from 9 min and is gone by 17 min.",
    compare: [
      { id: "v1-texas-new-cell", why: "new cell upshear" },
      { id: "v1-texas", why: "typical updraft" },
      { id: "v1-texas-growing", why: "growing cell" },
    ],
  },
  "v1-texas-new-cell": {
    label: "New cell upshear",
    note: "The cell is dying, and a new one is born 5 km upshear when the flare is lit. Light it 2 to 3 km out on the new cell's inflow side.",
    compare: [{ id: "v1-texas-dying", why: "no new cell" }],
  },
  "v1-texas-downdraft": {
    label: "With a downdraft",
    note: "Adds a downdraft as wide and as fast as the updraft, 1.2 km behind it: the median distance that radar measured in Texas storms. Its side is not measured.",
    compare: [{ id: "v1-texas", why: "no downdraft" }],
  },
  "v1-texas-elevated": {
    label: "Elevated storm",
    note: "The updraft starts 1.5 km up, over a cool layer at the ground. Raise the flare to the updraft floor to feed it.",
    compare: [{ id: "v1-texas", why: "ground-fed" }],
  },
  "v1-texas-no-updraft": {
    label: "No updraft",
    note: "No updraft: the plume spreads in the wind alone.",
    compare: [{ id: "v1-texas", why: "typical updraft" }],
  },
};

export type FlareKind = "ice" | "salt";

/** The flare a run carries, from its configuration. */
export const flareOf = (cfg: any): FlareKind => (cfg?.source?.agent === "hygroscopic" ? "salt" : "ice");

/** The configuration with the other flare: the source of `ice` or `salt` (an example's),
 * at this configuration's release position and platform velocity. Unchanged text when the
 * flare already matches, so an example runs exactly as written. */
export function withFlare(json: string, kind: FlareKind, ice: string, salt: string): string {
  const cfg = JSON.parse(json);
  if (flareOf(cfg) === kind) return json;
  const from = JSON.parse(kind === "salt" ? salt : ice);
  cfg.source = { ...from.source, position: cfg.source.position, platform_velocity: cfg.source.platform_velocity };
  if (kind === "salt") cfg.background_ccn = from.background_ccn;
  else delete cfg.background_ccn;
  return JSON.stringify(cfg, null, 2);
}

/** What the drone does while the flare burns: fly with the storm, so the flare keeps its place
 * under the updraft, or hold its position over the ground, so the storm moves past it. */
export type DroneMotion = "storm" | "hold";

const stormMotion = (cfg: any): [number, number] => cfg.storm.motion ?? [0, 0];
/** Platform velocity over the ground, m/s. */
export const droneVelocity = (cfg: any): [number, number] => {
  const v = cfg.source.platform_velocity ?? [0, 0, 0];
  return [v[0], v[1]];
};
const same = (a: number[], b: number[]) => Math.hypot(a[0] - b[0], a[1] - b[1]) < 0.05;

/** The drone's motion in a configuration; null when it is neither (a custom velocity). With a
 * storm that does not move the two are the same, and it holds its position. */
export function droneOf(cfg: any): DroneMotion | null {
  const v = droneVelocity(cfg);
  if (same(v, [0, 0])) return "hold";
  return same(v, stormMotion(cfg)) ? "storm" : null;
}

/** The configuration with the drone moving as `how`. Unchanged text when it does already, so
 * an example runs exactly as written. */
export function withDrone(json: string, how: DroneMotion | null): string {
  const cfg = JSON.parse(json);
  if (!how || droneOf(cfg) === how) return json;
  const [u, v] = how === "storm" ? stormMotion(cfg) : [0, 0];
  cfg.source.platform_velocity = [u, v, 0];
  return JSON.stringify(cfg, null, 2);
}

const km1 = (m: number) => `${(Math.abs(m) / 1000).toFixed(1).replace(/\.0$/, "")} km`;

/** A point relative to the updraft, in words along the storm's motion ("1 km ahead, 2 km
 * left of the updraft"). */
export function relWords(x: number, y: number, motion: [number, number]): string {
  const [u, v] = motion;
  const sp = Math.hypot(u, v);
  if (Math.hypot(x, y) < 50) return "at the updraft";
  const part = (d: number, pos: string, neg: string) => (Math.abs(d) < 50 ? "" : `${km1(d)} ${d > 0 ? pos : neg}`);
  const words = (sp < 0.05
    ? [part(x, "east", "west"), part(y, "north", "south")]
    : [part((x * u + y * v) / sp, "ahead", "behind"), part((-x * v + y * u) / sp, "left", "right")]
  ).filter(Boolean).join(", ");
  // Each part is below 50 m, but not the distance: say the distance.
  if (!words) return `${km1(Math.hypot(x, y))} from the updraft`;
  return `${words}${words.endsWith("behind") ? "" : " of"} the updraft`;
}

/** The drone's motion in words: `short` for the labels on the views, `long` for the toggle's
 * tooltip, with where the burn ends relative to the updraft. */
export function droneWords(cfg: any): { short: string; long: string } {
  const how = droneOf(cfg), m = stormMotion(cfg), sp = Math.hypot(m[0], m[1]);
  const burn = cfg.source.burn_duration as number;
  const mins = minutes(burn);
  const [x, y] = cfg.source.position;
  if (sp < 0.05 && how === "hold") return { short: "stationary, and so is the storm", long: `The storm is not moving, and the drone holds its position for the ${mins} burn.` };
  const track = `${kt(sp)} kt toward ${compass(m[0], m[1])}`;
  if (how === "storm")
    return {
      short: "following the storm",
      long: `The drone flies ${track}, as the storm does, so the flare burns ${relWords(x, y, m)} for the whole ${mins}. That is ${km1(sp * burn)} over the ground.`,
    };
  const v = droneVelocity(cfg);
  const end = relWords(x + (v[0] - m[0]) * burn, y + (v[1] - m[1]) * burn, m);
  if (how === "hold")
    return {
      short: "stationary",
      long: `The drone stays over one spot on the ground while the storm moves ${track}. The flare starts ${relWords(x, y, m)} and ends the ${mins} burn ${end}.`,
    };
  return {
    short: `flying ${kt(Math.hypot(v[0], v[1]))} kt toward ${compass(v[0], v[1])}`,
    long: `The drone flies ${kt(Math.hypot(v[0], v[1]))} kt toward ${compass(v[0], v[1])}; the storm moves ${track}. The flare starts ${relWords(x, y, m)} and ends the ${mins} burn ${end}.`,
  };
}

const COMPASS = ["N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW", "NW", "NNW"];
const minutes = (s: number) => `${(s / 60).toFixed(1).replace(/\.0$/, "")} min`;
const km = (m: number) => `${(m / 1000).toFixed(1)} km`;
const kt = (ms: number) => Math.round(ms * 1.943844);
/** Compass point of an offset east and north. */
const compass = (x: number, y: number) => COMPASS[Math.round((((Math.atan2(x, y) * 180) / Math.PI + 360) % 360) / 22.5) % 16];

/** Wind at a height, m/s east and north, between the levels of a configuration
 * (sim_core::KinematicStorm::env_wind). */
function windAt(levels: { z: number; u: number; v: number }[], z: number): [number, number] {
  const k = levels.findIndex((l) => l.z >= z);
  if (k <= 0) return k === 0 ? [levels[0].u, levels[0].v] : [levels.at(-1)!.u, levels.at(-1)!.v];
  const [a, b] = [levels[k - 1], levels[k]];
  const f = (z - a.z) / (b.z - a.z);
  return [a.u + f * (b.u - a.u), a.v + f * (b.v - a.v)];
}

/** Where the air at the updraft floor comes from, seen from the moving storm: a unit vector
 * east and north, from the updraft toward the side it arrives on, and its speed, m/s. This is
 * the side to light the flare on; it follows from the run's wind and storm motion, so it
 * differs from day to day. Null without an updraft, or when that air moves with the storm. */
export function inflowSide(cfg: any, floorM: number): { from: [number, number]; speed: number } | null {
  if (!(cfg.storm.w_max > 0)) return null;
  const [u, v] = windAt(cfg.wind, floorM), [mu, mv] = stormMotion(cfg);
  const speed = Math.hypot(u - mu, v - mv);
  return speed < 0.3 ? null : { from: [(mu - u) / speed, (mv - v) / speed], speed };
}

/** The updraft floor, m above ground, to the nearest 10 m: cloud base, or the updraft's own
 * base when the storm feeds from above it (an elevated storm). Release heights in the
 * research view are measured from it, so a flare lit below it has a negative height. */
export function updraftFloor(cfg: any, cloudBaseM?: number): number {
  const cb = cfg.thermo && cloudBaseM != null && Number.isFinite(cloudBaseM) ? cloudBaseM : (cfg.storm.cloud_base ?? 0);
  return Math.round(Math.max(cb, cfg.storm.base ?? 0) / 10) * 10;
}

/** The inflow side in words along the storm's motion: ahead of, behind, left or right of it. */
function inflowWords(from: [number, number], motion: [number, number]): string {
  const sp = Math.hypot(motion[0], motion[1]);
  if (sp < 0.05) return "beside the storm";
  const ahead = (from[0] * motion[0] + from[1] * motion[1]) / sp, left = (-from[0] * motion[1] + from[1] * motion[0]) / sp;
  const deg = (Math.atan2(left, ahead) * 180) / Math.PI;
  if (Math.abs(deg) <= 22.5) return "ahead of the storm";
  if (Math.abs(deg) >= 157.5) return "behind the storm";
  const side = deg > 0 ? "left" : "right";
  return Math.abs(deg) < 67.5 ? `ahead and ${side} of the storm` : Math.abs(deg) > 112.5 ? `behind and ${side} of the storm` : `${side} of the storm`;
}

/** The settings that make one run differ from another, read from its configuration. */
export function describe(cfg: any, cloudBaseM?: number): [string, string][] {
  const s = cfg.storm, src = cfg.source;
  const rows: [string, string][] = [];
  const th = cfg.thermo;
  const source: string = th?.source ?? "";
  const when = /(\d{4}-\d{2}-\d{2} \d{2} UTC)/.exec(source)?.[1] ?? "";
  rows.push([
    "Sounding",
    !th ? "none (plume only)" : source.startsWith("observed") ? `weather balloon, ${when}` : source.startsWith("model: HRRR") ? `HRRR model, ${when}` : "Weisman–Klemp (1982)",
  ]);
  const floor = updraftFloor(cfg, cloudBaseM);
  const elevated = (s.base ?? 0) > 0 && (s.base ?? 0) >= floor;
  rows.push(["Updraft floor", `${km(floor)} above ground (${elevated ? "the updraft's own base" : "cloud base"})`]);
  if (th && src.agent === "agi") {
    const [cold, warm] = th.window_c;
    rows.push(["Seeding band", `${`${warm}`.replace("-", "−")} to ${`${cold}`.replace("-", "−")} °C`]);
  }
  const lc = s.lifecycle;
  const life = lc ? `cell ${Math.round(lc.age_at_start_s / 60)} min old at release, lives ${Math.round(lc.lifetime_s / 60)} min` : "";
  const pulses = s.pulses
    ? `in pulses every ${minutes(s.pulses.period_s)}, ${Math.round(100 * s.pulses.lull)} % of the peak between them`
    : lc ? "" : "steady";
  const nc = s.new_cell;
  const newCell = nc
    ? `new cell ${km(Math.hypot(nc.offset[0], nc.offset[1]))} ${compass(nc.offset[0], nc.offset[1])}, ${nc.w_max} m/s, ${Math.round(nc.lifecycle.age_at_start_s / 60)} min old at release`
    : "";
  const extras = [pulses, life, s.downdraft ? "with downdraft and outflow" : "", newCell].filter(Boolean).join(", ");
  const span = s.base ? `from ${km(s.base)} to ${km(s.top)}` : `up to ${km(s.top)}`;
  const share = cloudBaseShare(cfg, cloudBaseM ?? s.cloud_base);
  const atBase = share == null ? "" : ` (${(share * s.w_max).toFixed(1)} m/s at cloud base)`;
  rows.push(["Updraft", s.w_max > 0 ? `${s.w_max} m/s peak${atBase}, ${km(s.updraft_radius)} radius, ${span}; ${extras}` : "none"]);
  const wind = (z: number) => {
    const [u, v] = windAt(cfg.wind, z);
    return `${kt(Math.hypot(u, v))} kt from ${compass(-u, -v)} at ${km(z)}`;
  };
  rows.push(["Wind", [1000, 6000, 10000].map(wind).join(", ")]);
  const [u, v] = s.motion ?? [0, 0];
  const sp = Math.hypot(u, v);
  const toward = ((Math.atan2(u, v) * 180) / Math.PI + 360) % 360;
  rows.push(["Storm moves", sp < 0.05 ? "not moving" : `toward ${COMPASS[Math.round(toward / 22.5) % 16]} at ${kt(sp)} kt`]);
  const inflow = inflowSide(cfg, floor);
  rows.push(["Inflow side", inflow ? `${inflowWords(inflow.from, [u, v])} (${compass(...inflow.from)}), ${kt(inflow.speed)} kt` : "none"]);
  rows.push([
    "Flare",
    `${src.agent === "agi" ? "silver iodide" : "salt (hygroscopic)"}, ${src.mass_g} g${src.flare ? ` (${src.flare})` : ""}, burns ${Math.round(src.burn_duration)} s`,
  ]);
  const [x, y, z] = src.position;
  const metres = (m: number) => `${Math.round(m).toLocaleString("en-US")} m`.replace("-", "−");
  rows.push(["ΔX (east)", metres(x)]);
  rows.push(["ΔY (north)", metres(y)]);
  rows.push(["ΔZ (from the updraft floor)", metres(z - floor)]);
  rows.push(["Drone", droneWords(cfg).short]);
  rows.push(["Run", `${cfg.particles.toLocaleString("en-US")} particles, ${Math.round(cfg.duration / 60)} min`]);
  return rows;
}

/** One table for A, or A beside B with the rows that differ marked. */
export function renderTable(table: HTMLTableElement, a: [string, string][], b?: [string, string][]) {
  table.replaceChildren();
  if (b) {
    const head = table.createTHead().insertRow();
    for (const h of ["", "A", "B"]) {
      const th = document.createElement("th");
      th.textContent = h;
      head.append(th);
    }
  }
  const body = table.createTBody();
  a.forEach(([k, va], i) => {
    const tr = body.insertRow();
    const th = document.createElement("th");
    th.textContent = k;
    th.scope = "row";
    tr.append(th);
    tr.insertCell().textContent = va;
    if (b) {
      const vb = b[i]?.[1] ?? "";
      tr.insertCell().textContent = vb;
      if (vb !== va) tr.classList.add("differs");
    }
  });
}

