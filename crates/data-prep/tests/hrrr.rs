//! HRRR model columns: reading, wind rotation, conversion, and agreement with the
//! radiosonde launched from the same place for the same hour.
//!
//! Fixtures: the HRRR analysis valid 2025-08-04 00 UTC and the 6 h forecast from the
//! 18 UTC cycle valid at the same time, at the grid point nearest the Midland, Texas
//! radiosonde (USM00072265), as `scripts/hrrr-column.mjs` writes them; and that hour's
//! radiosonde.

use data_prep::environment::{environment as raob_environment, Environment};
use data_prep::hrrr::{cone_constant, earth_relative, environment, parse, source_note};
use data_prep::igra2;
use data_prep::{build_config, engine_diagnostics, hydrostatic_check, BuildOptions, Release};

const F00: &str = include_str!("data/hrrr-2025080400-f00-midland.tsv");
const F06: &str = include_str!("data/hrrr-2025080318-f06-midland.tsv");
const RAOB: &str = include_str!("data/USM00072265-2025080400.txt");
const TEMPLATE: &str = include_str!("../../../examples/v1-wk82.json");
const EXAMPLE: &str = include_str!("../../../examples/v1-maf-20250804-hrrr.json");

#[test]
fn reads_the_column_header_and_records() {
    let c = parse(F00).unwrap();
    assert_eq!(c.cycle, "2025-08-04T00");
    assert_eq!(c.fhour, 0);
    assert_eq!(c.requested, (31.9425, -102.1891));
    assert_eq!(c.nearest, (31.93, -102.18));
    assert_eq!(c.distance_km, 1.07);
    assert_eq!(c.grid_type, "lambert");
    assert_eq!((c.lov_deg, c.latin1_deg, c.latin2_deg), (262.5, 38.5, 38.5));
    assert!(c.uv_relative_to_grid);
    // 40 pressure levels × 5 fields, 6 surface records, 3 HRRR diagnostics.
    assert_eq!(c.records.len(), 209);
    assert_eq!(c.pressure_levels().len(), 40);
    assert_eq!(c.pressure_levels()[0], 1013.2);
    let d = c.diagnostics();
    assert_eq!(d.cape_j_kg, Some(740.0));
    assert_eq!(d.lcl_gph_m, Some(2883.00961));
    assert_eq!(c.valid(), "2025-08-04 00 UTC");
    assert_eq!(parse(F06).unwrap().valid(), "2025-08-04 00 UTC");
}

#[test]
fn valid_time_rolls_over_days_months_and_leap_years() {
    let mut c = parse(F00).unwrap();
    for (cycle, fhour, want) in [
        ("2024-12-31T23", 3, "2025-01-01 02 UTC"),
        ("2024-02-28T22", 4, "2024-02-29 02 UTC"),
        ("2023-02-28T22", 4, "2023-03-01 02 UTC"),
        ("2025-08-03T18", 48, "2025-08-05 18 UTC"),
    ] {
        c.cycle = cycle.into();
        c.fhour = fhour;
        assert_eq!(c.valid(), want, "{cycle} + {fhour} h");
    }
}

#[test]
fn rotation_to_east_and_north() {
    // Tangent cone: the cone constant is the sine of the standard latitude.
    assert!((cone_constant(38.5, 38.5) - 38.5_f64.to_radians().sin()).abs() < 1e-15);
    // Secant cone, standard latitudes 30 and 60: n = 0.71557 (to five places).
    assert!((cone_constant(30.0, 60.0) - 0.71557).abs() < 5e-6);
    let n = cone_constant(38.5, 38.5);
    // On the orientation meridian grid and earth axes agree.
    assert_eq!(earth_relative(3.0, -4.0, -97.5, 262.5, n), (3.0, -4.0));
    // West of it, meridians lean toward the cone's apex, so true north is turned
    // clockwise (toward +x) from the grid's y axis by n·|Δλ|. A wind from due south,
    // written in grid components, comes back as pure v.
    let a = (n * 4.68_f64).to_radians();
    let (ue, ve) = earth_relative(10.0 * a.sin(), 10.0 * a.cos(), -102.18, 262.5, n);
    assert!(ue.abs() < 1e-12 && (ve - 10.0).abs() < 1e-12, "{ue} {ve}");
    // Speed is unchanged.
    let (u, v) = earth_relative(7.0, 2.0, -120.0, 262.5, n);
    assert!((u.hypot(v) - 7.0_f64.hypot(2.0)).abs() < 1e-12);
}

#[test]
fn conversion_drops_levels_below_the_model_surface_and_is_hydrostatic() {
    let c = parse(F00).unwrap();
    let env = environment(&c, 16000.0).unwrap();
    assert_eq!(env.surface_pressure_hpa, 913.7);
    assert_eq!(env.surface_gph_m, 873.5);
    // 1013.2 to 925 hPa lie below the 913.7 hPa surface.
    assert_eq!(env.below_surface, 5);
    assert_eq!(env.sounding.len(), 34);
    assert_eq!(env.sounding_p_hpa[1], 900.0);
    let s0 = env.sounding[0];
    assert_eq!((s0.z, s0.t_c, s0.td_c), (0.0, 36.79, 11.41));
    assert_eq!(env.wind[0].z, 10.0);
    assert!(env.sounding.windows(2).all(|w| w[1].z > w[0].z));
    // The engine's hydrostatic pressure at each level against HRRR's pressure level.
    let dp = hydrostatic_check(&env);
    assert!(dp < 0.25, "hydrostatic check {dp:.3} hPa");
}

fn at(env: &Environment, z: f64) -> Option<(f64, f64)> {
    let s = &env.sounding;
    let i = s.iter().position(|l| l.z >= z)?;
    if i == 0 {
        return (s[0].z == z).then_some((s[0].t_c, s[0].td_c));
    }
    let (a, b) = (s[i - 1], s[i]);
    let f = (z - a.z) / (b.z - a.z);
    Some((a.t_c + f * (b.t_c - a.t_c), a.td_c + f * (b.td_c - a.td_c)))
}

/// RMS model-minus-radiosonde temperature and vector wind difference, 500 m to 12 km
/// above ground, at the radiosonde's levels.
fn against_raob(model: &Environment, raob: &Environment) -> (f64, f64, usize) {
    let (mut t2, mut v2, mut n) = (0.0, 0.0, 0);
    for l in raob
        .sounding
        .iter()
        .filter(|l| (500.0..=12000.0).contains(&l.z))
    {
        if let Some((t, _)) = at(model, l.z) {
            t2 += (t - l.t_c).powi(2);
            let (mu, mv) = model.wind_at(l.z);
            let (ou, ov) = raob.wind_at(l.z);
            v2 += (mu - ou).powi(2) + (mv - ov).powi(2);
            n += 1;
        }
    }
    ((t2 / n as f64).sqrt(), (v2 / n as f64).sqrt(), n)
}

#[test]
fn hrrr_against_the_midland_radiosonde() {
    let s = &igra2::parse(RAOB).unwrap()[0];
    let raob = raob_environment(s, 16000.0).unwrap();
    let f00 = environment(&parse(F00).unwrap(), 16000.0).unwrap();
    let f06 = environment(&parse(F06).unwrap(), 16000.0).unwrap();
    let (t00, v00, n) = against_raob(&f00, &raob);
    let (t06, v06, _) = against_raob(&f06, &raob);
    println!("f00: T rms {t00:.2} K, wind rms {v00:.2} m/s over {n} levels; f06: {t06:.2} K, {v06:.2} m/s");
    assert!(n > 80);
    assert!(
        t00 < 0.5 && t06 < 0.6,
        "temperature rms {t00:.2}, {t06:.2} K"
    );
    assert!(v00 < 2.5 && v06 < 4.0, "wind rms {v00:.2}, {v06:.2} m/s");
    // The surface dew point is where they part: 14.9 °C at the radiosonde's surface, 11.4 °C
    // at HRRR's 2 m. The surface parcel, cloud base and CAPE follow it.
    assert_eq!(raob.sounding[0].td_c, 14.9);
    assert_eq!(f00.sounding[0].td_c, 11.41);
    let (cb_raob, cape_raob) = engine_diagnostics(&raob);
    let (cb_f00, cape_f00) = engine_diagnostics(&f00);
    println!("cloud base {cb_raob:.0} / {cb_f00:.0} m, CAPE {cape_raob:.0} / {cape_f00:.0} J/kg");
    assert!(cb_f00 - cb_raob > 350.0 && cape_f00 < 0.3 * cape_raob);
}

#[test]
fn the_rotation_sign_fits_the_radiosonde_better_than_its_reverse() {
    let s = &igra2::parse(RAOB).unwrap()[0];
    let raob = raob_environment(s, 16000.0).unwrap();
    let c = parse(F00).unwrap();
    let rms = |lov: f64| {
        let mut c = c.clone();
        // Mirroring the orientation longitude about the point reverses the turn.
        c.lov_deg = lov;
        against_raob(&environment(&c, 16000.0).unwrap(), &raob).1
    };
    let right = rms(262.5);
    let reversed = rms(2.0 * (360.0 + c.nearest.1) - 262.5);
    println!("wind rms: {right:.3} m/s as rotated, {reversed:.3} m/s turned the other way");
    assert!(right < reversed);
}

#[test]
fn source_note_and_committed_example() {
    let c = parse(F00).unwrap();
    let env = environment(&c, 16000.0).unwrap();
    let note = source_note(&c, &env, 16000.0);
    assert!(note.starts_with(
        "model: HRRR analysis valid 2025-08-04 00 UTC, cycle 2025-08-04 00 UTC, from NOAA's HRRR archive on AWS; \
         nearest 3 km grid point 31.93 N, 102.18 W (1.1 km from 31.94 N, 102.19 W)"
    ), "{note}");
    // The example holds the storm of v1-maf-20250804 (its motion and top) and changes only
    // the environment, and the release the Texas rule takes from it.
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
        motion: Some([5.31, -4.24]),
        top_m: Some(13800.0),
        release: Release::TexasCloudBase,
        source: note,
    };
    assert_eq!(build_config(TEMPLATE, &env, &opts).unwrap(), EXAMPLE);
}
