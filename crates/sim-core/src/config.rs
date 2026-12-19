//! Run configuration. JSON in, JSON out; a config plus its seed reproduces a run.

use serde::{Deserialize, Serialize};

/// Which agent the release carries. V0 only labels it; V1 will give each its own physics.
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
    /// Cloud-base height above ground, m.
    pub cloud_base: f64,
    /// Updraft depth: the updraft is nonzero from the ground to this height, m.
    pub top: f64,
    /// Horizontal e-folding radius of the updraft, m.
    pub updraft_radius: f64,
    /// Peak updraft speed, m/s.
    pub w_max: f64,
    /// A particle counts as ingested once it has felt at least this updraft speed, m/s.
    pub ingest_w_threshold: f64,
}

/// Constant eddy diffusivities. Placeholder for a stochastic turbulence model.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiffusionParams {
    /// Horizontal, m²/s.
    pub k_h: f64,
    /// Vertical, m²/s.
    pub k_v: f64,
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
}

/// Why a configuration was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigError(pub String);

impl core::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "invalid config: {}", self.0)
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    /// Parse and validate a JSON configuration.
    pub fn from_json(s: &str) -> Result<Self, ConfigError> {
        let cfg: Config = serde_json::from_str(s).map_err(|e| ConfigError(e.to_string()))?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        fn bad<T>(msg: &str) -> Result<T, ConfigError> {
            Err(ConfigError(msg.to_string()))
        }
        let finite = |xs: &[f64]| xs.iter().all(|x| x.is_finite());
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
            && finite(&[
                s.cloud_base,
                s.top,
                s.updraft_radius,
                s.w_max,
                s.ingest_w_threshold,
            ]))
        {
            return bad("storm values must be finite");
        }
        if !(s.top > s.cloud_base && s.cloud_base >= 0.0) {
            return bad("storm needs 0 <= cloud_base < top");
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
        Ok(())
    }
}
