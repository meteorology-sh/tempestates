//! Prescribed flow fields (V0; V1 uses the same flow).
//!
//! The updraft is axisymmetric about the moving storm centre:
//! `w = w_max · exp(-(r/R)²) · sin(πz/top)`. The horizontal inflow and outflow follow
//! from mass continuity with constant density (`∂w/∂z + (1/r)∂(r·u_r)/∂r = 0`), so the
//! field is non-divergent. With a `storm.lifecycle`, the whole updraft field is scaled by
//! the life-cycle factor of the cloud's age, which keeps it non-divergent. There is no
//! downdraft, outflow pool, or storm-generated shear structure: those are
//! prescribed-or-absent in V0 and must not be read as results.

use crate::{
    config::{Config, Lifecycle},
    Vec3,
};

/// Velocity of the air at a point and time (ground frame).
pub trait Flow {
    fn velocity(&self, p: Vec3, t: f64) -> Vec3;
    /// Updraft speed felt at a point, for the ingestion flag.
    fn updraft(&self, p: Vec3, t: f64) -> f64;
    /// Horizontal updraft-core weight in [0, 1] (1 on the axis); used to blend the
    /// particle temperature from the environment to the parcel (V1).
    fn core_weight(&self, _p: Vec3, _t: f64) -> f64 {
        0.0
    }
    /// Height to which the updraft column extends, m.
    fn column_top(&self) -> f64 {
        f64::INFINITY
    }
    /// Storm centre at time `t` (ground frame), the origin of the storm-relative frame.
    fn center(&self, _t: f64) -> [f64; 2] {
        [0.0, 0.0]
    }
}

/// Kinematic storm: environmental wind plus a mass-conserving updraft.
#[derive(Clone, Debug)]
pub struct KinematicStorm {
    center: [f64; 2],
    motion: [f64; 2],
    top: f64,
    radius: f64,
    w_max: f64,
    wind: Vec<(f64, f64, f64)>,
    lifecycle: Option<Lifecycle>,
}

impl KinematicStorm {
    pub fn new(cfg: &Config) -> Self {
        Self {
            center: cfg.storm.center,
            motion: cfg.storm.motion,
            top: cfg.storm.top,
            radius: cfg.storm.updraft_radius,
            w_max: cfg.storm.w_max,
            wind: cfg.wind.iter().map(|l| (l.z, l.u, l.v)).collect(),
            lifecycle: cfg.storm.lifecycle.clone(),
        }
    }

    /// Peak updraft speed at time `t`: `w_max` times the life-cycle factor.
    pub fn w_peak(&self, t: f64) -> f64 {
        match &self.lifecycle {
            None => self.w_max,
            Some(l) => self.w_max * l.strength(l.age_at_start_s + t),
        }
    }

    /// Storm centre at time `t`.
    pub fn center_at(&self, t: f64) -> [f64; 2] {
        [
            self.center[0] + self.motion[0] * t,
            self.center[1] + self.motion[1] * t,
        ]
    }

    /// Environmental wind at height `z`.
    pub fn env_wind(&self, z: f64) -> (f64, f64) {
        let w = &self.wind;
        if z <= w[0].0 {
            return (w[0].1, w[0].2);
        }
        for pair in w.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if z <= b.0 {
                let f = (z - a.0) / (b.0 - a.0);
                return (a.1 + f * (b.1 - a.1), a.2 + f * (b.2 - a.2));
            }
        }
        let last = w[w.len() - 1];
        (last.1, last.2)
    }
}

impl Flow for KinematicStorm {
    fn velocity(&self, p: Vec3, t: f64) -> Vec3 {
        let (mut u, mut v) = self.env_wind(p[2]);
        let c = self.center_at(t);
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        let r2 = dx * dx + dy * dy;
        let r_over_big_r2 = r2 / (self.radius * self.radius);
        let g = libm::exp(-r_over_big_r2);
        let (mut w, mut dwdz) = (0.0, 0.0);
        let w_peak = self.w_peak(t);
        if (0.0..=self.top).contains(&p[2]) {
            let k = core::f64::consts::PI / self.top;
            w = w_peak * g * libm::sin(k * p[2]);
            dwdz = w_peak * k * libm::cos(k * p[2]);
        }
        // u_r = -(dW/dz) · R²/(2r) · (1 - e^{-r²/R²}); the r -> 0 limit is -(dW/dz) r / 2.
        let radial = if r2 < 1e-12 {
            0.0
        } else {
            let r = libm::sqrt(r2);
            let shape = if r_over_big_r2 < 1e-8 {
                r / 2.0
            } else {
                self.radius * self.radius / (2.0 * r) * (1.0 - g)
            };
            -dwdz * shape / r // component factor per unit (dx, dy): u_r · (dx/r)
        };
        // `radial` is u_r / r, so the Cartesian components are radial · (dx, dy).
        u += radial * dx;
        v += radial * dy;
        [u, v, w]
    }

    fn updraft(&self, p: Vec3, t: f64) -> f64 {
        if !(0.0..=self.top).contains(&p[2]) {
            return 0.0;
        }
        let c = self.center_at(t);
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        let g = libm::exp(-(dx * dx + dy * dy) / (self.radius * self.radius));
        self.w_peak(t) * g * libm::sin(core::f64::consts::PI / self.top * p[2])
    }

    fn core_weight(&self, p: Vec3, t: f64) -> f64 {
        let c = self.center_at(t);
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        libm::exp(-(dx * dx + dy * dy) / (self.radius * self.radius))
    }

    fn column_top(&self) -> f64 {
        self.top
    }

    fn center(&self, t: f64) -> [f64; 2] {
        self.center_at(t)
    }
}
