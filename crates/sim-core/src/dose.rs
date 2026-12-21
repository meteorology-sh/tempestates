//! Dose field for the seeding attribution epic (plan WP 11).
//!
//! The epic's B1 tier (epic §5.2) predicts, for one burn sequence on one tracked cell, the
//! plume footprint, its arrival time, and the ice-nucleus dose along it; the dose-response
//! test (§5.5) treats that field as a continuous exposure, and the matched filter (§5.6)
//! uses an ensemble of such fields as templates. This module computes it for a sequence of
//! releases of one agent under an ensemble of storm and environment perturbations.
//!
//! Frame: east and north of the storm centre, which moves with the (member's) storm motion,
//! so a tracked cell's lineage frame. Each output frame also carries the centre in the
//! ground frame, so a consumer can place it on a map once the cell track is known.
//!
//! Every quantity is a column total over a square cell per m², summed over all releases.
//! The plume is a passive tracer, so every field is linear in each release's mass: a
//! consumer may rescale a release's contribution for a different flare count without
//! rerunning, if it reruns nothing else. Releases of the other agent go in their own file
//! (the epic carries glaciogenic and hygroscopic dose as separate columns).
//!
//! No I/O and no threads; `sim-cli dose` runs members in parallel.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    config::{Agent, Config, ConfigError},
    flares,
    sim::Sim,
    sweep::{metrics_of, mix, perturb_member, MemberDraw, Perturbations, RunMetrics, METRICS},
};

/// Format name and version written into every dose file.
pub const DOSE_FORMAT: &str = "tempestates-dose-field";
pub const DOSE_VERSION: u32 = 1;

/// Largest grid side, cells.
pub const MAX_GRID_SIDE: usize = 401;

/// One release of the sequence.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoseRelease {
    /// Start, s after the sequence start t0 (normally the first release). A multiple of
    /// `base.dt`.
    pub t_s: f64,
    /// Position relative to the storm centre at this release's start: east, north (m),
    /// height above ground (m).
    pub position: [f64; 3],
    /// Agent mass, g. With `base.source.flare`, a whole number of that flare.
    pub mass_g: f64,
    /// Burn time, s.
    pub burn_duration: f64,
}

/// Square storm-relative grid centred on the storm centre.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoseGrid {
    /// Cell edge, m.
    pub cell_m: f64,
    /// Half the grid's side, m. The grid covers ±this east and north.
    pub half_width_m: f64,
}

impl DoseGrid {
    /// Cells per side.
    pub fn side(&self) -> usize {
        (2.0 * self.half_width_m / self.cell_m).round() as usize
    }

    /// Cell index of a storm-relative point, or `None` outside the grid.
    pub fn index(&self, x: f64, y: f64) -> Option<(u32, u32)> {
        let n = self.side() as f64;
        let h = 0.5 * n * self.cell_m;
        let (fx, fy) = ((x + h) / self.cell_m, (y + h) / self.cell_m);
        if fx >= 0.0 && fy >= 0.0 && fx < n && fy < n {
            Some((fx as u32, fy as u32))
        } else {
            None
        }
    }

    /// Centre of the first cell (west and south edge), m.
    pub fn first_center(&self) -> f64 {
        -0.5 * self.side() as f64 * self.cell_m + 0.5 * self.cell_m
    }
}

/// A burn sequence, its storm, and the ensemble to run it under.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoseSpec {
    /// Storm, environment, agent and flare type, platform velocity, particles per release,
    /// `dt`, and `duration` (from t0). Its `source.position`, `mass_g` and
    /// `burn_duration` are replaced by each release's; its `seed` is the root of every
    /// run seed.
    pub base: Config,
    pub releases: Vec<DoseRelease>,
    pub grid: DoseGrid,
    /// Output interval, s. A multiple of `base.dt`.
    pub output_every_s: f64,
    pub members: usize,
    #[serde(default, skip_serializing_if = "Perturbations::is_empty")]
    pub perturb: Perturbations,
    /// Thickness of the layers the peak concentrations are counted in, m (default
    /// `DEFAULT_LAYER_M`). A concentration is per grid cell times this layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer_m: Option<f64>,
}

/// Default layer thickness for the peak concentrations, m: the run summary's default
/// concentration cell edge.
pub const DEFAULT_LAYER_M: f64 = 500.0;

/// Cell fields, in the order of each cell's values after its two indices.
pub const CELL_FIELDS: &[&str] = &[
    "agent_g_m2",
    "in_cloud_g_m2",
    "in_window_g_m2",
    "ice_nuclei_m2",
    "activated_o24_g_m2",
    "activated_m25_g_m2",
    "mean_height_m",
    "ice_nuclei_peak_per_l",
];
/// Appended when the flare type gives a particle number per gram: the column, and the peak
/// concentration over layers.
pub const PARTICLES_FIELDS: &[&str] = &["particles_m2", "particles_peak_per_cm3"];

/// One output time of one member.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DoseFrame {
    /// Time after t0, s.
    pub t_s: f64,
    /// Storm centre in the ground frame, m.
    pub center_m: [f64; 2],
    /// Agent emitted so far, g.
    pub emitted_g: f64,
    /// Emitted agent outside the grid, g.
    pub outside_g: f64,
    /// Non-empty cells, by index: `[ix, iy, field values in CELL_FIELDS order...]`.
    pub cells: Vec<Vec<f32>>,
}

/// One member: what it drew, its runs, and its frames.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemberDose {
    pub member: usize,
    pub draw: MemberDraw,
    /// Storm motion of this member, m/s.
    pub motion_m_s: [f64; 2],
    /// Seed of each release's run.
    pub seeds: Vec<u64>,
    /// Each release's run metrics at the end of the sequence, in the order of `metrics`.
    pub release_metrics: Vec<RunMetrics>,
    pub frames: Vec<DoseFrame>,
}

/// A dose file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DoseField {
    pub format: String,
    pub version: u32,
    pub engine_version: String,
    pub fidelity: String,
    pub agent: Agent,
    pub flare: Option<String>,
    pub notes: Vec<String>,
    /// The full spec, so the file regenerates.
    pub spec: DoseSpec,
    pub frame: String,
    /// Cell-centre coordinates of the first cell (east and north), the cell edge, and the
    /// cells per side.
    pub grid_first_center_m: f64,
    pub grid_cell_m: f64,
    pub grid_side: usize,
    pub times_s: Vec<f64>,
    pub cell_fields: Vec<String>,
    pub metrics: Vec<String>,
    pub released_g: f64,
    pub members: Vec<MemberDose>,
}

#[derive(Clone, Copy, Default)]
struct CellAcc {
    agent: f64,
    cloud: f64,
    window: f64,
    nuclei: f64,
    o24: f64,
    m25: f64,
    mz: f64,
}

impl DoseSpec {
    pub fn from_json(s: &str) -> Result<Self, ConfigError> {
        let spec: DoseSpec = serde_json::from_str(s).map_err(|e| ConfigError(e.to_string()))?;
        spec.validate()?;
        Ok(spec)
    }

    fn on_step(&self, t: f64) -> bool {
        let k = t / self.base.dt;
        (k - k.round()).abs() < 1e-9
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        let bad = |m: String| Err(ConfigError(m));
        self.base.validate()?;
        if self.releases.is_empty() {
            return bad("releases needs at least one release".into());
        }
        for (k, r) in self.releases.iter().enumerate() {
            if !(r.t_s.is_finite() && r.t_s >= 0.0 && r.t_s < self.base.duration) {
                return bad(format!("release {k}: t_s must be in [0, base.duration)"));
            }
            if !self.on_step(r.t_s) {
                return bad(format!("release {k}: t_s must be a multiple of base.dt"));
            }
            if r.position.iter().any(|v| !v.is_finite()) || r.position[2] < 0.0 {
                return bad(format!("release {k}: position must be finite, height >= 0"));
            }
        }
        if !(self.grid.cell_m.is_finite() && self.grid.cell_m > 0.0)
            || !(self.grid.half_width_m.is_finite() && self.grid.half_width_m >= self.grid.cell_m)
        {
            return bad("grid needs cell_m > 0 and half_width_m >= cell_m".into());
        }
        if self.grid.side() > MAX_GRID_SIDE {
            return bad(format!("grid is wider than {MAX_GRID_SIDE} cells"));
        }
        if !(self.output_every_s.is_finite() && self.output_every_s > 0.0)
            || !self.on_step(self.output_every_s)
        {
            return bad("output_every_s must be a positive multiple of base.dt".into());
        }
        if self.members == 0 {
            return bad("members must be at least 1".into());
        }
        if !(self.layer().is_finite() && self.layer() > 0.0) {
            return bad("layer_m must be positive".into());
        }
        self.perturb.validate()?;
        for m in 0..self.members {
            for k in 0..self.releases.len() {
                self.release_config(m, k)
                    .validate()
                    .map_err(|e| ConfigError(format!("member {m}, release {k}: {}", e.0)))?;
            }
        }
        Ok(())
    }

    /// Output times after t0, s: every `output_every_s` up to `base.duration`.
    pub fn times(&self) -> Vec<f64> {
        let n = (self.base.duration / self.output_every_s + 1e-9).floor() as usize;
        (1..=n).map(|i| i as f64 * self.output_every_s).collect()
    }

    /// The run of release `k` in member `m`. Its clock starts at the release: the storm
    /// centre is moved along the member's motion to where it is at `t_s`, a life cycle is
    /// aged by `t_s`, and the run ends with the sequence.
    pub fn release_config(&self, m: usize, k: usize) -> Config {
        let (mut cfg, d) = perturb_member(&self.base, &self.perturb, m);
        let r = &self.releases[k];
        let (c0, v) = (cfg.storm.center, cfg.storm.motion);
        let c = [c0[0] + v[0] * r.t_s, c0[1] + v[1] * r.t_s];
        cfg.storm.center = c;
        if let Some(l) = cfg.storm.lifecycle.as_mut() {
            l.age_at_start_s += r.t_s;
        }
        // `source.position` is relative to the run's storm centre at its start.
        let o = d.release_offset_m;
        cfg.source.position = [
            r.position[0] + o[0],
            r.position[1] + o[1],
            (r.position[2] + o[2]).max(0.0),
        ];
        cfg.source.mass_g = r.mass_g;
        cfg.source.burn_duration = r.burn_duration;
        cfg.duration = self.base.duration - r.t_s;
        cfg.seed = mix(self.base.seed ^ mix(0xD05E ^ ((m as u64) << 32 | k as u64))) >> 11;
        cfg
    }

    /// Layer thickness for the peak concentrations, m.
    pub fn layer(&self) -> f64 {
        self.layer_m.unwrap_or(DEFAULT_LAYER_M)
    }

    fn particles_per_g(&self) -> Option<f64> {
        self.base
            .source
            .flare
            .as_deref()
            .and_then(flares::find)
            .and_then(|f| f.particles_per_g)
    }

    pub fn cell_fields(&self) -> Vec<String> {
        let mut f: Vec<String> = CELL_FIELDS.iter().map(|s| s.to_string()).collect();
        if self.particles_per_g().is_some() {
            f.extend(PARTICLES_FIELDS.iter().map(|s| s.to_string()));
        }
        f
    }

    /// Run member `m`: every release, sampled at every output time.
    pub fn run_member(&self, m: usize) -> Result<MemberDose, ConfigError> {
        let times = self.times();
        let (member_cfg, draw) = perturb_member(&self.base, &self.perturb, m);
        let mut acc: Vec<BTreeMap<(u32, u32), CellAcc>> = vec![BTreeMap::new(); times.len()];
        // Ice nuclei and agent mass by cell and layer, for the peak concentrations.
        let mut layers: Vec<BTreeMap<(u32, u32, u32), [f64; 2]>> =
            vec![BTreeMap::new(); times.len()];
        let layer = self.layer();
        let mut emitted = vec![0.0; times.len()];
        let mut outside = vec![0.0; times.len()];
        let mut seeds = Vec::new();
        let mut release_metrics = Vec::new();
        for k in 0..self.releases.len() {
            let cfg = self.release_config(m, k);
            seeds.push(cfg.seed);
            let t_s = self.releases[k].t_s;
            let dt = cfg.dt;
            let mut sim = Sim::new(cfg)?;
            for (ti, &t) in times.iter().enumerate() {
                if t <= t_s {
                    continue;
                }
                let target = t - t_s;
                while sim.time() + 0.5 * dt < target {
                    sim.step();
                }
                let cells = &mut acc[ti];
                let by_layer = &mut layers[ti];
                sim.for_each_dose_particle(|p| {
                    emitted[ti] += p.mass_g;
                    match self.grid.index(p.x, p.y) {
                        Some(key) => {
                            let c = cells.entry(key).or_default();
                            c.agent += p.mass_g;
                            if p.in_cloud {
                                c.cloud += p.mass_g;
                            }
                            if p.in_window {
                                c.window += p.mass_g;
                            }
                            c.nuclei += p.ice_nuclei;
                            c.o24 += p.mass_g * p.activated_o24;
                            c.m25 += p.mass_g * p.activated_m25;
                            c.mz += p.mass_g * p.z;
                            let l = by_layer
                                .entry((key.0, key.1, (p.z / layer) as u32))
                                .or_default();
                            l[0] += p.ice_nuclei;
                            l[1] += p.mass_g;
                        }
                        None => outside[ti] += p.mass_g,
                    }
                });
            }
            sim.run();
            release_metrics.push(metrics_of(&sim.summary()));
        }
        let area = self.grid.cell_m * self.grid.cell_m;
        let ppg = self.particles_per_g();
        // Peak over layers of each cell: (ice nuclei, agent mass) in the densest layer of each.
        let peaks: Vec<BTreeMap<(u32, u32), [f64; 2]>> = layers
            .iter()
            .map(|by_layer| {
                let mut out: BTreeMap<(u32, u32), [f64; 2]> = BTreeMap::new();
                for (&(ix, iy, _), v) in by_layer {
                    let p = out.entry((ix, iy)).or_default();
                    p[0] = p[0].max(v[0]);
                    p[1] = p[1].max(v[1]);
                }
                out
            })
            .collect();
        let volume = area * layer;
        let (c0, v) = (member_cfg.storm.center, member_cfg.storm.motion);
        let frames = times
            .iter()
            .enumerate()
            .map(|(ti, &t)| DoseFrame {
                t_s: t,
                center_m: [c0[0] + v[0] * t, c0[1] + v[1] * t],
                emitted_g: emitted[ti],
                outside_g: outside[ti],
                cells: acc[ti]
                    .iter()
                    .filter(|(_, c)| c.agent > 0.0)
                    .map(|(&(ix, iy), c)| {
                        let mut row = vec![
                            ix as f32,
                            iy as f32,
                            (c.agent / area) as f32,
                            (c.cloud / area) as f32,
                            (c.window / area) as f32,
                            (c.nuclei / area) as f32,
                            (c.o24 / area) as f32,
                            (c.m25 / area) as f32,
                            (c.mz / c.agent) as f32,
                        ];
                        let peak = peaks[ti].get(&(ix, iy)).copied().unwrap_or_default();
                        // Per litre: m³ times 1000.
                        row.push((peak[0] / (volume * 1e3)) as f32);
                        if let Some(n) = ppg {
                            row.push((c.agent * n / area) as f32);
                            // Per cm³: m³ times 10⁶.
                            row.push((peak[1] * n / (volume * 1e6)) as f32);
                        }
                        row
                    })
                    .collect(),
            })
            .collect();
        Ok(MemberDose {
            member: m,
            draw,
            motion_m_s: v,
            seeds,
            release_metrics,
            frames,
        })
    }

    /// The dose file from every member's result, in member order.
    pub fn assemble(&self, members: Vec<MemberDose>) -> DoseField {
        let fidelity = self.base.fidelity().to_string();
        let mut notes = vec![
            format!("Fidelity {fidelity}: prescribed kinematic storm; the plume is a passive tracer. Model output: a modelled exposure. Ice growth and precipitation are outside the simulation."),
            "Frame: east and north of the storm centre, which moves with each member's storm motion from base.storm.center at t0; each frame gives the centre in the ground frame.".into(),
            "Each cell value is a column total over the cell divided by its area, summed over the releases, except mean_height_m and the peak concentrations. Every field but mean_height_m is linear in each release's mass.".into(),
            format!("ice_nuclei_peak_per_l{}: the count in the densest {} m layer of the cell, divided by that volume. A volume mean: it falls as the cell or layer grows, so it is lower than the run summary's peak in 500 m cubes.", if self.particles_per_g().is_some() { " and particles_peak_per_cm3" } else { "" }, self.layer()),
        ];
        if self.base.source.agent == Agent::Agi && self.base.thermo.is_some() {
            let transfer = !self
                .base
                .source
                .flare
                .as_deref()
                .and_then(flares::find)
                .is_some_and(|f| f.ice_yield_formulation);
            notes.push("activated_o24_g_m2 and activated_m25_g_m2: mass times the ice-nucleated fraction at each particle's coldest in-cloud temperature below 0 C, under the two schemes, which disagree by one to two orders of magnitude and are mostly extrapolated (docs/research/PARAMETERS.md).".into());
            notes.push(format!(
                "ice_nuclei_m2: mass times the ICE chamber yield at each particle's coldest in-cloud temperature so far (gilbert2016alberta; zero warmer than -4.0 C, held at the -10.5 C value when colder); an upper bound: activation time, growth, and fallout are set to zero.{}",
                if transfer { " The yield was measured on a different formulation: a transfer to this flare." } else { "" }
            ));
        }
        if self.perturb.wind_offset_m_s.is_some() {
            notes.push("wind_offset_m_s perturbs the environmental wind; the storm motion stays fixed, standing for an observed cell motion.".into());
        }
        DoseField {
            format: DOSE_FORMAT.into(),
            version: DOSE_VERSION,
            engine_version: env!("CARGO_PKG_VERSION").to_string(),
            fidelity,
            agent: self.base.source.agent,
            flare: self.base.source.flare.clone(),
            notes,
            spec: self.clone(),
            frame: "storm-relative".into(),
            grid_first_center_m: self.grid.first_center(),
            grid_cell_m: self.grid.cell_m,
            grid_side: self.grid.side(),
            times_s: self.times(),
            cell_fields: self.cell_fields(),
            metrics: METRICS.iter().map(|s| s.to_string()).collect(),
            released_g: self.releases.iter().map(|r| r.mass_g).sum(),
            members,
        }
    }

    /// Every member in order on this thread.
    pub fn run_all(&self) -> Result<DoseField, ConfigError> {
        let members = (0..self.members)
            .map(|m| self.run_member(m))
            .collect::<Result<_, _>>()?;
        Ok(self.assemble(members))
    }
}
