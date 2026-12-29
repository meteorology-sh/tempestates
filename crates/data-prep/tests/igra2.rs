//! The IGRA2 reader and the conversion to the engine's environment, on one archived
//! sounding: Midland, Texas (USM00072265), 2025-08-04 00 UTC, as NCEI distributes it.

use data_prep::environment::{compact_json, environment, pressure_level_heights};
use data_prep::igra2::{parse, parse_derived};
use data_prep::{
    build_config, engine_diagnostics, hydrostatic_check, texas_cloud_base_release, BuildOptions,
    Release, TEXAS_IGNITION_W_M_S,
};
use sim_core::{Config, Flow, KinematicStorm};

const DATA: &str = include_str!("data/USM00072265-2025080400.txt");
const DERIVED: &str = include_str!("data/USM00072265-2025080400-drvd-header.txt");
const TEMPLATE: &str = include_str!("../../../examples/v1-wk82.json");
const EXAMPLE: &str = include_str!("../../../examples/v1-maf-20250804.json");

#[test]
fn reads_the_header_and_every_level() {
    let all = parse(DATA).unwrap();
    assert_eq!(all.len(), 1);
    let s = &all[0];
    let h = &s.header;
    assert_eq!(h.id, "USM00072265");
    assert_eq!((h.year, h.month, h.day, h.hour), (2025, 8, 4, 0));
    assert_eq!(h.key(), "2025-08-04T00");
    assert_eq!(h.reltime, Some(2304));
    assert_eq!(h.numlev, 376);
    assert_eq!(s.levels.len(), 376);
    assert_eq!((h.lat, h.lon), (31.9425, -102.1891));
    // "21     0  91378B  874   370B  270   221   202    46 ": the surface.
    let sfc = &s.levels[0];
    assert!(sfc.is_surface() && sfc.is_pressure_level());
    assert_eq!(sfc.p_pa, Some(91378.0));
    assert_eq!(sfc.gph_m, Some(874.0));
    assert_eq!(sfc.t_c, Some(37.0));
    assert_eq!(sfc.rh_pct, Some(27.0));
    assert_eq!(sfc.dpd_c, Some(22.1));
    assert_eq!(sfc.td_c(), Some(14.9));
    assert_eq!((sfc.wdir_deg, sfc.wspd_m_s), (Some(202.0), Some(4.6)));
    // Height-only wind levels carry -9999 for pressure and temperature.
    let last = s.levels.last().unwrap();
    assert_eq!(last.major, 3);
    assert_eq!((last.p_pa, last.t_c), (None, None));
    assert_eq!(last.gph_m, Some(34000.0));
}

#[test]
fn reads_ncei_derived_parameters() {
    let d = &parse_derived(DERIVED).unwrap()[0];
    assert_eq!(d.key, "2025-08-04T00");
    assert_eq!(d.lcl_hgt_m, Some(2761.0));
    assert_eq!(d.lfc_hgt_m, Some(3167.0));
    assert_eq!(d.lnb_hgt_m, Some(13801.0));
    assert_eq!(d.cape_j_kg, Some(2386.0));
    assert_eq!(d.cin_j_kg, Some(-17.0));
}

/// Older files lack heights at many pressure levels; the conversion fills them from the
/// hypsometric equation. Here every height was reported, so filling all of them from the
/// surface up and comparing with the reported ones tests the fill.
#[test]
fn hypsometric_heights_match_the_reported_ones() {
    let s = &parse(DATA).unwrap()[0];
    let reported = pressure_level_heights(s, false);
    let filled = pressure_level_heights(s, true);
    let mut worst: f64 = 0.0;
    let mut n = 0;
    for (r, f) in reported.iter().zip(&filled) {
        if let (Some(r), Some(f)) = (r, f) {
            // Up to 16 km above the surface, the range the conversion keeps.
            if *r - 874.0 <= 16000.0 {
                worst = worst.max((r - f).abs());
                n += 1;
            }
        }
    }
    assert!(n > 100);
    println!("hypsometric fill: worst {worst:.1} m over {n} levels");
    // Reported heights are whole metres; 16 km of integration stays within 10 m.
    assert!(worst < 10.0, "worst difference {worst} m");
}

#[test]
fn conversion_keeps_pressure_levels_and_is_hydrostatic() {
    let s = &parse(DATA).unwrap()[0];
    let env = environment(s, 16000.0).unwrap();
    assert_eq!(env.surface_pressure_hpa, 913.78);
    assert_eq!(env.surface_gph_m, 874.0);
    assert_eq!(env.sounding[0].z, 0.0);
    assert_eq!((env.sounding[0].t_c, env.sounding[0].td_c), (37.0, 14.9));
    assert_eq!(env.sounding.len(), 135);
    assert_eq!(env.wind.len(), 135);
    assert_eq!(env.height_only, 98);
    assert_eq!(
        (
            env.heights_filled,
            env.no_humidity,
            env.no_wind,
            env.not_rising
        ),
        (0, 0, 0, 0)
    );
    assert!(env.sounding.windows(2).all(|w| w[1].z > w[0].z));
    assert!(env.sounding.last().unwrap().z <= 16000.0);
    // From 202° at 4.6 m/s: blowing toward the north-north-east.
    let w0 = &env.wind[0];
    assert_eq!((w0.u, w0.v), (1.72, 4.27));
    // The engine's hydrostatic pressure at each level is within 0.25 hPa of the reported.
    let dp = hydrostatic_check(&env);
    assert!(dp < 0.25, "max |dp| {dp} hPa");
}

/// The engine's surface-parcel cloud base against NCEI's lifting condensation level for the
/// same sounding, and its CAPE against NCEI's. Both use a surface parcel, Bolton's LCL, and
/// temperature rather than virtual temperature (IGRA v2.2 product description supplement).
/// NCEI steps the pseudo-adiabatic lapse rate in height, layer by layer, which leaves a
/// buoyant parcel too warm; the engine steps it in the environment's pressure and keeps
/// Bolton's equivalent potential temperature. So the engine's CAPE is lower by about a
/// fifth (docs/research/VALIDATION.md).
#[test]
fn engine_diagnostics_against_ncei() {
    let env = environment(&parse(DATA).unwrap()[0], 16000.0).unwrap();
    let (cb, cape) = engine_diagnostics(&env);
    let d = &parse_derived(DERIVED).unwrap()[0];
    assert!(
        (cb - d.lcl_hgt_m.unwrap()).abs() < 20.0,
        "cloud base {cb} vs NCEI LCL 2761"
    );
    let ratio = cape / d.cape_j_kg.unwrap();
    assert!((0.72..0.89).contains(&ratio), "CAPE {cape} vs NCEI 2386");
}

#[test]
fn texas_release_is_at_cloud_base_on_the_leading_edge() {
    let s = &parse(DATA).unwrap()[0];
    let env = environment(s, 16000.0).unwrap();
    let opts = BuildOptions {
        set: vec![
            ("source.flare".into(), "\"twma-agi-27\"".into()),
            ("source.mass_g".into(), "27".into()),
        ],
        motion: Some([5.31, -4.24]),
        top_m: Some(13800.0),
        release: Release::TexasCloudBase,
        source: "test".into(),
    };
    let cfg = Config::from_json(&build_config(TEMPLATE, &env, &opts).unwrap()).unwrap();
    let (pos, vel) = texas_cloud_base_release(&cfg).unwrap();
    assert_eq!(cfg.source.position, pos);
    let (cb, _) = engine_diagnostics(&env);
    assert!(pos[2] <= cb && cb - pos[2] < 10.0, "at cloud base");
    // Along the storm motion from the axis: within a metre of that line (whole-metre rounding).
    let m = cfg.storm.motion;
    let off_line = (pos[0] * m[1] - pos[1] * m[0]).abs() / m[0].hypot(m[1]);
    assert!(off_line < 1.0, "{off_line} m off the motion line");
    assert!(pos[0] * m[0] + pos[1] * m[1] > 0.0);
    // Inside the 300 ft/min criterion, and within 20 m of its edge.
    let flow = KinematicStorm::new(&cfg);
    let r = pos[0].hypot(pos[1]);
    let at = |d: f64| flow.updraft([pos[0] * (r + d) / r, pos[1] * (r + d) / r, pos[2]], 0.0);
    assert!(at(0.0) >= TEXAS_IGNITION_W_M_S && at(20.0) < TEXAS_IGNITION_W_M_S);
    assert!((TEXAS_IGNITION_W_M_S - 1.524).abs() < 1e-12);
    // The platform moves with the storm.
    assert_eq!(vel, [m[0], m[1], 0.0]);
}

/// The committed example is exactly what the documented command makes from this sounding.
#[test]
fn committed_example_is_reproduced_from_the_sounding() {
    let s = &parse(DATA).unwrap()[0];
    let env = environment(s, 16000.0).unwrap();
    let (u, v) = env.mean_wind(0.0, 6000.0);
    let round = |x: f64| (x * 100.0).round() / 100.0;
    let cfg: serde_json::Value = serde_json::from_str(EXAMPLE).unwrap();
    let opts = BuildOptions {
        set: vec![
            ("seed".into(), "20250804".into()),
            ("storm.w_max".into(), "12.0".into()),
            (
                "storm.pulses".into(),
                r#"{"period_s": 480.0, "lull": 0.4, "phase": 0.25}"#.into(),
            ),
            ("storm.updraft_radius".into(), "1500.0".into()),
            ("source.flare".into(), "\"twma-agi-27\"".into()),
            ("source.mass_g".into(), "27".into()),
            ("source.burn_duration".into(), "60".into()),
        ],
        motion: Some([round(u), round(v)]),
        top_m: Some(13800.0),
        release: Release::TexasCloudBase,
        source: cfg["thermo"]["source"].as_str().unwrap().to_string(),
    };
    assert_eq!(build_config(TEMPLATE, &env, &opts).unwrap(), EXAMPLE);
}

#[test]
fn levels_and_short_arrays_go_on_one_line() {
    let v: serde_json::Value = serde_json::from_str(
        r#"{"a": [1.5, 2.0], "levels": [{"v": 2.0, "u": 1.0, "z": 0.0}], "s": {"k": 1}}"#,
    )
    .unwrap();
    let t = compact_json(&v);
    assert!(t.contains(r#""a": [1.5, 2.0]"#), "{t}");
    assert!(t.contains(r#"{ "z": 0.0, "u": 1.0, "v": 2.0 }"#), "{t}");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&t).unwrap(), v);
}

/// `igra2-config --case` rebuilds the Midland example case from the same sounding: the same
/// base, ground elevation, and cell motion (the updraft position belongs to the example).
#[test]
fn case_from_the_midland_sounding_matches_the_example_case() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let example = format!("{dir}/../../examples/cases/maf-20250804.case.json");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_data-prep"))
        .args([
            "igra2-config",
            &format!("{dir}/tests/data/USM00072265-2025080400.txt"),
            "--at",
            "2025-08-04T00",
            "--case",
            &example,
            "--motion",
            "5.31,-4.24",
            "--name",
            "Midland radiosonde, 2025-08-04 00 UTC",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let got: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut want: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&example).unwrap()).unwrap();
    want["cell"].as_object_mut().unwrap().remove("position");
    assert_eq!(got, want);
}
