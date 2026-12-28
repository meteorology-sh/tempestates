//! Salt and background particles becoming cloud droplets at cloud base.
//!
//! κ-Köhler theory (`petters2007kappa`) and an adiabatic parcel that rises through cloud
//! base at a constant updraft. The parcel gives the peak supersaturation and the number of
//! droplets, with and without flare particles. Condensation only: no collisions, no
//! entrainment, no fallout.
//!
//! The question it answers: do the flare particles add droplets, or do they take water
//! from the natural ones? Small hygroscopic particles add droplets and make them smaller,
//! which works against rain (`kuo2024hygroscopic`). Particles larger than about 1 µm are
//! the ones that can start rain.

use serde::{Deserialize, Serialize};

use crate::thermo::{e_sat_hpa, latent_heat, mixing_ratio, CPD, EPS, G, RD, RV, T0C};

/// Surface tension of water against air, J/m². κ values are defined with this number
/// (`petters2007kappa`, Table 1), so it does not vary with temperature here.
pub const SIGMA_W: f64 = 0.072;
/// Density of liquid water, kg/m³.
pub const RHO_W: f64 = 1000.0;

/// One lognormal mode of dry particles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mode {
    /// Number, cm⁻³ at the parcel's start.
    pub n_per_cm3: f64,
    /// Median dry diameter, µm.
    pub d_um: f64,
    /// Natural logarithm of the geometric standard deviation.
    pub ln_sigma: f64,
}

impl Mode {
    /// Number of particles larger than dry diameter `d_um`, cm⁻³.
    pub fn n_larger_than(&self, d_um: f64) -> f64 {
        let x = libm::log(d_um / self.d_um) / (self.ln_sigma * core::f64::consts::SQRT_2);
        0.5 * self.n_per_cm3 * libm::erfc(x)
    }
}

/// Hygroscopicity κ as a function of dry size: linear in ln D between the points, constant
/// outside them.
#[derive(Clone, Debug, PartialEq)]
pub struct Kappa(pub Vec<(f64, f64)>);

impl Kappa {
    pub fn constant(k: f64) -> Self {
        Kappa(vec![(1.0, k)])
    }

    pub fn at(&self, d_um: f64) -> f64 {
        let pts = &self.0;
        if d_um <= pts[0].0 {
            return pts[0].1;
        }
        for w in pts.windows(2) {
            let ((d0, k0), (d1, k1)) = (w[0], w[1]);
            if d_um <= d1 {
                return k0 + (k1 - k0) * libm::log(d_um / d0) / libm::log(d1 / d0);
            }
        }
        pts[pts.len() - 1].1
    }
}

/// A particle population: lognormal modes that share one κ function.
#[derive(Clone, Debug, PartialEq)]
pub struct Population {
    pub modes: Vec<Mode>,
    pub kappa: Kappa,
}

impl Population {
    pub fn total(&self) -> f64 {
        self.modes.iter().map(|m| m.n_per_cm3).sum()
    }

    /// Particles whose critical supersaturation is at or below `s_pct` (%), cm⁻³, at
    /// temperature `t_k`: the CCN spectrum.
    pub fn ccn_at(&self, s_pct: f64, t_k: f64) -> f64 {
        let d = self.critical_dry_d_um(s_pct, t_k);
        self.modes.iter().map(|m| m.n_larger_than(d)).sum()
    }

    /// The smallest dry diameter that activates at supersaturation `s_pct` (%), µm.
    pub fn critical_dry_d_um(&self, s_pct: f64, t_k: f64) -> f64 {
        // Critical supersaturation falls with size, so bisect in ln D.
        let (mut lo, mut hi) = (libm::log(1e-3), libm::log(1e2));
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            let d = libm::exp(mid);
            if critical_supersaturation_pct(d, self.kappa.at(d), t_k) > s_pct {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        libm::exp(0.5 * (lo + hi))
    }
}

/// Kelvin length A = 4 σ M_w / (R T ρ_w), m (`petters2007kappa`, Eq. 10).
fn kelvin_a(t_k: f64) -> f64 {
    4.0 * SIGMA_W / (RV * t_k * RHO_W)
}

/// Equilibrium saturation ratio over a droplet of wet diameter `d` on a dry particle of
/// diameter `dd` (same units as each other, m): `petters2007kappa`, Eq. 6.
pub fn equilibrium_saturation(d: f64, dd: f64, kappa: f64, t_k: f64) -> f64 {
    let (d3, dd3) = (d * d * d, dd * dd * dd);
    (d3 - dd3) / (d3 - dd3 * (1.0 - kappa)) * libm::exp(kelvin_a(t_k) / d)
}

/// Critical supersaturation, %, of a dry particle: `petters2007kappa`, Eq. 10, the
/// approximation for κ > 0.2.
pub fn critical_supersaturation_pct(d_um: f64, kappa: f64, t_k: f64) -> f64 {
    let a = kelvin_a(t_k);
    let dd = d_um * 1e-6;
    let ln_s = libm::sqrt(4.0 * a * a * a / (27.0 * dd * dd * dd * kappa));
    (libm::exp(ln_s) - 1.0) * 100.0
}

/// κ of a particle with dry diameter `d_um` that just activates at `s_pct` %:
/// `petters2007kappa`, Eq. 10.
pub fn kappa_from_critical(d_um: f64, s_pct: f64, t_k: f64) -> f64 {
    let a = kelvin_a(t_k);
    let dd = d_um * 1e-6;
    let ln_s = libm::log(1.0 + s_pct / 100.0);
    4.0 * a * a * a / (27.0 * dd * dd * dd * ln_s * ln_s)
}

/// Condensation (mass) and thermal accommodation coefficients. No source in Oracle fixes
/// them; 1 is the upper limit. VALIDATION.md gives the sensitivity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Accommodation {
    pub mass: f64,
    pub thermal: f64,
}

impl Default for Accommodation {
    fn default() -> Self {
        Self {
            mass: 1.0,
            thermal: 1.0,
        }
    }
}

/// Diffusivity of water vapour in air, m²/s (Pruppacher and Klett 1997, eq. 13-3; cited
/// only). `shima2020superdroplet` gives 2.52e-5 at 20 °C and 1000 hPa.
pub fn vapour_diffusivity(t_k: f64, p_hpa: f64) -> f64 {
    2.11e-5 * libm::pow(t_k / T0C, 1.94) * 1013.25 / p_hpa
}

/// Thermal conductivity of air, W/(m K) (Pruppacher and Klett 1997, eq. 13-18a; cited
/// only). `shima2020superdroplet` gives 2.55e-2 at 20 °C.
pub fn air_conductivity(t_k: f64) -> f64 {
    4.1868e-3 * (5.69 + 0.017 * (t_k - T0C))
}

/// The factor G in `r dr/dt = G (S − S_eq)`, m²/s (`chen2020dns`, Eq. 1), with the kinetic
/// corrections to diffusivity and conductivity for a droplet of radius `r`.
fn growth_factor(r: f64, t_k: f64, p_hpa: f64, acc: Accommodation) -> f64 {
    let pi = core::f64::consts::PI;
    let rho_a = p_hpa * 100.0 / (RD * t_k);
    let dv = vapour_diffusivity(t_k, p_hpa);
    let ka = air_conductivity(t_k);
    let dv = dv / (1.0 + dv / (r * acc.mass) * libm::sqrt(2.0 * pi / (RV * t_k)));
    let ka = ka / (1.0 + ka / (r * acc.thermal * rho_a * CPD) * libm::sqrt(2.0 * pi / (RD * t_k)));
    let es = e_sat_hpa(t_k - T0C) * 100.0;
    let lv = latent_heat(t_k);
    1.0 / (RHO_W * RV * t_k / (es * dv) + RHO_W * lv / (ka * t_k) * (lv / (RV * t_k) - 1.0))
}

/// The rising parcel's inputs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ascent {
    /// Updraft through cloud base, m/s, constant.
    pub updraft_ms: f64,
    /// Temperature at the start, K.
    pub t_k: f64,
    /// Pressure at the start, hPa.
    pub p_hpa: f64,
    /// Relative humidity at the start, 0 to 1.
    pub rh: f64,
    pub accommodation: Accommodation,
}

/// Relative humidity at which a parcel starts below cloud base.
const START_RH: f64 = 0.9;

impl Ascent {
    /// A parcel that starts at 90 % relative humidity below a cloud base with this
    /// temperature and pressure and reaches saturation there.
    pub fn to_cloud_base(base_t_c: f64, base_p_hpa: f64, updraft_ms: f64) -> Self {
        let (t_b, e_b) = (base_t_c + T0C, e_sat_hpa(base_t_c));
        // Along the dry adiabat, vapour pressure is proportional to pressure.
        let at = |p: f64| {
            let t = t_b * libm::pow(p / base_p_hpa, RD / CPD);
            (t, e_b * p / base_p_hpa / e_sat_hpa(t - T0C))
        };
        let (mut lo, mut hi) = (base_p_hpa, base_p_hpa * 1.2);
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            if at(mid).1 > START_RH {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let p_hpa = 0.5 * (lo + hi);
        Self {
            updraft_ms,
            t_k: at(p_hpa).0,
            p_hpa,
            rh: START_RH,
            accommodation: Accommodation::default(),
        }
    }
}

/// What the parcel did.
#[derive(Clone, Debug, PartialEq)]
pub struct Activation {
    /// Peak supersaturation, %.
    pub peak_supersaturation_pct: f64,
    /// Temperature at the peak, K.
    pub t_peak_k: f64,
    /// Droplets from each population, cm⁻³ at the parcel's start.
    pub droplets_per_cm3: Vec<f64>,
}

impl Activation {
    pub fn total(&self) -> f64 {
        self.droplets_per_cm3.iter().sum()
    }
}

struct Bin {
    dd: f64,
    kappa: f64,
    /// Particles per kg of dry air.
    n: f64,
    r: f64,
}

/// Size bins in each mode.
const BINS: usize = 60;
/// Half-width of a mode's grid, geometric standard deviations.
const SPAN: f64 = 4.5;
/// Largest step, m of ascent.
const STEP_M: f64 = 0.2;
/// Largest step as a share of the time in which the droplets use up excess vapour.
const STEP_RELAX: f64 = 0.1;
/// Give up this far above the start, m.
const MAX_RISE_M: f64 = 2000.0;

fn wet_radius_at(rh: f64, dd: f64, kappa: f64, t_k: f64) -> f64 {
    // The stable root, below the critical size.
    let (mut lo, mut hi) = (dd * (1.0 + 1e-9), dd * 50.0);
    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        if equilibrium_saturation(mid, dd, kappa, t_k) < rh {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.25 * (lo + hi)
}

/// Lift the parcel until its supersaturation has peaked.
///
/// Every particle starts in equilibrium with the starting humidity. Each step advances
/// each droplet's radius with the growth equation linearised about its present size (exact
/// for the linear part, so small haze droplets stay at equilibrium without tiny steps),
/// then updates vapour and temperature from the water that condensed.
pub fn ascend(ascent: &Ascent, pops: &[Population]) -> Activation {
    ascend_with_step(ascent, pops, STEP_M)
}

/// [`ascend`] with another height step, for the convergence test.
#[doc(hidden)]
pub fn ascend_with_step(ascent: &Ascent, pops: &[Population], step_m: f64) -> Activation {
    let Ascent {
        updraft_ms: w,
        rh,
        accommodation: acc,
        ..
    } = *ascent;
    let (mut t, mut p) = (ascent.t_k, ascent.p_hpa);
    let e0 = rh * e_sat_hpa(t - T0C);
    let mut qv = mixing_ratio(e0, p);
    let rho_dry = (p - e0) * 100.0 / (RD * t);

    let mut bins = Vec::new();
    for pop in pops {
        for m in &pop.modes {
            if m.n_per_cm3 <= 0.0 {
                continue;
            }
            let step = 2.0 * SPAN / BINS as f64;
            for i in 0..BINS {
                let x0 = -SPAN + i as f64 * step;
                let edge = |x: f64| m.d_um * libm::exp(x * m.ln_sigma);
                let n = m.n_larger_than(edge(x0)) - m.n_larger_than(edge(x0 + step));
                let d_um = edge(x0 + 0.5 * step);
                let (dd, kappa) = (d_um * 1e-6, pop.kappa.at(d_um));
                bins.push(Bin {
                    dd,
                    kappa,
                    n: n * 1e6 / rho_dry,
                    r: wet_radius_at(rh, dd, kappa, t),
                });
            }
        }
    }

    let saturation = |qv: f64, t: f64, p: f64| {
        let e = qv * p / (EPS + qv);
        e / e_sat_hpa(t - T0C)
    };
    let four_thirds_pi_rho = 4.0 / 3.0 * core::f64::consts::PI * RHO_W;
    let mut s = saturation(qv, t, p);
    let (mut best, mut t_best) = (f64::NEG_INFINITY, t);
    let mut z = 0.0;
    while z < MAX_RISE_M {
        // Vapour relaxation time, 1 / (4π D Σ n r).
        let nr: f64 = bins.iter().map(|b| b.n * b.r).sum::<f64>() * rho_dry;
        let relax = 1.0 / (4.0 * core::f64::consts::PI * vapour_diffusivity(t, p) * nr);
        let dt = (step_m / w).min(STEP_RELAX * relax);
        z += w * dt;
        let mut condensed = 0.0;
        for b in &mut bins {
            let seq = equilibrium_saturation(2.0 * b.r, b.dd, b.kappa, t);
            let rate = |r: f64, seq: f64| growth_factor(r, t, p, acc) * (s - seq) / r;
            let f0 = rate(b.r, seq);
            let h = b.r * 1e-5;
            let f1 = rate(
                b.r + h,
                equilibrium_saturation(2.0 * (b.r + h), b.dd, b.kappa, t),
            );
            let jdt = (f1 - f0) / h * dt;
            // (exp(J dt) − 1) / J, with its limit dt for small J dt.
            let gain = if jdt.abs() < 1e-8 {
                dt
            } else {
                dt * libm::expm1(jdt) / jdt
            };
            let r = (b.r + f0 * gain).max(0.5 * b.dd * (1.0 + 1e-6));
            condensed += b.n * four_thirds_pi_rho * (r * r * r - b.r * b.r * b.r);
            b.r = r;
        }
        // Dry ascent of the parcel, then the latent heat of what condensed.
        let tv = t * (1.0 + qv / EPS) / (1.0 + qv);
        p *= libm::exp(-G * w * dt / (RD * tv));
        t += -G * w * dt / CPD + latent_heat(t) / CPD * condensed;
        qv -= condensed;
        s = saturation(qv, t, p);
        if s > best {
            (best, t_best) = (s, t);
        } else if best > 1.0 && s - 1.0 < 0.98 * (best - 1.0) {
            break;
        }
    }
    let peak = (best - 1.0) * 100.0;
    Activation {
        peak_supersaturation_pct: peak,
        t_peak_k: t_best,
        droplets_per_cm3: pops
            .iter()
            .map(|pop| {
                if peak > 0.0 {
                    pop.ccn_at(peak, t_best)
                } else {
                    0.0
                }
            })
            .collect(),
    }
}

/// κ of hygroscopic flare particles: 0.6, measured for the ICE flare's particles up to
/// 0.1 µm (`kuo2024hygroscopic`, citing Tajiri et al. 2020).
pub const FLARE_KAPPA: f64 = 0.6;
/// κ of pure potassium chloride, the upper case in `kuo2024hygroscopic`.
pub const FLARE_KAPPA_KCL: f64 = 1.1;

/// Dry size distribution of a flare type, as shares that sum to 1. `None` where no source
/// gives one.
///
/// - `sa-hygroscopic-1kg`: derived, not measured. One lognormal through the two shares in
///   `rosenfeld2010hygroscopic`: 0.5 % of particles larger than 1 µm and 0.05 % larger than
///   2 µm. It then gives 1.1e-5 larger than 5 µm, where the paper says about 1e-5.
/// - `ice-hygroscopic-1kg`: the two-mode fit to the ICE 70 % flare in
///   `bruintjes2012flares` Fig. 15. Diameters and widths are printed there. The 1.2 % share
///   of the large mode is read from the plot. `kuo2024hygroscopic` also measured a mode
///   near 0.1 µm, which this fit does not have.
pub fn flare_modes(id: &str) -> Option<Vec<Mode>> {
    let mode = |n_per_cm3, d_um, ln_sigma| Mode {
        n_per_cm3,
        d_um,
        ln_sigma,
    };
    match id {
        "sa-hygroscopic-1kg" => Some(vec![mode(1.0, 0.0822, 0.970)]),
        "ice-hygroscopic-1kg" => Some(vec![mode(0.988, 0.30, 0.27), mode(0.012, 0.80, 1.0)]),
        _ => None,
    }
}

/// Flare particles of type `id` at `n_per_cm3`, with one κ. `None` without a known
/// size distribution.
pub fn flare_population(id: &str, n_per_cm3: f64, kappa: f64) -> Option<Population> {
    let mut modes = flare_modes(id)?;
    for m in &mut modes {
        m.n_per_cm3 *= n_per_cm3;
    }
    Some(Population {
        modes,
        kappa: Kappa::constant(kappa),
    })
}

/// One parcel through cloud base with a given number of flare particles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DropletCase {
    /// Flare particles in the rising air, cm⁻³.
    pub flare_particles_per_cm3: f64,
    pub peak_supersaturation_pct: f64,
    /// Droplets on background particles, cm⁻³.
    pub background_droplets_per_cm3: f64,
    /// Droplets on flare particles, cm⁻³.
    pub flare_droplets_per_cm3: f64,
    /// All droplets over the droplets without the flare.
    pub droplet_ratio: f64,
}

/// Droplets at cloud base with and without the flare ([`crate::Sim::droplet_formation`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DropletFormation {
    pub flare: String,
    pub background: String,
    pub flare_kappa: f64,
    /// Updraft through cloud base used for the parcel, m/s.
    pub updraft_ms: f64,
    pub cloud_base_t_c: f64,
    pub cloud_base_p_hpa: f64,
    pub unseeded: DropletCase,
    /// At the median and the 90th percentile of the concentration at cloud entry.
    pub at_entry_p50: DropletCase,
    pub at_entry_p90: DropletCase,
}

/// Run the parcel without flare particles and with each number in `flare_n`, cm⁻³.
pub fn seeding_cases(
    ascent: &Ascent,
    background: &Population,
    flare: &str,
    kappa: f64,
    flare_n: &[f64],
) -> Option<(DropletCase, Vec<DropletCase>)> {
    flare_modes(flare)?;
    let run = |n: f64, base: Option<f64>| {
        let mut pops = vec![background.clone()];
        if n > 0.0 {
            pops.extend(flare_population(flare, n, kappa));
        }
        let a = ascend(ascent, &pops);
        DropletCase {
            flare_particles_per_cm3: n,
            peak_supersaturation_pct: a.peak_supersaturation_pct,
            background_droplets_per_cm3: a.droplets_per_cm3[0],
            flare_droplets_per_cm3: a.droplets_per_cm3.get(1).copied().unwrap_or(0.0),
            droplet_ratio: base.map_or(1.0, |b| a.total() / b),
        }
    };
    let unseeded = run(0.0, None);
    let base = unseeded.background_droplets_per_cm3;
    let seeded = flare_n.iter().map(|&n| run(n, Some(base))).collect();
    Some((unseeded, seeded))
}
