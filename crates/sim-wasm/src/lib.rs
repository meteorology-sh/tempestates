//! WebAssembly bindings. Thin: all logic lives in `sim-core`.

use sim_core::{
    dose::DoseSpec, recommend::Job, Attribute, Case, Config, Sim, SweepJob, SweepSpec, FLARES,
};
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

/// The flare catalogue as JSON.
#[wasm_bindgen]
pub fn flares_json() -> String {
    serde_json::to_string(FLARES).expect("the catalogue serialises")
}

/// The operator's answer for a case (`tempestates-case` JSON), computed in steps so the
/// page can show progress. The result is the same for any step size and thread count.
#[wasm_bindgen]
pub struct Recommender {
    job: Job,
}

#[wasm_bindgen]
impl Recommender {
    #[wasm_bindgen(constructor)]
    pub fn new(case_json: &str) -> Result<Recommender, JsError> {
        let case = Case::from_json(case_json).map_err(|e| JsError::new(&e.0))?;
        let job = Job::new(case).map_err(|e| JsError::new(&e.0))?;
        Ok(Recommender { job })
    }

    /// Run up to `n` more simulations (on the thread pool in the threaded build). Returns
    /// whether the answer is ready.
    pub fn advance(&mut self, n: u32) -> Result<bool, JsError> {
        self.job.advance(n as usize).map_err(|e| JsError::new(&e.0))
    }

    /// Share of the work done, in [0, 1].
    pub fn progress(&self) -> f64 {
        self.job.progress()
    }

    /// The recommendation as JSON, once ready.
    pub fn result_json(&self) -> Option<String> {
        self.job
            .recommendation()
            .map(|r| serde_json::to_string(r).expect("a recommendation serialises"))
    }
}

/// A response map for a sweep spec, computed in steps so the page can show progress. The
/// map is the same for any step size and thread count, and equals `tempestates sweep`.
#[wasm_bindgen]
pub struct Mapper {
    job: SweepJob,
}

#[wasm_bindgen]
impl Mapper {
    #[wasm_bindgen(constructor)]
    pub fn new(spec_json: &str) -> Result<Mapper, JsError> {
        let spec = SweepSpec::from_json(spec_json).map_err(|e| JsError::new(&e.to_string()))?;
        let job = SweepJob::new(spec).map_err(|e| JsError::new(&e.to_string()))?;
        Ok(Mapper { job })
    }

    /// Run up to `n` more runs. Returns whether the map is ready.
    pub fn advance(&mut self, n: u32) -> Result<bool, JsError> {
        self.job
            .advance(n as usize)
            .map_err(|e| JsError::new(&e.to_string()))
    }

    pub fn progress(&self) -> f64 {
        self.job.progress()
    }

    pub fn result_json(&self) -> Option<String> {
        self.job
            .map()
            .map(|m| serde_json::to_string(m).expect("a map serialises"))
    }
}

/// The dose field of a dose spec (`tempestates dose`), every member in turn.
#[wasm_bindgen]
pub fn dose_field(spec_json: &str) -> Result<String, JsError> {
    let spec = DoseSpec::from_json(spec_json).map_err(|e| JsError::new(&e.to_string()))?;
    let field = spec.run_all().map_err(|e| JsError::new(&e.to_string()))?;
    Ok(serde_json::to_string(&field).expect("a dose field serialises"))
}

/// One HRRR column read from NOAA's archive record by record (`data_prep::hrrr`). The page
/// fetches each record's leading bytes, asks [`HrrrColumn::needed`] how many it needs for
/// the column's point, and adds the record once it has them.
#[wasm_bindgen]
pub struct HrrrColumn {
    inner: data_prep::hrrr::ColumnBuilder,
}

#[wasm_bindgen]
impl HrrrColumn {
    /// `cycle` as YYYY-MM-DDTHH; `fhour` the forecast hour of the file at `source_url`.
    #[wasm_bindgen(constructor)]
    pub fn new(source_url: &str, cycle: &str, fhour: u32, lat: f64, lon: f64) -> HrrrColumn {
        HrrrColumn {
            inner: data_prep::hrrr::ColumnBuilder::new(source_url, cycle, fhour, lat, lon),
        }
    }

    /// Whether the column reads the `.idx` record `name` at `level`.
    pub fn wants(name: &str, level: &str) -> bool {
        data_prep::hrrr::record_key(name, level).is_some()
    }

    /// Bytes needed from the start of a record, given its first bytes; at or under
    /// `prefix.length`, add the record.
    pub fn needed(&mut self, prefix: &[u8]) -> Result<f64, JsError> {
        self.inner
            .needed(prefix)
            .map(|n| n as f64)
            .map_err(|e| JsError::new(&e))
    }

    /// Add record number `order` of the file (its `.idx` line), from its leading bytes.
    pub fn add(
        &mut self,
        order: u32,
        name: &str,
        level: &str,
        bytes: &[u8],
    ) -> Result<(), JsError> {
        self.inner
            .add(order, name, level, bytes)
            .map_err(|e| JsError::new(&e))
    }

    /// The column file text.
    pub fn tsv(&self) -> Result<String, JsError> {
        self.inner.tsv().map_err(|e| JsError::new(&e))
    }
}

/// An operator case from an HRRR column file, with `case_template` supplying everything
/// but the sounding, wind, ground elevation and cell motion (`data_prep::case_from_hrrr`).
#[wasm_bindgen]
pub fn hrrr_case(case_template: &str, column_tsv: &str, name: &str) -> Result<String, JsError> {
    data_prep::case_from_hrrr(case_template, column_tsv, name).map_err(|e| JsError::new(&e))
}
