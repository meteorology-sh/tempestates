//! A GRIB2 reader for the HRRR records the operator page fetches.
//!
//! It reads what NOAA's HRRR pressure-level files (`wrfprs`) use: the Lambert conformal
//! grid (template 3.30), the analysis or forecast product (4.0), and simple packing (5.0)
//! or complex packing with or without spatial differencing (5.2, 5.3), with or without a
//! bitmap. Anything else is refused with the template number. The layout follows the WMO
//! GRIB2 Manual on Codes (FM 92 GRIB edition 2); octet numbers in comments count from 1,
//! as the manual does.
//!
//! The grid is found on the sphere HRRR declares (shape 6: radius 6 371 229 m). The
//! nearest grid point to a requested latitude and longitude is the closest by great-circle
//! distance of the four around its projected position, as ECMWF eccodes chooses it.

use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};

/// One GRIB2 message, borrowed from the bytes it was read from.
#[derive(Debug, Clone)]
pub struct Message<'a> {
    pub discipline: u8,
    pub grid: Lambert,
    pub category: u8,
    pub number: u8,
    /// Type of the first fixed surface (code table 4.5) and its value.
    pub surface_type: u8,
    pub surface_value: f64,
    pub n_points: usize,
    packing: Packing,
    bitmap: Option<&'a [u8]>,
    data: &'a [u8],
}

/// The Lambert conformal grid of template 3.30.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lambert {
    pub nx: usize,
    pub ny: usize,
    pub la1_deg: f64,
    pub lo1_deg: f64,
    pub lad_deg: f64,
    pub lov_deg: f64,
    pub dx_m: f64,
    pub dy_m: f64,
    pub latin1_deg: f64,
    pub latin2_deg: f64,
    /// Flag table 3.4.
    pub scanning_mode: u8,
    /// Flag table 3.3, bit 5: u and v relative to the grid's x and y.
    pub uv_relative_to_grid: bool,
    pub radius_m: f64,
}

#[derive(Debug, Clone, Copy)]
struct Packing {
    template: u16,
    reference: f64,
    binary_scale: i32,
    decimal_scale: i32,
    bits: u8,
    // Complex packing (5.2, 5.3).
    missing_management: u8,
    groups: usize,
    width_reference: u8,
    width_bits: u8,
    length_reference: u32,
    length_increment: u8,
    last_length: u32,
    length_bits: u8,
    // Spatial differencing (5.3).
    order: u8,
    extra_octets: u8,
}

fn be(b: &[u8]) -> u64 {
    b.iter().fold(0u64, |a, &x| (a << 8) | x as u64)
}

/// A sign-and-magnitude integer: the high bit is the sign.
fn signed(b: &[u8]) -> i64 {
    let n = b.len() * 8;
    let v = be(b);
    let mag = (v & ((1u64 << (n - 1)) - 1)) as i64;
    if v >> (n - 1) == 1 {
        -mag
    } else {
        mag
    }
}

fn at<'a>(s: &'a [u8], from: usize, to: usize, what: &str) -> Result<&'a [u8], String> {
    s.get(from - 1..to)
        .ok_or_else(|| format!("GRIB2 {what}: section is {} octets, needs {to}", s.len()))
}

/// Split concatenated GRIB2 messages and read each.
pub fn messages(bytes: &[u8]) -> Result<Vec<Message<'_>>, String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 16 <= bytes.len() {
        if &bytes[i..i + 4] != b"GRIB" {
            return Err(format!("no GRIB marker at byte {i}"));
        }
        let len = be(&bytes[i + 8..i + 16]) as usize;
        let msg = bytes.get(i..i + len).ok_or_else(|| {
            format!(
                "message at byte {i} is {len} bytes; only {} left",
                bytes.len() - i
            )
        })?;
        out.push(Message::read(msg)?);
        i += len;
    }
    if out.is_empty() {
        return Err("no GRIB2 message".into());
    }
    Ok(out)
}

/// How many leading bytes of a message are needed to read the value at grid index
/// `index`, given its first `prefix.len()` bytes. When the prefix is too short to tell, the
/// answer is a longer prefix to ask with again; it never exceeds the message's length.
pub fn needed_len(prefix: &[u8], index: usize) -> Result<usize, String> {
    if prefix.len() < 16 {
        return Ok(16);
    }
    if &prefix[0..4] != b"GRIB" {
        return Err("no GRIB marker".into());
    }
    let total = be(&prefix[8..16]) as usize;
    let mut i = 16;
    let s7 = loop {
        if i + 5 > prefix.len() {
            return Ok((i + 5).min(total));
        }
        let len = be(&prefix[i..i + 4]) as usize;
        if len < 5 {
            return Err(format!("section of {len} octets"));
        }
        if prefix[i + 4] == 7 {
            break i;
        }
        if i + len + 5 > prefix.len() {
            return Ok((i + len + 5).min(total));
        }
        i += len;
    };
    let m = Message::read(prefix)?;
    let meta = s7 + 5 + m.metadata_len();
    if prefix.len() < meta {
        return Ok(meta.min(total));
    }
    let bits = m.bits_through(m.stored_index(index)?.unwrap_or(0))?;
    Ok((meta + bits.div_ceil(8)).min(total))
}

impl<'a> Message<'a> {
    /// Read one message from "GRIB". The data section may be cut short: values past its
    /// end cannot be read, and earlier ones can.
    pub fn read(msg: &'a [u8]) -> Result<Self, String> {
        if msg.len() < 16 || &msg[0..4] != b"GRIB" {
            return Err("not a GRIB2 message".into());
        }
        if msg[7] != 2 {
            return Err(format!("GRIB edition {} (only 2 is read)", msg[7]));
        }
        let discipline = msg[6];
        let mut sections: [Option<&[u8]>; 8] = [None; 8];
        let mut i = 16;
        while i + 5 <= msg.len() && &msg[i..i + 4] != b"7777" {
            let len = be(&msg[i..i + 4]) as usize;
            let n = msg[i + 4] as usize;
            if n >= 8 || n == 0 || len < 5 {
                return Err(format!("unexpected section {n} of {len} octets"));
            }
            let s = match msg.get(i..i + len) {
                Some(s) => s,
                // The data section may be cut short.
                None if n == 7 => &msg[i..],
                None => {
                    return Err(format!(
                        "section {n} of {len} octets runs past the bytes given"
                    ))
                }
            };
            if n == 2 {
                i += len;
                continue;
            }
            if sections[n].is_some() {
                return Err("more than one field in a message is not read".into());
            }
            sections[n] = Some(s);
            i += len;
        }
        let need = |n: usize| sections[n].ok_or_else(|| format!("message has no section {n}"));
        let s3 = need(3)?;
        let s4 = need(4)?;
        let s5 = need(5)?;
        let s6 = need(6)?;
        let s7 = need(7)?;
        let grid = Lambert::read(s3)?;

        let t4 = be(at(s4, 8, 9, "section 4")?);
        if t4 != 0 {
            return Err(format!("product template 4.{t4} (only 4.0 is read)"));
        }
        let s4b = at(s4, 1, 28, "section 4")?;
        let category = s4b[9];
        let number = s4b[10];
        let surface_type = s4b[22];
        let scale = signed(&s4b[23..24]) as i32;
        let raw = be(&s4b[24..28]);
        let surface_value = if raw == 0xFFFF_FFFF {
            f64::NAN
        } else {
            raw as f64 / 10f64.powi(scale)
        };

        let n_points = be(at(s5, 6, 9, "section 5")?) as usize;
        let template = be(at(s5, 10, 11, "section 5")?) as u16;
        let s5b = at(s5, 1, 21, "section 5")?;
        let mut packing = Packing {
            template,
            reference: f32::from_bits(be(&s5b[11..15]) as u32) as f64,
            binary_scale: signed(&s5b[15..17]) as i32,
            decimal_scale: signed(&s5b[17..19]) as i32,
            bits: s5b[19],
            missing_management: 0,
            groups: 0,
            width_reference: 0,
            width_bits: 0,
            length_reference: 0,
            length_increment: 0,
            last_length: 0,
            length_bits: 0,
            order: 0,
            extra_octets: 0,
        };
        match template {
            0 => {}
            2 | 3 => {
                let c = at(s5, 1, if template == 3 { 49 } else { 47 }, "section 5")?;
                if c[21] != 1 {
                    return Err(format!("group splitting method {} (only 1 is read)", c[21]));
                }
                packing.missing_management = c[22];
                if packing.missing_management > 2 {
                    return Err(format!("missing value management {}", c[22]));
                }
                packing.groups = be(&c[31..35]) as usize;
                packing.width_reference = c[35];
                packing.width_bits = c[36];
                packing.length_reference = be(&c[37..41]) as u32;
                packing.length_increment = c[41];
                packing.last_length = be(&c[42..46]) as u32;
                packing.length_bits = c[46];
                if template == 3 {
                    packing.order = c[47];
                    packing.extra_octets = c[48];
                    if !(1..=2).contains(&packing.order) || packing.extra_octets == 0 {
                        return Err(format!(
                            "spatial differencing of order {} with {} octets",
                            c[47], c[48]
                        ));
                    }
                }
            }
            t => {
                return Err(format!(
                    "data representation template 5.{t} (5.0, 5.2, 5.3 are read)"
                ))
            }
        }

        let bitmap = match at(s6, 6, 6, "section 6")?[0] {
            255 => None,
            0 => Some(&s6[6..]),
            b => return Err(format!("bitmap indicator {b} (only 0 and 255 are read)")),
        };
        if n_points > grid.nx * grid.ny {
            return Err("more data points than grid points".into());
        }
        Ok(Message {
            discipline,
            grid,
            category,
            number,
            surface_type,
            surface_value,
            n_points,
            packing,
            bitmap,
            data: &s7[5..],
        })
    }

    /// Position of grid index `index` among the stored values; `None` where the bitmap
    /// leaves it out.
    fn stored_index(&self, index: usize) -> Result<Option<usize>, String> {
        let n = self.grid.nx * self.grid.ny;
        if index >= n {
            return Err(format!("index {index} outside a grid of {n} points"));
        }
        // With a bitmap, data are stored only for points the bitmap sets.
        Ok(match self.bitmap {
            None => Some(index),
            Some(b) => {
                let bit = |i: usize| b.get(i / 8).map(|x| (x >> (7 - i % 8)) & 1 == 1);
                if !bit(index).ok_or("bitmap shorter than the grid")? {
                    None
                } else {
                    Some((0..index).filter(|&i| bit(i) == Some(true)).count())
                }
            }
        })
    }

    /// Octets of the data section, after its 5-octet header, before the packed values:
    /// the spatial-differencing descriptors and the group references, widths and lengths.
    fn metadata_len(&self) -> usize {
        let p = &self.packing;
        if p.template == 0 {
            return 0;
        }
        let ng = p.groups;
        let extra = if p.template == 3 {
            (p.order as usize + 1) * p.extra_octets as usize
        } else {
            0
        };
        extra
            + (ng * p.bits as usize).div_ceil(8)
            + (ng * p.width_bits as usize).div_ceil(8)
            + (ng * p.length_bits as usize).div_ceil(8)
    }

    /// Bits of packed values, after the metadata, up to and including stored value `k`.
    fn bits_through(&self, k: usize) -> Result<usize, String> {
        let p = &self.packing;
        if p.template == 0 {
            return Ok((k + 1) * p.bits as usize);
        }
        let g = self.groups()?;
        let mut pos = 0usize;
        let mut bits = 0usize;
        for (w, len) in g.widths.iter().zip(&g.lengths) {
            let len = *len as usize;
            if pos + len > k {
                return Ok(bits + (k - pos + 1) * *w as usize);
            }
            pos += len;
            bits += len * *w as usize;
        }
        Err(format!("data point {k} of {}", self.n_points))
    }

    /// The group references, widths and lengths of complex packing.
    fn groups(&self) -> Result<Groups, String> {
        let p = &self.packing;
        let mut r = Bits::new(self.data);
        let mut first = [0i64; 2];
        let mut minimum = 0i64;
        if p.template == 3 {
            let w = p.extra_octets as usize;
            for f in first.iter_mut().take(p.order as usize) {
                *f = signed(r.octets(w)?);
            }
            minimum = signed(r.octets(w)?);
        }
        let ng = p.groups;
        let mut refs = Vec::with_capacity(ng);
        for _ in 0..ng {
            refs.push(r.read(p.bits)?);
        }
        r.align();
        let mut widths = Vec::with_capacity(ng);
        for _ in 0..ng {
            widths.push(p.width_reference as u32 + r.read(p.width_bits)? as u32);
        }
        r.align();
        let mut lengths = Vec::with_capacity(ng);
        for g in 0..ng {
            let v = r.read(p.length_bits)?;
            lengths.push(if g + 1 == ng {
                p.last_length as u64
            } else {
                p.length_reference as u64 + p.length_increment as u64 * v
            });
        }
        r.align();
        let sum: u64 = lengths.iter().sum();
        if sum != self.n_points as u64 {
            return Err(format!(
                "group lengths sum to {sum}, not {} points",
                self.n_points
            ));
        }
        Ok(Groups {
            first,
            minimum,
            refs,
            widths,
            lengths,
            start: r.pos,
        })
    }

    /// The value at grid index `index` (in the order the grid is scanned), or `None` where
    /// the bitmap or missing-value management marks it missing.
    pub fn value_at(&self, index: usize) -> Result<Option<f64>, String> {
        let Some(k) = self.stored_index(index)? else {
            return Ok(None);
        };
        if k >= self.n_points {
            return Err(format!("data point {k} of {}", self.n_points));
        }
        let p = &self.packing;
        let x = match p.template {
            0 => {
                if p.bits == 0 {
                    Some(0)
                } else {
                    let mut r = Bits::new(self.data);
                    r.skip(k * p.bits as usize);
                    Some(r.read(p.bits)? as i64)
                }
            }
            _ => self.complex(k)?,
        };
        Ok(x.map(|x| {
            let v = p.reference + x as f64 * 2f64.powi(p.binary_scale);
            v / 10f64.powi(p.decimal_scale)
        }))
    }

    /// Complex packing: integer value `k` (0-based among stored points), before scaling.
    fn complex(&self, k: usize) -> Result<Option<i64>, String> {
        let p = &self.packing;
        let Groups {
            first,
            minimum,
            refs,
            widths,
            lengths,
            start,
        } = self.groups()?;
        let ng = p.groups;
        let mut r = Bits::new(self.data);
        r.skip(start);

        // Values up to k. With spatial differencing every earlier value is needed.
        let upto = if p.template == 3 { k + 1 } else { usize::MAX };
        let mut values: Vec<Option<i64>> =
            Vec::with_capacity(if p.template == 3 { k + 1 } else { 1 });
        let mut pos = 0usize;
        let mut found = None;
        for g in 0..ng {
            let (w, len, base) = (widths[g], lengths[g] as usize, refs[g]);
            if p.template != 3 && pos + len <= k {
                r.skip(w as usize * len);
                pos += len;
                continue;
            }
            for _ in 0..len {
                let v = if w == 0 {
                    let all = (1u64 << p.bits) - 1;
                    if p.missing_management >= 1 && p.bits > 0 && base == all
                        || p.missing_management == 2 && p.bits > 1 && base == all - 1
                    {
                        None
                    } else {
                        Some(base as i64)
                    }
                } else {
                    let x = r.read(w as u8)?;
                    let all = (1u64 << w) - 1;
                    if p.missing_management >= 1 && x == all
                        || p.missing_management == 2 && x == all - 1
                    {
                        None
                    } else {
                        Some((base + x) as i64)
                    }
                };
                if p.template == 3 {
                    values.push(v);
                } else if pos == k {
                    found = Some(v);
                }
                pos += 1;
                if pos >= upto || found.is_some() {
                    break;
                }
            }
            if pos >= upto || found.is_some() {
                break;
            }
        }
        if p.template != 3 {
            return found.ok_or_else(|| "value not reached".to_string());
        }
        // Undo the differencing over the values that are present.
        let order = p.order as usize;
        let mut prev = [0i64; 2];
        let mut seen = 0usize;
        let mut last = None;
        for v in values {
            let Some(x) = v else {
                last = None;
                continue;
            };
            let y = if seen < order {
                first[seen]
            } else if order == 1 {
                x + minimum + prev[1]
            } else {
                x + minimum + 2 * prev[1] - prev[0]
            };
            prev = [prev[1], y];
            seen += 1;
            last = Some(y);
        }
        Ok(last)
    }
}

struct Groups {
    first: [i64; 2],
    minimum: i64,
    refs: Vec<u64>,
    widths: Vec<u32>,
    lengths: Vec<u64>,
    /// Bit position of the first packed value in the data section.
    start: usize,
}

/// A big-endian bit reader.
struct Bits<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Bits<'a> {
    fn new(b: &'a [u8]) -> Self {
        Bits { b, pos: 0 }
    }

    fn read(&mut self, n: u8) -> Result<u64, String> {
        if n == 0 {
            return Ok(0);
        }
        if n > 57 {
            return Err(format!("{n}-bit field"));
        }
        let (byte, off) = (self.pos / 8, self.pos % 8);
        let need = (off + n as usize).div_ceil(8);
        let chunk = self
            .b
            .get(byte..byte + need)
            .ok_or("packed data end before the values do")?;
        let v = be(chunk);
        self.pos += n as usize;
        Ok((v >> (need * 8 - off - n as usize)) & ((1u64 << n) - 1))
    }

    fn skip(&mut self, bits: usize) {
        self.pos += bits;
    }

    fn align(&mut self) {
        self.pos = self.pos.div_ceil(8) * 8;
    }

    fn octets(&mut self, n: usize) -> Result<&'a [u8], String> {
        self.align();
        let s = self
            .b
            .get(self.pos / 8..self.pos / 8 + n)
            .ok_or("packed data end before the descriptors do")?;
        self.pos += n * 8;
        Ok(s)
    }
}

impl Lambert {
    fn read(s3: &[u8]) -> Result<Self, String> {
        let t = be(at(s3, 13, 14, "section 3")?);
        if t != 30 {
            return Err(format!(
                "grid template 3.{t} (only 3.30, Lambert conformal, is read)"
            ));
        }
        let s = at(s3, 1, 81, "section 3")?;
        let o = |a: usize, b: usize| be(&s[a - 1..b]);
        let deg = |a: usize, b: usize| signed(&s[a - 1..b]) as f64 / 1e6;
        let radius_m = match s[14] {
            0 => 6_367_470.0,
            6 => 6_371_229.0,
            1 => {
                let v = o(17, 20) as f64;
                v / 10f64.powi(signed(&s[15..16]) as i32)
            }
            e => return Err(format!("shape of the earth {e} (0, 1, and 6 are read)")),
        };
        let g = Lambert {
            nx: o(31, 34) as usize,
            ny: o(35, 38) as usize,
            la1_deg: deg(39, 42),
            lo1_deg: o(43, 46) as f64 / 1e6,
            lad_deg: deg(48, 51),
            lov_deg: o(52, 55) as f64 / 1e6,
            dx_m: o(56, 59) as f64 / 1e3,
            dy_m: o(60, 63) as f64 / 1e3,
            latin1_deg: deg(66, 69),
            latin2_deg: deg(70, 73),
            scanning_mode: s[64],
            uv_relative_to_grid: s[46] & 0x08 != 0,
            radius_m,
        };
        if s[63] & 0x80 != 0 {
            return Err("south-pole projection centre is not read".into());
        }
        // Points scan +i (east) and +j (north) with i varying fastest.
        if g.scanning_mode & 0xF0 != 0x40 {
            return Err(format!(
                "scanning mode {:#04x} (only 0x40 is read)",
                g.scanning_mode
            ));
        }
        if g.nx == 0 || g.ny == 0 {
            return Err("empty grid".into());
        }
        Ok(g)
    }

    fn cone(&self) -> f64 {
        crate::hrrr::cone_constant(self.latin1_deg, self.latin2_deg)
    }

    /// Projected x and y (m) of a latitude and longitude, relative to the cone's apex.
    fn xy(&self, lat: f64, lon: f64) -> (f64, f64) {
        let n = self.cone();
        let p1 = self.latin1_deg.to_radians();
        let f = libm::cos(p1) * libm::pow(libm::tan(FRAC_PI_4 + p1 / 2.0), n) / n;
        let rho = self.radius_m * f / libm::pow(libm::tan(FRAC_PI_4 + lat.to_radians() / 2.0), n);
        let mut d = lon - self.lov_deg;
        d -= 360.0 * libm::floor((d + 180.0) / 360.0);
        let th = n * d.to_radians();
        (rho * libm::sin(th), -rho * libm::cos(th))
    }

    /// Latitude and longitude (degrees east, −180 to 180) of grid point (i, j).
    pub fn point(&self, i: usize, j: usize) -> (f64, f64) {
        let n = self.cone();
        let (x1, y1) = self.xy(self.la1_deg, self.lo1_deg);
        let (x, y) = (x1 + i as f64 * self.dx_m, y1 + j as f64 * self.dy_m);
        let p1 = self.latin1_deg.to_radians();
        let f = libm::cos(p1) * libm::pow(libm::tan(FRAC_PI_4 + p1 / 2.0), n) / n;
        let rho = n.signum() * libm::hypot(x, y);
        let th = libm::atan2(x, -y);
        let lat = 2.0 * libm::atan(libm::pow(self.radius_m * f / rho, 1.0 / n)) - FRAC_PI_2;
        let mut lon = self.lov_deg + th.to_degrees() / n;
        lon -= 360.0 * libm::floor((lon + 180.0) / 360.0);
        (lat.to_degrees(), lon)
    }

    /// Great-circle distance (km) on the grid's sphere.
    pub fn distance_km(&self, a: (f64, f64), b: (f64, f64)) -> f64 {
        let (p1, p2) = (a.0.to_radians(), b.0.to_radians());
        let dl = (b.1 - a.1).to_radians();
        let h = libm::pow(libm::sin((p2 - p1) / 2.0), 2.0)
            + libm::cos(p1) * libm::cos(p2) * libm::pow(libm::sin(dl / 2.0), 2.0);
        2.0 * self.radius_m / 1000.0 * libm::asin(libm::sqrt(h.min(1.0)))
    }

    /// The grid point nearest a latitude and longitude: index, its latitude and longitude,
    /// and the distance (km). `None` outside the grid.
    pub fn nearest(&self, lat: f64, lon: f64) -> Option<(usize, (f64, f64), f64)> {
        let (x1, y1) = self.xy(self.la1_deg, self.lo1_deg);
        let (x, y) = self.xy(lat, lon);
        let (fi, fj) = ((x - x1) / self.dx_m, (y - y1) / self.dy_m);
        if !(fi >= 0.0 && fj >= 0.0 && fi <= (self.nx - 1) as f64 && fj <= (self.ny - 1) as f64) {
            return None;
        }
        let (i0, j0) = (libm::floor(fi) as usize, libm::floor(fj) as usize);
        let mut best: Option<(usize, (f64, f64), f64)> = None;
        for (i, j) in [(i0, j0), (i0 + 1, j0), (i0, j0 + 1), (i0 + 1, j0 + 1)] {
            if i >= self.nx || j >= self.ny {
                continue;
            }
            let p = self.point(i, j);
            let d = self.distance_km((lat, lon), p);
            if best.map_or(true, |b| d < b.2) {
                best = Some((j * self.nx + i, p, d));
            }
        }
        best
    }
}
