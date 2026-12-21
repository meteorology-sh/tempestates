// The research view's scenarios: a one-line note each, the comparisons that change one
// thing, and a settings table read from each run's configuration (rows where B differs
// from A are marked).

export type Scenario = {
  label: string;
  group: string;
  /** One line. */
  note: string;
  /** Scenarios that differ from this one in one thing, and what that thing is. */
  compare: { id: string; why: string }[];
};

export const GROUPS = ["Textbook storm", "West Texas summer sounding", "No storm"];

export const SCENARIOS: Record<string, Scenario> = {
  "v1-wk82": {
    group: "Textbook storm",
    label: "Steady updraft (start here)",
    note: "Start here: a steady updraft in a textbook sounding.",
    compare: [
      { id: "v1-wk82-lifecycle", why: "grows and dies" },
      { id: "v1-wk82-downdraft", why: "with a downdraft" },
      { id: "v1-wk82-hygroscopic", why: "salt flare" },
    ],
  },
  "v1-wk82-lifecycle": {
    group: "Textbook storm",
    label: "Updraft grows and dies",
    note: "The updraft grows, peaks, and dies. Try lighting the flare later in its life.",
    compare: [{ id: "v1-wk82", why: "steady updraft" }],
  },
  "v1-wk82-downdraft": {
    group: "Textbook storm",
    label: "With a downdraft",
    note: "Adds a downdraft and the outflow it spreads along the ground.",
    compare: [{ id: "v1-wk82", why: "no downdraft" }],
  },
  "v1-wk82-hygroscopic": {
    group: "Textbook storm",
    label: "Salt flare",
    note: "A salt flare. Salt makes cloud droplets, not ice.",
    compare: [{ id: "v1-wk82", why: "silver iodide flare" }],
  },
  "v0-baseline": {
    group: "Textbook storm",
    label: "Wind and updraft only",
    note: "No temperatures, so no cloud base or seeding window: only where the particles go.",
    compare: [{ id: "v1-wk82", why: "with temperatures" }],
  },
  "v1-maf-20250804": {
    group: "West Texas summer sounding",
    label: "Balloon sounding",
    note: "A real West Texas summer sounding from a weather balloon. The flare is lit at cloud base from a plane, the way Texas crews seed.",
    compare: [{ id: "v1-maf-20250804-hrrr", why: "HRRR model sounding" }],
  },
  "v1-maf-20250804-hrrr": {
    group: "West Texas summer sounding",
    label: "HRRR model sounding",
    note: "The same day from the HRRR weather model, the source the operator page uses.",
    compare: [{ id: "v1-maf-20250804", why: "balloon sounding" }],
  },
  "v0-cloudlab-hover": {
    group: "No storm",
    label: "No updraft",
    note: "No updraft: see how the plume spreads in the wind alone.",
    compare: [],
  },
};

const COMPASS = ["N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW", "NW", "NNW"];
const km = (m: number) => `${(m / 1000).toFixed(1)} km`;
const kt = (ms: number) => Math.round(ms * 1.943844);

/** The settings that make one run differ from another, read from its configuration. */
export function describe(cfg: any, cloudBaseM?: number): [string, string][] {
  const s = cfg.storm, src = cfg.source;
  const rows: [string, string][] = [];
  const th = cfg.thermo;
  const source: string = th?.source ?? "";
  const when = /(\d{4}-\d{2}-\d{2} \d{2} UTC)/.exec(source)?.[1] ?? "";
  rows.push([
    "Sounding",
    !th ? "none (plume only)" : source.startsWith("observed") ? `weather balloon, ${when}` : source.startsWith("model: HRRR") ? `HRRR model, ${when}` : "textbook (Weisman and Klemp 1982)",
  ]);
  rows.push(["Cloud base", th && cloudBaseM != null ? `${km(cloudBaseM)} above ground` : s.cloud_base != null ? `${km(s.cloud_base)} (set)` : "—"]);
  const extras = [s.lifecycle ? "grows and decays" : "steady", s.downdraft ? "with downdraft and outflow" : ""].filter(Boolean).join(", ");
  rows.push(["Updraft", s.w_max > 0 ? `${s.w_max} m/s peak, ${km(s.updraft_radius)} radius, top ${km(s.top)}; ${extras}` : "none"]);
  const [u, v] = s.motion ?? [0, 0];
  const sp = Math.hypot(u, v);
  const toward = ((Math.atan2(u, v) * 180) / Math.PI + 360) % 360;
  rows.push(["Storm moves", sp < 0.05 ? "not moving" : `toward ${COMPASS[Math.round(toward / 22.5) % 16]} at ${kt(sp)} kt`]);
  rows.push([
    "Flare",
    `${src.agent === "agi" ? "silver iodide" : "salt (hygroscopic)"}, ${src.mass_g} g${src.flare ? ` (${src.flare})` : ""}, burns ${Math.round(src.burn_duration)} s`,
  ]);
  const [x, y, z] = src.position;
  let where = "at the updraft centre";
  const d = Math.hypot(x, y);
  if (d >= 50) {
    if (sp >= 0.05) {
      const ahead = (x * u + y * v) / sp, left = (-x * v + y * u) / sp;
      const part = (val: number, pos: string, neg: string) => (Math.abs(val) < 50 ? "" : `${km(Math.abs(val))} ${val > 0 ? pos : neg}`);
      where = [part(ahead, "ahead", "behind"), part(left, "left", "right")].filter(Boolean).join(", ") + " of the updraft centre";
    } else where = `${km(d)} ${COMPASS[Math.round((((Math.atan2(x, y) * 180) / Math.PI + 360) % 360) / 22.5) % 16]} of the updraft centre`;
  }
  const pv = src.platform_velocity ?? [0, 0, 0];
  const moving = Math.hypot(pv[0], pv[1]) > 0.05;
  const withCell = moving && Math.hypot(pv[0] - u, pv[1] - v) < 0.05;
  rows.push(["Release", `${where}, ${Math.round(z)} m above ground; ${withCell ? "flown with the cell" : moving ? "moving" : "hovering"}`]);
  rows.push(["Run", `${cfg.particles.toLocaleString("en-US")} particles, ${Math.round(cfg.duration / 60)} min`]);
  rows.push(["Physics", th ? "V1: transport, temperatures, seeding window, activation" : "V0: transport only"]);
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
