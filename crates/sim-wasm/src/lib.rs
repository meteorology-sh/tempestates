//! WebAssembly bindings. Thin: all logic lives in `sim-core`.

use sim_core::{Attribute, Config, Sim, SweepSpec};
use wasm_bindgen::prelude::*;

/// `initThreadPool(n)` in JavaScript: start `n` worker threads for the step. Only in the
/// threaded build.
#[cfg(feature = "threads")]
pub use wasm_bindgen_rayon::init_thread_pool;

/// Whether this build steps particles on a thread pool.
#[wasm_bindgen]
pub fn threaded() -> bool {
    cfg!(feature = "threads")
}

/// The exact configuration (with its seed) of one run behind a response map: point `i`,
/// member `m` of the sweep spec embedded in the map. Opening it reproduces that run.
#[wasm_bindgen]
pub fn sweep_run_config(spec_json: &str, i: usize, m: usize) -> Result<String, JsError> {
    let spec = SweepSpec::from_json(spec_json).map_err(|e| JsError::new(&e.to_string()))?;
    if i >= spec.n_points() || m >= spec.members {
        return Err(JsError::new("point or member out of range"));
    }
    Ok(spec.run_config(i, m).to_json())
}

/// A run exposed to JavaScript.
#[wasm_bindgen]
pub struct Simulation {
    sim: Sim,
    buf: Vec<f32>,
}

#[wasm_bindgen]
impl Simulation {
    /// Build a run from a JSON configuration. Throws on an invalid config.
    #[wasm_bindgen(constructor)]
    pub fn new(config_json: &str) -> Result<Simulation, JsError> {
        let cfg = Config::from_json(config_json).map_err(|e| JsError::new(&e.to_string()))?;
        let sim = Sim::new(cfg).map_err(|e| JsError::new(&e.to_string()))?;
        Ok(Simulation {
            sim,
            buf: Vec::new(),
        })
    }

    /// Advance `n` timesteps (stops at the end of the run).
    pub fn step(&mut self, n: u32) {
        for _ in 0..n {
            if self.sim.finished() {
                break;
            }
            self.sim.step();
        }
    }

    pub fn time(&self) -> f64 {
        self.sim.time()
    }

    pub fn finished(&self) -> bool {
        self.sim.finished()
    }

    /// Emitted particle positions, storm-relative, as flat `x, y, z` f32 triples.
    pub fn positions(&mut self) -> Vec<f32> {
        self.sim.storm_relative_positions(&mut self.buf);
        self.buf.clone()
    }

    /// One value per emitted particle, same order as `positions`. `kind` is one of
    /// `age`, `height`, `temperature`, `ingested`, `window_time`, `activated_o24`.
    pub fn attribute(&mut self, kind: &str) -> Result<Vec<f32>, JsError> {
        let a = Attribute::parse(kind)
            .ok_or_else(|| JsError::new(&format!("unknown attribute {kind}")))?;
        self.sim.attribute(a, &mut self.buf);
        Ok(self.buf.clone())
    }

    /// Run summary as JSON.
    pub fn summary_json(&self) -> String {
        self.sim.summary_json()
    }

    /// Fidelity layer of this run (`V0` or `V1`), for the badge.
    pub fn fidelity(&self) -> String {
        self.sim.fidelity().to_string()
    }

    /// Cloud base used by this run, m.
    pub fn cloud_base(&self) -> f64 {
        self.sim.cloud_base()
    }
}
