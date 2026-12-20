// Messages between the viewer and the simulation worker (simworker.ts).

export type ToWorker =
  | { type: "init"; threads: number }
  | { type: "load"; gen: number; config: string }
  // Advance `steps` timesteps, or (with `until`) to that model time, then send a frame.
  | { type: "step"; gen: number; steps: number; until?: number; attr: string; summary: boolean };

export type FromWorker =
  | { type: "ready"; threaded: boolean; threads: number; note: string }
  | { type: "loaded"; gen: number; fidelity: string; cloudBase: number; summary: string }
  | {
      type: "frame";
      gen: number;
      positions: Float32Array;
      values: Float32Array;
      time: number;
      finished: boolean;
      summary?: string;
      stepMs: number;
      summaryMs: number;
    }
  | { type: "error"; gen: number; message: string };
