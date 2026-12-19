//! The simulation loop: emit particles from the moving source, advect them through the
//! prescribed flow, diffuse them, and summarise.

use serde::{Deserialize, Serialize};

use crate::{
    config::{Config, ConfigError},
    flow::{Flow, KinematicStorm},
    rng::Rng,
    Vec3, FIDELITY,
};

/// One run in progress. Particles are stored as parallel arrays.
pub struct Sim {
    cfg: Config,
    flow: KinematicStorm,
    rng: Rng,
    t: f64,
    steps: u64,
    x: Vec<f64>,
    y: Vec<f64>,
    z: Vec<f64>,
    t_emit: Vec<f64>,
    ingested: Vec<bool>,
}

/// What a run reports. Carries the fidelity layer and the seed so an export is self-describing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub fidelity: String,
    pub seed: u64,
    pub time_s: f64,
    pub particles: usize,
    pub emitted: usize,
    /// Sum of particle mass weights, g. Conserved: equals `mass_g` once all are emitted.
    pub mass_g: f64,
    /// Mean position of emitted particles (ground frame), m.
    pub mean_position: Vec3,
    /// Mean position relative to the storm centre at `time_s`, m.
    pub mean_storm_relative: Vec3,
    /// Fraction of emitted particles currently above cloud base.
    pub frac_above_cloud_base: f64,
    /// Fraction of emitted particles that have felt an updraft of at least the threshold.
    pub frac_ingested: f64,
    pub max_height_m: f64,
}

impl Sim {
    pub fn new(cfg: Config) -> Result<Self, ConfigError> {
        cfg.validate()?;
        let n = cfg.particles;
        let mut rng = Rng::new(cfg.seed);
        let flow = KinematicStorm::new(&cfg);
        let s = &cfg.source;
        let c0 = flow.center_at(0.0);
        // Emission times: stratified over the burn so the line source is evenly sampled.
        let t_emit: Vec<f64> = (0..n)
            .map(|i| (i as f64 + rng.uniform()) / n as f64 * s.burn_duration)
            .collect();
        let (mut x, mut y, mut z) = (vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        for (i, &te) in t_emit.iter().enumerate() {
            x[i] = c0[0] + s.position[0] + s.platform_velocity[0] * te;
            y[i] = c0[1] + s.position[1] + s.platform_velocity[1] * te;
            z[i] = (s.position[2] + s.platform_velocity[2] * te).max(0.0);
        }
        Ok(Self {
            cfg,
            flow,
            rng,
            t: 0.0,
            steps: 0,
            x,
            y,
            z,
            t_emit,
            ingested: vec![false; n],
        })
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    pub fn time(&self) -> f64 {
        self.t
    }

    pub fn finished(&self) -> bool {
        self.t >= self.cfg.duration
    }

    /// Whether particle `i` has been emitted by the current time.
    fn emitted(&self, i: usize) -> bool {
        self.t_emit[i] <= self.t
    }

    /// Advance one timestep (Heun's method for advection, then diffusion).
    pub fn step(&mut self) {
        let dt = self.cfg.dt;
        let t = self.t;
        let sh = libm::sqrt(2.0 * self.cfg.diffusion.k_h * dt);
        let sv = libm::sqrt(2.0 * self.cfg.diffusion.k_v * dt);
        let threshold = self.cfg.storm.ingest_w_threshold;
        for i in 0..self.x.len() {
            if self.t_emit[i] > t {
                continue; // not yet emitted; starts at its emission position next step
            }
            let p0 = [self.x[i], self.y[i], self.z[i]];
            let k1 = self.flow.velocity(p0, t);
            let pm = [p0[0] + dt * k1[0], p0[1] + dt * k1[1], p0[2] + dt * k1[2]];
            let k2 = self.flow.velocity(pm, t + dt);
            let mut p = [
                p0[0] + 0.5 * dt * (k1[0] + k2[0]) + sh * self.rng.normal(),
                p0[1] + 0.5 * dt * (k1[1] + k2[1]) + sh * self.rng.normal(),
                p0[2] + 0.5 * dt * (k1[2] + k2[2]) + sv * self.rng.normal(),
            ];
            if p[2] < 0.0 {
                p[2] = -p[2]; // reflect at the ground
            }
            self.x[i] = p[0];
            self.y[i] = p[1];
            self.z[i] = p[2];
            if self.flow.updraft(p, t + dt) >= threshold {
                self.ingested[i] = true;
            }
        }
        self.steps += 1;
        self.t = self.steps as f64 * dt;
    }

    pub fn run(&mut self) {
        while !self.finished() {
            self.step();
        }
    }

    /// Positions of emitted particles as `x, y, z` triples relative to the storm centre, f32.
    pub fn storm_relative_positions(&self, out: &mut Vec<f32>) {
        out.clear();
        let c = self.flow.center_at(self.t);
        for i in 0..self.x.len() {
            if self.emitted(i) {
                out.push((self.x[i] - c[0]) as f32);
                out.push((self.y[i] - c[1]) as f32);
                out.push(self.z[i] as f32);
            }
        }
    }

    /// The summary as pretty JSON.
    pub fn summary_json(&self) -> String {
        serde_json::to_string_pretty(&self.summary()).expect("summary serializes")
    }

    pub fn summary(&self) -> Summary {
        let n = self.x.len();
        let c = self.flow.center_at(self.t);
        let (mut emitted, mut above, mut ingested) = (0usize, 0usize, 0usize);
        let (mut sx, mut sy, mut sz, mut zmax) = (0.0, 0.0, 0.0, 0.0_f64);
        for i in 0..n {
            if !self.emitted(i) {
                continue;
            }
            emitted += 1;
            sx += self.x[i];
            sy += self.y[i];
            sz += self.z[i];
            zmax = zmax.max(self.z[i]);
            if self.z[i] > self.cfg.storm.cloud_base {
                above += 1;
            }
            if self.ingested[i] {
                ingested += 1;
            }
        }
        let m = emitted.max(1) as f64;
        let mean = [sx / m, sy / m, sz / m];
        Summary {
            fidelity: FIDELITY.to_string(),
            seed: self.cfg.seed,
            time_s: self.t,
            particles: n,
            emitted,
            mass_g: self.cfg.source.mass_g * emitted as f64 / n as f64,
            mean_position: mean,
            mean_storm_relative: [mean[0] - c[0], mean[1] - c[1], mean[2]],
            frac_above_cloud_base: above as f64 / m,
            frac_ingested: ingested as f64 / m,
            max_height_m: zmax,
        }
    }
}
