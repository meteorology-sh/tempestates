import init from "./wasm/sim_wasm.js";
import type { FromWorker, ToWorker } from "./simprotocol";
import v0Baseline from "../../examples/v0-baseline.json?raw";
import v0Cloudlab from "../../examples/v0-cloudlab-hover.json?raw";
import v1Wk82 from "../../examples/v1-wk82.json?raw";
import v1Wk82Hygro from "../../examples/v1-wk82-hygroscopic.json?raw";
import v1Wk82Lifecycle from "../../examples/v1-wk82-lifecycle.json?raw";
import v1Wk82Downdraft from "../../examples/v1-wk82-downdraft.json?raw";
import { RAMP, Renderer } from "./render";
import { compose, downloadPng } from "./snapshot";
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

type Frame = Extract<FromWorker, { type: "frame" }>;

async function main() {
  // The main thread keeps the single-threaded module for the map view's run rebuilds;
  // runs themselves step in the simulation worker.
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

  // The simulation worker. ?threads=N sets the pool size (default: all logical cores);
  // ?threads=1 forces the single-threaded build.
  const worker = new Worker(new URL("./simworker.ts", import.meta.url), { type: "module" });
  const send = (m: ToWorker) => worker.postMessage(m);
  const wantThreads = Math.max(1, Math.round(Number(params.get("threads")) || navigator.hardwareConcurrency || 1));
  let engine = { threaded: false, threads: 1, note: "" };
  let gen = 0;
  let pending = false; // a step request is out
  let refresh = false; // the next request should come back even with no steps (colour change)
  let cur: { fidelity: string; time: number; finished: boolean; summary: string } | null = null;
  let waiters: ((m: FromWorker) => void)[] = [];
  const reply = () => new Promise<FromWorker>((resolve) => waiters.push(resolve));

  let cfg: any = null;
  let playing = true;
  let mode: "plume" | "map" = "plume";
  let plumeBadge = "";
  const setBadge = (t: string) => ($("badge").textContent = t);
  const speed = $<HTMLInputElement>("speed");
  let lastSummary = 0;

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
        void start();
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

  // ?bench=SECONDS measures the particle budget (docs/BUDGET.md); see benchDone.
  const benchSeconds = Number(params.get("bench"));
  type Bench = {
    until: number;
    last: number;
    frame: number[];
    draw: number[];
    update: number[];
    step: number[];
    upload: number[];
    summary: number[];
    lastUpdate: number;
  };
  let bench: Bench | null = null;
  let benchShown = false;
  const median = (v: number[]) => [...v].sort((a, b) => a - b)[Math.floor(v.length / 2)] ?? NaN;

  function onFrame(f: Frame) {
    const t0 = performance.now();
    renderer.setParticles(f.positions, f.values, MODES[colourSel.value].range(cfg));
    const upload = performance.now() - t0;
    cur = { fidelity: cur?.fidelity ?? "", time: f.time, finished: f.finished, summary: f.summary ?? cur?.summary ?? "" };
    const lc = cfg.storm.lifecycle;
    const age = lc ? ` · cloud ${min(lc.age_at_start_s + f.time)} old` : "";
    $("clock").textContent = `t = ${f.time.toFixed(0)} s${age}${f.finished ? " (finished)" : ""}`;
    if (f.summary) {
      if (!bench && !benchShown) $("metrics").textContent = metrics(JSON.parse(f.summary));
      $("summary").textContent = f.summary;
    }
    if (bench && bench.until > 0 && t0 > bench.until - benchSeconds * 1000) {
      if (bench.lastUpdate > 0) bench.update.push(t0 - bench.lastUpdate);
      bench.step.push(f.stepMs);
      bench.upload.push(upload);
      if (f.summary) bench.summary.push(f.summaryMs);
    }
    if (bench) bench.lastUpdate = t0;
  }

  worker.onmessage = (e: MessageEvent<FromWorker>) => {
    const m = e.data;
    if (m.type === "frame") {
      if (m.gen !== gen) return; // from a run that has since been replaced
      pending = false;
      onFrame(m);
    } else if (m.type === "error" && m.gen === gen) {
      pending = false;
      $("error").textContent = m.message;
    }
    const w = waiters;
    waiters = [];
    for (const r of w) r(m);
  };

  send({ type: "init", threads: wantThreads });
  const ready = await reply();
  if (ready.type === "ready") engine = ready;
  $("engine").textContent =
    `engine: WebAssembly, ${engine.threaded ? `${engine.threads} threads` : "1 thread"}` +
    (engine.note ? ` (${engine.note})` : "") +
    (self.crossOriginIsolated ? "" : " · page not cross-origin isolated");

  /** Load the config box into the worker. Resolves once the run is set up. */
  async function start(): Promise<boolean> {
    $("error").textContent = "";
    try {
      cfg = JSON.parse(configBox.value);
    } catch (e) {
      $("error").textContent = String(e instanceof Error ? e.message : e);
      return false;
    }
    const g = ++gen;
    pending = false;
    send({ type: "load", gen: g, config: configBox.value });
    let m: FromWorker;
    do m = await reply();
    while (!((m.type === "loaded" || m.type === "error") && m.gen === g));
    if (m.type === "error" || g !== gen) {
      cur = null;
      return false;
    }
    const fid = m.fidelity;
    cur = { fidelity: fid, time: 0, finished: false, summary: m.summary };
    plumeBadge = badge(fid, cfg.source.agent, !!cfg.storm.lifecycle, !!cfg.storm.downdraft);
    if (mode === "plume") setBadge(plumeBadge);
    for (const opt of Array.from(colourSel.options)) opt.disabled = MODES[opt.value].v1Only && fid !== "V1";
    if (colourSel.selectedOptions[0]?.disabled) colourSel.value = "height";
    const v1 = JSON.parse(m.summary).v1;
    renderer.setStorm({
      radiusKm: cfg.storm.w_max > 0 ? cfg.storm.updraft_radius / 1000 : 0,
      cloudBaseKm: m.cloudBase / 1000,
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
    refresh = true;
    return true;
  }

  /** Step the current run to model time `until` (untimed), and wait for its frame. */
  async function skipTo(until: number) {
    pending = true;
    send({ type: "step", gen, steps: 0, until, attr: colourSel.value, summary: true });
    let m: FromWorker;
    do m = await reply();
    while (!((m.type === "frame" || m.type === "error") && m.gen === gen));
  }

  exampleSel.addEventListener("change", () => {
    if (!EXAMPLES[exampleSel.value]) return;
    configBox.value = EXAMPLES[exampleSel.value];
    void start();
  });
  colourSel.addEventListener("change", () => {
    legend();
    refresh = true;
  });
  $("play").addEventListener("click", () => {
    playing = !playing;
    $("play").textContent = playing ? "Pause" : "Play";
  });
  $("reset").addEventListener("click", () => void start());
  $("apply").addEventListener("click", () => void start());
  $("export").addEventListener("click", () => {
    if (!cur?.summary) return;
    // An export is the configuration (with its seed) plus the summary, which carries the
    // layer and its own model time.
    const summary = JSON.parse(cur.summary);
    const blob = new Blob([JSON.stringify({ config: JSON.parse(configBox.value), summary }, null, 2)], { type: "application/json" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = `tempestates-${summary.fidelity}-seed${cfg.seed}-t${Number(summary.time_s).toFixed(0)}.json`;
    a.click();
    URL.revokeObjectURL(a.href);
  });

  // Image export: the view plus everything the panel says about it (snapshot.ts).
  const text = (id: string) => ($(id).textContent ?? "").trim();
  const chosen = (id: string) => {
    const sel = $<HTMLSelectElement>(id);
    return sel.selectedOptions[0]?.text ?? sel.value;
  };
  const stamp = () => `exported ${new Date().toISOString().slice(0, 16).replace("T", " ")} UTC from tempestates`;
  $("export-image").addEventListener("click", () => {
    if (!cur?.summary || !cfg) return;
    const summary = JSON.parse(cur.summary);
    const lines = [
      `${chosen("example")} · seed ${cfg.seed} · ${text("clock")}`,
      "Single run: no ensemble spread. A response map carries the spread over storm realisations.",
      text("window-note"),
      "Model output from prescribed fields. Delivery and activation only: no ice growth, no precipitation, not a release recommendation.",
      stamp(),
    ].filter(Boolean);
    const png = compose({
      canvas: $<HTMLCanvasElement>("view"),
      badge: text("badge"),
      ramps: [{ title: `colour: ${chosen("colour")}`, lo: text("ramp-lo"), hi: text("ramp-hi") }],
      spreadDots: false,
      lines,
    });
    void downloadPng(png, `tempestates-${summary.fidelity}-seed${cfg.seed}-t${Number(summary.time_s).toFixed(0)}.png`);
  });
  $("map-export-image").addEventListener("click", () => {
    let header: any = {};
    try {
      header = JSON.parse(text("map-header"));
    } catch {
      return; // no map loaded
    }
    const ramps = [{ title: text("map-ramp-title"), lo: text("map-ramp-lo"), hi: text("map-ramp-hi") }];
    if (!$("map-ramp-b-wrap").hidden) ramps.push({ title: text("map-ramp-b-title"), lo: text("map-ramp-b-lo"), hi: text("map-ramp-b-hi") });
    const where = [`map ${chosen("map-source")}`, `metric ${chosen("map-metric")}`, `plan view at ${chosen("map-z")}`];
    if (!$("map-age-row").hidden) where.push(`cloud age ${chosen("map-age")}`);
    where.push(`slice at ${chosen("map-y")}`);
    if ($<HTMLSelectElement>("map-compare").value) where.push(`compared with ${chosen("map-compare")}`);
    const notes = Array.from($("map-notes").querySelectorAll("li")).map((li) => `• ${(li.textContent ?? "").trim()}`);
    const lines = [
      where.join(" · "),
      `Spread: ${header.spread ?? "not stated"}. Hatched: undefined for every member; notched corner: undefined for some.`,
      $("map-severe").hidden ? "" : "Severe screen exceeded: these release positions are not candidates (shown for model inspection only).",
      ...notes,
      `${stamp()} ${header.engine_version ?? ""}`.trim(),
    ].filter(Boolean);
    const png = compose({ canvas: $<HTMLCanvasElement>("mapview"), badge: text("badge"), ramps, spreadDots: true, lines });
    const name = (chosen("map-source").replace(/[^A-Za-z0-9.-]+/g, "-") || "map").slice(0, 60);
    void downloadPng(png, `tempestates-${name}-${$<HTMLSelectElement>("map-metric").value}.png`);
  });

  const started = await start();
  const skip = Number(params.get("t"));
  if (started && skip > 0) {
    await skipTo(skip);
    playing = false;
    $("play").textContent = "Play";
  }
  if (params.get("view") === "map") setMode("map");

  // Benchmark: skip to the end of the burn untimed, then play `?steps=N` steps per update
  // (default 1) for SECONDS after 1.5 s of warm-up. Drawing and stepping are separate:
  // frame_ms is the display interval, update_ms the interval between new particle states.
  if (benchSeconds > 0 && started) {
    await skipTo(cfg.source.burn_duration + cfg.dt);
    speed.value = String(Number(params.get("steps")) || 1);
    playing = true;
    bench = { until: 0, last: 0, frame: [], draw: [], update: [], step: [], upload: [], summary: [], lastUpdate: 0 };
  }
  function benchDone(b: Bench) {
    const canvas = $("view") as HTMLCanvasElement;
    const result = {
      particles: cfg.particles,
      fidelity: cur?.fidelity,
      threads: engine.threads,
      threaded: engine.threaded,
      cross_origin_isolated: self.crossOriginIsolated,
      steps_per_update: Number(speed.value),
      frames: b.frame.length,
      updates: b.update.length,
      frame_ms: median(b.frame),
      draw_ms: median(b.draw),
      update_ms: median(b.update),
      step_ms: median(b.step),
      upload_ms: median(b.upload),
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
    if (!pending && cur) {
      const steps = playing && !cur.finished ? Number(speed.value) : 0;
      if (steps > 0 || refresh) {
        const summary = now - lastSummary > 250;
        if (summary) lastSummary = now;
        send({ type: "step", gen, steps, attr: colourSel.value, summary });
        pending = true;
        refresh = false;
      }
    }
    const t0 = performance.now();
    renderer.draw();
    if (bench) {
      renderer.finish();
      const t1 = performance.now();
      // The first 1.5 s are not timed: the untimed skip-ahead leaves garbage and caches cold.
      if (bench.until === 0) bench.until = now + 1500 + benchSeconds * 1000;
      else if (now > bench.until - benchSeconds * 1000) {
        bench.frame.push(now - bench.last);
        bench.draw.push(t1 - t0);
        if (now >= bench.until || cur?.finished) {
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
