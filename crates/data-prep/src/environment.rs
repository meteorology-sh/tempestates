//! An observed sounding as the engine's environment: the `thermo` block (surface pressure
//! and a temperature and dew-point profile in height above ground) and the `wind` profile.
//!
//! Only pressure levels are used. Their heights are the reported geopotential heights
//! where given; a missing height is filled by the hypsometric equation from the level
//! below, with virtual temperature (the engine's own constants and vapour-pressure
//! formula). Height-only wind levels are left out: their reported heights are on a
//! coarse fixed ladder, and the pressure levels carry wind at fine spacing in the files
//! checked.

use sim_core::thermo::{e_sat_hpa, mixing_ratio, EPS, G, RD, T0C};
use sim_core::{SoundingLevel, ThermoParams, WindLevel};

use crate::igra2::{Level, Sounding};

/// What the conversion kept and why it left levels out.
#[derive(Debug, Clone, PartialEq)]
pub struct Environment {
    /// Station elevation (surface geopotential height), m above sea level.
    pub surface_gph_m: f64,
    pub surface_pressure_hpa: f64,
    pub sounding: Vec<SoundingLevel>,
    pub wind: Vec<WindLevel>,
    /// Observed pressure at each `sounding` level, hPa (for the hydrostatic check).
    pub sounding_p_hpa: Vec<f64>,
    /// Pressure levels whose height was filled hypsometrically.
    pub heights_filled: usize,
    /// Pressure levels without temperature or dew point, left out of `sounding`.
    pub no_humidity: usize,
    /// Pressure levels without wind, left out of `wind`.
    pub no_wind: usize,
    /// Levels dropped because their height did not rise above the level before.
    pub not_rising: usize,
    /// Height-only (non-pressure) levels, not used.
    pub height_only: usize,
    /// Pressure levels below the surface (listed by a few radiosonde files; extrapolated
    /// by a model), not used.
    pub below_surface: usize,
    /// Levels whose dew point was above the temperature (a model's relative humidity over
    /// 100 %), set to the temperature.
    pub dew_point_capped: usize,
}

/// Virtual temperature, K, at temperature `t_c` and dew point `td_c` (°C), pressure `p` hPa.
pub fn virtual_temperature_k(t_c: f64, td_c: Option<f64>, p_hpa: f64) -> f64 {
    let t = t_c + T0C;
    match td_c {
        Some(td) => {
            let r = mixing_ratio(e_sat_hpa(td), p_hpa);
            t * (1.0 + r / EPS) / (1.0 + r)
        }
        None => t,
    }
}

/// Thickness between two pressure levels, m, from the hypsometric equation with the mean
/// of the two virtual temperatures.
pub fn thickness_m(p_lo_hpa: f64, tv_lo_k: f64, p_hi_hpa: f64, tv_hi_k: f64) -> f64 {
    RD * 0.5 * (tv_lo_k + tv_hi_k) / G * libm::log(p_lo_hpa / p_hi_hpa)
}

/// Heights (m above sea level) of a sounding's pressure levels, in file order: the reported
/// geopotential height, or with `ignore_reported` every height above the surface filled
/// hypsometrically from the level below. `None` where a level has no pressure or
/// temperature to integrate through.
pub fn pressure_level_heights(s: &Sounding, ignore_reported: bool) -> Vec<Option<f64>> {
    let mut out = Vec::new();
    let mut below: Option<(f64, f64, f64)> = None; // (p hPa, Tv K, z m) of the last level with all three
    for l in s.levels.iter().filter(|l| l.is_pressure_level()) {
        let (Some(p_pa), Some(t)) = (l.p_pa, l.t_c) else {
            out.push(if ignore_reported { None } else { l.gph_m });
            continue;
        };
        let p = p_pa / 100.0;
        let tv = virtual_temperature_k(t, l.td_c(), p);
        let reported = if ignore_reported && !l.is_surface() {
            None
        } else {
            l.gph_m
        };
        let z = reported.or_else(|| below.map(|(pb, tvb, zb)| zb + thickness_m(pb, tvb, p, tv)));
        if let Some(z) = z {
            below = Some((p, tv, z));
        }
        out.push(z);
    }
    out
}

fn surface(s: &Sounding) -> Result<&Level, String> {
    s.levels
        .iter()
        .find(|l| l.is_surface())
        .ok_or_else(|| format!("sounding {} has no surface level", s.header.key()))
}

/// Convert a sounding up to `max_z_agl` m above the surface.
pub fn environment(s: &Sounding, max_z_agl: f64) -> Result<Environment, String> {
    let sfc = surface(s)?;
    let (Some(p0), Some(z0)) = (sfc.p_pa, sfc.gph_m) else {
        return Err("the surface level needs pressure and height".into());
    };
    if sfc.t_c.is_none() || sfc.dpd_c.is_none() {
        return Err("the surface level needs temperature and dew point".into());
    }
    let heights = pressure_level_heights(s, false);
    let reported = s
        .levels
        .iter()
        .filter(|l| l.is_pressure_level())
        .map(|l| l.gph_m.is_some());
    let mut env = Environment {
        surface_gph_m: z0,
        surface_pressure_hpa: p0 / 100.0,
        sounding: Vec::new(),
        wind: Vec::new(),
        sounding_p_hpa: Vec::new(),
        heights_filled: 0,
        no_humidity: 0,
        no_wind: 0,
        not_rising: 0,
        height_only: s.levels.iter().filter(|l| !l.is_pressure_level()).count(),
        below_surface: 0,
        dew_point_capped: 0,
    };
    let pressure_levels = s.levels.iter().filter(|l| l.is_pressure_level());
    // Levels below the surface (a few files list them) are skipped.
    let mut seen_surface = false;
    for ((l, z), had) in pressure_levels.zip(heights).zip(reported) {
        seen_surface |= l.is_surface();
        if !seen_surface {
            env.below_surface += 1;
            continue;
        }
        let Some(z) = z else { continue };
        if !had {
            env.heights_filled += 1;
        }
        // Reported heights are whole metres; a filled one is kept to 0.1 m.
        let z = ((z - z0) * 10.0).round() / 10.0;
        if z > max_z_agl {
            break;
        }
        match (l.t_c, l.td_c(), l.p_pa) {
            (Some(t), Some(td), Some(p)) => {
                if env.sounding.last().is_some_and(|last| z <= last.z) {
                    env.not_rising += 1;
                } else {
                    env.sounding.push(SoundingLevel {
                        z,
                        t_c: t,
                        td_c: td,
                    });
                    env.sounding_p_hpa.push(p / 100.0);
                }
            }
            _ => env.no_humidity += 1,
        }
        match (l.wdir_deg, l.wspd_m_s) {
            (Some(dir), Some(speed)) => {
                if env.wind.last().is_some_and(|last| z <= last.z) {
                    env.not_rising += 1;
                } else {
                    // Meteorological direction: where the wind blows from.
                    let a = dir.to_radians();
                    // To 0.01 m/s, below the reported 0.1 m/s.
                    let r2 = |x: f64| (x * 100.0).round() / 100.0;
                    env.wind.push(WindLevel {
                        z,
                        u: r2(-speed * libm::sin(a)),
                        v: r2(-speed * libm::cos(a)),
                    });
                }
            }
            _ => env.no_wind += 1,
        }
    }
    if env.sounding.first().map(|l| l.z) != Some(0.0) {
        return Err("no usable surface level for the sounding".into());
    }
    Ok(env)
}

impl Environment {
    /// The `thermo` block, with `window_c` and a provenance note.
    pub fn thermo(&self, window_c: [f64; 2], source: String) -> ThermoParams {
        ThermoParams {
            surface_pressure_hpa: self.surface_pressure_hpa,
            sounding: self.sounding.clone(),
            window_c,
            source: Some(source),
        }
    }

    /// Wind at height `z` (linear between levels, constant beyond the ends).
    pub fn wind_at(&self, z: f64) -> (f64, f64) {
        let w = &self.wind;
        if z <= w[0].z {
            return (w[0].u, w[0].v);
        }
        for p in w.windows(2) {
            if z <= p[1].z {
                let f = (z - p[0].z) / (p[1].z - p[0].z);
                return (
                    p[0].u + f * (p[1].u - p[0].u),
                    p[0].v + f * (p[1].v - p[0].v),
                );
            }
        }
        let l = &w[w.len() - 1];
        (l.u, l.v)
    }

    /// Height-weighted mean wind between `z0` and `z1`, m/s (1 m steps of the linear profile).
    pub fn mean_wind(&self, z0: f64, z1: f64) -> (f64, f64) {
        let n = ((z1 - z0).round() as usize).max(1);
        let (mut su, mut sv) = (0.0, 0.0);
        for k in 0..n {
            let (u, v) = self.wind_at(z0 + (k as f64 + 0.5) * (z1 - z0) / n as f64);
            su += u;
            sv += v;
        }
        (su / n as f64, sv / n as f64)
    }

    /// Magnitude of the vector wind difference between `z0` and `z1`, m/s.
    pub fn bulk_shear(&self, z0: f64, z1: f64) -> f64 {
        let (a, b) = (self.wind_at(z0), self.wind_at(z1));
        (b.0 - a.0).hypot(b.1 - a.1)
    }
}

/// Pretty JSON with every object of plain values (a sounding or wind level) on one line,
/// height first, and every array of plain values on one line.
pub fn compact_json(v: &serde_json::Value) -> String {
    let pretty = serde_json::to_string_pretty(v).expect("a Value always serializes");
    let lines: Vec<&str> = pretty.lines().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.trim() == "{" {
            // An object in an array: collapse it if every line before its closing brace is a
            // plain `"key": value`.
            let mut j = i + 1;
            let mut plain = true;
            while j < lines.len() && !lines[j].trim_start().starts_with('}') {
                let t = lines[j].trim();
                plain &= t.starts_with('"') && !t.ends_with('{') && !t.ends_with('[');
                j += 1;
            }
            if plain && j < lines.len() && j > i + 1 {
                let mut fields: Vec<&str> = lines[i + 1..j]
                    .iter()
                    .map(|l| l.trim().trim_end_matches(','))
                    .collect();
                // Height first: `{ "z": …, "t_c": …, "td_c": … }`.
                fields.sort_by_key(|f| !f.starts_with("\"z\":"));
                let close = lines[j].trim_start();
                out.push_str(line.trim_end());
                out.push(' ');
                out.push_str(&fields.join(", "));
                out.push(' ');
                out.push_str(close);
                out.push('\n');
                i = j + 1;
                continue;
            }
        }
        if line.trim_end().ends_with('[') {
            // An array of plain values on one line: `[0.0, 0.0]`.
            let mut j = i + 1;
            let mut plain = true;
            while j < lines.len() && !lines[j].trim_start().starts_with(']') {
                let t = lines[j].trim();
                plain &= !t.starts_with('{') && !t.starts_with('[') && !t.contains(':');
                j += 1;
            }
            if plain && j < lines.len() && j > i + 1 {
                let items: Vec<&str> = lines[i + 1..j]
                    .iter()
                    .map(|l| l.trim().trim_end_matches(','))
                    .collect();
                out.push_str(line.trim_end());
                out.push_str(&items.join(", "));
                out.push_str(lines[j].trim_start());
                out.push('\n');
                i = j + 1;
                continue;
            }
        }
        out.push_str(line);
        out.push('\n');
        i += 1;
    }
    out
}
