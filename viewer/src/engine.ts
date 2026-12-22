// Loads the WebAssembly engine inside a worker. With cross-origin isolation and more than
// one thread requested it loads the threaded build (wasm-bindgen-rayon: a pool of nested
// workers sharing the module's memory); otherwise the single-threaded build. Both give
// identical results.

export type Sim = {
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

export type Recommender = {
  advance(n: number): boolean;
  progress(): number;
  result_json(): string | undefined;
  free(): void;
};

export type Mapper = {
  advance(n: number): boolean;
  progress(): number;
  result_json(): string | undefined;
  free(): void;
};

export type Module = {
  default: () => Promise<unknown>;
  Simulation: new (config: string) => Sim;
  Recommender: new (caseJson: string) => Recommender;
  Mapper: new (specJson: string) => Mapper;
  dose_field: (specJson: string) => string;
  flares_json: () => string;
  threaded: () => boolean;
  initThreadPool?: (n: number) => Promise<unknown>;
};

export type Loaded = { mod: Module; threaded: boolean; threads: number; note: string };

// The threaded build is optional (it needs a nightly toolchain); the glob is empty when
// it was not built.
const threadedBuild = import.meta.glob("./wasm-threads/sim_wasm.js") as Record<string, () => Promise<Module>>;

export async function loadEngine(threads: number): Promise<Loaded> {
  const load = threadedBuild["./wasm-threads/sim_wasm.js"];
  let why = "";
  if (threads > 1 && !self.crossOriginIsolated) why = "page lacks cross-origin isolation";
  else if (threads > 1 && !load) why = "threaded build is missing (scripts/build-wasm.sh threads)";
  if (threads > 1 && !why && load) {
    try {
      const m = await load();
      await m.default();
      await m.initThreadPool!(threads);
      return { mod: m, threaded: true, threads, note: "" };
    } catch (e) {
      why = `threaded build failed to start: ${e instanceof Error ? e.message : e}`;
    }
  }
  const m = (await import("./wasm/sim_wasm.js")) as unknown as Module;
  await m.default();
  return { mod: m, threaded: false, threads: 1, note: threads > 1 ? why : "" };
}
