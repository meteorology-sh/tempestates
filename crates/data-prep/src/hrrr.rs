//! One HRRR model column, as written by `scripts/hrrr-column.mjs`, as the engine's
//! environment.
//!
//! The column holds HRRR's pressure-level height, temperature, dew point and wind, the
//! surface pressure and height, the 2 m temperature and dew point and the 10 m wind at one
//! grid point, and HRRR's own CAPE, LCL and equilibrium-level heights. HRRR extrapolates
//! pressure levels below the ground; those are left out. The 2 m values are the surface
//! level (as a radiosonde's surface record is), and the 10 m wind is put at 10 m.
//!
//! HRRR stores winds relative to its Lambert conformal grid. They are turned to east and
//! north with the standard rotation for that projection: the grid's y axis at longitude
//! λ is turned from true north by n(λ − λ0), where λ0 is the grid's orientation longitude
//! (`LoV`) and n its cone constant (sin of the standard latitude for a tangent cone).

use sim_core::{SoundingLevel, WindLevel};

use crate::environment::Environment;

#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub short_name: String,
    pub type_of_level: String,
    pub level: f64,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub source_url: String,
    /// Cycle as YYYY-MM-DDTHH, and forecast hour.
    pub cycle: String,
    pub fhour: u32,
    pub requested: (f64, f64),
    /// Nearest grid point (latitude, longitude) and its distance from the requested one, km.
    pub nearest: (f64, f64),
    pub distance_km: f64,
    pub grid_type: String,
    pub lov_deg: f64,
    pub latin1_deg: f64,
    pub latin2_deg: f64,
    pub uv_relative_to_grid: bool,
    pub records: Vec<Record>,
}

/// HRRR's own diagnostics at the column, as stored (heights are geopotential heights above
/// sea level, GRIB2 `HGT`).
#[derive(Debug, Clone, PartialEq)]
pub struct ModelDiagnostics {
    pub cape_j_kg: Option<f64>,
    pub lcl_gph_m: Option<f64>,
    pub el_gph_m: Option<f64>,
}

fn header_words<'a>(text: &'a str, tag: &str) -> Result<Vec<&'a str>, String> {
    text.lines()
        .find_map(|l| l.strip_prefix(&format!("# {tag} ")))
        .map(|r| r.split_whitespace().collect())
        .ok_or_else(|| format!("column header has no '# {tag}' line"))
}

fn num(s: &str, what: &str) -> Result<f64, String> {
    s.parse::<f64>()
        .map_err(|_| format!("{what}: '{s}' is not a number"))
}

/// Read a column file.
pub fn parse(text: &str) -> Result<Column, String> {
    if !text.starts_with("# tempestates HRRR column v1") {
        return Err("not a tempestates HRRR column (v1)".into());
    }
    let source = header_words(text, "source")?;
    let cycle = header_words(text, "cycle")?;
    let req = header_words(text, "requested")?;
    let near = header_words(text, "nearest")?;
    let grid = header_words(text, "grid")?;
    if cycle.len() < 3 || req.len() < 2 || near.len() < 4 || grid.len() < 9 {
        return Err("column header is short".into());
    }
    let named = |key: &str| -> Result<f64, String> {
        let i = grid
            .iter()
            .position(|w| *w == key)
            .ok_or_else(|| format!("grid line has no {key}"))?;
        num(
            grid.get(i + 1).ok_or(format!("grid {key} has no value"))?,
            key,
        )
    };
    let mut records = Vec::new();
    let mut table = false;
    for line in text.lines() {
        if line.starts_with('#') {
            continue;
        }
        if line.starts_with("shortName\t") {
            table = true;
            continue;
        }
        if !table || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 4 {
            return Err(format!("record line '{line}' does not have 4 fields"));
        }
        records.push(Record {
            short_name: f[0].to_string(),
            type_of_level: f[1].to_string(),
            level: num(f[2], "level")?,
            value: num(f[3], f[0])?,
        });
    }
    Ok(Column {
        source_url: source.first().ok_or("no source URL")?.to_string(),
        cycle: cycle[0].to_string(),
        fhour: cycle[2]
            .parse()
            .map_err(|_| format!("bad forecast hour '{}'", cycle[2]))?,
        requested: (num(req[0], "latitude")?, num(req[1], "longitude")?),
        nearest: (num(near[0], "latitude")?, num(near[1], "longitude")?),
        distance_km: num(near[3], "distance")?,
        grid_type: grid[0].to_string(),
        lov_deg: named("LoV")?,
        latin1_deg: named("Latin1")?,
        latin2_deg: named("Latin2")?,
        uv_relative_to_grid: named("uvRelativeToGrid")? != 0.0,
        records,
    })
}

/// The Lambert conformal cone constant for standard latitudes `latin1`, `latin2` (degrees).
pub fn cone_constant(latin1: f64, latin2: f64) -> f64 {
    let (a, b) = (latin1.to_radians(), latin2.to_radians());
    if (latin1 - latin2).abs() < 1e-9 {
        libm::sin(a)
    } else {
        let t = |p: f64| libm::tan(std::f64::consts::FRAC_PI_4 - p / 2.0);
        libm::log(libm::cos(a) / libm::cos(b)) / libm::log(t(a) / t(b))
    }
}

/// Grid-relative wind (u, v) at longitude `lon` (degrees) to east and north components.
pub fn earth_relative(u: f64, v: f64, lon: f64, lov: f64, cone: f64) -> (f64, f64) {
    let mut d = lon - lov;
    while d > 180.0 {
        d -= 360.0;
    }
    while d < -180.0 {
        d += 360.0;
    }
    let a = (cone * d).to_radians();
    let (s, c) = (libm::sin(a), libm::cos(a));
    (c * u + s * v, -s * u + c * v)
}

impl Column {
    fn get(&self, name: &str, type_of_level: &str, level: f64) -> Option<f64> {
        self.records
            .iter()
            .find(|r| r.short_name == name && r.type_of_level == type_of_level && r.level == level)
            .map(|r| r.value)
    }

    /// Pressure levels in the column, hPa, from the bottom up.
    pub fn pressure_levels(&self) -> Vec<f64> {
        let mut p: Vec<f64> = self
            .records
            .iter()
            .filter(|r| r.type_of_level == "isobaricInhPa" && r.short_name == "gh")
            .map(|r| r.level)
            .collect();
        p.sort_by(|a, b| b.total_cmp(a));
        p.dedup();
        p
    }

    pub fn diagnostics(&self) -> ModelDiagnostics {
        ModelDiagnostics {
            cape_j_kg: self.get("cape", "surface", 0.0),
            lcl_gph_m: self.get("gh", "adiabaticCondensation", 0.0),
            el_gph_m: self.get("gh", "equilibrium", 0.0),
        }
    }

    fn wind(&self, u: f64, v: f64) -> (f64, f64) {
        if self.uv_relative_to_grid {
            let cone = cone_constant(self.latin1_deg, self.latin2_deg);
            earth_relative(u, v, self.nearest.1, self.lov_deg, cone)
        } else {
            (u, v)
        }
    }

    /// Valid time as YYYY-MM-DD HH UTC (cycle plus forecast hour).
    pub fn valid(&self) -> String {
        let (y, m, d, h) = (
            &self.cycle[0..4],
            &self.cycle[5..7],
            &self.cycle[8..10],
            &self.cycle[11..13],
        );
        let (y, m, d, h): (i64, i64, i64, i64) = (
            y.parse().unwrap_or(0),
            m.parse().unwrap_or(0),
            d.parse().unwrap_or(0),
            h.parse().unwrap_or(0),
        );
        // Days from civil date and back (proleptic Gregorian), to add the forecast hour.
        let days = |y: i64, m: i64, d: i64| {
            let y = if m <= 2 { y - 1 } else { y };
            let era = y.div_euclid(400);
            let yoe = y - era * 400;
            let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
            era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy
        };
        let total = days(y, m, d) * 24 + h + self.fhour as i64;
        let (z, h) = (total.div_euclid(24), total.rem_euclid(24));
        let era = z.div_euclid(146097);
        let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
        format!("{y:04}-{m:02}-{d:02} {h:02} UTC")
    }
}

/// The column up to `max_z_agl` m above the model surface.
pub fn environment(c: &Column, max_z_agl: f64) -> Result<Environment, String> {
    if c.grid_type != "lambert" && c.uv_relative_to_grid {
        return Err(format!(
            "grid-relative winds on a '{}' grid are not handled",
            c.grid_type
        ));
    }
    let need = |name: &str, t: &str, l: f64| {
        c.get(name, t, l)
            .ok_or_else(|| format!("the column has no {name} at {t} {l}"))
    };
    let p_sfc = need("sp", "surface", 0.0)? / 100.0;
    let z0 = need("orog", "surface", 0.0)?;
    let t2 = need("2t", "heightAboveGround", 2.0)?;
    let d2 = need("2d", "heightAboveGround", 2.0)?;
    let (u10, v10) = c.wind(
        need("10u", "heightAboveGround", 10.0)?,
        need("10v", "heightAboveGround", 10.0)?,
    );
    let r1 = |x: f64| (x * 10.0).round() / 10.0;
    let r2 = |x: f64| (x * 100.0).round() / 100.0;
    let mut env = Environment {
        surface_gph_m: r1(z0),
        surface_pressure_hpa: r2(p_sfc),
        sounding: vec![SoundingLevel {
            z: 0.0,
            t_c: r2(t2 - 273.15),
            td_c: r2(d2 - 273.15),
        }],
        wind: vec![WindLevel {
            z: 10.0,
            u: r2(u10),
            v: r2(v10),
        }],
        sounding_p_hpa: vec![r2(p_sfc)],
        heights_filled: 0,
        no_humidity: 0,
        no_wind: 0,
        not_rising: 0,
        height_only: 0,
        below_surface: 0,
    };
    for p in c.pressure_levels() {
        let Some(gh) = c.get("gh", "isobaricInhPa", p) else {
            continue;
        };
        let z = r1(gh - z0);
        // HRRR fills levels below the ground by extrapolation.
        if p >= p_sfc || z <= 0.0 {
            env.below_surface += 1;
            continue;
        }
        if z > max_z_agl {
            break;
        }
        match (
            c.get("t", "isobaricInhPa", p),
            c.get("dpt", "isobaricInhPa", p),
        ) {
            (Some(t), Some(td)) => {
                if env.sounding.last().is_some_and(|l| z <= l.z) {
                    env.not_rising += 1;
                } else {
                    env.sounding.push(SoundingLevel {
                        z,
                        t_c: r2(t - 273.15),
                        td_c: r2(td - 273.15),
                    });
                    env.sounding_p_hpa.push(p);
                }
            }
            _ => env.no_humidity += 1,
        }
        match (
            c.get("u", "isobaricInhPa", p),
            c.get("v", "isobaricInhPa", p),
        ) {
            (Some(u), Some(v)) => {
                if env.wind.last().is_some_and(|l| z <= l.z) {
                    env.not_rising += 1;
                } else {
                    let (u, v) = c.wind(u, v);
                    env.wind.push(WindLevel {
                        z,
                        u: r2(u),
                        v: r2(v),
                    });
                }
            }
            _ => env.no_wind += 1,
        }
    }
    if env.sounding.len() < 2 || env.wind.len() < 2 {
        return Err("fewer than two usable levels above the model surface".into());
    }
    Ok(env)
}

/// Provenance for `thermo.source`.
pub fn source_note(c: &Column, env: &Environment, max_z: f64) -> String {
    let hemi = |x: f64, p: &str, n: &str| format!("{:.2} {}", x.abs(), if x < 0.0 { n } else { p });
    let kind = if c.fhour == 0 {
        "analysis".to_string()
    } else {
        format!("{} h forecast", c.fhour)
    };
    format!(
        "model: HRRR {kind} valid {}, cycle {} UTC, from NOAA's HRRR archive on AWS; nearest 3 km grid point \
         {}, {} ({:.1} km from {}, {}), model surface {:.0} m; {} pressure levels kept up to {max_z:.0} m above \
         the model surface, {} below it left out; 2 m temperature and dew point as the surface level; winds \
         turned from grid to east and north",
        c.valid(),
        c.cycle.replace('T', " "),
        hemi(c.nearest.0, "N", "S"),
        hemi(c.nearest.1, "E", "W"),
        c.distance_km,
        hemi(c.requested.0, "N", "S"),
        hemi(c.requested.1, "E", "W"),
        env.surface_gph_m,
        env.sounding.len() - 1,
        env.below_surface,
    )
}
