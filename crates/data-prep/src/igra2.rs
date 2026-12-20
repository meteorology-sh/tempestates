//! IGRA version 2 sounding files: the NOAA NCEI Integrated Global Radiosonde Archive.
//!
//! Formats from `igra2-data-format.txt` and `igra2-derived-format.txt` (IGRA v2.2, last
//! updated 19 January 2023), at
//! <https://www.ncei.noaa.gov/data/integrated-global-radiosonde-archive/doc/>. Columns
//! below are 1-based and inclusive, as in those documents. `-9999` (missing) and `-8888`
//! (removed by IGRA quality assurance) read as `None`; so does `-99999` in the derived
//! files.

use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

/// One sounding's header record.
#[derive(Debug, Clone, PartialEq)]
pub struct Header {
    /// Station identifier, for example `USM00072265` (Midland, Texas).
    pub id: String,
    pub year: i32,
    pub month: u32,
    pub day: u32,
    /// Nominal hour, UTC (99 = missing).
    pub hour: u32,
    /// Release time HHMM, UTC; `None` when missing (9999).
    pub reltime: Option<u32>,
    pub numlev: usize,
    /// Degrees north and east.
    pub lat: f64,
    pub lon: f64,
}

impl Header {
    /// `YYYY-MM-DDTHH`, the key the command line uses.
    pub fn key(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}T{:02}",
            self.year, self.month, self.day, self.hour
        )
    }
}

/// One data record.
#[derive(Debug, Clone, PartialEq)]
pub struct Level {
    /// 1 standard pressure level, 2 other pressure level, 3 non-pressure level.
    pub major: u8,
    /// 1 surface, 2 tropopause, 0 other.
    pub minor: u8,
    /// Pressure, Pa.
    pub p_pa: Option<f64>,
    /// Geopotential height, m above sea level.
    pub gph_m: Option<f64>,
    /// Temperature, °C.
    pub t_c: Option<f64>,
    /// Relative humidity, %.
    pub rh_pct: Option<f64>,
    /// Dew-point depression, °C.
    pub dpd_c: Option<f64>,
    /// Direction the wind blows from, degrees from north.
    pub wdir_deg: Option<f64>,
    /// Wind speed, m/s.
    pub wspd_m_s: Option<f64>,
}

impl Level {
    pub fn is_pressure_level(&self) -> bool {
        self.major == 1 || self.major == 2
    }
    pub fn is_surface(&self) -> bool {
        self.minor == 1
    }
    /// Dew point, °C, from temperature and dew-point depression (both in tenths, so the
    /// difference is rounded to tenths).
    pub fn td_c(&self) -> Option<f64> {
        Some(((self.t_c? - self.dpd_c?) * 10.0).round() / 10.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sounding {
    pub header: Header,
    pub levels: Vec<Level>,
}

/// Columns `a..=b` (1-based) of a line, or "" past its end.
fn cols(line: &str, a: usize, b: usize) -> &str {
    let bytes = line.as_bytes();
    if a > bytes.len() {
        return "";
    }
    line.get(a - 1..b.min(bytes.len())).unwrap_or("")
}

fn int(line: &str, a: usize, b: usize, n: usize, what: &str) -> Result<Option<i64>, ParseError> {
    let s = cols(line, a, b).trim();
    if s.is_empty() {
        return Ok(None);
    }
    let v: i64 = s.parse().map_err(|_| ParseError {
        line: n,
        message: format!("{what}: not an integer: {s:?}"),
    })?;
    Ok(if v == -9999 || v == -8888 || v == -99999 {
        None
    } else {
        Some(v)
    })
}

/// The value in its unit: the file's integer divided by `per_unit` (10 for tenths). A
/// division, so 277 tenths reads as exactly the nearest double to 27.7.
fn scaled(v: Option<i64>, per_unit: f64) -> Option<f64> {
    v.map(|x| x as f64 / per_unit)
}

/// A header record. Data and derived files share the first fields; NUMLEV sits one column
/// earlier in derived files, which have no LAT or LON.
fn header(line: &str, n: usize, derived: bool) -> Result<Header, ParseError> {
    let req = |a, b, what: &str| -> Result<i64, ParseError> {
        int(line, a, b, n, what)?.ok_or_else(|| ParseError {
            line: n,
            message: format!("{what} missing"),
        })
    };
    let reltime = int(line, 28, 31, n, "RELTIME")?.filter(|&t| t != 9999);
    Ok(Header {
        id: cols(line, 2, 12).trim().to_string(),
        year: req(14, 17, "YEAR")? as i32,
        month: req(19, 20, "MONTH")? as u32,
        day: req(22, 23, "DAY")? as u32,
        hour: req(25, 26, "HOUR")? as u32,
        reltime: reltime.map(|t| t as u32),
        numlev: if derived {
            req(32, 36, "NUMLEV")?
        } else {
            req(33, 36, "NUMLEV")?
        } as usize,
        // LAT and LON are given in ten-thousandths of a degree.
        lat: if derived {
            f64::NAN
        } else {
            int(line, 56, 62, n, "LAT")?.map_or(f64::NAN, |v| v as f64 / 1e4)
        },
        lon: if derived {
            f64::NAN
        } else {
            int(line, 64, 71, n, "LON")?.map_or(f64::NAN, |v| v as f64 / 1e4)
        },
    })
}

fn level(line: &str, n: usize) -> Result<Level, ParseError> {
    let digit = |c: usize, what: &str| -> Result<u8, ParseError> {
        cols(line, c, c).parse().map_err(|_| ParseError {
            line: n,
            message: format!("{what}: not a digit"),
        })
    };
    Ok(Level {
        major: digit(1, "LVLTYP1")?,
        minor: digit(2, "LVLTYP2")?,
        p_pa: scaled(int(line, 10, 15, n, "PRESS")?, 1.0),
        gph_m: scaled(int(line, 17, 21, n, "GPH")?, 1.0),
        t_c: scaled(int(line, 23, 27, n, "TEMP")?, 10.0),
        rh_pct: scaled(int(line, 29, 33, n, "RH")?, 10.0),
        dpd_c: scaled(int(line, 35, 39, n, "DPDP")?, 10.0),
        wdir_deg: scaled(int(line, 41, 45, n, "WDIR")?, 1.0),
        wspd_m_s: scaled(int(line, 47, 51, n, "WSPD")?, 10.0),
    })
}

/// Every sounding in an IGRA2 data file (`*-data.txt`, unzipped).
pub fn parse(text: &str) -> Result<Vec<Sounding>, ParseError> {
    let mut out: Vec<Sounding> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let n = i + 1;
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with('#') {
            out.push(Sounding {
                header: header(line, n, false)?,
                levels: Vec::new(),
            });
        } else {
            let s = out.last_mut().ok_or(ParseError {
                line: n,
                message: "data record before the first header".into(),
            })?;
            s.levels.push(level(line, n)?);
        }
    }
    for s in &out {
        if s.levels.len() != s.header.numlev {
            return Err(ParseError {
                line: 0,
                message: format!(
                    "sounding {} says {} levels and has {}",
                    s.header.key(),
                    s.header.numlev,
                    s.levels.len()
                ),
            });
        }
    }
    Ok(out)
}

/// The header of a derived-parameter record (`*-drvd.txt`): the sounding's own
/// diagnostics, computed by NCEI. Heights are m above the surface.
#[derive(Debug, Clone, PartialEq)]
pub struct Derived {
    pub key: String,
    pub lcl_hgt_m: Option<f64>,
    pub lfc_hgt_m: Option<f64>,
    pub lnb_hgt_m: Option<f64>,
    pub cape_j_kg: Option<f64>,
    pub cin_j_kg: Option<f64>,
}

/// The header records of an IGRA2 derived-parameter file; the per-level lines are skipped.
pub fn parse_derived(text: &str) -> Result<Vec<Derived>, ParseError> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let n = i + 1;
        if !line.starts_with('#') {
            continue;
        }
        let h = header(line, n, true)?;
        let f = |a, b, what| int(line, a, b, n, what).map(|v| scaled(v, 1.0));
        out.push(Derived {
            key: h.key(),
            lcl_hgt_m: f(92, 97, "LCLHGT")?,
            lfc_hgt_m: f(104, 109, "LFCHGT")?,
            lnb_hgt_m: f(116, 121, "LNBHGT")?,
            cape_j_kg: f(146, 151, "CAPE")?,
            cin_j_kg: f(152, 157, "CIN")?,
        });
    }
    Ok(out)
}
