//! The operator's answer (docs/EPIC-SIMPLIFY.md): where and when to light a flare under
//! one cell, at what altitude, and whether to fly.
//!
//! A [`Case`] (sounding, cell motion and stage, drone envelope, storm settings) becomes a
//! search sweep around the cell. Release points are ranked as in response maps, by the
//! time half the flare takes to reach the seeding window. The fastest point within the
//! drone's envelope is the answer. Its zone holds the points within [`NEAR_BEST`] of the
//! fastest in at least [`ZONE_SHARE`] of the storm variations. The answer and two
//! independent rules are then run again with more particles, for the comparison in the
//! Advanced section.
//!
//! [`Job`] runs the whole computation in steps, so a caller can report progress; with the
//! `parallel` feature each step runs its simulations on rayon's pool. The result is the
//! same for any step size and thread count.

use serde::{Deserialize, Serialize};

use crate::config::{Config, ConfigError};
use crate::flow::{Flow, KinematicStorm};
use crate::sim::Sim;
use crate::sweep::{
    metrics_of, mix, near_best, perturb_member, Axis, Perturbations, ResponseMap, RunMetrics,
    SevereScreen, SweepSpec, METRICS, NEAR_BEST, UAV_IGNITION_LIMIT_M,
};
use crate::thermo::Thermo;

pub const CASE_FORMAT: &str = "tempestates-case";
pub const CASE_VERSION: u32 = 1;
pub const RECOMMENDATION_FORMAT: &str = "tempestates-recommendation";
pub const RECOMMENDATION_VERSION: u32 = 1;

/// Metres per foot.
pub const M_PER_FT: f64 = 0.3048;
/// Metres per second per knot.
pub const M_S_PER_KT: f64 = 1852.0 / 3600.0;
/// Default drone ceiling, ft above sea level: the floor of Class A airspace (decision D2).
pub const DEFAULT_CEILING_FT_MSL: f64 = 18_000.0;
/// Texas pilots light a flare in an updraft of at least 300 ft/min (`laroche2017texas`), m/s.
pub const TEXAS_IGNITION_W_M_S: f64 = 300.0 * M_PER_FT / 60.0;
/// Distance of the cloud-model rule's point ahead of the updraft along the cell motion, m:
/// the middle of the 1 to 2.5 km the CM1 check found (docs/research/VALIDATION.md).
pub const CLOUD_MODEL_RULE_M: f64 = 1750.0;
/// A grid point is in the zone when at least this share of the storm variations rate it
/// near their own best.
pub const ZONE_SHARE: f64 = 0.5;
/// Share of storm variations with their best point in the zone for high confidence (with
/// an independent rule's point in the zone too) and for medium confidence.
pub const HIGH_AGREEMENT: f64 = 0.8;
pub const MEDIUM_AGREEMENT: f64 = 0.5;

const EARTH_RADIUS_M: f64 = 6_371_008.8;
const OBJECTIVE: &str = "time_to_half_in_window_s";

/// The cell's stage, as the operator judges it from radar or by eye.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Growing,
    Mature,
    Decaying,
}

/// A position in degrees (WGS 84).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LatLon {
    pub lat: f64,
    pub lon: f64,
}

impl LatLon {
    /// The point `[east, north]` m from here, on a local flat-earth approximation (error
    /// well under 1 % within 20 km).
    pub fn offset(&self, en: [f64; 2]) -> LatLon {
        let k = 180.0 / std::f64::consts::PI / EARTH_RADIUS_M;
        LatLon {
            lat: self.lat + en[1] * k,
            lon: self.lon + en[0] * k / libm::cos(self.lat.to_radians()),
        }
    }

    /// `[east, north]` m from here to `p`, on the same approximation.
    pub fn to(&self, p: &LatLon) -> [f64; 2] {
        let k = std::f64::consts::PI / 180.0 * EARTH_RADIUS_M;
        [
            (p.lon - self.lon) * k * libm::cos(self.lat.to_radians()),
            (p.lat - self.lat) * k,
        ]
    }

    fn valid(&self) -> bool {
        (-90.0..=90.0).contains(&self.lat) && (-180.0..=180.0).contains(&self.lon)
    }
}

/// The target cell.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    /// The updraft's position now. Gives the release point in latitude and longitude, and
    /// with the drone's launch point, the range check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<LatLon>,
    /// Cell motion over the ground, m/s east and north, from the radar track.
    pub motion_m_s: [f64; 2],
    pub stage: Stage,
}

/// The drone's envelope.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drone {
    /// Highest release altitude, ft above sea level.
    #[serde(default = "default_ceiling")]
    pub ceiling_ft_msl: f64,
    /// Range from the launch point, km.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_km: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch: Option<LatLon>,
}

fn default_ceiling() -> f64 {
    DEFAULT_CEILING_FT_MSL
}

impl Default for Drone {
    fn default() -> Self {
        Drone {
            ceiling_ft_msl: DEFAULT_CEILING_FT_MSL,
            range_km: None,
            launch: None,
        }
    }
}

/// The search grid and ensemble. The defaults answer in seconds on a laptop (S2 in the epic).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Search {
    /// The grid spans ± this distance from the updraft centre, east and north, m.
    pub half_width_m: f64,
    /// Grid spacing, m.
    pub spacing_m: f64,
    /// Release heights: cloud base (or the drone's ceiling, if lower) and this many in
    /// all, `level_spacing_m` apart, down to the platform's lowest ignition height.
    pub levels: usize,
    pub level_spacing_m: f64,
    /// Storm variations.
    pub members: usize,
    /// Particles per search run.
    pub particles: usize,
    /// Particles per comparison run.
    pub check_particles: usize,
    /// Simulated time per run, s. A point counts as delivering when half the flare
    /// reaches the seeding window within it.
    pub duration_s: f64,
}

impl Default for Search {
    fn default() -> Self {
        Search {
            half_width_m: 4000.0,
            spacing_m: 1000.0,
            levels: 3,
            level_spacing_m: 500.0,
            members: 4,
            particles: 200,
            check_particles: 1000,
            duration_s: 1200.0,
        }
    }
}

/// One operator case: JSON in; a case reproduces its recommendation exactly.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub format: String,
    pub version: u32,
    /// Short name shown with the answer: the sounding's place, time, and source.
    pub name: String,
    /// Ground elevation at the cell, m above sea level.
    pub ground_elevation_m: f64,
    pub cell: Cell,
    #[serde(default)]
    pub drone: Drone,
    /// Sounding, wind, storm settings, diffusion, and flare (`source` agent, mass, burn).
    /// Must be layer V1. The cell motion replaces `storm.motion`; the search sets the
    /// release position, the platform velocity (moving with the cell), the particle count,
    /// and the duration.
    pub base: Config,
    /// How the storm varies over the ensemble. Every range is an input.
    #[serde(default, skip_serializing_if = "Perturbations::is_empty")]
    pub perturb: Perturbations,
    #[serde(default)]
    pub search: Search,
    /// The operator's severe-storm limits; exceeding one gives No-go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severe_limits: Option<SevereScreen>,
}

/// Go, Hold, or No-go (decision D5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Go,
    Hold,
    NoGo,
}

/// Median and range of a value over the storm variations that define it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spread {
    pub median: f64,
    pub min: f64,
    pub max: f64,
    /// Variations that define the value.
    pub n: usize,
    /// Variations run.
    pub of: usize,
}

impl Spread {
    fn of(values: &[Option<f64>]) -> Option<Spread> {
        let mut v: Vec<f64> = values.iter().flatten().copied().collect();
        if v.is_empty() {
            return None;
        }
        v.sort_by(f64::total_cmp);
        Some(Spread {
            median: median_sorted(&v),
            min: v[0],
            max: v[v.len() - 1],
            n: v.len(),
            of: values.len(),
        })
    }
}

fn median_sorted(v: &[f64]) -> f64 {
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    }
}

/// The release point.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    /// From the updraft centre now, m.
    pub east_m: f64,
    pub north_m: f64,
    pub agl_m: f64,
    pub msl_m: f64,
    pub distance_m: f64,
    /// Bearing from the updraft centre, degrees clockwise from north.
    pub bearing_deg: f64,
    /// Where the point lies relative to the cell's motion: `centre`, `ahead`, `behind`,
    /// `left_flank`, or `right_flank`.
    pub relation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<LatLon>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_launch_m: Option<f64>,
}

/// One guidance source in the model comparison.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Guidance {
    /// `plume_model`, `leading_edge_rule`, or `cloud_model_rule`.
    pub id: String,
    pub label: String,
    /// What the source is, in one sentence.
    pub rule: String,
    pub source: String,
    /// Release point (east and north of the updraft centre now, height above ground), m.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[f64; 3]>,
    /// Why the source has no point for this case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Within the drone's ceiling and range.
    pub reachable: bool,
    /// Time for half the flare to reach the seeding level, s, from the comparison runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_to_half_s: Option<Spread>,
    /// Share of the flare that reaches the seeding level, from the comparison runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share_reached: Option<Spread>,
    /// The point lies in a zone cell (plan view).
    pub in_zone: bool,
}

/// How far the answer holds across the storm variations.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Confidence {
    /// `high`, `medium`, or `low`.
    pub level: String,
    /// Storm variations run.
    pub members: usize,
    /// Variations with a delivering point.
    pub members_delivering: usize,
    /// Variations whose own fastest point lies in the zone.
    pub members_in_zone: usize,
    /// An independent rule's point lies in the zone.
    pub rule_in_zone: bool,
}

/// The sounding and environment behind the answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Setting {
    pub cloud_base_agl_m: f64,
    pub ceiling_agl_m: f64,
    pub ground_elevation_m: f64,
    pub cape_j_kg: Option<f64>,
    pub bulk_shear_0_6km_m_s: f64,
    /// `unset`, `passed`, or `exceeded: ...`.
    pub severe_screen: String,
    /// Seeding window `[cold, warm]`, °C.
    pub window_c: [f64; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sounding_source: Option<String>,
}

/// The search grid at the release level, for drawing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grid {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub z: Vec<f64>,
    /// Index into `z` of the release level.
    pub level: usize,
    /// Per point at the release level (x fastest): median half-delivery time over the
    /// variations, s, where at least half deliver.
    pub median_time_s: Vec<Option<f64>>,
    /// Per point at the release level: share of the storm variations that rate it near
    /// their own best.
    pub near_best_share: Vec<f64>,
    pub in_zone: Vec<bool>,
    pub reachable: Vec<bool>,
}

/// The sentences the answer screen shows, in plain language.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Text {
    pub decision: String,
    pub reason: String,
    pub location: String,
    pub altitude: String,
    pub when: String,
    pub effect: String,
    pub confidence: String,
    pub basis: String,
    pub why: Vec<String>,
}

/// The answer for one case.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recommendation {
    pub format: String,
    pub version: u32,
    pub engine_version: String,
    pub decision: Decision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<Release>,
    /// Zone grid points at the release level, `[east, north]` m from the updraft centre.
    pub zone: Vec<[f64; 2]>,
    /// Edge of the square each zone point stands for, m.
    pub zone_cell_m: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<Confidence>,
    /// The answer first, then the independent rules.
    pub guidance: Vec<Guidance>,
    /// Each variation's own fastest point (east, north, height), m.
    pub member_best: Vec<Option<[f64; 3]>>,
    pub setting: Setting,
    pub grid: Grid,
    pub text: Text,
    pub case: Case,
}

fn floor10(x: f64) -> f64 {
    (x / 10.0).floor() * 10.0
}

impl Case {
    /// Parse and validate a JSON case.
    pub fn from_json(s: &str) -> Result<Self, ConfigError> {
        let c: Case = serde_json::from_str(s).map_err(|e| ConfigError(e.to_string()))?;
        c.validate()?;
        Ok(c)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        let bad = |m: &str| Err(ConfigError(m.to_string()));
        if self.format != CASE_FORMAT || self.version != CASE_VERSION {
            return bad(&format!(
                "a case needs format {CASE_FORMAT} version {CASE_VERSION}"
            ));
        }
        self.base.validate()?;
        if self.base.thermo.is_none() {
            return bad("a case needs a sounding (base.thermo)");
        }
        if self.base.source.agent != crate::config::Agent::Agi {
            return bad("the answer is for silver iodide (agi) flares");
        }
        if !self.ground_elevation_m.is_finite() {
            return bad("ground_elevation_m must be finite");
        }
        if !self.cell.motion_m_s.iter().all(|v| v.is_finite()) {
            return bad("cell.motion_m_s must be finite");
        }
        for p in [&self.cell.position, &self.drone.launch]
            .into_iter()
            .flatten()
        {
            if !p.valid() {
                return bad("latitude must be within ±90° and longitude within ±180°");
            }
        }
        if !self.drone.ceiling_ft_msl.is_finite() {
            return bad("drone.ceiling_ft_msl must be finite");
        }
        if let Some(r) = self.drone.range_km {
            if !(r.is_finite() && r > 0.0) {
                return bad("drone.range_km must be positive");
            }
        }
        let s = &self.search;
        if !(s.half_width_m > 0.0 && s.spacing_m > 0.0 && s.spacing_m <= 2.0 * s.half_width_m) {
            return bad("search needs half_width_m > 0 and 0 < spacing_m <= 2 half_width_m");
        }
        if s.levels == 0 || s.level_spacing_m.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
        {
            return bad("search needs levels >= 1 and level_spacing_m > 0");
        }
        if s.members == 0 || s.particles == 0 || s.check_particles == 0 {
            return bad("search needs members, particles, and check_particles >= 1");
        }
        if s.duration_s.partial_cmp(&self.base.source.burn_duration)
            != Some(std::cmp::Ordering::Greater)
        {
            return bad("search.duration_s must exceed the flare's burn time");
        }
        self.perturb.validate()?;
        if self.levels().is_empty() {
            return bad(&format!(
                "The drone's ceiling is {} ft above ground here, below the lowest release height, \
                 {} ft ({UAV_IGNITION_LIMIT_M} m) above ground.",
                thousands(ft(self.ceiling_agl_m())),
                thousands(ft(UAV_IGNITION_LIMIT_M))
            ));
        }
        Ok(())
    }

    fn thermo(&self) -> Thermo {
        Thermo::new(
            self.base
                .thermo
                .as_ref()
                .expect("validated: a case has a sounding"),
        )
    }

    /// Cloud base (the sounding's lifting condensation level), m above ground.
    pub fn cloud_base_m(&self) -> f64 {
        self.thermo().lcl_m()
    }

    /// The drone's ceiling, m above ground.
    pub fn ceiling_agl_m(&self) -> f64 {
        self.drone.ceiling_ft_msl * M_PER_FT - self.ground_elevation_m
    }

    /// Release heights searched, m above ground, ascending: from cloud base (or the
    /// ceiling, if lower) down, no lower than the platform's lowest ignition height.
    pub fn levels(&self) -> Vec<f64> {
        let top = floor10(self.cloud_base_m().min(self.ceiling_agl_m()));
        let mut z: Vec<f64> = (0..self.search.levels)
            .map(|k| top - k as f64 * self.search.level_spacing_m)
            .filter(|&z| z >= UAV_IGNITION_LIMIT_M)
            .collect();
        z.reverse();
        z
    }

    /// The base configuration with the cell motion, a platform moving with the cell, and
    /// `particles` and the search duration.
    fn run_base(&self, particles: usize) -> Config {
        let mut b = self.base.clone();
        let [u, v] = self.cell.motion_m_s;
        b.storm.motion = [u, v];
        b.storm.center = [0.0, 0.0];
        b.source.platform_velocity = [u, v, 0.0];
        b.particles = particles;
        b.duration = self.search.duration_s;
        b
    }

    /// The search sweep.
    pub fn search_spec(&self) -> Result<SweepSpec, ConfigError> {
        self.validate()?;
        let s = &self.search;
        let n = ((2.0 * s.half_width_m / s.spacing_m).round() as usize).max(1) + 1;
        let across = Axis {
            start: -s.half_width_m,
            stop: s.half_width_m,
            count: n,
        };
        let z = self.levels();
        let spec = SweepSpec {
            base: self.run_base(s.particles),
            x: across,
            y: across,
            z: Axis {
                start: z[0],
                stop: z[z.len() - 1],
                count: z.len(),
            },
            members: s.members,
            perturb: self.perturb.clone(),
            severe_screen: self.severe_limits.clone(),
            cloud_age_s: None,
        };
        spec.validate()?;
        Ok(spec)
    }

    /// Distance from the drone's launch point to `[east, north]` of the updraft centre,
    /// m, when both positions are known.
    fn launch_distance(&self, en: [f64; 2]) -> Option<f64> {
        let (c, l) = (self.cell.position?, self.drone.launch?);
        let d = l.to(&c);
        Some((d[0] + en[0]).hypot(d[1] + en[1]))
    }

    fn reachable(&self, p: [f64; 3]) -> bool {
        let in_range = match (self.drone.range_km, self.launch_distance([p[0], p[1]])) {
            (Some(r), Some(d)) => d <= r * 1000.0,
            _ => true,
        };
        p[2] <= self.ceiling_agl_m() + 1e-6 && in_range
    }

    /// The independent rules' points (leading edge, cloud model), each with a note when
    /// it has none.
    fn rules(&self) -> Vec<Guidance> {
        let base = self.run_base(1);
        let zb = floor10(self.cloud_base_m());
        let [u, v] = self.cell.motion_m_s;
        let speed = u.hypot(v);
        let mut edge = Guidance {
            id: "leading_edge_rule".into(),
            label: "Leading-edge rule".into(),
            rule: "Texas pilots light a flare at cloud base on the updraft's leading edge, where \
                   they meet an updraft of at least 300 ft/min."
                .into(),
            source: "laroche2017texas".into(),
            position: None,
            note: None,
            reachable: false,
            time_to_half_s: None,
            share_reached: None,
            in_zone: false,
        };
        match leading_edge_release(&base) {
            Ok(p) => edge.position = Some(p),
            Err(e) => edge.note = Some(e),
        }
        let mut cloud = Guidance {
            id: "cloud_model_rule".into(),
            label: "Cloud-model rule".into(),
            rule: "In the cloud-model check on the Midland sounding, the fastest release was 1 to \
                   2.5 km ahead of the strongest cloud-base updraft; this point is 1.75 km ahead, \
                   at cloud base."
                .into(),
            source: "CM1 check, Midland 2025-08-04 (docs/research/VALIDATION.md)".into(),
            position: None,
            note: None,
            reachable: false,
            time_to_half_s: None,
            share_reached: None,
            in_zone: false,
        };
        if speed > 0.0 {
            let k = CLOUD_MODEL_RULE_M / speed;
            cloud.position = Some([(k * u).round(), (k * v).round(), zb]);
        } else {
            cloud.note = Some("The cell is stationary: \"ahead\" needs a cell motion.".into());
        }
        let mut out = vec![edge, cloud];
        for g in &mut out {
            if let Some(p) = g.position {
                g.reachable = self.reachable(p);
                if !g.reachable {
                    g.note = Some("Outside the drone's ceiling or range.".into());
                }
            }
        }
        out
    }

    /// The configuration of comparison run `k` (point `k / members`, member `k % members`).
    fn check_config(&self, points: &[[f64; 3]], k: usize) -> Config {
        let nm = self.search.members;
        let (i, m) = (k / nm, k % nm);
        let (mut cfg, d) = perturb_member(
            &self.run_base(self.search.check_particles),
            &self.perturb,
            m,
        );
        let [px, py, pz] = points[i];
        let o = d.release_offset_m;
        cfg.source.position = [px + o[0], py + o[1], (pz + o[2]).max(0.0)];
        cfg.seed = mix(self.base.seed ^ mix(0xC0FFEE << 40 | (m as u64) << 32 | i as u64)) >> 11;
        cfg
    }
}

/// Texas practice as `laroche2017texas` describes it: cloud-base seeding only, a flare lit
/// when the pilot meets an updraft of at least 300 ft/min, flying along the updraft's
/// leading edge. The point is at cloud base (rounded down to 10 m), the farthest point
/// along the storm motion from the updraft axis where the updraft at t = 0 is at least
/// that speed, rounded toward the axis to 10 m. `cfg` must be layer V1.
pub fn leading_edge_release(cfg: &Config) -> Result<[f64; 3], String> {
    let th = cfg
        .thermo
        .as_ref()
        .ok_or("The leading-edge rule needs a sounding.")?;
    let z = floor10(Thermo::new(th).lcl_m());
    let [mx, my] = cfg.storm.motion;
    let speed = mx.hypot(my);
    if speed == 0.0 {
        return Err("The cell is stationary: the leading edge needs a cell motion.".into());
    }
    let (dx, dy) = (mx / speed, my / speed);
    let flow = KinematicStorm::new(cfg);
    let c = cfg.storm.center;
    let w = |r: f64| flow.updraft([c[0] + r * dx, c[1] + r * dy, z], 0.0);
    if w(0.0) < TEXAS_IGNITION_W_M_S {
        return Err(format!(
            "The model updraft at cloud base ({z} m) is below 300 ft/min even at its centre."
        ));
    }
    // The updraft falls off monotonically with radius: bisect for the edge.
    let (mut lo, mut hi) = (0.0, 10.0 * cfg.storm.updraft_radius);
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if w(mid) >= TEXAS_IGNITION_W_M_S {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let r = floor10(lo);
    Ok([(r * dx).round(), (r * dy).round(), z])
}

fn compass(bearing: f64) -> &'static str {
    const P: [&str; 16] = [
        "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW",
        "NW", "NNW",
    ];
    P[((bearing / 22.5).round() as usize) % 16]
}

fn bearing_deg(e: f64, n: f64) -> f64 {
    let b = libm::atan2(e, n).to_degrees();
    if b < 0.0 {
        b + 360.0
    } else {
        b
    }
}

/// Where `[e, n]` lies relative to a cell moving with `motion`, given a grid `cell` edge.
fn relation(e: f64, n: f64, motion: [f64; 2], cell: f64) -> &'static str {
    let d = e.hypot(n);
    let speed = motion[0].hypot(motion[1]);
    if d < 0.5 * cell {
        return "centre";
    }
    if speed == 0.0 {
        return "around";
    }
    let along = (e * motion[0] + n * motion[1]) / (d * speed);
    let left = motion[0] * n - motion[1] * e > 0.0;
    if along >= std::f64::consts::FRAC_1_SQRT_2 {
        "ahead"
    } else if along <= -std::f64::consts::FRAC_1_SQRT_2 {
        "behind"
    } else if left {
        "left_flank"
    } else {
        "right_flank"
    }
}

fn thousands(x: f64) -> String {
    let n = x.round() as i64;
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

fn ft(m: f64) -> f64 {
    (m / M_PER_FT / 10.0).round() * 10.0
}

fn lat_lon_text(p: &LatLon) -> String {
    format!(
        "{:.4}° {}, {:.4}° {}",
        p.lat.abs(),
        if p.lat >= 0.0 { "N" } else { "S" },
        p.lon.abs(),
        if p.lon >= 0.0 { "E" } else { "W" }
    )
}

/// A number with a true minus sign.
fn signed(x: f64) -> String {
    format!("{x:.0}").replace('-', "\u{2212}")
}

fn minutes(s: f64) -> String {
    format!("{:.0}", (s / 60.0).max(1.0))
}

/// The whole computation for one case, in steps: the search runs, then the comparison runs.
pub struct Job {
    case: Case,
    spec: SweepSpec,
    search: Vec<RunMetrics>,
    map: Option<ResponseMap>,
    guidance: Vec<Guidance>,
    points: Vec<[f64; 3]>,
    checks: Vec<RunMetrics>,
    result: Option<Recommendation>,
}

impl Job {
    pub fn new(case: Case) -> Result<Job, ConfigError> {
        let spec = case.search_spec()?;
        Ok(Job {
            case,
            spec,
            search: Vec::new(),
            map: None,
            guidance: Vec::new(),
            points: Vec::new(),
            checks: Vec::new(),
            result: None,
        })
    }

    pub fn spec(&self) -> &SweepSpec {
        &self.spec
    }

    fn search_total(&self) -> usize {
        self.spec.n_points() * self.spec.members
    }

    fn check_total(&self) -> usize {
        // Before the search ends the count is the most it can be: three points.
        let points = if self.map.is_some() {
            self.points.len()
        } else {
            3
        };
        points * self.case.search.members
    }

    /// Share of the work done, by simulated particles, in [0, 1].
    pub fn progress(&self) -> f64 {
        let s = &self.case.search;
        let w_search = (self.search_total() * s.particles) as f64;
        let w_check = (self.check_total() * s.check_particles) as f64;
        let done = (self.search.len() * s.particles + self.checks.len() * s.check_particles) as f64;
        if self.result.is_some() {
            1.0
        } else {
            (done / (w_search + w_check)).min(0.999)
        }
    }

    pub fn finished(&self) -> bool {
        self.result.is_some()
    }

    pub fn recommendation(&self) -> Option<&Recommendation> {
        self.result.as_ref()
    }

    pub fn into_recommendation(self) -> Option<Recommendation> {
        self.result
    }

    /// Supply every search result at once (`results[i * members + m]`), for a caller that
    /// runs the sweep itself.
    pub fn set_search(&mut self, results: Vec<RunMetrics>) -> Result<(), ConfigError> {
        if results.len() != self.search_total() {
            return Err(ConfigError("wrong number of search results".into()));
        }
        self.search = results;
        self.after_search()
    }

    /// The configurations of the comparison runs, after the search.
    pub fn check_configs(&self) -> Vec<Config> {
        (0..self.check_total())
            .map(|k| self.case.check_config(&self.points, k))
            .collect()
    }

    /// Supply every comparison result at once, in [`Job::check_configs`] order.
    pub fn set_checks(&mut self, results: Vec<RunMetrics>) -> Result<(), ConfigError> {
        if self.map.is_none() || results.len() != self.check_total() {
            return Err(ConfigError("wrong number of comparison results".into()));
        }
        self.checks = results;
        self.finish()
    }

    /// Run up to `n` more simulations. Returns whether the job is finished.
    pub fn advance(&mut self, n: usize) -> Result<bool, ConfigError> {
        if self.result.is_some() {
            return Ok(true);
        }
        if self.map.is_none() {
            let start = self.search.len();
            let end = (start + n.max(1)).min(self.search_total());
            let nm = self.spec.members;
            let spec = &self.spec;
            let batch = run_batch(start..end, |k| spec.run(k / nm, k % nm))?;
            self.search.extend(batch);
            if self.search.len() == self.search_total() {
                self.after_search()?;
            }
            return Ok(self.result.is_some());
        }
        let start = self.checks.len();
        let end = (start + n.max(1)).min(self.check_total());
        let (case, points) = (&self.case, &self.points);
        let batch = run_batch(start..end, |k| {
            let mut sim = Sim::new(case.check_config(points, k))?;
            sim.run();
            Ok(metrics_of(&sim.summary()))
        })?;
        self.checks.extend(batch);
        if self.checks.len() == self.check_total() {
            self.finish()?;
        }
        Ok(self.result.is_some())
    }

    /// Run to the end.
    pub fn run(mut self) -> Result<Recommendation, ConfigError> {
        while !self.advance(256)? {}
        Ok(self.result.expect("finished"))
    }

    fn after_search(&mut self) -> Result<(), ConfigError> {
        let map = self.spec.assemble(&self.search)?;
        let mut guidance = vec![Guidance {
            id: "plume_model".into(),
            label: "Plume model (the answer)".into(),
            rule: "The fastest release point in the search: the flare is released at every grid \
                   point, and the point where half of it reaches the seeding level soonest wins."
                .into(),
            source: "tempestates".into(),
            position: None,
            note: None,
            reachable: false,
            time_to_half_s: None,
            share_reached: None,
            in_zone: false,
        }];
        let ranked = rank(&self.case, &self.spec, &map);
        match ranked.best {
            Some(i) => {
                guidance[0].position = Some(self.spec.point(i));
                guidance[0].reachable = true;
            }
            None => guidance[0].note = Some("No reachable point delivers.".into()),
        }
        guidance.extend(self.case.rules());
        self.points = guidance.iter().filter_map(|g| g.position).collect();
        self.guidance = guidance;
        self.map = Some(map);
        if self.check_total() == 0 {
            self.finish()?;
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), ConfigError> {
        let map = self.map.as_ref().expect("search done");
        let rec = recommend(
            &self.case,
            &self.spec,
            map,
            &mut self.guidance.clone(),
            &self.checks,
        )?;
        self.result = Some(rec);
        Ok(())
    }
}

/// Run `f` over a range of run indices, on rayon's pool with the `parallel` feature.
fn run_batch(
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

/// The ranking of the search: per point the median half-delivery time, the zone, and the
/// fastest reachable point.
struct Ranked {
    best: Option<usize>,
    /// The fastest point ignoring range, when range removed it.
    best_out_of_range: Option<usize>,
    median: Vec<Option<f64>>,
    share: Vec<f64>,
    zone: Vec<bool>,
    reachable: Vec<bool>,
    member_best: Vec<Option<usize>>,
}

fn rank(case: &Case, spec: &SweepSpec, map: &ResponseMap) -> Ranked {
    let np = spec.n_points();
    let nm = spec.members;
    let empty = vec![vec![None; nm]; np];
    let values = map.member_values.get(OBJECTIVE).unwrap_or(&empty);
    let reachable: Vec<bool> = (0..np).map(|i| case.reachable(spec.point(i))).collect();
    let median: Vec<Option<f64>> = values
        .iter()
        .map(|row| {
            let mut v: Vec<f64> = row.iter().flatten().map(|&x| f64::from(x)).collect();
            if 2 * v.len() < nm {
                return None;
            }
            // Variations that do not deliver count as slower than any that do.
            v.sort_by(f64::total_cmp);
            v.resize(nm, f64::INFINITY);
            let m = median_sorted(&v);
            m.is_finite().then_some(m)
        })
        .collect();
    let argmin = |ok: &dyn Fn(usize) -> bool| {
        (0..np)
            .filter(|&i| ok(i))
            .filter_map(|i| median[i].map(|t| (i, t)))
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
            .map(|(i, _)| i)
    };
    let best = argmin(&|i| reachable[i]);
    let best_any = argmin(&|_| true);
    // Near-best within each variation, over the reachable points only.
    let masked: Vec<Vec<Option<f32>>> = values
        .iter()
        .enumerate()
        .map(|(i, row)| {
            if reachable[i] {
                row.clone()
            } else {
                vec![None; nm]
            }
        })
        .collect();
    let near = near_best(&masked, np, nm, NEAR_BEST, true);
    let share: Vec<f64> = near
        .iter()
        .map(|row| row.iter().filter(|b| **b == Some(true)).count() as f64 / nm as f64)
        .collect();
    let member_best: Vec<Option<usize>> = (0..nm)
        .map(|m| {
            (0..np)
                .filter_map(|i| masked[i][m].map(|t| (i, t)))
                .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
                .map(|(i, _)| i)
        })
        .collect();
    let level = best.map(|i| spec.point(i)[2]);
    let zone: Vec<bool> = (0..np)
        .map(|i| reachable[i] && share[i] >= ZONE_SHARE && level == Some(spec.point(i)[2]))
        .collect();
    Ranked {
        best,
        best_out_of_range: if best.is_none() { best_any } else { None },
        median,
        share,
        zone,
        reachable,
        member_best,
    }
}

fn recommend(
    case: &Case,
    spec: &SweepSpec,
    map: &ResponseMap,
    guidance: &mut [Guidance],
    checks: &[RunMetrics],
) -> Result<Recommendation, ConfigError> {
    let r = rank(case, spec, map);
    let [nx, ny, nz] = spec.shape();
    let (xs, ys, zs) = (spec.x.values(), spec.y.values(), spec.z.values());
    let cell = if nx > 1 {
        xs[1] - xs[0]
    } else {
        case.search.spacing_m
    };
    let level = r.best.map_or(nz - 1, |i| (i / (nx * ny)) % nz);
    let at_level = |i: usize| level * nx * ny + i;
    let zone: Vec<[f64; 2]> = (0..nx * ny)
        .filter(|&i| r.zone[at_level(i)])
        .map(|i| {
            let p = spec.point(at_level(i));
            [p[0], p[1]]
        })
        .collect();
    let in_zone = |p: [f64; 3]| {
        zone.iter().any(|z| {
            (p[0] - z[0]).abs() <= 0.5 * cell + 1e-6 && (p[1] - z[1]).abs() <= 0.5 * cell + 1e-6
        })
    };

    // Comparison runs: values per guidance point.
    let col = |name: &str| METRICS.iter().position(|&m| m == name).expect("metric");
    let (c_time, c_share) = (col(OBJECTIVE), col("frac_reached_window"));
    let nm = case.search.members;
    let mut k = 0;
    for g in guidance.iter_mut() {
        let Some(p) = g.position else { continue };
        let rows = &checks[k * nm..(k + 1) * nm];
        g.time_to_half_s = Spread::of(&rows.iter().map(|r| r[c_time]).collect::<Vec<_>>());
        g.share_reached = Spread::of(&rows.iter().map(|r| r[c_share]).collect::<Vec<_>>());
        g.in_zone = in_zone(p);
        k += 1;
    }

    let env = spec.environment()?;
    let th = case.thermo();
    let setting = Setting {
        cloud_base_agl_m: case.cloud_base_m(),
        ceiling_agl_m: case.ceiling_agl_m(),
        ground_elevation_m: case.ground_elevation_m,
        cape_j_kg: env.cape_j_kg,
        bulk_shear_0_6km_m_s: env.bulk_shear_0_6km_m_s,
        severe_screen: env.severe_screen.clone(),
        window_c: th.window_c(),
        sounding_source: case.base.thermo.as_ref().and_then(|t| t.source.clone()),
    };

    let release = r.best.map(|i| {
        let p = spec.point(i);
        Release {
            east_m: p[0],
            north_m: p[1],
            agl_m: p[2],
            msl_m: p[2] + case.ground_elevation_m,
            distance_m: p[0].hypot(p[1]),
            bearing_deg: bearing_deg(p[0], p[1]),
            relation: relation(p[0], p[1], case.cell.motion_m_s, cell).into(),
            position: case.cell.position.map(|c| c.offset([p[0], p[1]])),
            from_launch_m: case.launch_distance([p[0], p[1]]),
        }
    });

    let delivering: Vec<usize> = r.member_best.iter().flatten().copied().collect();
    let members_in_zone = delivering
        .iter()
        .filter(|&&i| {
            let p = spec.point(i);
            in_zone(p)
        })
        .count();
    let rule_in_zone = guidance.iter().skip(1).any(|g| g.in_zone);
    let confidence = release.as_ref().map(|_| {
        let a = members_in_zone as f64 / nm as f64;
        let level = if a >= HIGH_AGREEMENT && rule_in_zone {
            "high"
        } else if a >= MEDIUM_AGREEMENT {
            "medium"
        } else {
            "low"
        };
        Confidence {
            level: level.into(),
            members: nm,
            members_delivering: delivering.len(),
            members_in_zone,
            rule_in_zone,
        }
    });

    let minutes_total = minutes(case.search.duration_s);
    let (decision, reason) = if env.severe_screen.starts_with("exceeded") {
        (
            Decision::NoGo,
            format!(
                "The environment exceeds your severe-storm limits ({}).",
                env.severe_screen.trim_start_matches("exceeded: ")
            ),
        )
    } else if r.best.is_none() && r.best_out_of_range.is_some() {
        (
            Decision::NoGo,
            "Every point that gets half the flare to the seeding level is beyond your drone's \
             range."
                .to_string(),
        )
    } else if r.best.is_none() {
        let ceiling = if case.ceiling_agl_m() < case.cloud_base_m() {
            format!(
                " ({} ft above ground; cloud base is {} ft)",
                thousands(ft(case.ceiling_agl_m())),
                thousands(ft(case.cloud_base_m()))
            )
        } else {
            String::new()
        };
        (
            Decision::NoGo,
            format!(
                "No point within your drone's ceiling{ceiling} gets half the flare to the seeding \
                 level within {minutes_total} min."
            ),
        )
    } else if case.cell.stage == Stage::Decaying {
        (
            Decision::Hold,
            "You marked the cell as decaying.".to_string(),
        )
    } else {
        (
            Decision::Go,
            "A point within your drone's reach gets half the flare to the seeding level."
                .to_string(),
        )
    };

    let answer = &guidance[0];
    let [cold, warm] = setting.window_c;
    let window = format!("{} to {} °C", signed(warm), signed(cold));
    let location = match &release {
        None => "No release point.".to_string(),
        Some(rel) => {
            let mut s = if rel.relation == "centre" {
                "At the updraft centre".to_string()
            } else {
                let side = match rel.relation.as_str() {
                    "ahead" => ", ahead of the cell",
                    "behind" => ", behind the cell",
                    "left_flank" => ", on the cell's left flank",
                    "right_flank" => ", on the cell's right flank",
                    _ => "",
                };
                format!(
                    "{:.1} km {} of the updraft centre{side}",
                    rel.distance_m / 1000.0,
                    compass(rel.bearing_deg)
                )
            };
            if let Some(p) = &rel.position {
                s.push_str(&format!(" ({})", lat_lon_text(p)));
            }
            s.push('.');
            s
        }
    };
    let altitude = match &release {
        None => String::new(),
        Some(rel) => format!(
            "{} ft above ground ({:.0} m); {} ft above sea level.",
            thousands(ft(rel.agl_m)),
            rel.agl_m,
            thousands(ft(rel.msl_m))
        ),
    };
    let when = match decision {
        Decision::Go => "Light the flare when you reach the point.",
        Decision::Hold => "Wait for a growing cell, then run the case again.",
        Decision::NoGo => "Stand down for this cell.",
    }
    .to_string();
    let effect = match answer.time_to_half_s {
        Some(t) if t.n * 2 >= t.of => format!(
            "Half the flare reaches the seeding level ({window}) about {} min after lighting \
             ({} to {} min in {} of {} storm variations).",
            minutes(t.median),
            minutes(t.min),
            minutes(t.max),
            t.n,
            t.of
        ),
        _ => format!(
            "Less than half the flare reaches the seeding level ({window}) within {minutes_total} \
             min."
        ),
    };
    let confidence_text = match &confidence {
        None => String::new(),
        Some(c) => {
            let lead = match c.level.as_str() {
                "high" => "High",
                "medium" => "Medium",
                _ => "Low",
            };
            let rules = if c.rule_in_zone {
                "an independent rule's point lies in it too"
            } else {
                "the independent rules' points lie outside it"
            };
            format!(
                "{lead}: {} of {} storm variations put their fastest point in the zone; {rules}.",
                c.members_in_zone, c.members
            )
        }
    };
    let basis = format!("Model guidance from {}. Field trials pending.", case.name);
    let why = vec![
        format!(
            "The model releases the flare at {} points within {:.0} km of the cell, at {} \
             height{} up to {} ft above ground, and times how long half of it takes to reach the \
             seeding level ({window}).",
            nx * ny * nz,
            case.search.half_width_m / 1000.0,
            nz,
            if nz == 1 { "" } else { "s" },
            thousands(ft(zs[nz - 1]))
        ),
        if release.is_some() {
            format!(
                "The release point is the fastest. The zone holds the points within 10 % of the \
                 fastest time in at least half of the {nm} storm variations."
            )
        } else {
            format!(
                "Every searched point takes longer than {minutes_total} min to get half the flare \
                 there, in at least half of the {nm} storm variations."
            )
        },
        "The cell's motion moves the answer most: run the case again when the motion changes."
            .to_string(),
    ];
    let text = Text {
        decision: match decision {
            Decision::Go => "Go",
            Decision::Hold => "Hold",
            Decision::NoGo => "No-go",
        }
        .into(),
        reason,
        location,
        altitude,
        when,
        effect,
        confidence: confidence_text,
        basis,
        why,
    };

    let grid = Grid {
        x: xs,
        y: ys,
        z: zs,
        level,
        median_time_s: (0..nx * ny).map(|i| r.median[at_level(i)]).collect(),
        near_best_share: (0..nx * ny).map(|i| r.share[at_level(i)]).collect(),
        in_zone: (0..nx * ny).map(|i| r.zone[at_level(i)]).collect(),
        reachable: (0..nx * ny).map(|i| r.reachable[at_level(i)]).collect(),
    };

    Ok(Recommendation {
        format: RECOMMENDATION_FORMAT.into(),
        version: RECOMMENDATION_VERSION,
        engine_version: env!("CARGO_PKG_VERSION").into(),
        decision,
        release,
        zone,
        zone_cell_m: cell,
        confidence,
        guidance: guidance.to_vec(),
        member_best: r
            .member_best
            .iter()
            .map(|b| b.map(|i| spec.point(i)))
            .collect(),
        setting,
        grid,
        text,
        case: case.clone(),
    })
}
