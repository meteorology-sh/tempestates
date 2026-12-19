//! WebAssembly bindings. Thin: all logic lives in `sim-core`.

use sim_core::{Attribute, Config, Sim};
use wasm_bindgen::prelude::*;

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
