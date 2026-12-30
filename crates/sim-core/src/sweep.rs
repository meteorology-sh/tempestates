//! Release-position response map (plan §4, WP 4).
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
    config::{Agent, Config, ConfigError, WindLevel},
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

/// Perturbations drawn once per member. The four factors are multiplicative, each drawn
/// uniformly from `[lo, hi]`; the two offsets are additive. Absent means no perturbation.
/// These ranges are inputs; none has a sourced default.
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
    /// Scales `k_h`, `k_h_cloud`, `k_v`, and every level of `k_v_profile` together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diffusion: Option<[f64; 2]>,
    /// Adds one vector, uniform in a disc of this radius (m/s), to every wind level. The
    /// storm motion is not changed: it stands for an observed (tracked) cell motion, and
    /// the error is in the model wind around it. The rms of the added vector is
    /// radius / √2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wind_offset_m_s: Option<f64>,
    /// Moves the release by `[horizontal, vertical]` m: horizontally uniform in a disc of
    /// the first radius, vertically uniform in ± the second. One offset per member, shared
    /// by every release of that member (a systematic error, such as an unrecorded altitude).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_offset_m: Option<[f64; 2]>,
    /// Adds one vector, uniform in a disc of this radius (m/s), to the storm motion: the
    /// error of a cell motion read from radar. The wind is not changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion_offset_m_s: Option<f64>,
}

impl Perturbations {
    pub fn is_empty(&self) -> bool {
        self.w_max.is_none()
            && self.updraft_radius.is_none()
            && self.wind.is_none()
            && self.diffusion.is_none()
            && self.wind_offset_m_s.is_none()
            && self.release_offset_m.is_none()
            && self.motion_offset_m_s.is_none()
    }

    /// Check the ranges.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let bad = |m: String| Err(ConfigError(m));
        for (name, r) in [
            ("w_max", self.w_max),
            ("updraft_radius", self.updraft_radius),
            ("wind", self.wind),
            ("diffusion", self.diffusion),
        ] {
            if let Some([lo, hi]) = r {
                if !(lo.is_finite() && hi.is_finite() && lo > 0.0 && lo <= hi) {
                    return bad(format!("perturb.{name} must be [lo, hi] with 0 < lo <= hi"));
                }
            }
        }
        for (name, r) in [
            ("wind_offset_m_s", self.wind_offset_m_s),
            ("motion_offset_m_s", self.motion_offset_m_s),
        ] {
            if let Some(r) = r {
                if !(r.is_finite() && r >= 0.0) {
                    return bad(format!("perturb.{name} must be a radius >= 0"));
                }
            }
        }
        if let Some([h, v]) = self.release_offset_m {
            if !(h.is_finite() && v.is_finite() && h >= 0.0 && v >= 0.0) {
                return bad("perturb.release_offset_m must be [horizontal, vertical] >= 0".into());
            }
        }
        Ok(())
    }
}

/// What one member drew. Factors are 1 and offsets 0 where a perturbation is absent.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemberDraw {
    pub w_max: f64,
    pub updraft_radius: f64,
    pub wind: f64,
    pub diffusion: f64,
    /// Added to every wind level (east, north), m/s.
    pub wind_offset_m_s: [f64; 2],
    /// Added to every release position (east, north, up), m.
    pub release_offset_m: [f64; 3],
    /// Added to the storm motion (east, north), m/s.
    #[serde(default, skip_serializing_if = "is_zero2")]
    pub motion_offset_m_s: [f64; 2],
}

fn is_zero2(v: &[f64; 2]) -> bool {
    v[0] == 0.0 && v[1] == 0.0
}

/// `base` with member `m`'s perturbations applied (all but the release offset, which the
/// caller adds to its release positions), and what was drawn. The draws depend only on
/// `base.seed`, `m`, and the order below. An updraft that pulses is in another part of its
/// pulse in every member: nobody knows when the next one comes. The golden ratio spreads any
/// number of members evenly over the period, and member 0 keeps the base's phase.
pub fn perturb_member(base: &Config, p: &Perturbations, m: usize) -> (Config, MemberDraw) {
    let mut cfg = base.clone();
    if let Some(p) = &mut cfg.storm.pulses {
        const GOLDEN: f64 = 0.618_033_988_749_894_9;
        p.phase = (p.phase + m as f64 * GOLDEN).fract();
    }
    let mut d = MemberDraw {
        w_max: 1.0,
        updraft_radius: 1.0,
        wind: 1.0,
        diffusion: 1.0,
        wind_offset_m_s: [0.0, 0.0],
        release_offset_m: [0.0, 0.0, 0.0],
        motion_offset_m_s: [0.0, 0.0],
    };
    if p.is_empty() {
        return (cfg, d);
    }
    let mut rng = Rng::new(mix(base.seed ^ mix(0xA11CE ^ m as u64)));
    // Draw every value in a fixed order, used or not, so adding a perturbation does not
    // shift the others. New perturbations are appended after the existing draws.
    let mut u = || rng.uniform();
    let (u_w, u_r, u_v, u_d) = (u(), u(), u(), u());
    let (u_or, u_oa, u_rr, u_ra, u_rz) = (u(), u(), u(), u(), u());
    let (u_mr, u_ma) = (u(), u());
    let factor = |r: Option<[f64; 2]>, u: f64| r.map_or(1.0, |[lo, hi]| lo + (hi - lo) * u);
    d.w_max = factor(p.w_max, u_w);
    d.updraft_radius = factor(p.updraft_radius, u_r);
    d.wind = factor(p.wind, u_v);
    d.diffusion = factor(p.diffusion, u_d);
    // Uniform in a disc: radius r·√u, angle 2πu.
    let disc = |r: f64, ur: f64, ua: f64| {
        let (s, c) = (
            libm::sin(std::f64::consts::TAU * ua),
            libm::cos(std::f64::consts::TAU * ua),
        );
        let rho = r * libm::sqrt(ur);
        [rho * c, rho * s]
    };
    if let Some(r) = p.wind_offset_m_s {
        d.wind_offset_m_s = disc(r, u_or, u_oa);
    }
    if let Some([h, v]) = p.release_offset_m {
        let [dx, dy] = disc(h, u_rr, u_ra);
        d.release_offset_m = [dx, dy, v * (2.0 * u_rz - 1.0)];
    }
    if let Some(r) = p.motion_offset_m_s {
        d.motion_offset_m_s = disc(r, u_mr, u_ma);
    }
    if p.w_max.is_some() {
        cfg.storm.w_max *= d.w_max;
    }
    if p.updraft_radius.is_some() {
        cfg.storm.updraft_radius *= d.updraft_radius;
    }
    if p.wind.is_some() {
        for l in &mut cfg.wind {
            l.u *= d.wind;
            l.v *= d.wind;
        }
        cfg.storm.motion = [cfg.storm.motion[0] * d.wind, cfg.storm.motion[1] * d.wind];
    }
    if p.diffusion.is_some() {
        let f = d.diffusion;
        cfg.diffusion.k_h *= f;
        cfg.diffusion.k_h_cloud = cfg.diffusion.k_h_cloud.map(|k| k * f);
        cfg.diffusion.k_v *= f;
        if let Some(levels) = &mut cfg.diffusion.k_v_profile {
            for l in levels {
                l.k *= f;
            }
        }
    }
    if p.wind_offset_m_s.is_some() {
        let [du, dv] = d.wind_offset_m_s;
        for l in &mut cfg.wind {
            l.u += du;
            l.v += dv;
        }
    }
    if p.motion_offset_m_s.is_some() {
        let [du, dv] = d.motion_offset_m_s;
        cfg.storm.motion = [cfg.storm.motion[0] + du, cfg.storm.motion[1] + dv];
    }
    (cfg, d)
}

/// Optional screen for severe or hail-capable environments (plan §9). There are no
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

/// The wind of one real day and the storm motion that goes with it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindCase {
    pub wind: Vec<WindLevel>,
    /// Storm motion (east, north), m/s.
    pub motion: [f64; 2],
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
    /// Winds to average over. Member `m` replaces the base's wind and storm motion with
    /// case `m mod n`; the rest of the storm stays the base's. A drone that follows the
    /// base storm (same horizontal velocity) follows each case's storm. Empty: the base's
    /// wind in every member.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub winds: Vec<WindCase>,
    #[serde(default, skip_serializing_if = "Perturbations::is_empty")]
    pub perturb: Perturbations,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severe_screen: Option<SevereScreen>,
    /// Cloud ages at release start, s (plan §4: "at a few cloud-age times"). Each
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
    /// For each of [`OBJECTIVES`] the map defines, every member's value at every point,
    /// `[point][member]`, stored as 32-bit floats, so a reader can rank release points within
    /// one storm realisation. The `near_best.*` metrics are computed from these values.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub member_values: BTreeMap<String, Vec<Vec<Option<f32>>>>,
}

/// Delivery objectives that release points are ranked by, within each member and cloud age,
/// and whether a smaller value is better. The half-delivery time is the main one: it rewards
/// both how much of the flare reaches the window and how soon. Activation is not an
/// objective: under both schemes it rises with how cold the agent gets, past the window.
pub const OBJECTIVES: &[(&str, bool)] = &[
    ("time_to_half_in_window_s", true),
    ("frac_reached_window", false),
    ("frac_ingested", false),
    ("lifecycle.frac_ingested_first_half_life", false),
];

/// A point is near the best when it delivers at least this share of what the best point of
/// the same member (storm realisation) and cloud age delivers; for a time, when it takes at
/// most the best time divided by this share.
pub const NEAR_BEST: f64 = 0.9;

/// Near-best indicators from member values (`[point][member]`) on a grid of `per_age`
/// points per cloud age. For each point and member: `Some(true)` when the value is at least
/// `share` of the best value of that member and age (with `smaller_is_better`, at most the
/// best divided by `share`; a missing time never is); `None` when no point of that member
/// and age delivers anything.
pub fn near_best(
    values: &[Vec<Option<f32>>],
    per_age: usize,
    members: usize,
    share: f64,
    smaller_is_better: bool,
) -> Vec<Vec<Option<bool>>> {
    let mut out = vec![vec![None; members]; values.len()];
    for start in (0..values.len()).step_by(per_age.max(1)) {
        let slice = start..(start + per_age).min(values.len());
        for m in 0..members {
            let vals = slice
                .clone()
                .filter_map(|i| values[i][m])
                .map(f64::from)
                .filter(|v| v.is_finite());
            if smaller_is_better {
                let Some(best) = vals.filter(|&v| v > 0.0).reduce(f64::min) else {
                    continue;
                };
                for i in slice.clone() {
                    out[i][m] = Some(values[i][m].is_some_and(|v| f64::from(v) <= best / share));
                }
            } else {
                let best = vals.fold(0.0_f64, f64::max);
                if best <= 0.0 {
                    continue;
                }
                for i in slice.clone() {
                    let v = values[i][m].map_or(0.0, f64::from);
                    out[i][m] = Some(v >= share * best);
                }
            }
        }
    }
    out
}

/// SplitMix64 finaliser, used to derive independent seeds.
pub(crate) fn mix(mut z: u64) -> u64 {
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
    "time_to_half_in_window_s",
    "w_at_release_m_s",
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
        v1.and_then(|v| v.time_to_half_in_window_s),
        Some(s.w_at_release_m_s),
    ]
}

impl SweepSpec {
    /// The caveats a map carries, for its agent and flare type.
    fn notes(&self) -> Vec<String> {
        let mut notes: Vec<String> = vec![
            "Model output from a prescribed storm. Outputs: agent delivery to the seeding window and ice-nucleation activation; ice growth and precipitation are outside the simulation. The release-point ranking holds within this model and is provisional until it is checked against real storms.".into(),
            "Positions are relative to the storm centre at release start (t = 0).".into(),
        ];
        notes.insert(1, if self.base.storm.lifecycle.is_some() {
            "The updraft follows a prescribed life cycle (a trapezoid in cloud age whose shape is assumed); cloud age at release start is the map's age axis.".into()
        } else if self.base.storm.pulses.is_some() {
            "The storm neither grows nor decays: every point of this map shares one release time and cloud age.".into()
        } else {
            "The storm is steady: every point of this map shares one release time and cloud age.".into()
        });
        if let Some(p) = &self.base.storm.pulses {
            notes.insert(2, format!("The updraft comes in pulses, one every {:.0} s, and falls to {:.0} % of its peak between two of them. The members start at different moments of a pulse, spread evenly over it.", p.period_s, p.lull * 100.0));
        }
        if !self.winds.is_empty() {
            notes.push(format!("Member m runs in wind m mod {} of spec.winds, with that case's storm motion. The environment fields are the base's.", self.winds.len()));
        }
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
                    "Ice-nucleus numbers use a cloud-chamber yield measured for this pyrotechnic formulation (ICE); concentrations are upper bounds (growth, fallout, and activation time set to zero) and depend on the cell size.".into()
                } else {
                    "Ice-nucleus numbers use a cloud-chamber yield measured for one pyrotechnic formulation (ICE), transferred to the configured flare; concentrations are upper bounds (growth, fallout, and activation time set to zero) and depend on the cell size.".into()
                });
            }
            Agent::Hygroscopic => {
                notes.push("Hygroscopic: flare particles are a passive dry tracer. The CCN increment is their concentration where they enter cloud base in the updraft; droplet activation, growth, and rain are outside the simulation, and the numbers depend on the counting-cube size.".into());
            }
        }
        notes.push(format!("near_best.*: the share of storm realisations (members) in which releasing at this point does at least {:.0} % as well as the best point of the same realisation and cloud age (for the half-delivery time, takes at most 1/{:.1} of the best time). member_values holds every member's value, so a reader can rank with another threshold.", NEAR_BEST * 100.0, NEAR_BEST));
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
        if !self.winds.is_empty() && self.members < self.winds.len() {
            return bad("members must be at least the number of winds");
        }
        self.perturb.validate()?;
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

    /// The base configuration in member `m`'s wind.
    fn member_base(&self, m: usize) -> Config {
        let mut cfg = self.base.clone();
        if !self.winds.is_empty() {
            let case = &self.winds[m % self.winds.len()];
            let v = &mut cfg.source.platform_velocity;
            if [v[0], v[1]] == cfg.storm.motion {
                [v[0], v[1]] = case.motion;
            }
            cfg.storm.motion = case.motion;
            cfg.wind = case.wind.clone();
        }
        cfg
    }

    /// The base configuration with member `m`'s wind and perturbations applied (the
    /// release offset is added in [`Self::run_config`]).
    pub fn member_config(&self, m: usize) -> Config {
        perturb_member(&self.member_base(m), &self.perturb, m).0
    }

    /// The configuration of the run at point `i`, member `m`. `source.position` is
    /// relative to the storm centre at t = 0 (the engine adds the centre), so it is the
    /// grid point itself.
    pub fn run_config(&self, i: usize, m: usize) -> Config {
        let (mut cfg, d) = perturb_member(&self.member_base(m), &self.perturb, m);
        let [px, py, pz] = self.point(i);
        let o = d.release_offset_m;
        cfg.source.position = [px + o[0], py + o[1], (pz + o[2]).max(0.0)];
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
        environment_of(&self.base, self.severe_screen.as_ref())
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
        // Member values of the objectives, and the near-best shares computed from them.
        let mut member_values = BTreeMap::new();
        for &(name, smaller) in OBJECTIVES {
            let Some(k) = METRICS.iter().position(|m| *m == name) else {
                continue;
            };
            let values: Vec<Vec<Option<f32>>> = (0..np)
                .map(|i| {
                    (0..nm)
                        .map(|m| {
                            results[i * nm + m][k]
                                .filter(|v| v.is_finite())
                                .map(|v| v as f32)
                        })
                        .collect()
                })
                .collect();
            if !values.iter().flatten().any(Option::is_some) {
                continue;
            }
            let near = near_best(&values, np / self.n_ages(), nm, NEAR_BEST, smaller);
            let mut f = MetricField {
                mean: Vec::with_capacity(np),
                sd: Vec::with_capacity(np),
                min: Vec::with_capacity(np),
                max: Vec::with_capacity(np),
                n: Vec::with_capacity(np),
            };
            for row in &near {
                let vals: Vec<f64> = row
                    .iter()
                    .flatten()
                    .map(|&b| f64::from(u8::from(b)))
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
            metrics.insert(format!("near_best.{name}"), f);
            member_values.insert(name.to_string(), values);
        }
        let pulses = self.base.storm.pulses.is_some();
        let spread = match (self.winds.is_empty(), self.perturb.is_empty()) {
            (true, true) if pulses && nm > 1 => "particle sampling and the moment of the pulse",
            (true, true) => "particle sampling only (members differ only in seed)",
            (true, false) => {
                "particle sampling and the storm/wind/diffusion perturbations in spec.perturb"
            }
            (false, true) => "particle sampling and the winds in spec.winds",
            (false, false) => {
                "particle sampling, the winds in spec.winds and the perturbations in spec.perturb"
            }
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
            member_values,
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

/// A sweep computed in steps, so a caller can show progress between them (the browser's
/// release map). The map is the same for any step size and thread count, and equals
/// [`SweepSpec::run_all`].
pub struct SweepJob {
    spec: SweepSpec,
    results: Vec<RunMetrics>,
    map: Option<ResponseMap>,
}

impl SweepJob {
    pub fn new(spec: SweepSpec) -> Result<Self, ConfigError> {
        spec.validate()?;
        Ok(SweepJob {
            spec,
            results: Vec::new(),
            map: None,
        })
    }

    pub fn spec(&self) -> &SweepSpec {
        &self.spec
    }

    fn total(&self) -> usize {
        self.spec.n_points() * self.spec.members
    }

    /// Run up to `n` more runs (in parallel with the `parallel` feature). Returns whether
    /// the map is ready.
    pub fn advance(&mut self, n: usize) -> Result<bool, ConfigError> {
        if self.map.is_some() {
            return Ok(true);
        }
        let start = self.results.len();
        let end = (start + n.max(1)).min(self.total());
        let spec = &self.spec;
        let nm = spec.members;
        let batch = run_batch(start..end, |k| spec.run(k / nm, k % nm))?;
        self.results.extend(batch);
        if self.results.len() == self.total() {
            self.map = Some(self.spec.assemble(&self.results)?);
        }
        Ok(self.map.is_some())
    }

    /// Share of the runs done, in [0, 1].
    pub fn progress(&self) -> f64 {
        if self.map.is_some() {
            1.0
        } else {
            (self.results.len() as f64 / self.total() as f64).min(0.999)
        }
    }

    pub fn map(&self) -> Option<&ResponseMap> {
        self.map.as_ref()
    }
}

/// Run `f` over a range of run indices, on rayon's pool with the `parallel` feature.
pub(crate) fn run_batch(
    range: std::ops::Range<usize>,
    f: impl Fn(usize) -> Result<RunMetrics, ConfigError> + Sync + Send,
) -> Result<Vec<RunMetrics>, ConfigError> {
    #[cfg(feature = "parallel")]
    {
        use rayon::prelude::*;
        range.into_par_iter().map(f).collect()
    }
    #[cfg(not(feature = "parallel"))]
    {
        range.map(f).collect()
    }
}

/// Diagnostics of an environment (`base` with its sounding) and the severe screen's verdict.
pub fn environment_of(
    base: &Config,
    severe_screen: Option<&SevereScreen>,
) -> Result<Environment, ConfigError> {
    let probe = {
        let mut c = base.clone();
        c.particles = 1;
        Sim::new(c)?
    };
    let shear = base.bulk_shear_m_s(0.0, 6000.0);
    let cape = probe.thermo().map(|t| t.cape_j_kg());
    let lcl = probe.thermo().map(|t| t.lcl_m());
    let screen = match severe_screen {
        None => "unset".to_string(),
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
