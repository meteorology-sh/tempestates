//! Sounding thermodynamics for fidelity layer V1.
//!
//! From the sounding: hydrostatic pressure, a surface parcel lifted dry-adiabatically to
//! its lifting condensation level (LCL) and then along a pseudo-adiabat (liquid water
//! only, no ice latent heat, no entrainment). The LCL is cloud base. Inside the updraft a
//! particle's temperature blends from the environment to the parcel with the updraft's
//! own horizontal shape (`Flow::core_weight`); outside it is the environment. That blend
//! is a V1 modelling assumption, not a cited result.
//!
//! Formulas from Bolton (1980), `bolton1980epth` in Oracle: latent heat (eq. 2), saturation
//! vapour pressure over water (eq. 10), and LCL temperature (eq. 15). The pseudo-adiabat is
//! stepped in the environment's pressure, so the parcel keeps the equivalent potential
//! temperature of that paper's eq. 43 (tested).

use crate::config::ThermoParams;

/// Gas constant of dry air, J/(kg K).
pub const RD: f64 = 287.04;
/// Gas constant of water vapour, J/(kg K).
pub const RV: f64 = 461.5;
/// RD / RV.
pub const EPS: f64 = RD / RV;
/// Specific heat of dry air at constant pressure, J/(kg K).
pub const CPD: f64 = 1005.7;
/// Standard gravity, m/s².
pub const G: f64 = 9.80665;
/// 0 °C in kelvin.
pub const T0C: f64 = 273.15;

/// Saturation vapour pressure over liquid water, hPa (Bolton 1980, eq. 10). `t_c` in °C.
pub fn e_sat_hpa(t_c: f64) -> f64 {
    6.112 * libm::exp(17.67 * t_c / (t_c + 243.5))
}

/// Latent heat of vaporisation, J/kg, at `t_k` in K (Bolton 1980, eq. 2).
pub fn latent_heat(t_k: f64) -> f64 {
    (2.501 - 0.00237 * (t_k - T0C)) * 1e6
}

/// Mixing ratio, kg/kg, for vapour pressure `e` and pressure `p` (same units).
pub fn mixing_ratio(e: f64, p: f64) -> f64 {
    EPS * e / (p - e)
}

/// LCL temperature, K, from temperature and dew point in K (Bolton 1980, eq. 15).
pub fn lcl_temperature_k(t_k: f64, td_k: f64) -> f64 {
    1.0 / (1.0 / (td_k - 56.0) + libm::log(t_k / td_k) / 800.0) + 56.0
}

/// Slope of the pseudo-adiabat, dT/d(ln p) in K, at temperature `t_k` and pressure `p_hpa`.
/// Times g / (R_d T) it is the lapse rate in height of a parcel as warm as its
/// surroundings; a buoyant parcel cools faster than that, because pressure falls faster in
/// the colder air around it.
pub fn moist_dt_dlnp(t_k: f64, p_hpa: f64) -> f64 {
    let rs = mixing_ratio(e_sat_hpa(t_k - T0C), p_hpa);
    let lv = latent_heat(t_k);
    (RD * t_k + lv * rs) / (CPD + lv * lv * rs * EPS / (RD * t_k * t_k))
}

/// Grid spacing of the precomputed profiles, m.
const DZ: f64 = 10.0;

/// Precomputed environment and parcel profiles on a uniform height grid.
#[derive(Clone, Debug)]
pub struct Thermo {
    /// Environmental temperature, K.
    t_env: Vec<f64>,
    /// Environmental dew point, K.
    td_env: Vec<f64>,
    /// Parcel temperature, K.
    t_parcel: Vec<f64>,
    /// Pressure, hPa.
    p: Vec<f64>,
    lcl_m: f64,
    window_c: [f64; 2],
}

/// Heights where a profile first reaches the warm and cold edges of the window, m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowHeights {
    pub warm_edge_m: Option<f64>,
    pub cold_edge_m: Option<f64>,
}

fn interp_levels(levels: &[(f64, f64)], z: f64) -> f64 {
    if z <= levels[0].0 {
        return levels[0].1;
    }
    for pair in levels.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if z <= b.0 {
            return a.1 + (z - a.0) / (b.0 - a.0) * (b.1 - a.1);
        }
    }
    levels[levels.len() - 1].1
}

impl Thermo {
    /// The sounding with the parcel lifted from the ground.
    pub fn new(th: &ThermoParams) -> Self {
        Self::new_from(th, 0.0)
    }

    /// The sounding with the parcel lifted from `parcel_from_m` above ground (an elevated
    /// storm's updraft base), rounded to the 10 m grid.
    pub fn new_from(th: &ThermoParams, parcel_from_m: f64) -> Self {
        let snd = &th.sounding;
        let t_lv: Vec<(f64, f64)> = snd.iter().map(|l| (l.z, l.t_c + T0C)).collect();
        let td_lv: Vec<(f64, f64)> = snd.iter().map(|l| (l.z, l.td_c + T0C)).collect();
        let z_top = snd[snd.len() - 1].z;
        let n = (z_top / DZ).ceil() as usize + 1;
        let zs: Vec<f64> = (0..n).map(|i| i as f64 * DZ).collect();
        let t_env: Vec<f64> = zs.iter().map(|&z| interp_levels(&t_lv, z)).collect();
        let td_env: Vec<f64> = zs.iter().map(|&z| interp_levels(&td_lv, z)).collect();

        // Hydrostatic pressure with virtual temperature (trapezoid in ln p).
        let tv = |i: usize, p: f64| {
            let r = mixing_ratio(e_sat_hpa(td_env[i] - T0C), p);
            t_env[i] * (1.0 + r / EPS) / (1.0 + r)
        };
        let mut p = vec![th.surface_pressure_hpa; n];
        for i in 1..n {
            let tv0 = tv(i - 1, p[i - 1]);
            let guess = p[i - 1] * libm::exp(-G * DZ / (RD * tv0));
            let tv1 = tv(i, guess);
            p[i] = p[i - 1] * libm::exp(-G * DZ / (RD * 0.5 * (tv0 + tv1)));
        }

        // The parcel: dry adiabat to its LCL, pseudo-adiabat above.
        let i0 = ((parcel_from_m / DZ).round() as usize).min(n - 1);
        let (t_parcel, lcl_m) = lift(&zs, &t_env, &td_env, &p, i0);

        Self {
            t_env,
            td_env,
            t_parcel,
            p,
            lcl_m,
            window_c: th.window_c,
        }
    }

    fn lookup(table: &[f64], z: f64) -> f64 {
        let x = (z / DZ).max(0.0);
        let i = x.floor() as usize;
        if i + 1 >= table.len() {
            return table[table.len() - 1];
        }
        let f = x - i as f64;
        table[i] + f * (table[i + 1] - table[i])
    }

    /// Lifting condensation level of the parcel, m. This is cloud base.
    pub fn lcl_m(&self) -> f64 {
        self.lcl_m
    }

    /// Environmental temperature at height `z`, °C.
    pub fn env_t_c(&self, z: f64) -> f64 {
        Self::lookup(&self.t_env, z) - T0C
    }

    /// Parcel temperature at height `z`, °C.
    pub fn parcel_t_c(&self, z: f64) -> f64 {
        Self::lookup(&self.t_parcel, z) - T0C
    }

    /// Pressure at height `z`, hPa.
    pub fn pressure_hpa(&self, z: f64) -> f64 {
        Self::lookup(&self.p, z)
    }

    /// Temperature felt by a particle at height `z` with updraft core weight `core` in
    /// [0, 1], inside the updraft column (`z <= top`), °C.
    pub fn particle_t_c(&self, z: f64, core: f64, in_column: bool) -> f64 {
        let te = self.env_t_c(z);
        if in_column && core > 0.0 {
            te + core * (self.parcel_t_c(z) - te)
        } else {
            te
        }
    }

    /// Convective available potential energy of the parcel, J/kg: the positive
    /// buoyancy area `g (T_parcel − T_env) / T_env` above the LCL, integrated to the top of
    /// the sounding. Uses temperature, not virtual temperature, and the undilute
    /// pseudo-adiabat, so it is a diagnostic of the input sounding rather than of the
    /// prescribed storm (whose updraft speed is an input).
    pub fn cape_j_kg(&self) -> f64 {
        cape_of(&self.t_env, &self.t_parcel, self.lcl_m)
    }

    /// The parcel with the most CAPE among those lifted from the ground up to `max_from_m`
    /// (every 100 m), whatever parcel this `Thermo` was built with: its starting height, m,
    /// and its CAPE, J/kg, by the same definition as [`Thermo::cape_j_kg`]. A storm over a cool layer at the ground draws its air
    /// from above that layer, where this parcel starts.
    pub fn most_unstable(&self, max_from_m: f64) -> (f64, f64) {
        let n = self.t_env.len();
        let zs: Vec<f64> = (0..n).map(|i| i as f64 * DZ).collect();
        let step = (100.0 / DZ) as usize;
        let last = ((max_from_m / DZ) as usize).min(n.saturating_sub(2));
        let mut best = (0.0, f64::NEG_INFINITY);
        for i0 in (0..=last).step_by(step) {
            let (t_parcel, lcl_m) = lift(&zs, &self.t_env, &self.td_env, &self.p, i0);
            let cape = cape_of(&self.t_env, &t_parcel, lcl_m);
            if cape > best.1 {
                best = (zs[i0], cape);
            }
        }
        best
    }

    /// Seeding window `[cold, warm]`, °C.
    pub fn window_c(&self) -> [f64; 2] {
        self.window_c
    }

    pub fn in_window(&self, t_c: f64) -> bool {
        t_c >= self.window_c[0] && t_c <= self.window_c[1]
    }

    /// Window edge heights for the environment profile.
    pub fn window_env(&self) -> WindowHeights {
        self.window_heights(&self.t_env)
    }

    /// Window edge heights for the parcel (updraft core) profile.
    pub fn window_core(&self) -> WindowHeights {
        self.window_heights(&self.t_parcel)
    }

    fn window_heights(&self, table: &[f64]) -> WindowHeights {
        let first_below = |t_c: f64| {
            let tk = t_c + T0C;
            if table[0] <= tk {
                return Some(0.0);
            }
            table.windows(2).enumerate().find_map(|(i, w)| {
                (w[1] <= tk).then(|| (i as f64 + (w[0] - tk) / (w[0] - w[1])) * DZ)
            })
        };
        WindowHeights {
            warm_edge_m: first_below(self.window_c[1]),
            cold_edge_m: first_below(self.window_c[0]),
        }
    }
}

/// Height at which the pressure column falls to `p_target`, m (log-linear interpolation).
/// Lift a parcel from level `i0`: dry adiabat to its LCL, pseudo-adiabat above. Below
/// `i0` the parcel takes the environment's temperature. Returns the parcel temperature, K,
/// and the LCL, m.
fn lift(zs: &[f64], t_env: &[f64], td_env: &[f64], p: &[f64], i0: usize) -> (Vec<f64>, f64) {
    let n = zs.len();
    let (t0, td0, p0) = (t_env[i0], td_env[i0], p[i0]);
    let t_lcl = lcl_temperature_k(t0, td0).min(t0);
    let p_lcl = p0 * libm::pow(t_lcl / t0, CPD / RD);
    let lcl_m = height_of_pressure(p, p_lcl).max(zs[i0]);
    let mut t_parcel = t_env.to_vec();
    let mut prev = (t_lcl, p_lcl); // (T, p) of the last saturated point
    for i in i0..n {
        let z = zs[i];
        if z < lcl_m {
            t_parcel[i] = t0 * libm::pow(p[i] / p0, RD / CPD);
            continue;
        }
        // Midpoint (RK2) step in ln p.
        let (t_a, p_a) = prev;
        let dlnp = libm::log(p[i] / p_a).min(0.0);
        let t_mid = t_a + 0.5 * dlnp * moist_dt_dlnp(t_a, p_a);
        t_parcel[i] = t_a + dlnp * moist_dt_dlnp(t_mid, libm::sqrt(p_a * p[i]));
        prev = (t_parcel[i], p[i]);
    }
    (t_parcel, lcl_m)
}

/// Positive buoyancy area above the LCL, J/kg (see [`Thermo::cape_j_kg`]).
fn cape_of(t_env: &[f64], t_parcel: &[f64], lcl_m: f64) -> f64 {
    let start = (lcl_m / DZ).ceil() as usize;
    let b = |i: usize| (G * (t_parcel[i] - t_env[i]) / t_env[i]).max(0.0);
    (start..t_env.len().saturating_sub(1))
        .map(|i| 0.5 * (b(i) + b(i + 1)) * DZ)
        .sum()
}

fn height_of_pressure(p: &[f64], p_target: f64) -> f64 {
    if p_target >= p[0] {
        return 0.0;
    }
    for (i, w) in p.windows(2).enumerate() {
        if w[1] <= p_target {
            let f = libm::log(w[0] / p_target) / libm::log(w[0] / w[1]);
            return (i as f64 + f) * DZ;
        }
    }
    (p.len() - 1) as f64 * DZ
}

/// AgI ice-nucleated (frozen) fraction schemes evaluated at a temperature.
pub mod agi {
    /// Omanovic et al. (2024), eq. 1: sigmoid fit to the Marcolli et al. (2016) immersion
    /// freezing data for 400 nm AgI particles,
    /// `FF = -b / (1 + exp(-k (T - T0))) + b`, b = 0.97, k = 0.88, T0 = 263.95 K.
    /// A laboratory curve; Miller et al. (2025) measured field INFs well below it.
    pub fn o24(t_c: f64) -> f64 {
        const B: f64 = 0.97;
        const K: f64 = 0.88;
        const T0: f64 = 263.95;
        if t_c >= 0.0 {
            return 0.0;
        }
        let t_k = t_c + super::T0C;
        -B / (1.0 + libm::exp(-K * (t_k - T0))) + B
    }

    /// Miller et al. (2025), Fig. 4a: linear regression of the median in-cloud INF of 16
    /// CLOUDLAB experiments on temperature, `INF = -0.0015 T - 0.0047` (T in °C),
    /// r = -0.40, p = 0.125. Measured between -5.1 and -8.3 °C; clamped to [0, 1].
    pub fn m25(t_c: f64) -> f64 {
        if t_c >= 0.0 {
            return 0.0;
        }
        (-0.0015 * t_c - 0.0047).clamp(0.0, 1.0)
    }

    /// Temperature range of the field measurements both schemes are checked against, °C
    /// (Miller et al. 2025). Outside it an activated fraction is an extrapolation.
    pub const MEASURED_RANGE_C: [f64; 2] = [-8.3, -5.1];

    pub fn measured(t_c: f64) -> bool {
        (MEASURED_RANGE_C[0]..=MEASURED_RANGE_C[1]).contains(&t_c)
    }

    /// Ice-nucleus yield of the ICE glaciogenic pyrotechnic (Ice Crystal Engineering),
    /// nuclei per gram of pyrotechnic, from Colorado State University isothermal
    /// cloud-chamber tests at LWC 1.5 g m⁻³: DeMott (1999), as tabulated in
    /// `gilbert2016alberta` Table 2. `(°C, nuclei per gram)`, coldest first.
    pub const ICE_YIELD_TABLE: [(f64, f64); 3] =
        [(-10.5, 3.07e13), (-6.3, 6.00e12), (-4.0, 1.04e11)];

    /// Time to activate 90 % of the nuclei in the same tests, `(°C, min)`.
    pub const ICE_T90_MIN: [(f64, f64); 3] = [(-10.5, 0.73), (-6.3, 1.12), (-4.0, 4.32)];

    /// Temperatures the yield was measured at, °C.
    pub const ICE_YIELD_RANGE_C: [f64; 2] = [ICE_YIELD_TABLE[0].0, ICE_YIELD_TABLE[2].0];

    /// ICE yield at `t_c`, nuclei per gram of pyrotechnic: log-linear between the measured
    /// temperatures, held at the −10.5 °C value when colder (not extrapolated upward), and
    /// zero when warmer than −4.0 °C (not measured; AgI is ice-active below about −5 °C).
    /// The yield is for one formulation; applying it to another flare is a transfer.
    pub fn ice_yield_per_g(t_c: f64) -> f64 {
        let tab = ICE_YIELD_TABLE;
        if t_c > tab[2].0 {
            return 0.0;
        }
        if t_c <= tab[0].0 {
            return tab[0].1;
        }
        let w = if t_c <= tab[1].0 {
            (tab[0], tab[1])
        } else {
            (tab[1], tab[2])
        };
        let ((t0, y0), (t1, y1)) = w;
        let f = (t_c - t0) / (t1 - t0);
        let (l0, l1) = (libm::log10(y0), libm::log10(y1));
        libm::pow(10.0, l0 + f * (l1 - l0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SoundingLevel;

    fn sounding(t0: f64, td0: f64) -> ThermoParams {
        // Dry-adiabatic-ish lower layer, then a 6.5 K/km lapse rate.
        ThermoParams {
            surface_pressure_hpa: 1000.0,
            sounding: vec![
                SoundingLevel {
                    z: 0.0,
                    t_c: t0,
                    td_c: td0,
                },
                SoundingLevel {
                    z: 15000.0,
                    t_c: t0 - 6.5 * 15.0,
                    td_c: td0 - 6.5 * 15.0 - 10.0,
                },
            ],
            window_c: [-15.0, -5.0],
            source: None,
        }
    }

    #[test]
    fn most_unstable_parcel_starts_above_a_cool_layer_at_the_ground() {
        // Cool air at the ground under a warm, saturated layer at 1 km: the surface parcel
        // has no CAPE, a parcel from the warm layer has.
        let lv = |z: f64, t_c: f64, td_c: f64| SoundingLevel { z, t_c, td_c };
        let th = ThermoParams {
            surface_pressure_hpa: 1000.0,
            sounding: vec![
                lv(0.0, 12.0, 6.0),
                lv(800.0, 10.0, 9.0),
                lv(1000.0, 22.0, 22.0),
                lv(15000.0, 22.0 - 6.5 * 14.0, -80.0),
            ],
            window_c: [-15.0, -5.0],
            source: None,
        };
        let t = Thermo::new(&th);
        let (from, cape) = t.most_unstable(3000.0);
        assert_eq!(t.cape_j_kg(), 0.0);
        // Lifted from there, the parcel has that CAPE and a cloud base at or above it.
        let elevated = Thermo::new_from(&th, from);
        assert_eq!(elevated.cape_j_kg(), cape);
        assert!(elevated.lcl_m() >= from);
        assert!((500.0..=1500.0).contains(&from), "{from}");
        assert!(cape > 100.0, "{cape}");
    }

    #[test]
    fn cape_is_zero_when_stable_and_positive_when_conditionally_unstable() {
        let mut stable = sounding(30.0, 20.0);
        stable.sounding[1].t_c = 30.0; // isothermal: the lifted parcel is always colder
        stable.sounding[1].td_c = -20.0;
        assert_eq!(Thermo::new(&stable).cape_j_kg(), 0.0);
        let cape = Thermo::new(&sounding(30.0, 20.0)).cape_j_kg();
        assert!(cape > 500.0 && cape < 6000.0, "{cape}");
    }

    #[test]
    fn ice_yield_follows_the_table_and_its_limits() {
        for (t, y) in agi::ICE_YIELD_TABLE {
            let got = agi::ice_yield_per_g(t);
            assert!((got / y - 1.0).abs() < 1e-12, "{t}: {got} vs {y}");
        }
        assert_eq!(agi::ice_yield_per_g(-3.9), 0.0);
        assert_eq!(agi::ice_yield_per_g(5.0), 0.0);
        assert_eq!(agi::ice_yield_per_g(-30.0), 3.07e13);
        // Monotone: colder never yields fewer nuclei.
        let mut last = 0.0;
        for k in 0..=200 {
            let y = agi::ice_yield_per_g(-4.0 - k as f64 * 0.05);
            assert!(y >= last, "{k}");
            last = y;
        }
        // Log-linear midpoint between -6.3 and -4.0 °C is the geometric mean.
        let mid = agi::ice_yield_per_g(-5.15);
        assert!((mid / (6.00e12f64 * 1.04e11).sqrt() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn saturation_vapour_pressure_reference_values() {
        assert!((e_sat_hpa(0.0) - 6.112).abs() < 1e-12);
        // Bolton (1980) is within 0.1 % of the reference 23.39 hPa at 20 °C.
        assert!(
            (e_sat_hpa(20.0) - 23.39).abs() < 0.05,
            "{}",
            e_sat_hpa(20.0)
        );
    }

    #[test]
    fn moist_lapse_rate_textbook_value() {
        // About 4.3 K/km at 1000 hPa and 20 °C; it approaches the dry rate (9.75) when cold.
        let per_km = |t: f64, p: f64| moist_dt_dlnp(t, p) * G / (RD * t) * 1000.0;
        let g20 = per_km(293.15, 1000.0);
        assert!((g20 - 4.3).abs() < 0.15, "{g20}");
        let gcold = per_km(233.15, 300.0);
        assert!(gcold > 8.9 && gcold < G / CPD * 1000.0, "{gcold}");
    }

    /// Equivalent potential temperature of saturated air, K (Bolton 1980, eq. 43).
    fn theta_e(t_k: f64, p_hpa: f64) -> f64 {
        let r = mixing_ratio(e_sat_hpa(t_k - T0C), p_hpa) * 1000.0;
        t_k * (1000.0 / p_hpa).powf(0.2854 * (1.0 - 0.28e-3 * r))
            * ((3.376 / t_k - 0.00254) * r * (1.0 + 0.81e-3 * r)).exp()
    }

    #[test]
    fn parcel_keeps_boltons_equivalent_potential_temperature() {
        for (t0, td0) in [(32.0, 24.0), (30.0, 20.0), (25.0, 15.0)] {
            let th = Thermo::new(&sounding(t0, td0));
            let at = |z: f64| theta_e(th.parcel_t_c(z) + T0C, th.pressure_hpa(z));
            let start = at(th.lcl_m() + 10.0);
            let mut z = th.lcl_m() + 10.0;
            while z < 14_000.0 {
                // Eq. 43 is itself within 0.3 K.
                assert!(
                    (at(z) - start).abs() < 0.3,
                    "{t0}/{td0} at {z} m: {}",
                    at(z) - start
                );
                z += 100.0;
            }
        }
    }

    #[test]
    fn lcl_follows_the_dew_point_depression() {
        // Rule of thumb: about 125 m per kelvin of dew-point depression.
        let th = Thermo::new(&sounding(30.0, 20.0));
        let lcl = th.lcl_m();
        assert!((lcl - 1250.0).abs() < 120.0, "{lcl}");
        // Saturated surface parcel: cloud base at the ground.
        assert!(Thermo::new(&sounding(25.0, 25.0)).lcl_m() < 1.0);
    }

    #[test]
    fn parcel_is_dry_adiabatic_below_lcl_and_moist_above() {
        let th = Thermo::new(&sounding(30.0, 20.0));
        let lcl = th.lcl_m();
        let dry = (th.parcel_t_c(100.0) - th.parcel_t_c(lcl - 100.0)) / (lcl - 200.0) * 1000.0;
        assert!((dry - 9.76).abs() < 0.3, "dry lapse {dry} K/km");
        let moist = (th.parcel_t_c(lcl + 100.0) - th.parcel_t_c(lcl + 600.0)) / 500.0 * 1000.0;
        assert!(moist > 3.0 && moist < 5.5, "moist lapse {moist} K/km");
    }

    #[test]
    fn hydrostatic_pressure_is_reasonable() {
        let th = Thermo::new(&sounding(30.0, 20.0));
        // A warm column: 500 hPa near 5.8-6.0 km.
        let mut z = 0.0;
        while th.pressure_hpa(z) > 500.0 {
            z += 10.0;
        }
        assert!((5600.0..6100.0).contains(&z), "{z}");
    }

    #[test]
    fn window_heights_bracket_the_window() {
        let th = Thermo::new(&sounding(30.0, 20.0));
        for w in [th.window_env(), th.window_core()] {
            let (a, b) = (w.warm_edge_m.unwrap(), w.cold_edge_m.unwrap());
            assert!(a < b);
            assert!((th.env_t_c(a) - -5.0).abs() < 0.6 || (th.parcel_t_c(a) - -5.0).abs() < 0.6);
        }
        // The core is warmer than the environment above the LCL, so its window sits higher.
        assert!(th.window_core().warm_edge_m > th.window_env().warm_edge_m);
    }

    #[test]
    fn agi_schemes() {
        // O24 is b/2 at T0 = 263.95 K and saturates at b when cold.
        assert!((agi::o24(263.95 - T0C) - 0.485).abs() < 1e-12);
        assert!((agi::o24(-40.0) - 0.97).abs() < 1e-3);
        assert_eq!(agi::o24(1.0), 0.0);
        // M25 over the measured range spans about 0.3 % to 0.8 %.
        assert!((agi::m25(-5.1) - 0.00295).abs() < 1e-9);
        assert!((agi::m25(-8.3) - 0.00775).abs() < 1e-9);
        assert_eq!(agi::m25(-2.0), 0.0);
        // The laboratory curve is far above the field fit inside the measured range.
        assert!(agi::o24(-6.5) > 5.0 * agi::m25(-6.5));
    }
}
