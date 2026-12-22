//! The operator's answer (docs/EPIC-SIMPLIFY.md): where to aim a flare release around one
//! cell, how far off the release can be, and whether to fly.
//!
//! A [`Case`] (sounding, cell motion and stage, drone envelope, storm settings) becomes a
//! search on a grid aligned with the cell's motion: ahead and behind, left and right, at
//! several heights up to cloud base. The drone hovers: each release is at a fixed point
//! over the ground, given relative to the updraft centre at the moment the flare is lit.
//! Every release runs in every storm variation and gives the share of the flare that
//! reaches the seeding window within the search duration.
//!
//! The operator does not know exactly where the updraft is. The aim point is the one with
//! the highest expected share when the release lands anywhere within the cell's position
//! error of it (uniform over a disc at the aim's height). Around the aim the answer gives
//! the share at fixed offsets and the margin in each direction: how far off the release
//! can be with at least [`MARGIN_FRACTION`] of the aim's share still arriving. The best
//! point ahead of the cell, the point under the updraft centre, and two independent rules
//! are compared, and every compared point runs again with more particles.
//!
//! [`Job`] runs the whole computation in steps, so a caller can report progress; with the
//! `parallel` feature each step runs its simulations on rayon's pool. The result is the
//! same for any step size and thread count.

use serde::{Deserialize, Serialize};

use crate::config::{Config, ConfigError};
use crate::flow::{Flow, KinematicStorm};
use crate::sim::Sim;
use crate::sweep::{
    environment_of, metrics_of, mix, perturb_member, Perturbations, RunMetrics, SevereScreen,
    METRICS, UAV_IGNITION_LIMIT_M,
};
use crate::thermo::Thermo;

pub const CASE_FORMAT: &str = "tempestates-case";
pub const CASE_VERSION: u32 = 2;
pub const RECOMMENDATION_FORMAT: &str = "tempestates-recommendation";
pub const RECOMMENDATION_VERSION: u32 = 2;

/// Metres per foot.
pub const M_PER_FT: f64 = 0.3048;
/// Metres per second per knot.
pub const M_S_PER_KT: f64 = 1852.0 / 3600.0;
/// Default drone ceiling, ft above sea level: the floor of Class A airspace (decision D2).
pub const DEFAULT_CEILING_FT_MSL: f64 = 18_000.0;
/// Default distance between where the operator thinks the updraft is and where it is, m.
/// Input, unsourced.
pub const DEFAULT_POSITION_ERROR_M: f64 = 1000.0;
/// Default least expected share of the flare reaching the seeding window for Go. Input,
/// unsourced.
pub const DEFAULT_GO_MIN_SHARE: f64 = 0.25;
/// Texas pilots light a flare in an updraft of at least 300 ft/min (`laroche2017texas`), m/s.
pub const TEXAS_IGNITION_W_M_S: f64 = 300.0 * M_PER_FT / 60.0;
/// Distance of the cloud-model rule's point ahead of the updraft along the cell motion, m:
/// the middle of the 1 to 2.5 km the CM1 check found (docs/research/VALIDATION.md).
pub const CLOUD_MODEL_RULE_M: f64 = 1750.0;
/// The margin in a direction ends where the share falls below this fraction of the aim's.
pub const MARGIN_FRACTION: f64 = 0.5;
/// A storm variation agrees with the aim when the aim's expected share is at least this
/// fraction of the variation's own best; an independent rule agrees on the same terms.
pub const AGREEMENT_FRACTION: f64 = 0.8;
/// Share of storm variations that agree, for high confidence (with an independent rule
/// agreeing too) and for medium confidence.
pub const HIGH_AGREEMENT: f64 = 0.8;
pub const MEDIUM_AGREEMENT: f64 = 0.5;
/// Horizontal offsets in the "if you're off" table, m.
pub const OFFSETS_M: [f64; 3] = [500.0, 1000.0, 2000.0];
/// Vertical offsets in the same table, ft.
pub const OFFSETS_FT: [f64; 3] = [500.0, 1000.0, 2000.0];

const EARTH_RADIUS_M: f64 = 6_371_008.8;
const SHARE: &str = "frac_reached_window";
const TIME: &str = "time_to_half_in_window_s";
/// Points over the position-error disc (a Vogel spiral: equal area per point).
const DISC_POINTS: usize = 64;
const GOLDEN_ANGLE: f64 = 2.399_963_229_728_653;
/// Points tied on the expected share (a saturated plateau) are told apart by the expected
/// share over a disc of twice the radius, with this weight: the aim moves into the plateau.
const WIDE_WEIGHT: f64 = 0.25;
/// Step along a direction when searching for the margin, m.
const MARGIN_STEP_M: f64 = 50.0;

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
    /// How far the updraft may be from where the operator thinks it is, m. The aim allows
    /// for a release anywhere within this distance of it.
    #[serde(default = "default_position_error")]
    pub position_error_m: f64,
    /// Cell motion over the ground, m/s east and north, from the radar track.
    pub motion_m_s: [f64; 2],
    pub stage: Stage,
}

fn default_position_error() -> f64 {
    DEFAULT_POSITION_ERROR_M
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

/// The search grid and ensemble, aligned with the cell's motion. The defaults answer in
/// under 30 s in the browser on a laptop (S2 in the epic).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Search {
    /// The grid reaches this far ahead of the updraft centre along the cell motion, m.
    pub ahead_m: f64,
    /// And this far behind it, m.
    pub behind_m: f64,
    /// And this far to each side, m.
    pub side_m: f64,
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
    /// Simulated time per run from lighting, s. The share counts the flare that reaches
    /// the seeding window within it.
    pub duration_s: f64,
}

impl Default for Search {
    fn default() -> Self {
        Search {
            ahead_m: 4500.0,
            behind_m: 4500.0,
            side_m: 4500.0,
            spacing_m: 750.0,
            levels: 3,
            level_spacing_m: 600.0,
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
    /// release position, a hovering platform, the particle count, and the duration.
    pub base: Config,
    /// How the storm varies over the ensemble. Every range is an input.
    #[serde(default, skip_serializing_if = "Perturbations::is_empty")]
    pub perturb: Perturbations,
    #[serde(default)]
    pub search: Search,
    /// The operator's severe-storm limits; exceeding one gives No-go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severe_limits: Option<SevereScreen>,
    /// Go needs at least this expected share of the flare reaching the seeding window.
    #[serde(default = "default_go_min_share")]
    pub go_min_share: f64,
    /// Set the updraft strength from the sounding's CAPE instead of `base.storm.w_max`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updraft_from_cape: Option<UpdraftFromCape>,
}

/// The peak updraft from the sounding: `factor × √(2·CAPE)`, with the CAPE of the parcel
/// the search lifts (the elevated parcel for an elevated storm). The factor is drawn per
/// storm variation, uniformly in `factor` (it replaces `perturb.w_max`). The default is the
/// range of the measured-to-parcel-theory updraft ratio in `marinescu2020updraft`: five
/// radiosondes in two supercells, whose CAPE is the 0–90 hPa mixed-layer value; here it is
/// the lifted parcel's, by temperature.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdraftFromCape {
    #[serde(default = "default_cape_factor")]
    pub factor: [f64; 2],
}

/// `marinescu2020updraft`: "The ratio of w_air to w_MLCAPE ranges from 42% to 89%".
pub const CAPE_UPDRAFT_FACTOR: [f64; 2] = [0.42, 0.89];

fn default_cape_factor() -> [f64; 2] {
    CAPE_UPDRAFT_FACTOR
}

/// The updraft the search used when it comes from CAPE.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UpdraftSetting {
    /// CAPE of the lifted parcel, J/kg.
    pub cape_j_kg: f64,
    /// Parcel theory, `√(2·CAPE)`, m/s.
    pub parcel_w_m_s: f64,
    pub factor: [f64; 2],
    /// Peak updraft over the storm variations, `factor × parcel_w`, m/s.
    pub w_max_m_s: [f64; 2],
}

fn default_go_min_share() -> f64 {
    DEFAULT_GO_MIN_SHARE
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

/// The expected share of the flare reaching the seeding window with the position error:
/// the mean over the storm variations, and their range.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Expected {
    pub mean: f64,
    pub min: f64,
    pub max: f64,
}

impl Expected {
    fn of(v: &[f64]) -> Expected {
        Expected {
            mean: round4(v.iter().sum::<f64>() / v.len() as f64),
            min: round4(v.iter().copied().fold(f64::INFINITY, f64::min)),
            max: round4(v.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
        }
    }
}

/// The aim point.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    /// From the updraft centre at lighting, m.
    pub east_m: f64,
    pub north_m: f64,
    /// Along the cell motion (ahead positive) and across it (left positive), m.
    pub ahead_m: f64,
    pub left_m: f64,
    pub agl_m: f64,
    pub msl_m: f64,
    pub distance_m: f64,
    /// Bearing from the updraft centre, degrees clockwise from north.
    pub bearing_deg: f64,
    /// Where the point lies relative to the cell's motion: `centre`, `ahead`, `behind`,
    /// `left_flank`, `right_flank`, or `around` (stationary cell).
    pub relation: String,
    /// Lighting the flare now, with the updraft where the case puts it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<LatLon>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_launch_m: Option<f64>,
}

/// One compared point: the aim, the best point ahead of the cell, the point under the
/// updraft centre, or an independent rule's point.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    /// `aim`, `ahead`, `under`, `leading_edge_rule`, or `cloud_model_rule`.
    pub id: String,
    pub label: String,
    /// What the point is, in one sentence.
    pub rule: String,
    pub source: String,
    /// East and north of the updraft centre at lighting, and height above ground, m.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[f64; 3]>,
    /// Why the choice has no point, or why its point is out of reach.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Within the drone's ceiling and range.
    pub reachable: bool,
    /// With the position error, from the search; on a searched height only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<Expected>,
    /// Exactly on the point, from the comparison runs: mean over the variations and range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share_on_point: Option<Expected>,
    /// Time for half the flare to reach the seeding window, s, from the comparison runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_to_half_s: Option<Spread>,
}

/// How far the release can be off the aim in one direction with at least
/// [`MARGIN_FRACTION`] of the aim's share still arriving (mean over the variations).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Margin {
    /// `ahead`, `behind`, `left`, `right`, `lower`, or `higher`.
    pub direction: String,
    /// Where the share falls below the fraction, m; absent when it stays above out to
    /// `checked_m`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_m: Option<f64>,
    /// How far the search reaches in this direction, m.
    pub checked_m: f64,
    /// What ends the search: `search_edge`, `cloud_base`, `ceiling`, or `lowest_height`.
    pub limit: String,
}

/// The share of the flare reaching the seeding window (mean over the variations) for a
/// release this far off the aim.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Offset {
    /// `ahead`, `behind`, `left`, `right`, `lower`, or `higher`.
    pub direction: String,
    pub distance_m: f64,
    /// Absent outside the search.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<f64>,
}

/// How far the answer holds across the storm variations.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Confidence {
    /// `high`, `medium`, or `low`.
    pub level: String,
    /// Storm variations run.
    pub members: usize,
    /// Variations in which the aim does at least [`AGREEMENT_FRACTION`] as well as their
    /// own best point.
    pub members_agreeing: usize,
    /// An independent rule's point does at least that well too.
    pub rule_agrees: bool,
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
    /// Set when the storm draws its air from above a cool layer at the ground.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elevated: Option<Elevated>,
    /// Set when the updraft comes from CAPE (`Case::updraft_from_cape`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updraft: Option<UpdraftSetting>,
}

/// A sounding with no CAPE from the ground and CAPE from a parcel higher up: a storm here
/// draws its air from that height (an elevated storm). Unless the case sets `storm.base`,
/// the search starts the updraft and lifts the parcel from there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Elevated {
    /// Where the parcel with the most CAPE starts, m above ground.
    pub from_agl_m: f64,
    /// Its CAPE, J/kg.
    pub cape_j_kg: f64,
}

/// Surface CAPE below this is "none" (as in the zero-CAPE note), J/kg.
pub const ELEVATED_SURFACE_CAPE_J_KG: f64 = 1.0;
/// CAPE a higher parcel needs for the storm to count as elevated, J/kg. A prototype choice
/// with no source.
pub const ELEVATED_MIN_CAPE_J_KG: f64 = 100.0;
/// Parcels are lifted from every 100 m up to this height, m above ground.
pub const ELEVATED_SEARCH_M: f64 = 3000.0;

/// The search grid, for drawing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grid {
    /// Direction of the cell motion ("ahead"), degrees clockwise from north.
    pub heading_deg: f64,
    /// Along the motion (ahead positive) and across it (left positive), m.
    pub along: Vec<f64>,
    pub across: Vec<f64>,
    /// Heights above ground, ascending, m.
    pub z: Vec<f64>,
    /// Index into `z` of the aim's height.
    pub level: usize,
    /// Per point (along fastest, then across, then height): share of the flare reaching
    /// the seeding window, mean over the variations.
    pub share: Vec<f64>,
    /// Per point: the expected share with the position error, mean over the variations.
    pub expected: Vec<f64>,
    pub reachable: Vec<bool>,
}

/// The sentences the answer screen shows, in plain language.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Text {
    pub decision: String,
    pub reason: String,
    pub plan: String,
    pub location: String,
    pub altitude: String,
    pub when: String,
    pub effect: String,
    pub margin: String,
    pub compare: String,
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
    /// At the aim, with the position error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<Expected>,
    pub margins: Vec<Margin>,
    pub offsets: Vec<Offset>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<Confidence>,
    /// The aim first, then the other compared points.
    pub choices: Vec<Choice>,
    /// Each variation's own best point (east, north, height), m.
    pub member_best: Vec<Option<[f64; 3]>>,
    pub setting: Setting,
    pub grid: Grid,
    pub text: Text,
    pub case: Case,
}

fn floor10(x: f64) -> f64 {
    (x / 10.0).floor() * 10.0
}

fn round4(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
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
        if !(self.cell.position_error_m.is_finite() && self.cell.position_error_m >= 0.0) {
            return bad("cell.position_error_m must be zero or more");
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
        if !(0.0..=1.0).contains(&self.go_min_share) {
            return bad("go_min_share must be within 0 to 1");
        }
        let s = &self.search;
        let nonneg = |x: f64| x.is_finite() && x >= 0.0;
        if !(nonneg(s.ahead_m) && nonneg(s.behind_m) && nonneg(s.side_m)) {
            return bad("search needs ahead_m, behind_m, and side_m >= 0");
        }
        if !(s.spacing_m.is_finite() && s.spacing_m > 0.0) {
            return bad("search needs spacing_m > 0");
        }
        if s.levels == 0 || !(s.level_spacing_m.is_finite() && s.level_spacing_m > 0.0) {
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
        if let Some(u) = &self.updraft_from_cape {
            let [lo, hi] = u.factor;
            if !(lo.is_finite() && hi.is_finite() && 0.0 < lo && lo <= hi) {
                return bad("updraft_from_cape.factor needs 0 < low <= high");
            }
        }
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
        Thermo::new_from(
            self.base
                .thermo
                .as_ref()
                .expect("validated: a case has a sounding"),
            self.base.storm.base.unwrap_or(0.0),
        )
    }

    /// The storm is elevated: no CAPE from the ground, at least
    /// [`ELEVATED_MIN_CAPE_J_KG`] from a parcel up to [`ELEVATED_SEARCH_M`].
    pub fn elevated(&self) -> Option<Elevated> {
        let th = Thermo::new(self.base.thermo.as_ref()?);
        if th.cape_j_kg() >= ELEVATED_SURFACE_CAPE_J_KG {
            return None;
        }
        let (from, cape) = th.most_unstable(ELEVATED_SEARCH_M);
        (from > 0.0 && cape >= ELEVATED_MIN_CAPE_J_KG).then_some(Elevated {
            from_agl_m: from,
            cape_j_kg: libm::round(cape),
        })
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
    /// ceiling, if lower) down, no lower than the platform's lowest ignition height or the
    /// updraft's base.
    pub fn levels(&self) -> Vec<f64> {
        let top = floor10(self.cloud_base_m().min(self.ceiling_agl_m()));
        let floor = UAV_IGNITION_LIMIT_M.max(self.base.storm.base.unwrap_or(0.0));
        let mut z: Vec<f64> = (0..self.search.levels)
            .map(|k| top - k as f64 * self.search.level_spacing_m)
            .filter(|&z| z >= floor)
            .collect();
        z.reverse();
        z
    }

    /// The base configuration with the cell motion, a hovering platform, and `particles`
    /// and the search duration.
    fn run_base(&self, particles: usize) -> Config {
        let mut b = self.base.clone();
        b.storm.motion = self.cell.motion_m_s;
        b.storm.center = [0.0, 0.0];
        b.source.platform_velocity = [0.0, 0.0, 0.0];
        b.particles = particles;
        b.duration = self.search.duration_s;
        b
    }

    /// The search grid.
    pub fn lattice(&self) -> Result<Lattice, ConfigError> {
        self.validate()?;
        let s = &self.search;
        let axis = |lo: f64, hi: f64| {
            let n = (((hi - lo) / s.spacing_m).round() as usize).max(1) + 1;
            if hi == lo {
                return vec![lo];
            }
            (0..n)
                .map(|k| lo + (hi - lo) * k as f64 / (n - 1) as f64)
                .collect::<Vec<_>>()
        };
        let [u, v] = self.cell.motion_m_s;
        let speed = libm::hypot(u, v);
        let ahead = if speed > 0.0 {
            [u / speed, v / speed]
        } else {
            [0.0, 1.0]
        };
        Ok(Lattice {
            along: axis(-s.behind_m, s.ahead_m),
            across: axis(-s.side_m, s.side_m),
            z: self.levels(),
            ahead,
        })
    }

    /// Distance from the drone's launch point to `[east, north]` of the updraft centre,
    /// m, when both positions are known.
    fn launch_distance(&self, en: [f64; 2]) -> Option<f64> {
        let (c, l) = (self.cell.position?, self.drone.launch?);
        let d = l.to(&c);
        Some(libm::hypot(d[0] + en[0], d[1] + en[1]))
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
    fn rules(&self) -> Vec<Choice> {
        let base = self.run_base(1);
        let zb = floor10(self.cloud_base_m());
        let [u, v] = self.cell.motion_m_s;
        let speed = libm::hypot(u, v);
        let mut edge = Choice {
            id: "leading_edge_rule".into(),
            label: "Leading-edge rule".into(),
            rule: "Texas pilots light a flare at cloud base on the updraft's leading edge, where \
                   they meet an updraft of at least 300 ft/min."
                .into(),
            source: "laroche2017texas".into(),
            position: None,
            note: None,
            reachable: false,
            expected: None,
            share_on_point: None,
            time_to_half_s: None,
        };
        match leading_edge_release(&base) {
            Ok(p) => edge.position = Some(p),
            Err(e) => edge.note = Some(e),
        }
        let mut cloud = Choice {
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
            expected: None,
            share_on_point: None,
            time_to_half_s: None,
        };
        if speed > 0.0 {
            let k = CLOUD_MODEL_RULE_M / speed;
            cloud.position = Some([(k * u).round(), (k * v).round(), zb]);
        } else {
            cloud.note = Some("The cell is stationary: \"ahead\" needs a cell motion.".into());
        }
        vec![edge, cloud]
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

/// The search grid: along the cell motion, across it, and up.
#[derive(Clone, Debug, PartialEq)]
pub struct Lattice {
    /// Ahead positive, m.
    pub along: Vec<f64>,
    /// Left positive, m.
    pub across: Vec<f64>,
    /// Heights above ground, ascending, m.
    pub z: Vec<f64>,
    /// Unit vector of the motion, east and north (north for a stationary cell).
    pub ahead: [f64; 2],
}

impl Lattice {
    pub fn n_points(&self) -> usize {
        self.along.len() * self.across.len() * self.z.len()
    }

    fn index(&self, ia: usize, ic: usize, k: usize) -> usize {
        ia + self.along.len() * (ic + self.across.len() * k)
    }

    /// `(along index, across index, level)` of point `i`.
    fn parts(&self, i: usize) -> (usize, usize, usize) {
        let na = self.along.len();
        let nc = self.across.len();
        (i % na, (i / na) % nc, i / (na * nc))
    }

    /// East and north of `(along, across)`, m.
    pub fn east_north(&self, a: f64, c: f64) -> [f64; 2] {
        let [ux, uy] = self.ahead;
        [a * ux - c * uy, a * uy + c * ux]
    }

    /// Along and across of `[east, north]`, m.
    pub fn along_across(&self, en: [f64; 2]) -> [f64; 2] {
        let [ux, uy] = self.ahead;
        [en[0] * ux + en[1] * uy, -en[0] * uy + en[1] * ux]
    }

    /// Point `i`: east, north (rounded to the metre), and height above ground, m.
    pub fn point(&self, i: usize) -> [f64; 3] {
        let (ia, ic, k) = self.parts(i);
        let [e, n] = self.east_north(self.along[ia], self.across[ic]);
        [e.round(), n.round(), self.z[k]]
    }

    fn level_of(&self, z: f64) -> Option<usize> {
        self.z.iter().position(|&l| (l - z).abs() < 1e-6)
    }

    /// Bilinear value of `field` (one value per point) at `(a, c)` on level `k`; `None`
    /// outside the grid.
    fn sample(&self, field: &[f64], a: f64, c: f64, k: usize) -> Option<f64> {
        let frac = |axis: &[f64], x: f64| -> Option<(usize, f64)> {
            let n = axis.len();
            if n == 1 {
                return ((x - axis[0]).abs() < 1e-6).then_some((0, 0.0));
            }
            let step = (axis[n - 1] - axis[0]) / (n - 1) as f64;
            let f = (x - axis[0]) / step;
            if !(-1e-9..=(n - 1) as f64 + 1e-9).contains(&f) {
                return None;
            }
            let f = f.clamp(0.0, (n - 1) as f64);
            let i = (f.floor() as usize).min(n - 2);
            Some((i, f - i as f64))
        };
        let (ia, ta) = frac(&self.along, a)?;
        let (ic, tc) = frac(&self.across, c)?;
        let at = |da: usize, dc: usize| {
            let ia2 = (ia + da).min(self.along.len() - 1);
            let ic2 = (ic + dc).min(self.across.len() - 1);
            field[self.index(ia2, ic2, k)]
        };
        let lo = at(0, 0) * (1.0 - ta) + at(1, 0) * ta;
        let hi = at(0, 1) * (1.0 - ta) + at(1, 1) * ta;
        Some(lo * (1.0 - tc) + hi * tc)
    }

    /// Mean of `field` over the disc of radius `r` around `(a, c)` on level `k`, counting
    /// points outside the grid as zero.
    fn disc_mean(&self, field: &[f64], a: f64, c: f64, k: usize, r: f64) -> f64 {
        if r == 0.0 {
            return self.sample(field, a, c, k).unwrap_or(0.0);
        }
        let mut sum = 0.0;
        for j in 0..DISC_POINTS {
            let rho = r * ((j as f64 + 0.5) / DISC_POINTS as f64).sqrt();
            let th = j as f64 * GOLDEN_ANGLE;
            sum += self
                .sample(field, a + rho * libm::cos(th), c + rho * libm::sin(th), k)
                .unwrap_or(0.0);
        }
        sum / DISC_POINTS as f64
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
    let z = floor10(Thermo::new_from(th, cfg.storm.base.unwrap_or(0.0)).lcl_m());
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

/// Where `(along, across)` lies relative to a moving cell, given a grid `cell` edge.
fn relation(a: f64, c: f64, moving: bool, cell: f64) -> &'static str {
    let d = libm::hypot(a, c);
    if d < 0.5 * cell {
        return "centre";
    }
    if !moving {
        return "around";
    }
    let along = a / d;
    if along >= std::f64::consts::FRAC_1_SQRT_2 {
        "ahead"
    } else if along <= -std::f64::consts::FRAC_1_SQRT_2 {
        "behind"
    } else if c > 0.0 {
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

/// A horizontal distance: metres to the nearest 50 under 1 km, else km to 0.1.
fn dist(m: f64) -> String {
    if m < 950.0 {
        format!("{:.0} m", (m / 50.0).round() * 50.0)
    } else {
        format!("{:.1} km", m / 1000.0)
    }
}

fn pct(x: f64) -> String {
    format!("{:.0} %", 100.0 * x)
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

/// The search results as fields over the grid.
struct Field {
    /// `[member][point]`: share of the flare reaching the seeding window.
    share: Vec<Vec<f64>>,
    /// `[point]`: mean over the variations.
    mean: Vec<f64>,
    /// `[member][point]`: with the position error.
    expected_m: Vec<Vec<f64>>,
    /// `[point]`: mean over the variations, with the position error.
    expected: Vec<f64>,
    /// `[point]`: the ranking score, `expected` plus [`WIDE_WEIGHT`] times the expected
    /// share over twice the radius.
    score: Vec<f64>,
    reachable: Vec<bool>,
}

impl Field {
    fn new(case: &Case, lat: &Lattice, results: &[RunMetrics]) -> Field {
        let (np, nm) = (lat.n_points(), case.search.members);
        let col = METRICS.iter().position(|&m| m == SHARE).expect("metric");
        let share: Vec<Vec<f64>> = (0..nm)
            .map(|m| {
                (0..np)
                    .map(|i| results[i * nm + m][col].unwrap_or(0.0))
                    .collect()
            })
            .collect();
        let mean: Vec<f64> = (0..np)
            .map(|i| (0..nm).map(|m| share[m][i]).sum::<f64>() / nm as f64)
            .collect();
        let r = case.cell.position_error_m;
        let expected_m: Vec<Vec<f64>> = share
            .iter()
            .map(|f| {
                (0..np)
                    .map(|i| {
                        let (ia, ic, k) = lat.parts(i);
                        lat.disc_mean(f, lat.along[ia], lat.across[ic], k, r)
                    })
                    .collect()
            })
            .collect();
        let expected: Vec<f64> = (0..np)
            .map(|i| (0..nm).map(|m| expected_m[m][i]).sum::<f64>() / nm as f64)
            .collect();
        let score: Vec<f64> = (0..np)
            .map(|i| {
                let (ia, ic, k) = lat.parts(i);
                let wide = share
                    .iter()
                    .map(|f| lat.disc_mean(f, lat.along[ia], lat.across[ic], k, 2.0 * r))
                    .sum::<f64>()
                    / nm as f64;
                expected[i] + WIDE_WEIGHT * wide
            })
            .collect();
        let reachable = (0..np).map(|i| case.reachable(lat.point(i))).collect();
        Field {
            share,
            mean,
            expected_m,
            expected,
            score,
            reachable,
        }
    }

    /// The reachable point with the highest score among those `ok` admits, ties to the
    /// lower index.
    fn best(&self, ok: impl Fn(usize) -> bool) -> Option<usize> {
        (0..self.score.len())
            .filter(|&i| self.reachable[i] && ok(i))
            .max_by(|&a, &b| self.score[a].total_cmp(&self.score[b]).then(b.cmp(&a)))
    }

    /// The expected share per variation at `p` (east, north, height), when `p` is on a
    /// searched height.
    fn expected_at(&self, case: &Case, lat: &Lattice, p: [f64; 3]) -> Option<Expected> {
        if let Some(i) = (0..lat.n_points()).find(|&i| lat.point(i) == p) {
            return Some(Expected::of(
                &self.expected_m.iter().map(|f| f[i]).collect::<Vec<_>>(),
            ));
        }
        let k = lat.level_of(p[2])?;
        let [a, c] = lat.along_across([p[0], p[1]]);
        let v: Vec<f64> = self
            .share
            .iter()
            .map(|f| lat.disc_mean(f, a, c, k, case.cell.position_error_m))
            .collect();
        Some(Expected::of(&v))
    }
}

/// The whole computation for one case, in steps: the search runs, then the comparison runs.
pub struct Job {
    case: Case,
    lattice: Lattice,
    base: Config,
    search: Vec<RunMetrics>,
    field: Option<Field>,
    choices: Vec<Choice>,
    /// Index into `points` of each choice's point.
    choice_point: Vec<Option<usize>>,
    points: Vec<[f64; 3]>,
    checks: Vec<RunMetrics>,
    result: Option<Recommendation>,
}

impl Job {
    /// An elevated storm (see [`Case::elevated`]) is searched with its updraft and parcel
    /// starting at the height it feeds from, unless the case sets `storm.base`.
    pub fn new(mut case: Case) -> Result<Job, ConfigError> {
        if case.base.storm.base.is_none() {
            if let Some(e) = case.elevated() {
                case.base.storm.base = Some(e.from_agl_m);
            }
        }
        // After the base: the CAPE is that of the parcel the search lifts.
        if let Some(u) = &case.updraft_from_cape {
            case.base.storm.w_max = libm::sqrt(2.0 * case.thermo().cape_j_kg());
            case.perturb.w_max = Some(u.factor);
        }
        let lattice = case.lattice()?;
        let base = case.run_base(case.search.particles);
        Ok(Job {
            case,
            lattice,
            base,
            search: Vec::new(),
            field: None,
            choices: Vec::new(),
            choice_point: Vec::new(),
            points: Vec::new(),
            checks: Vec::new(),
            result: None,
        })
    }

    pub fn lattice(&self) -> &Lattice {
        &self.lattice
    }

    /// Search runs in all: points times storm variations.
    pub fn search_total(&self) -> usize {
        self.lattice.n_points() * self.case.search.members
    }

    /// The configuration of search run `k` (point `k / members`, member `k % members`).
    pub fn search_config(&self, k: usize) -> Config {
        let nm = self.case.search.members;
        let (i, m) = (k / nm, k % nm);
        let (mut cfg, d) = perturb_member(&self.base, &self.case.perturb, m);
        let [px, py, pz] = self.lattice.point(i);
        let o = d.release_offset_m;
        cfg.source.position = [px + o[0], py + o[1], (pz + o[2]).max(0.0)];
        cfg.seed = mix(self.base.seed ^ mix((m as u64) << 32 | i as u64)) >> 11; // < 2^53
        cfg
    }

    fn check_total(&self) -> usize {
        // Before the search ends the count is the most it can be: five points.
        let points = if self.field.is_some() {
            self.points.len()
        } else {
            5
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

    /// Supply every search result at once, in [`Job::search_config`] order, for a caller
    /// that runs the search itself.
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
        if self.field.is_none() || results.len() != self.check_total() {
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
        if self.field.is_none() {
            let start = self.search.len();
            let end = (start + n.max(1)).min(self.search_total());
            let job = &*self;
            let batch = run_batch(start..end, |k| {
                let mut sim = Sim::new(job.search_config(k))?;
                sim.run();
                Ok(metrics_of(&sim.summary()))
            })?;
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
        let (case, lat) = (&self.case, &self.lattice);
        let field = Field::new(case, lat, &self.search);
        let moving = libm::hypot(case.cell.motion_m_s[0], case.cell.motion_m_s[1]) > 0.0;
        let s = &case.search;
        let blank = |id: &str, label: &str, rule: &str| Choice {
            id: id.into(),
            label: label.into(),
            rule: rule.into(),
            source: "tempestates".into(),
            position: None,
            note: None,
            reachable: false,
            expected: None,
            share_on_point: None,
            time_to_half_s: None,
        };

        let mut aim = blank(
            "aim",
            "The plan",
            "The point with the highest expected share of the flare reaching the seeding level, \
             allowing for the position error.",
        );
        match field.best(|_| true) {
            Some(i) => aim.position = Some(lat.point(i)),
            None => aim.note = Some("No searched point is within the drone's reach.".into()),
        }

        let mut ahead = blank(
            "ahead",
            "Get ahead of the cell",
            "The best point ahead of the cell (within 45° of its track), where the drone \
             waits for the cell and its inflow carries the flare into the updraft.",
        );
        let ahead_best = moving
            .then(|| {
                field.best(|i| {
                    let (ia, ic, _) = lat.parts(i);
                    relation(lat.along[ia], lat.across[ic], true, s.spacing_m) == "ahead"
                })
            })
            .flatten();
        match ahead_best {
            Some(i) => ahead.position = Some(lat.point(i)),
            None if !moving => {
                ahead.note = Some("The cell is stationary: \"ahead\" needs a cell motion.".into())
            }
            None => ahead.note = Some("No point ahead of the cell is within reach.".into()),
        }

        let top = lat.z.len() - 1;
        let at_ceiling = case.ceiling_agl_m() < case.cloud_base_m();
        let mut under = blank(
            "under",
            if at_ceiling {
                "Under the updraft, at your ceiling"
            } else {
                "Under the updraft, at cloud base"
            },
            "The point under the updraft centre at the highest searched height.",
        );
        under.position = Some([0.0, 0.0, lat.z[top]]);

        let mut choices = vec![aim, ahead, under];
        choices.extend(case.rules());
        let mut points: Vec<[f64; 3]> = Vec::new();
        let mut choice_point = Vec::new();
        for ch in &mut choices {
            let Some(p) = ch.position else {
                choice_point.push(None);
                continue;
            };
            ch.reachable = case.reachable(p);
            if !ch.reachable && ch.note.is_none() {
                ch.note = Some("Outside the drone's ceiling or range.".into());
            }
            ch.expected = field.expected_at(case, lat, p);
            let k = match points.iter().position(|q| *q == p) {
                Some(k) => k,
                None => {
                    points.push(p);
                    points.len() - 1
                }
            };
            choice_point.push(Some(k));
        }
        self.choices = choices;
        self.choice_point = choice_point;
        self.points = points;
        self.field = Some(field);
        if self.check_total() == 0 {
            self.finish()?;
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), ConfigError> {
        let col = |name: &str| METRICS.iter().position(|&m| m == name).expect("metric");
        let (c_time, c_share) = (col(TIME), col(SHARE));
        let nm = self.case.search.members;
        let mut choices = self.choices.clone();
        for (ch, k) in choices.iter_mut().zip(&self.choice_point) {
            let Some(k) = *k else { continue };
            let rows = &self.checks[k * nm..(k + 1) * nm];
            ch.time_to_half_s = Spread::of(&rows.iter().map(|r| r[c_time]).collect::<Vec<_>>());
            ch.share_on_point = Some(Expected::of(
                &rows
                    .iter()
                    .map(|r| r[c_share].unwrap_or(0.0))
                    .collect::<Vec<_>>(),
            ));
        }
        let field = self.field.as_ref().expect("search done");
        self.result = Some(recommend(&self.case, &self.lattice, field, choices)?);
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

/// The margins around point `i` on the mean field.
fn margins(case: &Case, lat: &Lattice, mean: &[f64], i: usize) -> Vec<Margin> {
    let (ia, ic, k) = lat.parts(i);
    let (a0, c0) = (lat.along[ia], lat.across[ic]);
    let floor = MARGIN_FRACTION * mean[i];
    let mut out = Vec::new();
    for (dir, da, dc) in [
        ("ahead", 1.0, 0.0),
        ("behind", -1.0, 0.0),
        ("left", 0.0, 1.0),
        ("right", 0.0, -1.0),
    ] {
        let mut d = MARGIN_STEP_M;
        let mut found = None;
        let mut checked = 0.0;
        while let Some(v) = lat.sample(mean, a0 + da * d, c0 + dc * d, k) {
            if v < floor {
                found = Some(d);
                break;
            }
            checked = d;
            d += MARGIN_STEP_M;
        }
        out.push(Margin {
            direction: dir.into(),
            distance_m: found,
            checked_m: checked,
            limit: "search_edge".into(),
        });
    }
    // Vertically: linear between the searched heights.
    let column: Vec<f64> = (0..lat.z.len())
        .map(|kk| mean[lat.index(ia, ic, kk)])
        .collect();
    let crossing = |from: usize, to: usize| -> Option<f64> {
        let (z0, z1, v0, v1) = (lat.z[from], lat.z[to], column[from], column[to]);
        (v1 < floor).then(|| {
            let t = if v0 == v1 {
                0.0
            } else {
                (v0 - floor) / (v0 - v1)
            };
            (z0 + t * (z1 - z0) - lat.z[k]).abs()
        })
    };
    let walk = |down: bool| -> Option<f64> {
        let mut kk = k;
        loop {
            let next = if down {
                kk.checked_sub(1)?
            } else if kk + 1 < lat.z.len() {
                kk + 1
            } else {
                return None;
            };
            if let Some(d) = crossing(kk, next) {
                return Some(d);
            }
            kk = next;
        }
    };
    let top_limit = if case.ceiling_agl_m() < case.cloud_base_m() {
        "ceiling"
    } else {
        "cloud_base"
    };
    out.push(Margin {
        direction: "lower".into(),
        distance_m: walk(true),
        checked_m: lat.z[k] - lat.z[0],
        limit: "lowest_height".into(),
    });
    out.push(Margin {
        direction: "higher".into(),
        distance_m: walk(false),
        checked_m: lat.z[lat.z.len() - 1] - lat.z[k],
        limit: top_limit.into(),
    });
    out
}

/// The mean share at fixed offsets from point `i`.
fn offsets(lat: &Lattice, mean: &[f64], i: usize) -> Vec<Offset> {
    let (ia, ic, k) = lat.parts(i);
    let (a0, c0) = (lat.along[ia], lat.across[ic]);
    let mut out = Vec::new();
    for (dir, da, dc) in [
        ("ahead", 1.0, 0.0),
        ("behind", -1.0, 0.0),
        ("left", 0.0, 1.0),
        ("right", 0.0, -1.0),
    ] {
        for d in OFFSETS_M {
            out.push(Offset {
                direction: dir.into(),
                distance_m: d,
                share: lat.sample(mean, a0 + da * d, c0 + dc * d, k).map(round4),
            });
        }
    }
    let column: Vec<f64> = (0..lat.z.len())
        .map(|kk| mean[lat.index(ia, ic, kk)])
        .collect();
    let at_height = |z: f64| -> Option<f64> {
        let n = lat.z.len();
        if n == 1 || z < lat.z[0] - 1e-6 || z > lat.z[n - 1] + 1e-6 {
            return ((z - lat.z[0]).abs() < 1e-6).then_some(column[0]);
        }
        let j = (0..n - 1)
            .find(|&j| z <= lat.z[j + 1] + 1e-6)
            .unwrap_or(n - 2);
        let t = ((z - lat.z[j]) / (lat.z[j + 1] - lat.z[j])).clamp(0.0, 1.0);
        Some(column[j] * (1.0 - t) + column[j + 1] * t)
    };
    for (dir, sign) in [("lower", -1.0), ("higher", 1.0)] {
        for f in OFFSETS_FT {
            let d = f * M_PER_FT;
            out.push(Offset {
                direction: dir.into(),
                distance_m: d,
                share: at_height(lat.z[k] + sign * d).map(round4),
            });
        }
    }
    out
}

fn recommend(
    case: &Case,
    lat: &Lattice,
    field: &Field,
    choices: Vec<Choice>,
) -> Result<Recommendation, ConfigError> {
    let s = &case.search;
    let nm = s.members;
    let [mu, mv] = case.cell.motion_m_s;
    let speed = libm::hypot(mu, mv);
    let moving = speed > 0.0;
    let env = environment_of(&case.run_base(1), case.severe_limits.as_ref())?;
    let th = case.thermo();
    let elevated = case.elevated();
    let setting = Setting {
        cloud_base_agl_m: case.cloud_base_m(),
        ceiling_agl_m: case.ceiling_agl_m(),
        ground_elevation_m: case.ground_elevation_m,
        cape_j_kg: env.cape_j_kg,
        bulk_shear_0_6km_m_s: env.bulk_shear_0_6km_m_s,
        severe_screen: env.severe_screen.clone(),
        window_c: th.window_c(),
        sounding_source: case.base.thermo.as_ref().and_then(|t| t.source.clone()),
        elevated,
        updraft: case.updraft_from_cape.as_ref().map(|u| {
            let cape = th.cape_j_kg();
            let w = libm::sqrt(2.0 * cape);
            UpdraftSetting {
                cape_j_kg: libm::round(cape),
                parcel_w_m_s: w,
                factor: u.factor,
                w_max_m_s: [u.factor[0] * w, u.factor[1] * w],
            }
        }),
    };

    let best = field.best(|_| true);
    let meets = |i: usize| field.expected[i] >= case.go_min_share;
    let aim = best.filter(|&i| meets(i));
    let out_of_range = aim.is_none()
        && (0..field.expected.len()).any(|i| {
            meets(i) && lat.point(i)[2] <= case.ceiling_agl_m() + 1e-6 && !field.reachable[i]
        });

    let release = aim.map(|i| {
        let p = lat.point(i);
        let (ia, ic, _) = lat.parts(i);
        let (a, c) = (lat.along[ia], lat.across[ic]);
        Release {
            east_m: p[0],
            north_m: p[1],
            ahead_m: a,
            left_m: c,
            agl_m: p[2],
            msl_m: p[2] + case.ground_elevation_m,
            distance_m: libm::hypot(p[0], p[1]),
            bearing_deg: bearing_deg(p[0], p[1]),
            relation: relation(a, c, moving, s.spacing_m).into(),
            position: case.cell.position.map(|c| c.offset([p[0], p[1]])),
            from_launch_m: case.launch_distance([p[0], p[1]]),
        }
    });
    let expected =
        aim.map(|i| Expected::of(&(0..nm).map(|m| field.expected_m[m][i]).collect::<Vec<_>>()));

    // Each variation's own best point, and whether the aim does nearly as well there.
    let member_best: Vec<Option<usize>> = (0..nm)
        .map(|m| {
            (0..field.expected.len())
                .filter(|&i| field.reachable[i] && field.expected_m[m][i] > 0.0)
                .max_by(|&a, &b| {
                    field.expected_m[m][a]
                        .total_cmp(&field.expected_m[m][b])
                        .then(b.cmp(&a))
                })
        })
        .collect();
    let confidence = aim.map(|i| {
        let agreeing = member_best
            .iter()
            .enumerate()
            .filter(|(m, b)| {
                b.is_some_and(|b| {
                    field.expected_m[*m][i] >= AGREEMENT_FRACTION * field.expected_m[*m][b]
                })
            })
            .count();
        let rule_agrees = choices.iter().any(|ch| {
            ch.id.ends_with("_rule")
                && ch.reachable
                && ch
                    .expected
                    .is_some_and(|e| e.mean >= AGREEMENT_FRACTION * field.expected[i])
        });
        let a = agreeing as f64 / nm as f64;
        let level = if a >= HIGH_AGREEMENT && rule_agrees {
            "high"
        } else if a >= MEDIUM_AGREEMENT {
            "medium"
        } else {
            "low"
        };
        Confidence {
            level: level.into(),
            members: nm,
            members_agreeing: agreeing,
            rule_agrees,
        }
    });

    let margins = aim.map_or_else(Vec::new, |i| margins(case, lat, &field.mean, i));
    let offsets = aim.map_or_else(Vec::new, |i| offsets(lat, &field.mean, i));

    let minutes_total = minutes(s.duration_s);
    let min_share = pct(case.go_min_share);
    let (decision, reason) = if env.severe_screen.starts_with("exceeded") {
        (
            Decision::NoGo,
            format!(
                "The environment exceeds your severe-storm limits ({}).",
                env.severe_screen.trim_start_matches("exceeded: ")
            ),
        )
    } else if setting.updraft.as_ref().is_some_and(|u| u.cape_j_kg < 1.0) {
        (
            Decision::NoGo,
            "The sounding has 0 J/kg of CAPE, which gives no updraft to carry the flare."
                .to_string(),
        )
    } else if aim.is_none() && out_of_range {
        (
            Decision::NoGo,
            format!(
                "Every point where at least {min_share} of the flare is expected to reach the \
                 seeding level is beyond your drone's range."
            ),
        )
    } else if aim.is_none() {
        let most = best.map_or(0.0, |i| field.expected[i]);
        let ceiling = if case.ceiling_agl_m() < case.cloud_base_m() {
            format!(
                " (ceiling {} ft above ground; cloud base is {} ft)",
                thousands(ft(case.ceiling_agl_m())),
                thousands(ft(case.cloud_base_m()))
            )
        } else {
            String::new()
        };
        (
            Decision::NoGo,
            format!(
                "Within your drone's reach{ceiling}, at most {} of the flare is expected to \
                 reach the seeding level within {minutes_total} min; Go needs {min_share}.",
                pct(most)
            ),
        )
    } else if case.cell.stage == Stage::Decaying {
        (
            Decision::Hold,
            "You marked the cell as decaying.".to_string(),
        )
    } else {
        // The plume model takes the cell as given; a sounding with no CAPE grows none.
        let no_cape = setting.cape_j_kg.is_some_and(|c| c < 1.0);
        (
            Decision::Go,
            format!(
                "At least {min_share} of the flare is expected to reach the seeding level, \
                 allowing for your position error.{}",
                if no_cape {
                    " CAPE in this sounding is 0 J/kg: the answer holds for a growing cell you \
                     see on radar."
                } else {
                    ""
                }
            ),
        )
    };

    let reason = match &setting.elevated {
        Some(e) => format!(
            "This storm feeds from about {} ft above ground, over a cool layer at the ground. \
             {reason}",
            thousands(ft(e.from_agl_m))
        ),
        None => reason,
    };
    let [cold, warm] = setting.window_c;
    let window = format!("{} to {} °C", signed(warm), signed(cold));
    let err = case.cell.position_error_m;
    let side_text = |c: f64| {
        if c.abs() < 50.0 {
            String::new()
        } else {
            format!(
                ", {} to its {}",
                dist(c.abs()),
                if c > 0.0 { "left" } else { "right" }
            )
        }
    };
    let alt_text = |z: f64| format!("{} ft above ground", thousands(ft(z)));
    let plan = match &release {
        None => "No release for this cell.".to_string(),
        Some(r) => match r.relation.as_str() {
            "ahead" => format!(
                "Get ahead of the cell. Wait {} ahead of the updraft centre{}, at {}, and let \
                 the cell's inflow carry the flare into the updraft.",
                dist(r.ahead_m),
                side_text(r.left_m),
                alt_text(r.agl_m)
            ),
            "centre" => format!(
                "Release under the updraft centre, at {}.",
                alt_text(r.agl_m)
            ),
            "left_flank" | "right_flank" => format!(
                "Release on the cell's {} flank, {} from the updraft centre, at {}.",
                if r.relation == "left_flank" {
                    "left"
                } else {
                    "right"
                },
                dist(r.distance_m),
                alt_text(r.agl_m)
            ),
            "behind" => format!(
                "Release behind the cell, {} from the updraft centre, at {}.",
                dist(r.distance_m),
                alt_text(r.agl_m)
            ),
            _ => format!(
                "Release {} {} of the updraft centre, at {}.",
                dist(r.distance_m),
                compass(r.bearing_deg),
                alt_text(r.agl_m)
            ),
        },
    };
    let location = match &release {
        None => "No release point.".to_string(),
        Some(r) => {
            let mut t = if r.relation == "centre" {
                "At the updraft centre".to_string()
            } else if moving {
                let mut parts = Vec::new();
                if r.ahead_m.abs() >= 50.0 {
                    let way = if r.ahead_m > 0.0 { "ahead" } else { "behind" };
                    parts.push(format!("{} {way}", dist(r.ahead_m.abs())));
                }
                if r.left_m.abs() >= 50.0 {
                    let way = if r.left_m > 0.0 { "left" } else { "right" };
                    parts.push(format!("{} {way}", dist(r.left_m.abs())));
                }
                format!(
                    "{} {} of the updraft centre: {}",
                    dist(r.distance_m),
                    compass(r.bearing_deg),
                    parts.join(", ")
                )
            } else {
                format!(
                    "{} {} of the updraft centre",
                    dist(r.distance_m),
                    compass(r.bearing_deg)
                )
            };
            if let Some(p) = &r.position {
                t.push_str(&format!(" ({} if you light it now)", lat_lon_text(p)));
            }
            t.push('.');
            t
        }
    };
    let altitude = match &release {
        None => String::new(),
        Some(r) => format!(
            "{} ft above ground ({:.0} m); {} ft above sea level.",
            thousands(ft(r.agl_m)),
            r.agl_m,
            thousands(ft(r.msl_m))
        ),
    };
    let when = match (decision, &release) {
        (Decision::Go, Some(r)) if r.relation == "centre" => {
            "Light the flare when you are under the updraft centre.".to_string()
        }
        (Decision::Go, Some(r)) => {
            let to_updraft = compass(bearing_deg(-r.east_m, -r.north_m));
            let mut t = format!(
                "Hover at the point and light the flare when the updraft centre is {} {} of \
                 you",
                dist(r.distance_m),
                to_updraft
            );
            if moving && r.relation == "ahead" {
                t.push_str(&format!(
                    ", about {} min before the cell reaches you",
                    minutes(r.ahead_m / speed)
                ));
            }
            t.push('.');
            t
        }
        (Decision::Hold, _) => "Wait for a growing cell, then run the case again.".to_string(),
        _ => "Stand down for this cell.".to_string(),
    };
    let aim_choice = &choices[0];
    let effect = match (&release, expected) {
        (Some(_), Some(e)) => {
            let mut t = format!(
                "With the release up to {} off the point, about {} of the flare reaches the \
                 seeding level ({window}) within {minutes_total} min ({} to {} over the storm \
                 variations).",
                dist(err),
                pct(e.mean),
                pct(e.min),
                pct(e.max)
            );
            if let Some(i) = aim {
                t.push_str(&format!(" Exactly on the point: {}", pct(field.mean[i])));
                match aim_choice.time_to_half_s {
                    Some(tt) if tt.n * 2 >= tt.of => t.push_str(&format!(
                        ", half of the flare there about {} min after lighting.",
                        minutes(tt.median)
                    )),
                    _ => t.push('.'),
                }
            }
            t
        }
        _ => String::new(),
    };
    let margin = if release.is_some() {
        let mut parts = Vec::new();
        for m in &margins {
            if m.direction == "higher" && m.checked_m == 0.0 {
                continue;
            }
            let vertical = matches!(m.direction.as_str(), "lower" | "higher");
            let amount = |d: f64| {
                if vertical {
                    format!("{} ft", thousands(ft(d)))
                } else {
                    dist(d)
                }
            };
            parts.push(match m.distance_m {
                Some(d) => format!("{} {}", amount(d), m.direction),
                None => format!("{} or more {}", amount(m.checked_m), m.direction),
            });
        }
        format!(
            "At least half of the point's share still arrives with the release off by up to {}.",
            join_list(&parts)
        )
    } else {
        String::new()
    };
    let compare = {
        let get = |id: &str| choices.iter().find(|c| c.id == id);
        let line = |ch: &Choice| match (&ch.expected, ch.reachable) {
            (Some(e), true) => format!("{}: {}", ch.label, pct(e.mean)),
            (_, false) => format!("{}: out of reach", ch.label),
            (None, true) => format!("{}: not searched", ch.label),
        };
        let mut parts = Vec::new();
        let plan_is_ahead = release.as_ref().is_some_and(|r| r.relation == "ahead");
        if release.is_some() && !plan_is_ahead {
            parts.push(line(&choices[0]));
        }
        if let Some(ch) = get("ahead") {
            if ch.position.is_some() {
                parts.push(line(ch));
            }
        }
        if let Some(ch) = get("under") {
            parts.push(line(ch));
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!(
                "Expected share with the position error. {}.",
                parts.join(". ")
            )
        }
    };
    let confidence_text = match &confidence {
        None => String::new(),
        Some(c) => {
            let lead = match c.level.as_str() {
                "high" => "High",
                "medium" => "Medium",
                _ => "Low",
            };
            let rules = if c.rule_agrees {
                "an independent rule's point does nearly as well"
            } else {
                "the independent rules' points do worse"
            };
            format!(
                "{lead}: in {} of {} storm variations the point does nearly as well as their \
                 own best; {rules}.",
                c.members_agreeing, c.members
            )
        }
    };
    let basis = format!("Model guidance from {}. Field trials pending.", case.name);
    let nz = lat.z.len();
    let why = vec![
        format!(
            "The model lights the flare at {} points around the cell, from {} behind to {} \
             ahead of the updraft centre and {} to each side, at {} height{} up to {} ft above \
             ground, in {nm} storm variations, and counts the share that reaches the seeding \
             level ({window}) within {minutes_total} min.",
            lat.n_points(),
            dist(s.behind_m),
            dist(s.ahead_m),
            dist(s.side_m),
            nz,
            if nz == 1 { "" } else { "s" },
            thousands(ft(lat.z[nz - 1]))
        ),
        format!(
            "You may be up to {} off the updraft. The point is the one with the highest average \
             share over every release within that distance of it, so a point at the edge of the \
             updraft's reach loses to one with room on every side.",
            dist(err)
        ),
        "The cell's motion moves the answer most: run the case again when the motion changes."
            .to_string(),
    ];
    let mut why = why;
    if let Some(u) = &setting.updraft {
        why.insert(
            1,
            format!(
                "The updraft peaks at {:.0} to {:.0} m/s across the storm variations: {:.0} to \
                 {:.0} % of the {:.0} m/s that this sounding's CAPE ({} J/kg) gives a parcel, \
                 the range measured in supercell updrafts.",
                u.w_max_m_s[0],
                u.w_max_m_s[1],
                100.0 * u.factor[0],
                100.0 * u.factor[1],
                u.parcel_w_m_s,
                thousands(u.cape_j_kg)
            ),
        );
    }
    if let Some(e) = &setting.elevated {
        why.insert(
            1,
            format!(
                "The air with the most CAPE ({} J/kg) is at {} ft above ground, over a cool layer \
                 at the ground. The model starts the updraft there, so a flare lit lower stays \
                 in the cool layer.",
                e.cape_j_kg,
                thousands(ft(e.from_agl_m))
            ),
        );
    }
    let text = Text {
        decision: match decision {
            Decision::Go => "Go",
            Decision::Hold => "Hold",
            Decision::NoGo => "No-go",
        }
        .into(),
        reason,
        plan,
        location,
        altitude,
        when,
        effect,
        margin,
        compare,
        confidence: confidence_text,
        basis,
        why,
    };

    let level = best.map_or(nz - 1, |i| lat.parts(i).2);
    let grid = Grid {
        heading_deg: bearing_deg(lat.ahead[0], lat.ahead[1]),
        along: lat.along.clone(),
        across: lat.across.clone(),
        z: lat.z.clone(),
        level,
        share: field.mean.iter().map(|&v| round4(v)).collect(),
        expected: field.expected.iter().map(|&v| round4(v)).collect(),
        reachable: field.reachable.clone(),
    };

    Ok(Recommendation {
        format: RECOMMENDATION_FORMAT.into(),
        version: RECOMMENDATION_VERSION,
        engine_version: env!("CARGO_PKG_VERSION").into(),
        decision,
        release,
        expected,
        margins,
        offsets,
        confidence,
        choices,
        member_best: member_best
            .iter()
            .map(|b| b.map(|i| lat.point(i)))
            .collect(),
        setting,
        grid,
        text,
        case: case.clone(),
    })
}

/// "a, b, and c".
fn join_list(parts: &[String]) -> String {
    match parts.len() {
        0 => String::new(),
        1 => parts[0].clone(),
        2 => format!("{} and {}", parts[0], parts[1]),
        n => format!("{}, and {}", parts[..n - 1].join(", "), parts[n - 1]),
    }
}
