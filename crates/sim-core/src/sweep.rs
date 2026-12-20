//! Release-position response map (proposal §4, WP 4).
//!
//! A sweep runs the same storm and sounding for release points on a storm-relative grid,
//! with an ensemble of members at every point, and stores per-point statistics of the
//! delivery metrics over the members. A member is one storm realisation: its parameter
//! perturbations are shared by every release point, so the map compares release
//! positions under the same storm. Every run has its own seed derived from the base
//! seed, the member, and the point, so the map does not depend on the order or the
//! number of threads the runs are computed on.
//!
//! This module does no I/O and starts no threads; `sim-cli sweep` does both.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    config::{Agent, Config, ConfigError},
    rng::Rng,
    sim::{Sim, Summary},
    Vec3,
};

/// Format name and version written into every map file.
pub const MAP_FORMAT: &str = "tempestates-response-map";
/// Version 1: an (x, y, z) grid. Version 2 adds a cloud-age axis (`cloud_age_s`); a map
/// without one is still written as version 1.
pub const MAP_VERSION: u32 = 1;
pub const MAP_VERSION_WITH_AGES: u32 = 2;

/// Release height below which a point is under the 105 m UAV ignition limit of
/// `miller2024uav` (a platform safety rule, not a Texas rule). Points are flagged, not removed.
pub const UAV_IGNITION_LIMIT_M: f64 = 105.0;

/// Evenly spaced values from `start` to `stop` inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Axis {
    pub start: f64,
    pub stop: f64,
    pub count: usize,
}

impl Axis {
    pub fn values(&self) -> Vec<f64> {
        if self.count == 1 {
            return vec![self.start];
        }
        let step = (self.stop - self.start) / (self.count - 1) as f64;
        (0..self.count)
            .map(|i| self.start + step * i as f64)
            .collect()
    }
}

/// Multiplicative perturbations, each drawn uniformly from `[lo, hi]` once per member.
/// Absent means no perturbation. These ranges are inputs; none has a sourced default.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Perturbations {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w_max: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updraft_radius: Option<[f64; 2]>,
    /// Scales every wind level (u and v) and the storm motion together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wind: Option<[f64; 2]>,
    /// Scales `k_h`, `k_v`, and every level of `k_v_profile` together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diffusion: Option<[f64; 2]>,
}

impl Perturbations {
    pub fn is_empty(&self) -> bool {
        self.w_max.is_none()
            && self.updraft_radius.is_none()
            && self.wind.is_none()
            && self.diffusion.is_none()
    }
}

/// Optional screen for severe or hail-capable environments (proposal §9). There are no
/// default thresholds: `papaevangelou2026hail` found that neither CAPE nor 0–6 km shear
/// alone separates the hail response, so a threshold is a user input.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SevereScreen {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_cape_j_kg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bulk_shear_0_6km_m_s: Option<f64>,
}

/// A sweep description. JSON in; a spec reproduces its map exactly.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SweepSpec {
    /// Base run. Its `source.position` is replaced at each point and its `seed` is the
    /// root of every run seed.
    pub base: Config,
    /// Release-point grid relative to the storm centre at t = 0: east, north, height.
    pub x: Axis,
    pub y: Axis,
    pub z: Axis,
    /// Ensemble members per point.
    pub members: usize,
    #[serde(default, skip_serializing_if = "Perturbations::is_empty")]
    pub perturb: Perturbations,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severe_screen: Option<SevereScreen>,
    /// Cloud ages at release start, s (proposal §4: "at a few cloud-age times"). Each
    /// replaces `base.storm.lifecycle.age_at_start_s`, which must be set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud_age_s: Option<Vec<f64>>,
}

/// One scalar per metric for one run. `None` where a metric is undefined (for example
/// time to the window when no particle reached it).
pub type RunMetrics = Vec<Option<f64>>;

/// Statistics of one metric over the members at every point, in point order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MetricField {
    pub mean: Vec<Option<f64>>,
    /// Sample standard deviation over members (0 with one member).
    pub sd: Vec<Option<f64>>,
    pub min: Vec<Option<f64>>,
    pub max: Vec<Option<f64>>,
    /// Members for which the metric was defined.
    pub n: Vec<u32>,
}

/// Sounding and wind diagnostics of the base configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Environment {
    pub bulk_shear_0_6km_m_s: f64,
    /// V1 only.
    pub cape_j_kg: Option<f64>,
    /// V1 only.
    pub lcl_m: Option<f64>,
    /// `not set`, `passed`, or `exceeded: ...`.
    pub severe_screen: String,
}

/// A release-position response map.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResponseMap {
    pub format: String,
    pub version: u32,
    pub engine_version: String,
    /// Fidelity layer of every run in the map.
    pub fidelity: String,
    /// What the spread represents.
    pub spread: String,
    /// What this map is and is not.
    pub notes: Vec<String>,
    pub spec: SweepSpec,
    pub environment: Environment,
    /// Axis values, m. Point `i = ((ia * nz + iz) * ny + iy) * nx + ix`, with `ia` the
    /// cloud-age index (always 0 without a cloud-age axis).
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub z: Vec<f64>,
    /// Cloud ages at release start, s (version 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud_age_s: Option<Vec<f64>>,
    /// Per point: release height below the `miller2024uav` 105 m UAV ignition limit.
    pub below_uav_ignition_limit: Vec<bool>,
    pub metrics: BTreeMap<String, MetricField>,
}

/// SplitMix64 finaliser, used to derive independent seeds.
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Metric names, in the order of [`RunMetrics`]. V1 metrics are `None` in a V0 sweep.
pub const METRICS: &[&str] = &[
    "frac_ingested",
    "fate.in_updraft",
    "fate.detrained_aloft",
    "fate.detrained_below_base",
    "fate.missed_below_base",
    "fate.missed_aloft",
    "frac_reached_window",
    "time_to_window_p50_s",
    "time_in_window_p50_s",
    "agi.activated_in_window.o24",
    "agi.activated_in_window.m25",
    "agi.activated_total.o24",
    "agi.activated_total.m25",
    "agi.frac_total_extrapolated",
    "agi.ice_nuclei.per_gram_emitted",
    "agi.ice_nuclei.peak_per_litre",
    "agi.ice_nuclei.mean_per_litre",
    "aerosol.peak_per_cm3",
    "aerosol.mean_per_cm3",
    "ccn.frac_entered_cloud",
    "ccn.at_entry_p50_per_cm3",
    "ccn.at_entry_p90_per_cm3",
    "lifecycle.frac_ingested_first_half_life",
    "lifecycle.share_of_ingested_in_first_half_life",
    "sinks.flank",
    "sinks.anvil",
    "sinks.downdraft",
    "sinks.outflow",
    "sinks.ever_in_downdraft",
];

/// The metrics of one run, in the order of [`METRICS`].
pub fn metrics_of(s: &Summary) -> RunMetrics {
    let v1 = s.v1.as_ref();
    let agi = v1.and_then(|v| v.agi.as_ref());
    let ice = agi.and_then(|a| a.ice_nuclei.as_ref());
    vec![
        Some(s.frac_ingested),
        Some(s.fate.in_updraft),
        Some(s.fate.detrained_aloft),
        Some(s.fate.detrained_below_base),
        Some(s.fate.missed_below_base),
        Some(s.fate.missed_aloft),
        v1.map(|v| v.frac_reached_window),
        v1.and_then(|v| v.time_to_window_s.map(|q| q.p50)),
        v1.and_then(|v| v.time_in_window_s.map(|q| q.p50)),
        agi.map(|a| a.activated_in_window.o24),
        agi.map(|a| a.activated_in_window.m25),
        agi.map(|a| a.activated_total.o24),
        agi.map(|a| a.activated_total.m25),
        agi.map(|a| a.frac_total_extrapolated),
        ice.map(|n| n.per_gram_emitted),
        ice.map(|n| n.peak_per_litre),
        ice.map(|n| n.mean_per_litre),
        s.aerosol.as_ref().map(|a| a.peak_per_cm3),
        s.aerosol.as_ref().map(|a| a.mean_per_cm3),
        s.ccn_increment.as_ref().map(|c| c.frac_entered_cloud),
        s.ccn_increment
            .as_ref()
            .and_then(|c| c.at_entry_per_cm3.map(|q| q.p50)),
        s.ccn_increment
            .as_ref()
            .and_then(|c| c.at_entry_per_cm3.map(|q| q.p90)),
        s.lifecycle
            .as_ref()
            .map(|l| l.frac_ingested_first_half_life),
        s.lifecycle
            .as_ref()
            .map(|l| l.share_of_ingested_in_first_half_life),
        Some(s.sinks.flank),
        Some(s.sinks.anvil),
        s.sinks.downdraft,
        s.sinks.outflow,
        s.sinks.ever_in_downdraft,
    ]
}

impl SweepSpec {
    /// The caveats a map carries, for its agent and flare type.
    fn notes(&self) -> Vec<String> {
        let mut notes: Vec<String> = vec![
            "Model output from a prescribed storm: delivery and activation only; no rain, not a release recommendation.".into(),
            "Positions are relative to the storm centre at release start (t = 0).".into(),
        ];
        notes.insert(1, if self.base.storm.lifecycle.is_some() {
            "The updraft follows a prescribed life cycle (a trapezoid in cloud age whose shape is assumed); cloud age at release start is the map's age axis.".into()
        } else {
            "The storm is steady, so release time and cloud age are not dimensions of this map.".into()
        });
        let flare = self
            .base
            .source
            .flare
            .as_deref()
            .and_then(crate::flares::find);
        match self.base.source.agent {
            Agent::Agi => {
                notes.push("Activation is reported under two schemes (O24 laboratory, M25 field) that differ by one to two orders of magnitude.".into());
                notes.push(if flare.is_some_and(|f| f.ice_yield_formulation) {
                    "Ice-nucleus numbers use a cloud-chamber yield measured for this pyrotechnic formulation (ICE); concentrations ignore growth, fallout, and activation time, and depend on the cell size.".into()
                } else {
                    "Ice-nucleus numbers use a cloud-chamber yield measured for one pyrotechnic formulation (ICE), transferred to the configured flare; concentrations ignore growth, fallout, and activation time, and depend on the cell size.".into()
                });
            }
            Agent::Hygroscopic => {
                notes.push("Hygroscopic: flare particles are a passive dry tracer. The CCN increment is their concentration where they enter cloud base in the updraft; no droplet activation, growth, or rain is computed, and the numbers depend on the counting-cube size.".into());
            }
        }
        notes
    }

    pub fn from_json(s: &str) -> Result<Self, ConfigError> {
        let spec: SweepSpec = serde_json::from_str(s).map_err(|e| ConfigError(e.to_string()))?;
        spec.validate()?;
        Ok(spec)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        let bad = |m: &str| Err(ConfigError(m.to_string()));
        self.base.validate()?;
        for (name, a) in [("x", &self.x), ("y", &self.y), ("z", &self.z)] {
            if a.count == 0 || !a.start.is_finite() || !a.stop.is_finite() {
                return bad(&format!("axis {name} needs count >= 1 and finite ends"));
            }
        }
        if self.z.start.min(self.z.stop) < 0.0 {
            return bad("release heights must be non-negative");
        }
        if self.members == 0 {
            return bad("members must be at least 1");
        }
        if let Some(ages) = &self.cloud_age_s {
            if ages.is_empty() || ages.iter().any(|a| !a.is_finite()) {
                return bad("cloud_age_s needs at least one finite age");
            }
            if self.base.storm.lifecycle.is_none() {
                return bad("cloud_age_s needs base.storm.lifecycle");
            }
        }
        let p = &self.perturb;
        for (name, r) in [
            ("w_max", p.w_max),
            ("updraft_radius", p.updraft_radius),
            ("wind", p.wind),
            ("diffusion", p.diffusion),
        ] {
            if let Some([lo, hi]) = r {
                if !(lo.is_finite() && hi.is_finite() && lo > 0.0 && lo <= hi) {
                    return bad(&format!(
                        "perturb.{name} must be [lo, hi] with 0 < lo <= hi"
                    ));
                }
            }
        }
        // Every member configuration must itself be valid (for example a perturbed
        // updraft radius must stay positive).
        for m in 0..self.members {
            self.member_config(m).validate()?;
        }
        Ok(())
    }

    pub fn shape(&self) -> [usize; 3] {
        [self.x.count, self.y.count, self.z.count]
    }

    /// Cloud ages on the age axis (1 without one).
    pub fn n_ages(&self) -> usize {
        self.cloud_age_s.as_ref().map_or(1, Vec::len)
    }

    pub fn n_points(&self) -> usize {
        self.x.count * self.y.count * self.z.count * self.n_ages()
    }

    /// Cloud age at release start for point `i`, when the spec has an age axis.
    pub fn age(&self, i: usize) -> Option<f64> {
        let per_age = self.x.count * self.y.count * self.z.count;
        self.cloud_age_s.as_ref().map(|a| a[i / per_age])
    }

    /// Release point `i`, storm-relative, in the order `i = ((ia * nz + iz) * ny + iy) * nx + ix`.
    pub fn point(&self, i: usize) -> Vec3 {
        let [nx, ny, nz] = self.shape();
        let i = i % (nx * ny * nz);
        let (ix, iy, iz) = (i % nx, (i / nx) % ny, i / (nx * ny));
        [
            self.x.values()[ix],
            self.y.values()[iy],
            self.z.values()[iz],
        ]
    }

    /// The base configuration with member `m`'s perturbations applied.
    pub fn member_config(&self, m: usize) -> Config {
        let mut cfg = self.base.clone();
        let p = &self.perturb;
        if p.is_empty() {
            return cfg;
        }
        let mut rng = Rng::new(mix(self.base.seed ^ mix(0xA11CE ^ m as u64)));
        // Draw every factor in a fixed order, used or not, so adding one perturbation
        // does not shift the others.
        let mut draw = |r: Option<[f64; 2]>| {
            let u = rng.uniform();
            r.map(|[lo, hi]| lo + (hi - lo) * u)
        };
        let (fw, fr, fv, fd) = (
            draw(p.w_max),
            draw(p.updraft_radius),
            draw(p.wind),
            draw(p.diffusion),
        );
        if let Some(f) = fw {
            cfg.storm.w_max *= f;
        }
        if let Some(f) = fr {
            cfg.storm.updraft_radius *= f;
        }
        if let Some(f) = fv {
            for l in &mut cfg.wind {
                l.u *= f;
                l.v *= f;
            }
            cfg.storm.motion = [cfg.storm.motion[0] * f, cfg.storm.motion[1] * f];
        }
        if let Some(f) = fd {
            cfg.diffusion.k_h *= f;
            cfg.diffusion.k_v *= f;
            if let Some(levels) = &mut cfg.diffusion.k_v_profile {
                for l in levels {
                    l.k *= f;
                }
            }
        }
        cfg
    }

    /// The configuration of the run at point `i`, member `m`. The release position is the
    /// storm-relative point plus the storm centre at t = 0, in the ground frame.
    pub fn run_config(&self, i: usize, m: usize) -> Config {
        let mut cfg = self.member_config(m);
        let [px, py, pz] = self.point(i);
        let c = cfg.storm.center;
        cfg.source.position = [c[0] + px, c[1] + py, pz];
        if let (Some(age), Some(l)) = (self.age(i), cfg.storm.lifecycle.as_mut()) {
            l.age_at_start_s = age;
        }
        cfg.seed = mix(self.base.seed ^ mix((m as u64) << 32 | i as u64)) >> 11; // < 2^53
        cfg
    }

    /// Run point `i`, member `m` to the end and return its metrics.
    pub fn run(&self, i: usize, m: usize) -> Result<RunMetrics, ConfigError> {
        let mut sim = Sim::new(self.run_config(i, m))?;
        sim.run();
        Ok(metrics_of(&sim.summary()))
    }

    /// Diagnostics of the base environment and the severe screen's verdict.
    pub fn environment(&self) -> Result<Environment, ConfigError> {
        let probe = {
            let mut c = self.base.clone();
            c.particles = 1;
            Sim::new(c)?
        };
        let shear = self.base.bulk_shear_m_s(0.0, 6000.0);
        let cape = probe.thermo().map(|t| t.cape_j_kg());
        let lcl = probe.thermo().map(|t| t.lcl_m());
        let screen = match &self.severe_screen {
            None => "not set".to_string(),
            Some(s) => {
                let mut why = Vec::new();
                if let (Some(max), Some(c)) = (s.max_cape_j_kg, cape) {
                    if c > max {
                        why.push(format!("CAPE {c:.0} J/kg > {max}"));
                    }
                }
                if let Some(max) = s.max_bulk_shear_0_6km_m_s {
                    if shear > max {
                        why.push(format!("0-6 km shear {shear:.1} m/s > {max}"));
                    }
                }
                if why.is_empty() {
                    "passed".to_string()
                } else {
                    format!("exceeded: {}", why.join("; "))
                }
            }
        };
        Ok(Environment {
            bulk_shear_0_6km_m_s: shear,
            cape_j_kg: cape,
            lcl_m: lcl,
            severe_screen: screen,
        })
    }

    /// Assemble the map from every run's metrics, indexed `results[i * members + m]`.
    pub fn assemble(&self, results: &[RunMetrics]) -> Result<ResponseMap, ConfigError> {
        let (np, nm) = (self.n_points(), self.members);
        if results.len() != np * nm {
            return Err(ConfigError(format!(
                "expected {} runs, got {}",
                np * nm,
                results.len()
            )));
        }
        let mut metrics = BTreeMap::new();
        for (k, name) in METRICS.iter().enumerate() {
            let mut f = MetricField {
                mean: Vec::with_capacity(np),
                sd: Vec::with_capacity(np),
                min: Vec::with_capacity(np),
                max: Vec::with_capacity(np),
                n: Vec::with_capacity(np),
            };
            for i in 0..np {
                let vals: Vec<f64> = (0..nm)
                    .filter_map(|m| results[i * nm + m][k])
                    .filter(|v| v.is_finite())
                    .collect();
                let n = vals.len();
                f.n.push(n as u32);
                if n == 0 {
                    f.mean.push(None);
                    f.sd.push(None);
                    f.min.push(None);
                    f.max.push(None);
                    continue;
                }
                let mean = vals.iter().sum::<f64>() / n as f64;
                let sd = if n > 1 {
                    (vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt()
                } else {
                    0.0
                };
                f.mean.push(Some(mean));
                f.sd.push(Some(sd));
                f.min.push(vals.iter().copied().reduce(f64::min));
                f.max.push(vals.iter().copied().reduce(f64::max));
            }
            if f.n.iter().any(|&n| n > 0) {
                metrics.insert(name.to_string(), f);
            }
        }
        let spread = if self.perturb.is_empty() {
            "particle sampling only (members differ only in seed)"
        } else {
            "particle sampling and the storm/wind/diffusion perturbations in spec.perturb"
        };
        Ok(ResponseMap {
            format: MAP_FORMAT.to_string(),
            version: if self.cloud_age_s.is_some() {
                MAP_VERSION_WITH_AGES
            } else {
                MAP_VERSION
            },
            engine_version: env!("CARGO_PKG_VERSION").to_string(),
            fidelity: self.base.fidelity().to_string(),
            spread: spread.to_string(),
            notes: self.notes(),
            spec: self.clone(),
            environment: self.environment()?,
            x: self.x.values(),
            y: self.y.values(),
            z: self.z.values(),
            cloud_age_s: self.cloud_age_s.clone(),
            below_uav_ignition_limit: (0..np)
                .map(|i| self.point(i)[2] < UAV_IGNITION_LIMIT_M)
                .collect(),
            metrics,
        })
    }

    /// Run every point and member in order on this thread. `sim-cli` parallelises the same work.
    pub fn run_all(&self) -> Result<ResponseMap, ConfigError> {
        let mut results = Vec::with_capacity(self.n_points() * self.members);
        for i in 0..self.n_points() {
            for m in 0..self.members {
                results.push(self.run(i, m)?);
            }
        }
        self.assemble(&results)
    }
}
