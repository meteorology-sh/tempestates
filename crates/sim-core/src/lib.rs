//! Deterministic flare-plume engine.
//!
//! Fidelity layer **V0**: a prescribed (kinematic) storm and a Lagrangian
//! plume. Nothing here generates storm structure, nucleation, or rain. See
//! `docs/ARCHITECTURE.md` for the layer ladder and `docs/PARAMETERS.md` for
//! the source of every default.
//!
//! The crate does no I/O and uses no clock. A [`Config`] plus its seed
//! regenerates a run exactly, natively and under WebAssembly (transcendental
//! functions come from `libm`, not the platform).

pub mod config;
pub mod flow;
pub mod rng;
pub mod sim;

pub use config::{
    Agent, Config, ConfigError, DiffusionParams, SourceParams, StormParams, WindLevel,
};
pub use flow::{Flow, KinematicStorm};
pub use sim::{Sim, Summary};

/// Fidelity layer of this engine, carried on every output.
pub const FIDELITY: &str = "V0";

/// A point or vector in metres (or m/s), ground frame: x east, y north, z up.
pub type Vec3 = [f64; 3];
