// The simulation runs in this worker, so stepping never blocks drawing. engine.ts picks
// the threaded or the single-threaded build; both give identical runs.

import type { FromWorker, Slot, ToWorker } from "./simprotocol";
import { loadEngine, type Module, type Sim } from "./engine";

let mod: Module | null = null;
const sims: Record<Slot, Sim | null> = { a: null, b: null };
const gens: Record<Slot, number> = { a: 0, b: 0 };
const post = (m: FromWorker, transfer: Transferable[] = []) => (self as unknown as Worker).postMessage(m, transfer);

async function init(threads: number): Promise<FromWorker> {
  const e = await loadEngine(threads);
  mod = e.mod;
  return { type: "ready", threaded: e.threaded, threads: e.threads, note: e.note };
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

// Runs per map step: enough to keep the pool busy, few enough for a smooth bar.
const MAP_STEP = 64;
let job = 0;

async function runJob(id: number, kind: "map" | "dose", spec: string): Promise<void> {
  job = id;
  const t0 = performance.now();
  try {
    if (kind === "dose") {
      const result = mod!.dose_field(spec);
      post({ type: "job-done", id, result, ms: performance.now() - t0 });
      return;
    }
    const mapper = new mod!.Mapper(spec);
    try {
      while (!mapper.advance(MAP_STEP)) {
        post({ type: "job-progress", id, share: mapper.progress() });
        // Yield, so plume steps and a newer job get through.
        await new Promise((r) => setTimeout(r, 0));
        if (job !== id) return;
      }
      post({ type: "job-done", id, result: mapper.result_json()!, ms: performance.now() - t0 });
    } finally {
      mapper.free();
    }
  } catch (err) {
    post({ type: "job-error", id, message: err instanceof Error ? err.message : String(err) });
  }
}

self.onmessage = async (e: MessageEvent<ToWorker>) => {
  const m = e.data;
  if (m.type === "job") return runJob(m.id, m.kind, m.spec);
  if (m.type === "cancel") {
    if (job === m.id) job = 0;
    return;
  }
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
