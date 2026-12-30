//! Run configuration. JSON in, JSON out; a config plus its seed reproduces a run.

use serde::{Deserialize, Serialize};

/// Largest seed a config accepts: 2^53 − 1, the largest integer a JSON number carries
/// exactly in JavaScript, so a config exported from the viewer reproduces its run.
pub const MAX_SEED: u64 = (1 << 53) - 1;

/// Which agent the release carries. Only silver iodide has an activation step (V1);
/// hygroscopic releases are tracked for delivery only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Agent {
    /// Silver iodide (glaciogenic).
    Agi,
    /// Hygroscopic salt.
    Hygroscopic,
}

/// One level of the environmental wind profile (ground frame).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindLevel {
    /// Height above ground, m.
    pub z: f64,
    /// Eastward wind, m/s.
    pub u: f64,
    /// Northward wind, m/s.
    pub v: f64,
}

/// Prescribed storm. Every field is an explicit input.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StormParams {
    /// Storm centre at t = 0 (ground frame), m.
    pub center: [f64; 2],
    /// Storm motion, m/s (ground frame).
    pub motion: [f64; 2],
    /// Cloud-base height above ground, m. Required without `thermo`; with `thermo` it must
    /// be omitted, because cloud base is then the lifting condensation level of the sounding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud_base: Option<f64>,
    /// Updraft depth: the updraft is nonzero from `base` to this height, m.
    pub top: f64,
    /// Height of the updraft's base, m above ground. Absent: the ground. A storm over a
    /// cool layer at the ground (an elevated storm) draws its air from above that layer:
    /// its updraft and inflow start here, and with a sounding the parcel behind the
    /// updraft's temperatures is lifted from here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<f64>,
    /// Horizontal e-folding radius of the updraft, m.
    pub updraft_radius: f64,
    /// Peak updraft speed, m/s.
    pub w_max: f64,
    /// A particle counts as ingested once it has felt at least this updraft speed, m/s.
    /// Above cloud base the same threshold marks a particle as in cloud (V1).
    pub ingest_w_threshold: f64,
    /// Updraft life cycle. Absent: a steady updraft at `w_max` for the whole run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifecycle: Option<Lifecycle>,
    /// The updraft comes in pulses, and `w_max` is the peak of one. Absent: it blows evenly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pulses: Option<Pulses>,
    /// A prescribed downdraft, whose low-level divergence is the outflow pool. Absent: none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downdraft: Option<Downdraft>,
    /// A second updraft cell moving with the storm, such as a new tower growing upshear
    /// of a mature cell. Absent: none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_cell: Option<NewCell>,
}

/// A second updraft cell moving with the storm: the main updraft's column shape, base
/// and top about a centre offset from the storm centre, with its own radius, strength and
/// life cycle. Its flow adds to the main updraft's, so the field stays non-divergent; a
/// particle counts as ingested, and its temperature follows the parcel, in either cell.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewCell {
    /// Centre relative to the storm centre (east, north), m.
    pub offset: [f64; 2],
    /// Horizontal e-folding radius, m.
    pub updraft_radius: f64,
    /// Peak updraft speed at full strength, m/s.
    pub w_max: f64,
    /// The cell's life cycle; `age_at_start_s` 0 means it is born at the release start.
    pub lifecycle: Lifecycle,
}

/// A prescribed downdraft column moving with the storm:
/// `w = -w_max · exp(-(r/R)²) · sin(πz/top)` about a centre offset from the storm centre.
/// Mass continuity gives it the same kind of radial flow as the updraft: convergence
/// aloft and, below `top/2`, divergence near the ground, which is the outflow pool. It is
/// steady (it does not follow `lifecycle`), and every value is an explicit input.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Downdraft {
    /// Centre relative to the storm centre (east, north), m.
    pub offset: [f64; 2],
    /// Horizontal e-folding radius, m.
    pub radius: f64,
    /// Peak downward speed, m/s (positive).
    pub w_max: f64,
    /// The downdraft spans the ground to this height, m.
    pub top: f64,
}

/// An updraft that comes in pulses (thermals) instead of blowing evenly: one after the
/// other they leave cloud base and rise through the cloud at half the speed of the air in
/// their middle. Between two pulses the updraft falls to `lull` of the peak; its strength
/// goes back and forth as sin². Every updraft of the storm pulses alike.
/// Sources: docs/research/PARAMETERS.md, "Pulses".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pulses {
    /// Time from one pulse to the next, s.
    pub period_s: f64,
    /// Strength between two pulses, as a share of the peak in [0, 1]. 1 is an even updraft.
    pub lull: f64,
    /// Where in a pulse cloud base is when the run starts, as a share of the period in
    /// [0, 1): 0 is the lull, 0.5 the peak. A sweep with several members spreads them over
    /// the period.
    #[serde(default)]
    pub phase: f64,
}

/// The updraft's strength over the cloud's life: `w_max` (and the inflow that feeds it)
/// is scaled by a trapezoid in cloud age that rises linearly from zero at birth to full
/// strength at `growth_end × lifetime`, holds, and falls linearly from
/// `decay_start × lifetime` to zero at the end of life. Scaling the whole field by one
/// factor keeps it non-divergent at every instant. The trapezoid shape is an assumption;
/// the defaults behind its breakpoints are in docs/research/PARAMETERS.md.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lifecycle {
    /// Cloud lifetime, s.
    pub lifetime_s: f64,
    /// Cloud age when the run starts (release start), s. Negative: the cloud forms later.
    pub age_at_start_s: f64,
    /// Fraction of the lifetime at which the updraft reaches full strength.
    pub growth_end: f64,
    /// Fraction of the lifetime at which the updraft starts to decay.
    pub decay_start: f64,
}

impl Lifecycle {
    /// Updraft strength factor in [0, 1] at cloud age `age` s.
    pub fn strength(&self, age: f64) -> f64 {
        let a = age / self.lifetime_s;
        if !(0.0..1.0).contains(&a) {
            0.0
        } else if a < self.growth_end {
            a / self.growth_end
        } else if a <= self.decay_start {
            1.0
        } else {
            (1.0 - a) / (1.0 - self.decay_start)
        }
    }
}

/// One level of a vertical eddy-diffusivity profile.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiffusivityLevel {
    /// Height above ground, m.
    pub z: f64,
    /// Vertical eddy diffusivity, m²/s.
    pub k: f64,
}

/// Eddy diffusivities for the random-displacement turbulence model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiffusionParams {
    /// Horizontal, m²/s, outside the cloud (everywhere when `k_h_cloud` is absent).
    pub k_h: f64,
    /// Horizontal, m²/s, in the middle of the cloud, from cloud base up. It falls off to `k_h`
    /// with [`crate::flow::Flow::cloud_weight`]. The transport adds the drift dK/dx so that
    /// particles do not collect at the cloud's edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub k_h_cloud: Option<f64>,
    /// Vertical, m²/s, used when `k_v_profile` is absent.
    pub k_v: f64,
    /// Optional height-dependent vertical diffusivity, piecewise linear in z, strictly
    /// increasing z, clamped outside. Overrides `k_v`. The transport adds the drift dK/dz
    /// so the well-mixed condition holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub k_v_profile: Option<Vec<DiffusivityLevel>>,
}

/// The release: a moving line source, one flare burning along the platform path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceParams {
    pub agent: Agent,
    /// Release start, relative to the storm centre at t = 0: east, north (m), height above ground (m).
    pub position: [f64; 3],
    /// Platform velocity during the burn (ground frame), m/s. Zero for a hover.
    pub platform_velocity: [f64; 3],
    /// Burn time, s. Zero releases everything at once.
    pub burn_duration: f64,
    /// Mass released, g. Split equally over the simulated particles.
    pub mass_g: f64,
    /// Flare type from [`crate::flares::FLARES`]. When set, the release is checked
    /// against it, and its per-gram particle number (if any) gives number concentrations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flare: Option<String>,
}

/// One sounding level.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SoundingLevel {
    /// Height above ground, m.
    pub z: f64,
    /// Temperature, °C.
    pub t_c: f64,
    /// Dew point, °C.
    pub td_c: f64,
}

/// Sounding thermodynamics (fidelity layer V1). Present means the run is V1.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThermoParams {
    /// Surface pressure, hPa.
    pub surface_pressure_hpa: f64,
    /// Environmental sounding: first level at z = 0, strictly increasing z, reaching at
    /// least `storm.top`. Linear in z between levels.
    pub sounding: Vec<SoundingLevel>,
    /// Seeding temperature window `[cold, warm]`, °C.
    pub window_c: [f64; 2],
    /// Where the sounding came from, as free text: for an observed sounding, the archive,
    /// station, and time (`data-prep` writes it). Carried in exports and shown by the
    /// viewer; not used by the physics. Absent for a constructed sounding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// A complete run description.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub seed: u64,
    /// Timestep, s.
    pub dt: f64,
    /// Simulated time, s.
    pub duration: f64,
    /// Number of simulated particles.
    pub particles: usize,
    pub storm: StormParams,
    /// Environmental wind, piecewise linear in z, strictly increasing z, clamped outside.
    pub wind: Vec<WindLevel>,
    pub diffusion: DiffusionParams,
    pub source: SourceParams,
    /// Sounding thermodynamics. Absent: layer V0. Present: layer V1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thermo: Option<ThermoParams>,
    /// Edge of the cubic storm-relative cells the ice-nucleus concentration is counted
    /// in, m. Absent: [`DEFAULT_CONCENTRATION_CELL_M`]. A numerical choice: the peak
    /// concentration depends on it, so every output reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concentration_cell_m: Option<f64>,
    /// Background CCN region from [`crate::ccn::ROBERTS2026`] (`roberts2026ccn` Table 3)
    /// that the hygroscopic CCN increment is compared with. Absent: no comparison.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_ccn: Option<String>,
}

/// Default concentration cell edge, m: small against a 3 km updraft radius, large
/// enough that a few thousand particles put several in the densest cell.
pub const DEFAULT_CONCENTRATION_CELL_M: f64 = 500.0;

/// Why a configuration was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigError(pub String);

impl core::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "invalid config: {}", self.0)
    }
}

impl std::error::Error for ConfigError {}

fn bad<T>(msg: &str) -> Result<T, ConfigError> {
    Err(ConfigError(msg.to_string()))
}

fn finite(xs: &[f64]) -> bool {
    xs.iter().all(|x| x.is_finite())
}

impl Config {
    /// Parse and validate a JSON configuration.
    pub fn from_json(s: &str) -> Result<Self, ConfigError> {
        let cfg: Config = serde_json::from_str(s).map_err(|e| ConfigError(e.to_string()))?;
        cfg.validate()?;
        Ok(cfg)
    }

    /// Pretty-printed JSON that [`Config::from_json`] reads back to an equal config.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a config always serialises")
    }

    /// Environmental wind `(u, v)` at height `z`, m/s: piecewise linear, clamped outside.
    pub fn wind_at(&self, z: f64) -> (f64, f64) {
        let w = &self.wind;
        if z <= w[0].z {
            return (w[0].u, w[0].v);
        }
        for pair in w.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if z <= b.z {
                let f = (z - a.z) / (b.z - a.z);
                return (a.u + f * (b.u - a.u), a.v + f * (b.v - a.v));
            }
        }
        let last = w[w.len() - 1];
        (last.u, last.v)
    }

    /// Magnitude of the vector wind difference between two heights, m/s (bulk shear).
    pub fn bulk_shear_m_s(&self, z_lo: f64, z_hi: f64) -> f64 {
        let (a, b) = (self.wind_at(z_lo), self.wind_at(z_hi));
        libm::hypot(b.0 - a.0, b.1 - a.1)
    }

    /// Fidelity layer this configuration runs at.
    pub fn fidelity(&self) -> &'static str {
        if self.thermo.is_some() {
            "V1"
        } else {
            "V0"
        }
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.seed > MAX_SEED {
            return bad("seed must be at most 2^53 - 1, so JavaScript reads it exactly");
        }
        if let Some(h) = self.concentration_cell_m {
            if !(h.is_finite() && h > 0.0) {
                return bad("concentration_cell_m must be positive");
            }
        }
        if !(self.dt.is_finite() && self.dt > 0.0) {
            return bad("dt must be positive");
        }
        if !(self.duration.is_finite() && self.duration > 0.0) {
            return bad("duration must be positive");
        }
        if self.particles == 0 {
            return bad("particles must be at least 1");
        }
        let s = &self.storm;
        if !(finite(&s.center)
            && finite(&s.motion)
            && finite(&[s.top, s.updraft_radius, s.w_max, s.ingest_w_threshold]))
        {
            return bad("storm values must be finite");
        }
        if s.top <= 0.0 {
            return bad("storm top must be positive");
        }
        if let Some(b) = s.base {
            if !(b.is_finite() && b >= 0.0 && b < s.top) {
                return bad("storm.base must be at least 0 and below storm.top");
            }
        }
        if let Some(d) = &s.downdraft {
            if !(finite(&d.offset) && finite(&[d.radius, d.w_max, d.top])) {
                return bad("downdraft values must be finite");
            }
            if !(d.radius > 0.0 && d.w_max >= 0.0 && d.top > 0.0) {
                return bad("downdraft needs radius > 0, w_max >= 0, and top > 0");
            }
        }
        let check_lifecycle = |l: &Lifecycle| {
            if !(l.lifetime_s.is_finite() && l.lifetime_s > 0.0 && l.age_at_start_s.is_finite()) {
                return bad("lifecycle.lifetime_s must be positive and age_at_start_s finite");
            }
            if !(0.0 < l.growth_end && l.growth_end <= l.decay_start && l.decay_start < 1.0) {
                return bad("lifecycle needs 0 < growth_end <= decay_start < 1");
            }
            Ok(())
        };
        if let Some(l) = &s.lifecycle {
            check_lifecycle(l)?;
        }
        if let Some(p) = &s.pulses {
            if !(p.period_s.is_finite()
                && p.period_s > 0.0
                && (0.0..=1.0).contains(&p.lull)
                && (0.0..1.0).contains(&p.phase))
            {
                return bad("pulses need period_s > 0, 0 <= lull <= 1 and 0 <= phase < 1");
            }
        }
        if let Some(c) = &s.new_cell {
            if !(finite(&c.offset) && finite(&[c.updraft_radius, c.w_max])) {
                return bad("new_cell values must be finite");
            }
            if !(c.updraft_radius > 0.0 && c.w_max >= 0.0) {
                return bad("new_cell needs updraft_radius > 0 and w_max >= 0");
            }
            check_lifecycle(&c.lifecycle)?;
        }
        match (s.cloud_base, &self.thermo) {
            (Some(_), Some(_)) => {
                return bad(
                    "omit storm.cloud_base when thermo is set: cloud base is the sounding's LCL",
                )
            }
            (None, None) => return bad("storm.cloud_base is required when thermo is absent"),
            (Some(cb), None) => {
                if !(cb.is_finite() && cb >= 0.0 && cb < s.top) {
                    return bad("storm needs 0 <= cloud_base < top");
                }
            }
            (None, Some(_)) => {}
        }
        if s.updraft_radius <= 0.0 {
            return bad("updraft_radius must be positive");
        }
        if self.wind.is_empty() {
            return bad("wind needs at least one level");
        }
        if !self.wind.iter().all(|l| finite(&[l.z, l.u, l.v])) {
            return bad("wind values must be finite");
        }
        if !self.wind.windows(2).all(|w| w[1].z > w[0].z) {
            return bad("wind levels must have strictly increasing z");
        }
        let d = &self.diffusion;
        if !(finite(&[d.k_h, d.k_v]) && d.k_h >= 0.0 && d.k_v >= 0.0) {
            return bad("diffusivities must be finite and non-negative");
        }
        if d.k_h_cloud.is_some_and(|k| !(k.is_finite() && k >= 0.0)) {
            return bad("k_h_cloud must be finite and non-negative");
        }
        if let Some(p) = &d.k_v_profile {
            if p.is_empty() {
                return bad("k_v_profile needs at least one level");
            }
            if !p.iter().all(|l| finite(&[l.z, l.k]) && l.k >= 0.0) {
                return bad("k_v_profile values must be finite and k non-negative");
            }
            if !p.windows(2).all(|w| w[1].z > w[0].z) {
                return bad("k_v_profile levels must have strictly increasing z");
            }
        }
        let src = &self.source;
        if !(finite(&src.position)
            && finite(&src.platform_velocity)
            && finite(&[src.burn_duration, src.mass_g]))
        {
            return bad("source values must be finite");
        }
        if src.position[2] < 0.0 {
            return bad("release height must be non-negative");
        }
        if src.burn_duration < 0.0 || src.mass_g < 0.0 {
            return bad("burn_duration and mass_g must be non-negative");
        }
        if let Some(id) = &src.flare {
            let f = crate::flares::find(id).ok_or_else(|| {
                let ids: Vec<_> = crate::flares::FLARES.iter().map(|f| f.id).collect();
                ConfigError(format!("unknown flare {id:?}; known: {}", ids.join(", ")))
            })?;
            crate::flares::check_release(f, src.agent, src.mass_g, src.burn_duration)
                .map_err(ConfigError)?;
        }
        if let Some(id) = &self.background_ccn {
            if crate::ccn::find(id).is_none() {
                let ids: Vec<_> = crate::ccn::ROBERTS2026.iter().map(|b| b.id).collect();
                return Err(ConfigError(format!(
                    "unknown background_ccn {id:?}; known: {}",
                    ids.join(", ")
                )));
            }
            let numbered = src
                .flare
                .as_deref()
                .and_then(crate::flares::find)
                .is_some_and(|f| f.particles_per_g.is_some());
            if !numbered {
                return bad("background_ccn needs a source.flare that gives particles per gram");
            }
        }
        if let Some(th) = &self.thermo {
            th.validate(s.top)?;
        }
        Ok(())
    }
}

impl ThermoParams {
    fn validate(&self, storm_top: f64) -> Result<(), ConfigError> {
        let p = self.surface_pressure_hpa;
        if !(p.is_finite() && (500.0..=1100.0).contains(&p)) {
            return bad("surface_pressure_hpa must be between 500 and 1100");
        }
        let snd = &self.sounding;
        if snd.len() < 2 {
            return bad("sounding needs at least two levels");
        }
        if !snd.iter().all(|l| finite(&[l.z, l.t_c, l.td_c])) {
            return bad("sounding values must be finite");
        }
        if snd[0].z != 0.0 {
            return bad(
                "the first sounding level must be at z = 0 (the parcel starts at the surface)",
            );
        }
        if !snd.windows(2).all(|w| w[1].z > w[0].z) {
            return bad("sounding levels must have strictly increasing z");
        }
        if !snd
            .iter()
            .all(|l| l.td_c <= l.t_c && l.t_c > -100.0 && l.t_c < 60.0)
        {
            return bad("sounding needs -100 < t_c < 60 and td_c <= t_c");
        }
        if snd[snd.len() - 1].z < storm_top {
            return bad("sounding must reach storm.top");
        }
        let [cold, warm] = self.window_c;
        if !(finite(&self.window_c) && cold < warm && warm <= 0.0) {
            return bad("window_c must be [cold, warm] with cold < warm <= 0");
        }
        Ok(())
    }
}
