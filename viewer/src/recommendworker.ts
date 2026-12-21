// Computes the operator's answer off the page's thread: the engine's Recommender runs the
// search and the comparison runs in steps, and the worker reports progress between them.

import { loadEngine, type Module } from "./engine";

export type ToRecommendWorker =
  | { type: "init"; threads: number }
  | { type: "run"; id: number; caseJson: string };

export type FromRecommendWorker =
  | { type: "ready"; threaded: boolean; threads: number; note: string; flares: string }
  | { type: "progress"; id: number; share: number }
  | { type: "done"; id: number; result: string; ms: number }
  | { type: "error"; id: number; message: string };

let mod: Module | null = null;
let current = 0;
const post = (m: FromRecommendWorker) => (self as unknown as Worker).postMessage(m);

// Simulations per step: enough to keep the thread pool busy, few enough for a smooth bar.
const STEP = 48;

self.onmessage = async (e: MessageEvent<ToRecommendWorker>) => {
  const m = e.data;
  if (m.type === "init") {
    const l = await loadEngine(m.threads);
    mod = l.mod;
    post({ type: "ready", threaded: l.threaded, threads: l.threads, note: l.note, flares: mod.flares_json() });
    return;
  }
  current = m.id;
  const t0 = performance.now();
  try {
    const rec = new mod!.Recommender(m.caseJson);
    try {
      while (!rec.advance(STEP)) {
        post({ type: "progress", id: m.id, share: rec.progress() });
        // Yield so a newer request can supersede this one.
        await new Promise((r) => setTimeout(r, 0));
        if (current !== m.id) return;
      }
      post({ type: "done", id: m.id, result: rec.result_json()!, ms: performance.now() - t0 });
    } finally {
      rec.free();
    }
  } catch (err) {
    post({ type: "error", id: m.id, message: err instanceof Error ? err.message : String(err) });
  }
};
