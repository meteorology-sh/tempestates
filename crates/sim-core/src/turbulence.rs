//! Random-displacement turbulence model.
//!
//! Horizontal: constant diffusivity, `dx = sqrt(2 K_h dt) · N`; with `k_h_cloud` it is higher
//! inside the cloud, with the matching drift (`sim.rs`, [`crate::flow::Flow::cloud_weight`]).
//! Vertical: diffusivity `K(z)`, piecewise linear in height, with the drift correction
//! `dz = dK/dz · dt + sqrt(2 K(z) dt) · N` (Euler–Maruyama). Without the drift term,
//! particles pile up where `K` is small and an initially uniform tracer does not stay
//! uniform; with it, the well-mixed condition holds for constant air density, which is
//! the density the V0 kinematic storm assumes. `tests/physics.rs` checks both cases.
//!
//! This is the diffusion limit of a Lagrangian stochastic model (Thomson 1987 is the
//! criterion the plan names). It ignores velocity memory, so it overstates spread at
//! times shorter than the Lagrangian time scale near the source.

use crate::config::DiffusionParams;

/// Vertical eddy diffusivity as a function of height.
#[derive(Clone, Debug)]
pub struct VerticalDiffusivity {
    /// `(z, K)` levels, strictly increasing z. One level means constant K.
    levels: Vec<(f64, f64)>,
}

impl VerticalDiffusivity {
    pub fn constant(k: f64) -> Self {
        Self {
            levels: vec![(0.0, k)],
        }
    }

    /// Piecewise-linear profile; `levels` must be non-empty with strictly increasing z.
    pub fn profile(levels: Vec<(f64, f64)>) -> Self {
        assert!(!levels.is_empty(), "diffusivity profile needs a level");
        Self { levels }
    }

    pub fn from_params(d: &DiffusionParams) -> Self {
        match &d.k_v_profile {
            Some(p) => Self::profile(p.iter().map(|l| (l.z, l.k)).collect()),
            None => Self::constant(d.k_v),
        }
    }

    /// `K(z)` and `dK/dz` at height `z`. Clamped (zero gradient) outside the levels.
    pub fn k_and_gradient(&self, z: f64) -> (f64, f64) {
        let l = &self.levels;
        if z <= l[0].0 {
            return (l[0].1, 0.0);
        }
        for pair in l.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if z <= b.0 {
                let slope = (b.1 - a.1) / (b.0 - a.0);
                return (a.1 + slope * (z - a.0), slope);
            }
        }
        (l[l.len() - 1].1, 0.0)
    }

    /// Vertical turbulent displacement over `dt` for a particle at `z`, given a standard
    /// normal draw: drift plus random part.
    pub fn displacement(&self, z: f64, dt: f64, normal: f64) -> f64 {
        let (k, dkdz) = self.k_and_gradient(z);
        dkdz * dt + libm::sqrt(2.0 * k * dt) * normal
    }
}

/// Reflect a height at the ground.
pub fn reflect_ground(z: f64) -> f64 {
    if z < 0.0 {
        -z
    } else {
        z
    }
}
