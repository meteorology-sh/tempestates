// Reads today's HRRR column off the page's thread (hrrr.ts for the archive, the engine's
// GRIB2 reader to decode) and builds the operator case from it.

import { findCycle, readColumn, type Cycle } from "./hrrr";

export type ToHrrrWorker = {
  type: "fetch";
  id: number;
  lat: number;
  lon: number;
  /** Valid time, ms since the epoch. */
  valid: number;
  /** The case to take everything but the sounding from. */
  template: string;
};

export type FromHrrrWorker =
  | { type: "cycle"; id: number; label: string; fhour: number; url: string }
  | { type: "progress"; id: number; records: number; of: number; bytes: number }
  | { type: "done"; id: number; caseJson: string; tsv: string; cycle: Omit<Cycle, "run">; bytes: number; ms: number }
  | { type: "error"; id: number; message: string };

type Wasm = {
  default: () => Promise<unknown>;
  HrrrColumn: {
    new (url: string, cycle: string, fhour: number, lat: number, lon: number): {
      needed(prefix: Uint8Array): number;
      add(order: number, name: string, level: string, bytes: Uint8Array): void;
      tsv(): string;
      free(): void;
    };
    wants(name: string, level: string): boolean;
  };
  hrrr_case: (template: string, tsv: string, name: string) => string;
};

let wasm: Promise<Wasm> | null = null;
let abort: AbortController | null = null;
const post = (m: FromHrrrWorker) => (self as unknown as Worker).postMessage(m);

const hemi = (x: number, p: string, n: string) => `${Math.abs(x).toFixed(2)}° ${x < 0 ? n : p}`;

self.onmessage = async (e: MessageEvent<ToHrrrWorker>) => {
  const m = e.data;
  abort?.abort();
  const ctl = (abort = new AbortController());
  const t0 = performance.now();
  try {
    wasm ??= import("./wasm/sim_wasm.js").then(async (w) => {
      await (w as unknown as Wasm).default();
      return w as unknown as Wasm;
    });
    const w = await wasm;
    const { cycle, rows } = await findCycle(new Date(m.valid), fetch, ctl.signal);
    post({ type: "cycle", id: m.id, label: cycle.label, fhour: cycle.fhour, url: cycle.url });
    const col = new w.HrrrColumn(cycle.url, cycle.label, cycle.fhour, m.lat, m.lon);
    try {
      const stats = await readColumn(
        cycle,
        rows,
        col,
        (n, l) => w.HrrrColumn.wants(n, l),
        (p) => post({ type: "progress", id: m.id, ...p }),
        { signal: ctl.signal },
      );
      const tsv = col.tsv();
      const valid = new Date(cycle.run.getTime() + cycle.fhour * 3_600_000).toISOString().slice(0, 13).replace("T", " ");
      const kind = cycle.fhour === 0 ? "analysis" : `${cycle.fhour} h forecast`;
      const name = `HRRR ${kind} at ${hemi(m.lat, "N", "S")}, ${hemi(m.lon, "E", "W")}, valid ${valid} UTC`;
      const caseJson = w.hrrr_case(m.template, tsv, name);
      const { run: _run, ...rest } = cycle;
      post({ type: "done", id: m.id, caseJson, tsv, cycle: rest, bytes: stats.bytes, ms: performance.now() - t0 });
    } finally {
      col.free();
    }
  } catch (err) {
    if (ctl.signal.aborted) return;
    post({ type: "error", id: m.id, message: err instanceof Error ? err.message : String(err) });
  }
};
