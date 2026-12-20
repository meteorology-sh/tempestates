import init, { Simulation } from "./wasm/sim_wasm.js";
import v0Baseline from "../../examples/v0-baseline.json?raw";
import v0Cloudlab from "../../examples/v0-cloudlab-hover.json?raw";
import v1Wk82 from "../../examples/v1-wk82.json?raw";
import v1Wk82Hygro from "../../examples/v1-wk82-hygroscopic.json?raw";
import v1Wk82Lifecycle from "../../examples/v1-wk82-lifecycle.json?raw";
import v1Wk82Downdraft from "../../examples/v1-wk82-downdraft.json?raw";
import { RAMP, Renderer } from "./render";
import { MapMode } from "./mapmode";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

const EXAMPLES: Record<string, string> = {
  "v1-wk82": v1Wk82,
  "v1-wk82-hygroscopic": v1Wk82Hygro,
  "v1-wk82-lifecycle": v1Wk82Lifecycle,
  "v1-wk82-downdraft": v1Wk82Downdraft,
  "v0-baseline": v0Baseline,
  "v0-cloudlab-hover": v0Cloudlab,
};

// The badge is always visible: every picture carries its fidelity layer and what it leaves out.
// What the layer claims depends on the agent: a hygroscopic run has no AgI activation.
function badge(fid: string, agent: string, lifecycle = false, downdraft = false): string {
  let b =
    fid === "V1" && agent === "hygroscopic"
      ? "V1 · prescribed kinematic storm + sounding parcel · hygroscopic flare particles as a passive tracer · no droplet activation, no rain"
      : (BADGE[fid] ?? fid);
  // The life cycle is prescribed too: say so, so it is not read as a simulated storm.
  if (lifecycle) b = b.replace("prescribed kinematic storm", "prescribed kinematic storm with an assumed life cycle");
  if (downdraft) b = b.replace("prescribed kinematic storm", "prescribed kinematic storm and downdraft");
  return b;
}

const BADGE: Record<string, string> = {
  V0: "V0 · prescribed kinematic storm · plume transport only · no nucleation, no rain",
  V1: "V1 · prescribed kinematic storm + sounding parcel · AgI activation from two schemes that disagree, mostly extrapolated · no ice growth, no rain",
};

interface ColourMode {
  label: string;
  v1Only: boolean;
  range: (cfg: any) => [number, number];
  unit: string;
}

const MODES: Record<string, ColourMode> = {
  height: { label: "height", v1Only: false, range: (c) => [0, c.storm.top], unit: "m" },
  age: { label: "age since emission", v1Only: false, range: (c) => [0, c.duration], unit: "s" },
  ingested: { label: "ever ingested (0/1)", v1Only: false, range: () => [0, 1], unit: "" },
  temperature: { label: "temperature", v1Only: true, range: () => [-50, 30], unit: "°C" },
  window_time: { label: "in-cloud time in window", v1Only: true, range: () => [0, 240], unit: "s" },
  activated_o24: { label: "AgI frozen fraction, O24 (lab)", v1Only: true, range: () => [0, 0.97], unit: "" },
};

const pct = (x: number) => `${(100 * x).toFixed(1)} %`;
const pct2 = (x: number) => `${(100 * x).toFixed(2)} %`;
const min = (s: number) => `${(s / 60).toFixed(1)} min`;

function metrics(s: any): string {
  const f = s.fate;
  const lines = [
    `ingested            ${pct(s.frac_ingested)}`,
    `cloud base          ${s.cloud_base_m.toFixed(0)} m`,
    `fate now: in updraft ${pct(f.in_updraft)}, detrained aloft ${pct(f.detrained_aloft)},`,
    `  missed below base ${pct(f.missed_below_base)}, missed aloft ${pct(f.missed_aloft)}`,
  ];
  const k = s.sinks;
  if (k) {
    lines.push(`sinks now: anvil ${pct(k.anvil)} (above ${(k.anvil_base_m / 1000).toFixed(1)} km), flank ${pct(k.flank)}` + (k.downdraft !== undefined && k.downdraft !== null ? `,` : ""));
    if (k.downdraft !== undefined && k.downdraft !== null)
      lines.push(`  downdraft ${pct(k.downdraft)}, outflow ${pct(k.outflow)}; ever in the downdraft ${pct(k.ever_in_downdraft)}`);
  }
  const v = s.v1;
  if (v) {
    lines.push(`reached window      ${pct(v.frac_reached_window)}`);
    if (v.time_to_window_s) {
      const q = v.time_to_window_s;
      lines.push(`time to window      ${min(q.p50)} (p10 ${min(q.p10)}, p90 ${min(q.p90)})`);
      lines.push(`time in window p50  ${v.time_in_window_s.p50.toFixed(0)} s`);
    }
    if (v.agi) {
      const a = v.agi;
      lines.push(`AgI activated (all in-cloud exposure):`);
      lines.push(`  O24 lab ${pct2(a.activated_total.o24)}  vs  M25 field ${pct2(a.activated_total.m25)}`);
      lines.push(`  ${pct(a.frac_total_extrapolated)} of it outside the measured ${a.measured_range_c[0]}…${a.measured_range_c[1]} °C`);
      const n = a.ice_nuclei;
      if (n) {
        lines.push(`ice nuclei (ICE chamber yield, another formulation):`);
        lines.push(`  ${n.per_gram_emitted.toExponential(2)} per gram emitted, ${pct(n.frac_held_at_cold_limit)} held at the −10.5 °C value`);
        lines.push(`  peak ${n.peak_per_litre.toFixed(0)} /L in a ${n.cell_m} m cell (${n.particles_in_peak_cell} particles), mean ${n.mean_per_litre.toFixed(0)} /L`);
        lines.push(`  no growth, fallout, or activation time: an upper bound`);
      }
    }
  }
  const ae = s.aerosol;
  if (ae) {
    lines.push(`flare particles (${ae.flare}, ${ae.particles_per_g.toExponential(1)} per g, dry, passive):`);
    lines.push(`  peak ${ae.peak_per_cm3.toFixed(2)} /cm³ in a ${ae.cell_m} m cell (${ae.particles_in_peak_cell} particles), mean ${ae.mean_per_cm3.toFixed(2)} /cm³`);
    if (ae.peak_larger_than_1um_per_cm3 !== undefined && ae.peak_larger_than_1um_per_cm3 !== null)
      lines.push(`  larger than 1 µm: peak ${ae.peak_larger_than_1um_per_cm3.toFixed(3)} /cm³, mean ${ae.mean_larger_than_1um_per_cm3.toFixed(3)} /cm³`);
  }
  const lc = s.lifecycle;
  if (lc) {
    lines.push(`cloud age ${min(lc.age_now_s)} of a ${min(lc.lifetime_s)} life (prescribed); updraft at ${pct(lc.strength_now)} of peak`);
    lines.push(`ingested in the cloud's first half-life: ${pct(lc.frac_ingested_first_half_life)} of emitted, ${pct(lc.share_of_ingested_in_first_half_life)} of ingested`);
    if (lc.age_at_ingestion_s) lines.push(`  cloud age at ingestion: median ${min(lc.age_at_ingestion_s.p50)} (p10 ${min(lc.age_at_ingestion_s.p10)}, p90 ${min(lc.age_at_ingestion_s.p90)})`);
  }
  const cc = s.ccn_increment;
  if (cc) {
    lines.push(`entering cloud base in the updraft: ${(cc.frac_entered_cloud * 100).toFixed(1)} %`);
    const q = cc.at_entry_per_cm3;
    if (q) {
      lines.push(`  at entry (${cc.cell_m} m cube): p10 ${q.p10.toFixed(2)}, median ${q.p50.toFixed(2)}, p90 ${q.p90.toFixed(2)} /cm³`);
      const q1 = cc.at_entry_larger_than_1um_per_cm3, q2 = cc.at_entry_larger_than_2um_per_cm3;
      if (q1) lines.push(`  larger than 1 µm: median ${q1.p50.toFixed(3)} /cm³${q2 ? `; larger than 2 µm: ${(q2.p50 * 1000).toFixed(1)} /L` : ""}`);
    }
    const b = cc.background;
    if (b && q) {
      const pct = b.upper_bound_ratio_p50.map((r: number) => (r * 100).toFixed(1));
      lines.push(`  vs ${b.id} CCN (roberts2026ccn) at ${b.supersaturation_pct.join(" / ")} % SS: at most ${pct.join(" / ")} % (every flare particle counted as a CCN)`);
    }
  }
  return lines.join("\n");
}

async function main() {
  await init();

  const renderer = new Renderer($("view") as HTMLCanvasElement);
  const configBox = $<HTMLTextAreaElement>("config");
  const exampleSel = $<HTMLSelectElement>("example");
  const colourSel = $<HTMLSelectElement>("colour");
  for (const name of Object.keys(EXAMPLES)) exampleSel.add(new Option(name, name));
  for (const [key, m] of Object.entries(MODES)) colourSel.add(new Option(m.label, key));
  // URL parameters open a view directly: ?example=v1-wk82&colour=temperature&t=900, or
  // ?view=map&metric=frac_ingested&z=0&y=4&point=42&compare=A:agi.activated_total.m25
  const params = new URLSearchParams(location.search);
  if (params.get("example") && EXAMPLES[params.get("example")!]) exampleSel.value = params.get("example")!;
  if (params.get("colour") && MODES[params.get("colour")!]) colourSel.value = params.get("colour")!;
  configBox.value = EXAMPLES[exampleSel.value];
  // ?particles=N overrides the example's particle count (used to measure the budget).
  const nParam = Number(params.get("particles"));
  if (nParam > 0) {
    const c = JSON.parse(configBox.value);
    c.particles = Math.round(nParam);
    configBox.value = JSON.stringify(c, null, 2);
  }

  let sim: Simulation | null = null;
  let cfg: any = null;
  let playing = true;
  let mode: "plume" | "map" = "plume";
  let plumeBadge = "";
  const setBadge = (t: string) => ($("badge").textContent = t);

  const mapMode = new MapMode(
    {
      badgeFor: (fid, agent, lifecycle, downdraft) => badge(fid, agent, lifecycle, downdraft),
      setBadge,
      openInPlume: (configJson, label) => {
        let opt = Array.from(exampleSel.options).find((o) => o.value === "(from map)");
        if (!opt) exampleSel.add((opt = new Option("(from map)", "(from map)")));
        opt.text = `(from map: ${label})`;
        exampleSel.value = "(from map)";
        configBox.value = configJson;
        setMode("plume");
        start();
      },
    },
    params,
  );

  function setMode(m: "plume" | "map") {
    mode = m;
    $("tab-plume").classList.toggle("on", m === "plume");
    $("tab-map").classList.toggle("on", m === "map");
    $("plume-panel").hidden = m !== "plume";
    $("map-panel").hidden = m !== "map";
    $("view").hidden = m !== "plume";
    $("mapview").hidden = m !== "map";
    mapMode.show(m === "map");
    if (m === "plume") setBadge(plumeBadge);
  }
  $("tab-plume").addEventListener("click", () => setMode("plume"));
  $("tab-map").addEventListener("click", () => setMode("map"));

  function legend() {
    const m = MODES[colourSel.value];
    const [lo, hi] = cfg ? m.range(cfg) : [0, 1];
    const stops = RAMP.map(([r, g, b], i) => `rgb(${r * 255},${g * 255},${b * 255}) ${(i / (RAMP.length - 1)) * 100}%`);
    $("ramp").style.background = `linear-gradient(to right, ${stops.join(",")})`;
    $("ramp-lo").textContent = `${lo} ${m.unit}`;
    $("ramp-hi").textContent = `${hi} ${m.unit}`;
  }

  function start() {
    $("error").textContent = "";
    try {
      sim?.free();
      sim = new Simulation(configBox.value);
      cfg = JSON.parse(configBox.value);
      const fid = sim.fidelity();
      plumeBadge = badge(fid, cfg.source.agent, !!cfg.storm.lifecycle, !!cfg.storm.downdraft);
      if (mode === "plume") setBadge(plumeBadge);
      for (const opt of Array.from(colourSel.options)) opt.disabled = MODES[opt.value].v1Only && fid !== "V1";
      if (colourSel.selectedOptions[0]?.disabled) colourSel.value = "height";
      const v1 = JSON.parse(sim.summary_json()).v1;
      renderer.setStorm({
        radiusKm: cfg.storm.w_max > 0 ? cfg.storm.updraft_radius / 1000 : 0,
        cloudBaseKm: sim.cloud_base() / 1000,
        topKm: cfg.storm.top / 1000,
        windowKm: v1 ? (v1.window_core_m.map((z: number | null) => (z === null ? null : z / 1000)) as [number | null, number | null]) : undefined,
        downdraft: cfg.storm.downdraft
          ? {
              offsetKm: [cfg.storm.downdraft.offset[0] / 1000, cfg.storm.downdraft.offset[1] / 1000],
              radiusKm: cfg.storm.downdraft.radius / 1000,
              topKm: cfg.storm.downdraft.top / 1000,
            }
          : undefined,
      });
      $("window-note").textContent = v1
        ? `Cyan rings: the ${v1.window_c[1]} to ${v1.window_c[0]} °C window on the updraft axis (${(v1.window_core_m[0] / 1000).toFixed(1)}–${(v1.window_core_m[1] / 1000).toFixed(1)} km); in the environment it is lower (${(v1.window_env_m[0] / 1000).toFixed(1)}–${(v1.window_env_m[1] / 1000).toFixed(1)} km).`
        : "";
      legend();
    } catch (e) {
      sim = null;
      $("error").textContent = String(e instanceof Error ? e.message : e);
    }
  }

  exampleSel.addEventListener("change", () => {
    if (!EXAMPLES[exampleSel.value]) return;
    configBox.value = EXAMPLES[exampleSel.value];
    start();
  });
  colourSel.addEventListener("change", legend);
  $("play").addEventListener("click", () => {
    playing = !playing;
    $("play").textContent = playing ? "Pause" : "Play";
  });
  $("reset").addEventListener("click", start);
  $("apply").addEventListener("click", start);
  $("export").addEventListener("click", () => {
    if (!sim) return;
    // An export is the configuration (with its seed) plus the summary, which carries the layer.
    const blob = new Blob([JSON.stringify({ config: JSON.parse(configBox.value), summary: JSON.parse(sim.summary_json()) }, null, 2)], { type: "application/json" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = `tempestates-${sim.fidelity()}-seed${cfg.seed}-t${sim.time().toFixed(0)}.json`;
    a.click();
    URL.revokeObjectURL(a.href);
  });
  start();
  const skipTo = Number(params.get("t"));
  const first = sim as Simulation | null; // assigned inside start(); TS cannot see that
  if (first && skipTo > 0) {
    while (!first.finished() && first.time() < skipTo) first.step(1);
    playing = false;
    $("play").textContent = "Play";
  }

  if (params.get("view") === "map") setMode("map");

  const speed = $<HTMLInputElement>("speed");
  let lastSummary = 0;

  // ?bench=SECONDS measures the particle budget (docs/BUDGET.md): skip to the end of the
  // burn untimed, then play one step per frame (or ?steps=N) and time each part of every
  // frame for that many seconds after 1.5 s of warm-up. The result goes to
  // window.__bench and the page.
  const benchSeconds = Number(params.get("bench"));
  type Bench = { until: number; last: number; frame: number[]; step: number[]; upload: number[]; draw: number[]; summary: number[] };
  let bench: Bench | null = null;
  let benchShown = false;
  if (benchSeconds > 0 && sim) {
    const s = sim as Simulation;
    while (!s.finished() && s.time() < cfg.source.burn_duration + cfg.dt) s.step(1);
    speed.value = String(Number(params.get("steps")) || 1);
    playing = true;
    bench = { until: 0, last: 0, frame: [], step: [], upload: [], draw: [], summary: [] };
  }
  const median = (v: number[]) => [...v].sort((a, b) => a - b)[Math.floor(v.length / 2)] ?? NaN;
  function benchDone(b: Bench) {
    const canvas = $("view") as HTMLCanvasElement;
    const result = {
      particles: cfg.particles,
      fidelity: sim?.fidelity(),
      steps_per_frame: Number(speed.value),
      frames: b.frame.length,
      frame_ms: median(b.frame),
      step_ms: median(b.step),
      upload_ms: median(b.upload),
      draw_ms: median(b.draw),
      summary_ms: median(b.summary),
      renderer: renderer.glRenderer(),
      user_agent: navigator.userAgent,
      device_pixel_ratio: window.devicePixelRatio,
      canvas: [canvas.width, canvas.height],
    };
    (window as any).__bench = result;
    benchShown = true;
    $("metrics").textContent = `benchmark\n${JSON.stringify(result, null, 2)}`;
  }

  function frame(now: number) {
    if (mode === "map") {
      requestAnimationFrame(frame);
      return;
    }
    const t0 = performance.now();
    let t1 = t0, t2 = t0, tSummary = 0;
    if (sim) {
      if (playing && !sim.finished()) sim.step(Number(speed.value));
      t1 = performance.now();
      const mode = MODES[colourSel.value];
      renderer.setParticles(sim.positions(), sim.attribute(colourSel.value), mode.range(cfg));
      t2 = performance.now();
      const lc = cfg.storm.lifecycle;
      const age = lc ? ` · cloud ${min(lc.age_at_start_s + sim.time())} old` : "";
      $("clock").textContent = `t = ${sim.time().toFixed(0)} s${age}${sim.finished() ? " (finished)" : ""}`;
      if (now - lastSummary > 250 || sim.finished()) {
        const ts = performance.now();
        const json = sim.summary_json();
        if (!bench && !benchShown) $("metrics").textContent = metrics(JSON.parse(json));
        $("summary").textContent = json;
        tSummary = performance.now() - ts;
        lastSummary = now;
      }
    }
    renderer.draw();
    if (bench) {
      renderer.finish();
      const t3 = performance.now();
      // The first 1.5 s are not timed: the untimed skip-ahead leaves garbage and caches cold.
      if (bench.until === 0) bench.until = now + 1500 + benchSeconds * 1000;
      else if (now > bench.until - benchSeconds * 1000) {
        bench.frame.push(now - bench.last);
        bench.step.push(t1 - t0);
        bench.upload.push(t2 - t1);
        bench.draw.push(t3 - t2 - tSummary);
        if (tSummary > 0) bench.summary.push(tSummary);
        if (now >= bench.until || sim?.finished()) {
          benchDone(bench);
          bench = null;
        }
      }
      if (bench) bench.last = now;
    }
    requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);
}

main().catch((e) => {
  document.body.textContent = `failed to start: ${e instanceof Error ? e.message : e}`;
});
