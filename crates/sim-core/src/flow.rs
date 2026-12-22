//! Prescribed flow fields (V0; V1 uses the same flow).
//!
//! The updraft is axisymmetric about the moving storm centre:
//! `w = w_max · exp(-(r/R)²) · sin(π(z − base)/(top − base))` between `storm.base` (the
//! ground unless set) and `top`, zero outside. The horizontal inflow and outflow follow
//! from mass continuity with constant density (`∂w/∂z + (1/r)∂(r·u_r)/∂r = 0`), so the
//! field is non-divergent. With a `storm.lifecycle`, the whole updraft field is scaled by
//! the life-cycle factor of the cloud's age, which keeps it non-divergent. An optional
//! `storm.downdraft` is a second column of the same form with the opposite sign; its
//! low-level divergence is the outflow pool. The superposition stays non-divergent.
//! There is no storm-generated shear structure or vorticity: what is not prescribed is
//! absent and must not be read as a result.

use crate::{
    config::{Config, Lifecycle, NewCell},
    Vec3,
};

/// Velocity of an axisymmetric column
/// `w = w_peak · exp(-(r/R)²) · sin(π(z − base)/(top − base))` and its mass-continuity
/// radial flow, at offset `(dx, dy)` from the column axis.
fn column(dx: f64, dy: f64, z: f64, radius: f64, base: f64, top: f64, w_peak: f64) -> Vec3 {
    let r2 = dx * dx + dy * dy;
    let r_over_big_r2 = r2 / (radius * radius);
    let g = libm::exp(-r_over_big_r2);
    let (mut w, mut dwdz) = (0.0, 0.0);
    if (base..=top).contains(&z) {
        let k = core::f64::consts::PI / (top - base);
        w = w_peak * g * libm::sin(k * (z - base));
        dwdz = w_peak * k * libm::cos(k * (z - base));
    }
    // u_r = -(dW/dz) · R²/(2r) · (1 - e^{-r²/R²}); the r -> 0 limit is -(dW/dz) r / 2.
    let radial = if r2 < 1e-12 {
        0.0
    } else {
        let r = libm::sqrt(r2);
        let shape = if r_over_big_r2 < 1e-8 {
            r / 2.0
        } else {
            radius * radius / (2.0 * r) * (1.0 - g)
        };
        -dwdz * shape / r
    };
    // `radial` is u_r / r, so the Cartesian components are radial · (dx, dy).
    [radial * dx, radial * dy, w]
}

/// Velocity of the air at a point and time (ground frame).
/// `Sync` so a step can evaluate it from several threads.
pub trait Flow: Sync {
    fn velocity(&self, p: Vec3, t: f64) -> Vec3;
    /// Updraft speed felt at a point, for the ingestion flag.
    fn updraft(&self, p: Vec3, t: f64) -> f64;
    /// Downward speed of the prescribed downdraft at a point (positive down), for the
    /// downdraft and outflow sinks. Zero without one.
    fn downdraft(&self, _p: Vec3, _t: f64) -> f64 {
        0.0
    }
    fn has_downdraft(&self) -> bool {
        false
    }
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
    base: f64,
    top: f64,
    radius: f64,
    w_max: f64,
    wind: Vec<(f64, f64, f64)>,
    lifecycle: Option<Lifecycle>,
    /// (offset, radius, peak downward speed, top).
    downdraft: Option<([f64; 2], f64, f64, f64)>,
    new_cell: Option<NewCell>,
}

impl KinematicStorm {
    pub fn new(cfg: &Config) -> Self {
        Self {
            center: cfg.storm.center,
            motion: cfg.storm.motion,
            base: cfg.storm.base.unwrap_or(0.0),
            top: cfg.storm.top,
            radius: cfg.storm.updraft_radius,
            w_max: cfg.storm.w_max,
            wind: cfg.wind.iter().map(|l| (l.z, l.u, l.v)).collect(),
            lifecycle: cfg.storm.lifecycle.clone(),
            downdraft: cfg
                .storm
                .downdraft
                .as_ref()
                .map(|d| (d.offset, d.radius, d.w_max, d.top)),
            new_cell: cfg.storm.new_cell.clone(),
        }
    }

    /// Peak updraft speed of the new cell at time `t`; zero without one.
    pub fn w_peak_new_cell(&self, t: f64) -> f64 {
        self.new_cell.as_ref().map_or(0.0, |c| {
            c.w_max * c.lifecycle.strength(c.lifecycle.age_at_start_s + t)
        })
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
        let (u, v) = self.env_wind(p[2]);
        let c = self.center_at(t);
        let up = column(
            p[0] - c[0],
            p[1] - c[1],
            p[2],
            self.radius,
            self.base,
            self.top,
            self.w_peak(t),
        );
        let mut out = [u + up[0], v + up[1], up[2]];
        if let Some(cell) = &self.new_cell {
            let n = column(
                p[0] - c[0] - cell.offset[0],
                p[1] - c[1] - cell.offset[1],
                p[2],
                cell.updraft_radius,
                self.base,
                self.top,
                self.w_peak_new_cell(t),
            );
            for k in 0..3 {
                out[k] += n[k];
            }
        }
        if let Some((off, radius, w_d, top)) = self.downdraft {
            let d = column(
                p[0] - c[0] - off[0],
                p[1] - c[1] - off[1],
                p[2],
                radius,
                0.0,
                top,
                -w_d,
            );
            for k in 0..3 {
                out[k] += d[k];
            }
        }
        out
    }

    fn downdraft(&self, p: Vec3, t: f64) -> f64 {
        let Some((off, radius, w_d, top)) = self.downdraft else {
            return 0.0;
        };
        if !(0.0..=top).contains(&p[2]) {
            return 0.0;
        }
        let c = self.center_at(t);
        let (dx, dy) = (p[0] - c[0] - off[0], p[1] - c[1] - off[1]);
        let g = libm::exp(-(dx * dx + dy * dy) / (radius * radius));
        w_d * g * libm::sin(core::f64::consts::PI / top * p[2])
    }

    fn has_downdraft(&self) -> bool {
        self.downdraft.is_some()
    }

    fn updraft(&self, p: Vec3, t: f64) -> f64 {
        if !(self.base..=self.top).contains(&p[2]) {
            return 0.0;
        }
        let c = self.center_at(t);
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        let g = libm::exp(-(dx * dx + dy * dy) / (self.radius * self.radius));
        let vertical =
            libm::sin(core::f64::consts::PI / (self.top - self.base) * (p[2] - self.base));
        let mut w = self.w_peak(t) * g * vertical;
        if let Some(cell) = &self.new_cell {
            let (nx, ny) = (dx - cell.offset[0], dy - cell.offset[1]);
            let gn = libm::exp(-(nx * nx + ny * ny) / (cell.updraft_radius * cell.updraft_radius));
            w += self.w_peak_new_cell(t) * gn * vertical;
        }
        w
    }

    fn core_weight(&self, p: Vec3, t: f64) -> f64 {
        let c = self.center_at(t);
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        let g = libm::exp(-(dx * dx + dy * dy) / (self.radius * self.radius));
        // In either core: the nearer one sets the weight.
        self.new_cell.as_ref().map_or(g, |cell| {
            let (nx, ny) = (dx - cell.offset[0], dy - cell.offset[1]);
            g.max(libm::exp(
                -(nx * nx + ny * ny) / (cell.updraft_radius * cell.updraft_radius),
            ))
        })
    }

    fn column_top(&self) -> f64 {
        self.top
    }

    fn center(&self, t: f64) -> [f64; 2] {
        self.center_at(t)
    }
}
