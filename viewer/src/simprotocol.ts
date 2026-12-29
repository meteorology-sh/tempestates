// Messages between the viewer and the simulation worker (simworker.ts). The worker holds
// up to two runs, A and B, for side-by-side comparison; they share one thread pool. It
// also computes the release map (a job), on the same pool.

export type Slot = "a" | "b";

export type ToWorker =
  | { type: "init"; threads: number }
  | { type: "load"; slot: Slot; gen: number; config: string }
  | { type: "unload"; slot: Slot }
  // Advance `steps` timesteps, or (with `until`) to that model time, then send a frame.
  | { type: "step"; slot: Slot; gen: number; steps: number; until?: number; attr: string; summary: boolean }
  // A release map (sweep spec). A newer job or a cancel stops it between its steps.
  | { type: "job"; id: number; kind: JobKind; spec: string }
  | { type: "cancel"; id: number };

export type JobKind = "map";

export type FromWorker =
  | { type: "ready"; threaded: boolean; threads: number; note: string }
  | { type: "loaded"; slot: Slot; gen: number; fidelity: string; cloudBase: number; summary: string }
  | {
      type: "frame";
      slot: Slot;
      gen: number;
      positions: Float32Array;
      values: Float32Array;
      /** The middle of the plume since the last frame, as flat triples: model time, s; updraft
       * speed where it is, m/s; height above ground, m. */
      plume: Float32Array;
      time: number;
      finished: boolean;
      summary?: string;
      stepMs: number;
      summaryMs: number;
    }
  | { type: "error"; slot: Slot; gen: number; message: string }
  | { type: "job-progress"; id: number; share: number }
  | { type: "job-done"; id: number; result: string; ms: number }
  | { type: "job-error"; id: number; message: string };
