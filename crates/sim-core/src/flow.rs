//! Prescribed flow fields (V0; V1 uses the same flow).
//!
//! The updraft is axisymmetric about the moving storm centre:
//! `w = w_max · exp(-(r/R)²) · s(z)` between `storm.base` (the ground unless set) and
//! `top`, zero outside, with the measured [`UpdraftProfile`] `s(z)`. The horizontal inflow
//! and outflow follow from mass continuity with constant density
//! (`∂w/∂z + (1/r)∂(r·u_r)/∂r = 0`), so the field is non-divergent. In cloud the updraft
//! keeps part of the storm-relative wind out ([`UpdraftProfile::shielding`]); that part
//! flows around it at the same height, which adds no divergence. With a
//! `storm.lifecycle`, the updraft and its inflow are scaled by the life-cycle factor of the
//! cloud's age, which keeps the field non-divergent. With `storm.pulses` its strength runs up
//! the column as a train of pulses, and the inflow and outflow follow each pulse. An optional `storm.downdraft` is a second
//! Gaussian column with the opposite sign and half a sine wave from the ground to its top;
//! its low-level divergence is the outflow pool. The superposition stays non-divergent.
//! There is no storm-generated shear structure or vorticity: what is not prescribed is
//! absent and must not be read as a result.

use crate::{
    config::{Config, Lifecycle, NewCell, Pulses},
    thermo::Thermo,
    Vec3,
};

/// Updraft speed by height on the axis, as a share of its peak.
///
/// - Cloud base has half the peak, and the full peak is reached 4 km above it, along a
///   smoothstep. Both numbers fit the mean speeds of 219 updraft cores over coastal Texas
///   and Louisiana, from 0.65 to 4.8 km above cloud base (`patil2026supersaturation`
///   Fig. 7d), within 0.1 m/s.
/// - Above, the peak holds to 2 km below the storm top and falls to zero there: the
///   strongest updraft is within 2 km of cloud top (`yang2016vertical`).
/// - Below cloud base it rises from zero at the updraft's base along a parabola: the inflow
///   weakens evenly with height to a third of its strength at the base. No flight measured
///   this part; the curvature is the middle of the updraft cores of a cloud-resolving run
///   on a Texas sounding (`tools/cm1`).
///
/// docs/research/PARAMETERS.md, "Updraft by height".
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UpdraftProfile {
    base: f64,
    /// Where the share is [`Self::CLOUD_BASE_SHARE`]: cloud base, m.
    half: f64,
    /// Depth of the rise above `half`, m.
    rise: f64,
    /// Depth of the fall below `top`, m.
    fall: f64,
    top: f64,
}

/// `x²(3 − 2x)` and its derivative, for x in [0, 1].
fn smoothstep(x: f64) -> (f64, f64) {
    (x * x * (3.0 - 2.0 * x), 6.0 * x * (1.0 - x))
}

impl UpdraftProfile {
    /// Share of the peak speed at cloud base.
    pub const CLOUD_BASE_SHARE: f64 = 0.5;
    /// The shielding sets in over this depth below cloud base, m. Lower down the air under
    /// the updraft is still outside air on its way in.
    pub const SHIELD_ONSET_M: f64 = 500.0;
    /// Curvature of the rise below cloud base: 0 is a straight line, 1 has no slope left at
    /// cloud base.
    pub const BELOW_BASE_CURVATURE: f64 = 0.5;
    /// Height above cloud base at which the peak is reached, m.
    pub const RISE_M: f64 = 4000.0;
    /// Depth below the storm top over which the updraft ends, m.
    pub const FALL_M: f64 = 2000.0;
    /// The updraft takes at least this depth to reach the cloud-base share, m, where cloud
    /// base is lower than that above the updraft's base. A shallower layer would need a
    /// stronger inflow than its depth can feed.
    pub const MIN_INFLOW_DEPTH_M: f64 = 500.0;

    /// Heights above ground, m. A storm too shallow for the rise and the fall gets both
    /// scaled down in proportion.
    pub fn new(base: f64, cloud_base: f64, top: f64) -> Self {
        let inflow_top = (base + Self::MIN_INFLOW_DEPTH_M).min(0.5 * (base + top));
        let half = cloud_base.max(inflow_top).min(top);
        let scale = ((top - half) / (Self::RISE_M + Self::FALL_M)).min(1.0);
        Self {
            base,
            half,
            rise: scale * Self::RISE_M,
            fall: scale * Self::FALL_M,
            top,
        }
    }

    /// Share of the wind across the updraft that stays out of its core at height `z`:
    /// `w / (w + wind)` in cloud, with the axis rising at `w` and the wind blowing past at
    /// `wind`, both in m/s. A rule fitted to two cloud-resolving storms
    /// (`tools/cm1/shielding.py`; docs/research/PARAMETERS.md, "The wind around the updraft").
    pub fn shielding(&self, z: f64, w: f64, wind: f64) -> f64 {
        if w <= 0.0 {
            return 0.0;
        }
        let x = 1.0 + (z - self.half) / Self::SHIELD_ONSET_M;
        smoothstep(x.clamp(0.0, 1.0)).0 * w / (w + wind)
    }

    /// Share of the peak speed at height `z`, and its derivative, 1/m.
    pub fn at(&self, z: f64) -> (f64, f64) {
        let a = Self::CLOUD_BASE_SHARE;
        if z < self.base || z >= self.top {
            (0.0, 0.0)
        } else if z < self.half {
            let c = Self::BELOW_BASE_CURVATURE;
            let depth = self.half - self.base;
            let x = (z - self.base) / depth;
            (
                a * x * (1.0 + c - c * x),
                a * (1.0 + c - 2.0 * c * x) / depth,
            )
        } else if z < self.half + self.rise {
            let (s, d) = smoothstep((z - self.half) / self.rise);
            (a + (1.0 - a) * s, (1.0 - a) * d / self.rise)
        } else if z < self.top - self.fall {
            (1.0, 0.0)
        } else {
            let (s, d) = smoothstep((self.top - z) / self.fall);
            (s, -d / self.fall)
        }
    }
}

/// The pulses of [`Pulses`] on one storm's height profile.
#[derive(Clone, Debug)]
struct PulseTrain {
    period: f64,
    lull: f64,
    phase: f64,
    /// Cloud base, where the pulses set out, m. Below it the whole inflow pulses together.
    start: f64,
    /// How long a pulse takes from `start` to `start + i · STEP_M`, times the peak speed of
    /// the updraft it is in, m.
    delay: Vec<f64>,
}

impl PulseTrain {
    const STEP_M: f64 = 50.0;
    /// A pulse rises at this share of the speed of the air in its middle
    /// (`damiani2005horizontal`; `rosenfeld1993westtexas` uses the same for cloud tops).
    const RISE_SHARE: f64 = 0.5;

    fn new(p: &Pulses, profile: &UpdraftProfile) -> Self {
        // In the last kilometres under the storm top the profile goes to zero; a pulse there
        // keeps the speed it has at cloud base.
        let slowness = |z: f64| {
            1.0 / (Self::RISE_SHARE * profile.at(z).0.max(UpdraftProfile::CLOUD_BASE_SHARE))
        };
        let n = ((profile.top - profile.half) / Self::STEP_M).ceil() as usize + 1;
        let mut delay = vec![0.0; n + 1];
        for i in 0..n {
            let mid = profile.half + (i as f64 + 0.5) * Self::STEP_M;
            delay[i + 1] = delay[i] + Self::STEP_M * slowness(mid);
        }
        Self {
            period: p.period_s,
            lull: p.lull,
            phase: p.phase,
            start: profile.half,
            delay,
        }
    }

    /// Strength, `lull` to 1, at height `z` and time `t` of an updraft with peak speed `w_max`,
    /// and its derivative by height, 1/m.
    fn at(&self, z: f64, t: f64, w_max: f64) -> (f64, f64) {
        if w_max <= 0.0 {
            return (0.0, 0.0);
        }
        let x = (z - self.start) / Self::STEP_M;
        let (delay, slope) = if x <= 0.0 {
            (0.0, 0.0)
        } else {
            let i = (x as usize).min(self.delay.len() - 2);
            let step = self.delay[i + 1] - self.delay[i];
            (self.delay[i] + (x - i as f64) * step, step / Self::STEP_M)
        };
        let angle = core::f64::consts::PI * (self.phase + (t - delay / w_max) / self.period);
        let (s, c) = (libm::sin(angle), libm::cos(angle));
        let per_m = -core::f64::consts::PI * slope / (w_max * self.period);
        let swing = 1.0 - self.lull;
        (self.lull + swing * s * s, swing * 2.0 * s * c * per_m)
    }
}

/// How far out the updraft slows the wind, as a multiple of its radius.
const SHIELD_SIZE: f64 = 2.0;

/// Half a sine wave from the ground to `top`, and its derivative: the downdraft's shape.
fn half_sine(z: f64, top: f64) -> (f64, f64) {
    if !(0.0..=top).contains(&z) {
        return (0.0, 0.0);
    }
    let k = core::f64::consts::PI / top;
    (libm::sin(k * z), k * libm::cos(k * z))
}

/// Velocity of an axisymmetric column `w = w_peak · exp(-(r/R)²) · s(z)` and its
/// mass-continuity radial flow, at offset `(dx, dy)` from the column axis; `(s, dsdz)` is
/// the column's shape at this height.
fn column(dx: f64, dy: f64, radius: f64, w_peak: f64, (s, dsdz): (f64, f64)) -> Vec3 {
    let r2 = dx * dx + dy * dy;
    let r_over_big_r2 = r2 / (radius * radius);
    let g = libm::exp(-r_over_big_r2);
    let (w, dwdz) = (w_peak * g * s, w_peak * dsdz);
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

/// What an updraft of the given radius adds to the wind that would otherwise blow through it.
///
/// `rel` is that wind relative to the updraft, and `share` is how much of it is kept out on
/// the axis. The flow is the stream function `m · (1 - share · exp(-(r/S)²))`, where `m` is
/// that of the undisturbed wind: the wind parts around the column, faster along its flanks,
/// and the field stays non-divergent at every height.
fn shield(dx: f64, dy: f64, radius: f64, share: f64, rel: [f64; 2]) -> [f64; 2] {
    let s2 = (SHIELD_SIZE * radius) * (SHIELD_SIZE * radius);
    let g = share * libm::exp(-(dx * dx + dy * dy) / s2);
    let turn = 2.0 * g * (rel[0] * dy - rel[1] * dx) / s2;
    [turn * dy - g * rel[0], -turn * dx - g * rel[1]]
}

/// How much wider the turbulent cloud is than its updraft. The cumuli in which `weil1993dispersion`
/// measured the spread were 2 to 8 km across, their updrafts 1 to 2 km.
pub const CLOUD_TO_UPDRAFT: f64 = 2.0;

/// Velocity of the air at a point and time (ground frame).
/// `Sync` so a step can evaluate it from several threads.
pub trait Flow: Sync {
    fn velocity(&self, p: Vec3, t: f64) -> Vec3;
    /// Updraft speed felt at a point, for the ingestion flag.
    fn updraft(&self, p: Vec3, t: f64) -> f64;
    /// Updraft speed at a point at the peak of a pulse, for telling cloud from clear air: a
    /// cloud stays between two pulses. Equal to [`Self::updraft`] without pulses.
    fn updraft_at_pulse_peak(&self, p: Vec3, t: f64) -> f64 {
        self.updraft(p, t)
    }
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
    /// How far a point is inside the turbulent cloud, seen from above, in [0, 1] (1 on the
    /// axis), and the gradient of that weight (per m, east and north).
    fn cloud_weight(&self, _p: Vec3, _t: f64) -> (f64, [f64; 2]) {
        (0.0, [0.0, 0.0])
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

/// Kinematic storm: environmental wind, kept partly out of the updraft ([`shield`]), plus a
/// mass-conserving updraft.
#[derive(Clone, Debug)]
pub struct KinematicStorm {
    center: [f64; 2],
    motion: [f64; 2],
    top: f64,
    profile: UpdraftProfile,
    radius: f64,
    w_max: f64,
    wind: Vec<(f64, f64, f64)>,
    lifecycle: Option<Lifecycle>,
    pulses: Option<PulseTrain>,
    /// (offset, radius, peak downward speed, top).
    downdraft: Option<([f64; 2], f64, f64, f64)>,
    new_cell: Option<NewCell>,
}

impl KinematicStorm {
    /// The storm `cfg` describes. With a sounding, cloud base is worked out from it.
    pub fn new(cfg: &Config) -> Self {
        let base = cfg.storm.base.unwrap_or(0.0);
        let cloud_base = match &cfg.thermo {
            Some(th) => Thermo::new_from(th, base).lcl_m(),
            None => cfg.storm.cloud_base.unwrap_or(base),
        };
        Self::with_cloud_base(cfg, cloud_base)
    }

    /// The storm `cfg` describes, for a caller that already knows its cloud base, m.
    pub fn with_cloud_base(cfg: &Config, cloud_base: f64) -> Self {
        let base = cfg.storm.base.unwrap_or(0.0);
        let profile = UpdraftProfile::new(base, cloud_base, cfg.storm.top);
        Self {
            center: cfg.storm.center,
            motion: cfg.storm.motion,
            top: cfg.storm.top,
            profile,
            radius: cfg.storm.updraft_radius,
            w_max: cfg.storm.w_max,
            wind: cfg.wind.iter().map(|l| (l.z, l.u, l.v)).collect(),
            lifecycle: cfg.storm.lifecycle.clone(),
            pulses: cfg
                .storm
                .pulses
                .as_ref()
                .map(|p| PulseTrain::new(p, &profile)),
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

    /// The shape by height, at time `t`, of an updraft with peak speed `w_max` at full
    /// strength: the profile, times the pulses running up it. With its derivative, 1/m.
    fn shape(&self, z: f64, t: f64, w_max: f64) -> (f64, f64) {
        let (s, ds) = self.profile.at(z);
        match &self.pulses {
            Some(train) if s > 0.0 => {
                let (p, dp) = train.at(z, t, w_max);
                (s * p, ds * p + s * dp)
            }
            _ => (s, ds),
        }
    }

    /// Updraft speed at a point, each updraft with its own shape by height.
    fn updraft_with(&self, p: Vec3, t: f64, shape: impl Fn(f64) -> f64) -> f64 {
        let c = self.center_at(t);
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        let g = libm::exp(-(dx * dx + dy * dy) / (self.radius * self.radius));
        let mut w = self.w_peak(t) * g * shape(self.w_max);
        if let Some(cell) = &self.new_cell {
            let (nx, ny) = (dx - cell.offset[0], dy - cell.offset[1]);
            let gn = libm::exp(-(nx * nx + ny * ny) / (cell.updraft_radius * cell.updraft_radius));
            w += self.w_peak_new_cell(t) * gn * shape(cell.w_max);
        }
        w
    }

    /// The updraft's shape by height.
    pub fn profile(&self) -> &UpdraftProfile {
        &self.profile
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
        // The wind relative to the storm: what would blow through its updrafts.
        let rel = [u - self.motion[0], v - self.motion[1]];
        let speed = libm::hypot(rel[0], rel[1]);
        let mut out = [u, v, 0.0];
        let mut add = |dx: f64, dy: f64, radius: f64, w_peak: f64, w_max: f64| {
            let shape = self.shape(p[2], t, w_max);
            let up = column(dx, dy, radius, w_peak, shape);
            let share = self.profile.shielding(p[2], w_peak * shape.0, speed);
            let kept = shield(dx, dy, radius, share, rel);
            out[0] += up[0] + kept[0];
            out[1] += up[1] + kept[1];
            out[2] += up[2];
        };
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        add(dx, dy, self.radius, self.w_peak(t), self.w_max);
        if let Some(cell) = &self.new_cell {
            add(
                dx - cell.offset[0],
                dy - cell.offset[1],
                cell.updraft_radius,
                self.w_peak_new_cell(t),
                cell.w_max,
            );
        }
        if let Some((off, radius, w_d, top)) = self.downdraft {
            let d = column(
                p[0] - c[0] - off[0],
                p[1] - c[1] - off[1],
                radius,
                -w_d,
                half_sine(p[2], top),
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
        let c = self.center_at(t);
        let (dx, dy) = (p[0] - c[0] - off[0], p[1] - c[1] - off[1]);
        let g = libm::exp(-(dx * dx + dy * dy) / (radius * radius));
        w_d * g * half_sine(p[2], top).0
    }

    fn has_downdraft(&self) -> bool {
        self.downdraft.is_some()
    }

    fn updraft(&self, p: Vec3, t: f64) -> f64 {
        if self.profile.at(p[2]).0 == 0.0 {
            return 0.0;
        }
        self.updraft_with(p, t, |w_max| self.shape(p[2], t, w_max).0)
    }

    fn updraft_at_pulse_peak(&self, p: Vec3, t: f64) -> f64 {
        let vertical = self.profile.at(p[2]).0;
        if vertical == 0.0 {
            return 0.0;
        }
        self.updraft_with(p, t, |_| vertical)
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

    fn cloud_weight(&self, p: Vec3, t: f64) -> (f64, [f64; 2]) {
        let c = self.center_at(t);
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        let gaussian = |dx: f64, dy: f64, radius: f64| {
            let r2 = (CLOUD_TO_UPDRAFT * radius) * (CLOUD_TO_UPDRAFT * radius);
            let g = libm::exp(-(dx * dx + dy * dy) / r2);
            (g, [-2.0 * dx / r2 * g, -2.0 * dy / r2 * g])
        };
        let main = gaussian(dx, dy, self.radius);
        // Two cells share one cloud: the nearer one sets the weight.
        match &self.new_cell {
            Some(cell) => {
                let new = gaussian(
                    dx - cell.offset[0],
                    dy - cell.offset[1],
                    cell.updraft_radius,
                );
                if new.0 > main.0 {
                    new
                } else {
                    main
                }
            }
            None => main,
        }
    }

    fn column_top(&self) -> f64 {
        self.top
    }

    fn center(&self, t: f64) -> [f64; 2] {
        self.center_at(t)
    }
}
