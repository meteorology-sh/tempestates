// The simulation runs in this worker, so stepping never blocks drawing. With
// cross-origin isolation and more than one thread requested, it loads the threaded build
// (wasm-bindgen-rayon: a pool of nested workers sharing the module's memory) and steps
// particles in parallel; otherwise the single-threaded build. Both give identical runs.

import type { FromWorker, Slot, ToWorker } from "./simprotocol";

type Module = {
  default: () => Promise<unknown>;
  Simulation: new (config: string) => Sim;
  threaded: () => boolean;
  initThreadPool?: (n: number) => Promise<unknown>;
};
type Sim = {
  step(n: number): void;
  time(): number;
  finished(): boolean;
  positions(): Float32Array;
  attribute(kind: string): Float32Array;
  summary_json(): string;
  fidelity(): string;
  cloud_base(): number;
  free(): void;
};

// The threaded build is optional (it needs a nightly toolchain); the glob is empty
// when it was not built.
const threadedBuild = import.meta.glob("./wasm-threads/sim_wasm.js") as Record<string, () => Promise<Module>>;

let mod: Module | null = null;
const sims: Record<Slot, Sim | null> = { a: null, b: null };
const gens: Record<Slot, number> = { a: 0, b: 0 };
const post = (m: FromWorker, transfer: Transferable[] = []) => (self as unknown as Worker).postMessage(m, transfer);

async function init(threads: number): Promise<FromWorker> {
  const load = threadedBuild["./wasm-threads/sim_wasm.js"];
  let why = "";
  if (threads > 1 && !self.crossOriginIsolated) why = "page is not cross-origin isolated";
  else if (threads > 1 && !load) why = "threaded build not present (scripts/build-wasm.sh threads)";
  if (threads > 1 && !why && load) {
    try {
      const m = await load();
      await m.default();
      await m.initThreadPool!(threads);
      mod = m;
      return { type: "ready", threaded: true, threads, note: "" };
    } catch (e) {
      why = `threaded build failed to start: ${e instanceof Error ? e.message : e}`;
    }
  }
  const m = (await import("./wasm/sim_wasm.js")) as unknown as Module;
  await m.default();
  mod = m;
  return { type: "ready", threaded: false, threads: 1, note: threads > 1 ? why : "" };
}

function frame(slot: Slot, attr: string, withSummary: boolean, stepMs: number): void {
  const s = sims[slot]!;
  const positions = s.positions();
  const values = s.attribute(attr);
  let summary: string | undefined;
  let summaryMs = 0;
  if (withSummary || s.finished()) {
    const t = performance.now();
    summary = s.summary_json();
    summaryMs = performance.now() - t;
  }
  post(
    { type: "frame", slot, gen: gens[slot], positions, values, time: s.time(), finished: s.finished(), summary, stepMs, summaryMs },
    [positions.buffer, values.buffer],
  );
}

self.onmessage = async (e: MessageEvent<ToWorker>) => {
  const m = e.data;
  try {
    switch (m.type) {
      case "init":
        post(await init(m.threads));
        break;
      case "load": {
        sims[m.slot]?.free();
        sims[m.slot] = null;
        gens[m.slot] = m.gen;
        const s = new mod!.Simulation(m.config);
        sims[m.slot] = s;
        post({ type: "loaded", slot: m.slot, gen: m.gen, fidelity: s.fidelity(), cloudBase: s.cloud_base(), summary: s.summary_json() });
        break;
      }
      case "unload":
        sims[m.slot]?.free();
        sims[m.slot] = null;
        gens[m.slot]++;
        break;
      case "step": {
        const sim = sims[m.slot];
        if (!sim || m.gen !== gens[m.slot]) break;
        const t = performance.now();
        if (m.until !== undefined) {
          while (!sim.finished() && sim.time() < m.until) sim.step(1);
        } else if (m.steps > 0 && !sim.finished()) sim.step(m.steps);
        frame(m.slot, m.attr, m.summary, performance.now() - t);
        break;
      }
    }
  } catch (err) {
    const slot: Slot = "slot" in m ? m.slot : "a";
    post({ type: "error", slot, gen: "gen" in m ? m.gen : gens[slot], message: err instanceof Error ? err.message : String(err) });
  }
};
