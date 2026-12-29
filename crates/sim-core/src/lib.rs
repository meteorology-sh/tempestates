//! Deterministic flare-plume engine.
//!
//! Fidelity layer **V0**: a prescribed (kinematic) storm and a Lagrangian plume.
//! Fidelity layer **V1** (a config with a `thermo` block): V0 plus sounding
//! thermodynamics, seeding-window timing, and silver iodide activation along each
//! trajectory. Nothing here generates storm structure, grows ice, or makes rain. See
//! `docs/ARCHITECTURE.md` for the layer ladder and `docs/research/PARAMETERS.md` for the source
//! of every default.
//!
//! The crate does no I/O and uses no clock. A [`Config`] plus its seed regenerates a
//! run exactly, natively and under WebAssembly (transcendental functions come from
//! `libm`, not the platform).

pub mod ccn;
pub mod config;
pub mod dose;
pub mod droplet;
pub mod flares;
pub mod flow;
pub mod recommend;
pub mod rng;
pub mod sim;
pub mod sweep;
pub mod thermo;
pub mod turbulence;

pub use config::{
    Agent, Config, ConfigError, DiffusionParams, DiffusivityLevel, Downdraft, Lifecycle, NewCell,
    Pulses, SoundingLevel, SourceParams, StormParams, ThermoParams, WindLevel,
};
pub use dose::{DoseField, DoseSpec};
pub use droplet::{DropletCase, DropletFormation};
pub use flares::{FlareType, FLARES};
pub use flow::{Flow, KinematicStorm, UpdraftProfile};
pub use recommend::{Case, Recommendation};
pub use sim::{
    Aerosol, AgiSummary, Attribute, BackgroundRatio, CcnIncrement, DoseParticle, Fate, IceNuclei,
    LifecycleSummary, Quantiles, SchemePair, Sim, Sinks, Summary, V1Summary,
};
pub use sweep::{ResponseMap, SweepJob, SweepSpec};
pub use thermo::Thermo;
pub use turbulence::VerticalDiffusivity;

/// Highest fidelity layer this engine implements. A run's own layer is
/// [`Config::fidelity`]; every output carries that one.
pub const MAX_FIDELITY: &str = "V1";

/// A point or vector in metres (or m/s), ground frame: x east, y north, z up.
pub type Vec3 = [f64; 3];
