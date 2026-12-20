//! Offline data preparation (plan §5, WP 10): observed data into the engine's inputs.
//!
//! Built: an observed radiosonde sounding from the IGRA v2 archive into a configuration's
//! `thermo` and `wind` blocks, with checks of the conversion. Not built: extraction of a
//! tracked cell (attribution epic WP 1). The browser never reads these archives; this
//! runs offline and writes small JSON files.

pub mod environment;
pub mod hrrr;
pub mod igra2;

use environment::{compact_json, Environment};

/// Top-level keys in the order the example files use; any others follow, alphabetically.
const KEY_ORDER: &[&str] = &[
    "seed",
    "dt",
    "duration",
    "particles",
    "concentration_cell_m",
    "background_ccn",
    "storm",
    "wind",
    "diffusion",
    "source",
    "thermo",
];

/// A configuration as JSON text with its top-level keys in [`KEY_ORDER`] and every level
/// on one line.
pub fn ordered_json(v: &Value) -> String {
    let Some(map) = v.as_object() else {
        return compact_json(v);
    };
    let mut keys: Vec<&String> = map.keys().collect();
    let rank = |k: &str| {
        KEY_ORDER
            .iter()
            .position(|x| *x == k)
            .unwrap_or(KEY_ORDER.len())
    };
    keys.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.cmp(b)));
    let fields: Vec<String> = keys
        .iter()
        .map(|k| {
            let body = compact_json(&map[*k]);
            let body = body.trim_end().replace('\n', "\n  ");
            format!("  {}: {body}", Value::String((*k).clone()))
        })
        .collect();
    format!("{{\n{}\n}}\n", fields.join(",\n"))
}
use serde_json::{json, Value};
use sim_core::{Config, Flow, KinematicStorm, Thermo};

/// The updraft in which Texas pilots light a flare: "at least 300 feet per minute"
/// (`laroche2017texas`), in m/s.
pub const TEXAS_IGNITION_W_M_S: f64 = 300.0 * 0.3048 / 60.0;

/// Largest difference between the engine's hydrostatic pressure at each sounding level
/// and the pressure the radiosonde reported there, hPa. The engine integrates pressure
/// upward from the surface value using the converted heights, temperatures and dew
/// points, so this checks the conversion end to end.
pub fn hydrostatic_check(env: &Environment) -> f64 {
    let th = Thermo::new(&env.thermo([-15.0, -5.0], String::new()));
    env.sounding
        .iter()
        .zip(&env.sounding_p_hpa)
        .map(|(l, p)| (th.pressure_hpa(l.z) - p).abs())
        .fold(0.0, f64::max)
}

/// Diagnostics the engine computes from an environment on its own: cloud base (surface
/// parcel LCL, m above ground) and CAPE (J/kg, temperature not virtual temperature).
pub fn engine_diagnostics(env: &Environment) -> (f64, f64) {
    let th = Thermo::new(&env.thermo([-15.0, -5.0], String::new()));
    (th.lcl_m(), th.cape_j_kg())
}

/// How the release is placed in a built configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Release {
    /// Keep the template's release.
    Template,
    /// Texas practice as `laroche2017texas` describes it: cloud-base seeding only, a flare
    /// lit when the pilot meets an updraft of at least 300 ft/min, the aircraft flying back
    /// and forth along the updraft's leading edge. Placed at cloud base (rounded down to
    /// 10 m), at the farthest point along the storm motion from the updraft axis where the
    /// updraft at t = 0 is at least that speed, on a platform that moves with the storm
    /// (the mean of flying back and forth).
    TexasCloudBase,
}

/// Options for [`build_config`].
#[derive(Debug, Clone, PartialEq)]
pub struct BuildOptions {
    /// Storm motion: `None` keeps the template's; `Some` sets it, m/s east and north.
    pub motion: Option<[f64; 2]>,
    /// Storm top (updraft depth), m: `None` keeps the template's.
    pub top_m: Option<f64>,
    pub release: Release,
    /// Provenance note for `thermo.source`.
    pub source: String,
    /// Further edits to the template, applied first: (dotted path, JSON value), for
    /// example `("source.flare", "\"twma-agi-27\"")`.
    pub set: Vec<(String, String)>,
}

/// A configuration from a template with the observed environment in place of the
/// template's sounding and wind. Returns the JSON text, already validated by the engine.
pub fn build_config(
    template: &str,
    env: &Environment,
    opt: &BuildOptions,
) -> Result<String, String> {
    let mut v: Value = serde_json::from_str(template).map_err(|e| format!("template: {e}"))?;
    for (path, value) in &opt.set {
        let new: Value = serde_json::from_str(value).map_err(|e| format!("--set {path}: {e}"))?;
        let mut at = &mut v;
        for key in path.split('.') {
            at = at
                .as_object_mut()
                .ok_or_else(|| format!("--set {path}: {key} is not inside an object"))?
                .entry(key)
                .or_insert(Value::Null);
        }
        *at = new;
    }
    let window = v["thermo"]["window_c"].clone();
    let window_c: [f64; 2] =
        serde_json::from_value(window).map_err(|_| "template needs thermo.window_c".to_string())?;
    let thermo = env.thermo(window_c, opt.source.clone());
    v["thermo"] = serde_json::to_value(&thermo).map_err(|e| e.to_string())?;
    v["wind"] = serde_json::to_value(&env.wind).map_err(|e| e.to_string())?;
    if let Some(m) = opt.motion {
        v["storm"]["motion"] = json!(m);
    }
    if let Some(top) = opt.top_m {
        v["storm"]["top"] = json!(top);
    }
    if opt.release == Release::TexasCloudBase {
        let cfg = Config::from_json(&v.to_string()).map_err(|e| e.to_string())?;
        let (pos, vel) = texas_cloud_base_release(&cfg)?;
        v["source"]["position"] = json!(pos);
        v["source"]["platform_velocity"] = json!(vel);
    }
    let text = ordered_json(&v);
    Config::from_json(&text).map_err(|e| format!("built configuration: {e}"))?;
    Ok(text)
}

/// Release start and platform velocity for [`Release::TexasCloudBase`].
pub fn texas_cloud_base_release(cfg: &Config) -> Result<([f64; 3], [f64; 3]), String> {
    let th = cfg
        .thermo
        .as_ref()
        .ok_or("the Texas release needs a sounding")?;
    let z = (Thermo::new(th).lcl_m() / 10.0).floor() * 10.0;
    let [mx, my] = cfg.storm.motion;
    let speed = mx.hypot(my);
    if speed == 0.0 {
        return Err(
            "the Texas release needs a moving storm: the leading edge is along the motion".into(),
        );
    }
    let (dx, dy) = (mx / speed, my / speed);
    let flow = KinematicStorm::new(cfg);
    let c = cfg.storm.center;
    let w = |r: f64| flow.updraft([c[0] + r * dx, c[1] + r * dy, z], 0.0);
    if w(0.0) < TEXAS_IGNITION_W_M_S {
        return Err(format!(
            "the updraft at cloud base ({z} m) is below {TEXAS_IGNITION_W_M_S:.3} m/s even on its axis"
        ));
    }
    // The updraft falls off monotonically with radius: bisect for the edge.
    let (mut lo, mut hi) = (0.0, 10.0 * cfg.storm.updraft_radius);
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if w(mid) >= TEXAS_IGNITION_W_M_S {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    // Rounded toward the axis to 10 m, so the start is still inside the criterion; the
    // components to whole metres.
    let r = (lo / 10.0).floor() * 10.0;
    let round = |x: f64| x.round();
    Ok((
        [round(r * dx), round(r * dy), z],
        [cfg.storm.motion[0], cfg.storm.motion[1], 0.0],
    ))
}
