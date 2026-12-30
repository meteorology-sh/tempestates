//! How fast a plume spreads inside a cloud, against measurements in real cumuli. The
//! diffusivity of the Texas storms (50 m²/s) is checked here, not fitted.
//!
//! - `stith1986transport`: SF6 released into North Dakota cumuli and crossed by an aircraft
//!   minutes later (Tables 1 and 2, Fig. 1).
//! - Weil et al. (1993), as reported by `rosenfeld2010hygroscopic`: in seeded High Plains
//!   cumuli, a plume needs 260 s to fill an updraft 1 km across.

use sim_core::{Attribute, Config, Sim};

const TEXAS: &str = include_str!("../../../examples/v1-texas.json");

/// Width at half the peak (2.355 sigma), across the storm's track, of the smoke that is
/// `age` seconds old: the typical storm, lit under its core, averaged over the burn.
fn width_at(age: f32) -> f64 {
    let mut cfg = Config::from_json(TEXAS).unwrap();
    cfg.source.position = [0.0, 0.0, cfg.source.position[2]];
    let m = cfg.storm.motion;
    let speed = m[0].hypot(m[1]);
    let burn = cfg.source.burn_duration;
    let mut sim = Sim::new(cfg).unwrap();
    let (mut pos, mut ages) = (Vec::new(), Vec::new());
    let (mut variance, mut looks) = (0.0, 0.0);
    let mut next = f64::from(age) + 10.0;
    while next < burn {
        while sim.time() < next {
            sim.step();
        }
        sim.storm_relative_positions(&mut pos);
        sim.attribute(Attribute::Age, &mut ages);
        let across: Vec<f64> = pos
            .chunks(3)
            .zip(&ages)
            .filter(|(_, &a)| (a - age).abs() <= 4.0)
            .map(|(p, _)| (f64::from(p[0]) * m[1] - f64::from(p[1]) * m[0]) / speed)
            .collect();
        assert!(across.len() > 100, "{} particles", across.len());
        let n = across.len() as f64;
        let mean = across.iter().sum::<f64>() / n;
        variance += across.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
        looks += 1.0;
        next += 20.0;
    }
    2.3548 * (variance / looks).sqrt()
}

/// Two plumes lit at cloud base and crossed at midlevels. The spike of pass 2-1, 132 s old, is
/// 0.3 km wide at half its peak (read off Fig. 1), and so is the model's. Pass 4-1, 168 s old,
/// was "extremely narrow (<0.2 km)" in air with little turbulence: the model is wider.
#[test]
fn a_young_plume_against_two_measured_ones() {
    let (first, second) = (width_at(132.0), width_at(168.0));
    eprintln!("wide at half the peak: {first:.0} m at 132 s, {second:.0} m at 168 s");
    assert!((first / 300.0 - 1.0).abs() < 0.1, "{first} m");
    assert!(
        (300.0..400.0).contains(&second),
        "the documented disagreement: {second} m"
    );
}

/// The constant diffusivity that thins a straight line of SF6 to the peak that was measured:
/// `sigma² = Q / (2 pi C)` and `K = sigma² / 2t`. A plume crossed off its middle gives too
/// high a value; a circling release, whose lines overlap, too low a one.
fn implied_k(ppt: f64, kg_per_km: f64, altitude_m: f64, temp_c: f64, age_s: f64) -> f64 {
    let pressure = 101_325.0 * (1.0 - 2.25577e-5 * altitude_m).powf(5.25588);
    let mol_per_m3 = pressure / (8.314 * (temp_c + 273.15));
    let kg_per_m3 = ppt * 1e-12 * mol_per_m3 * 0.14606;
    kg_per_km * 1e-3 / (2.0 * std::f64::consts::PI * kg_per_m3) / (2.0 * age_s)
}

#[test]
fn the_default_is_in_the_middle_of_what_clouds_imply() {
    // Every first pass through a plume whose age the paper gives, but 7-1: its 40 s is a climb
    // of 120 m at the measured updraft, while the plume had been released 3 min before.
    let mut k = [
        implied_k(93.0, 0.040, 3350.0, 0.0, 132.0),    // 2-1
        implied_k(1080.0, 0.046, 5000.0, -8.0, 168.0), // 4-1
        implied_k(134.0, 0.042, 5790.0, -10.0, 200.0), // 6-1
        implied_k(56.0, 0.053, 3890.0, -1.7, 573.0),   // 9-1
        implied_k(50.0, 0.076, 4600.0, -4.0, 335.0),   // 10-1
    ];
    k.sort_by(f64::total_cmp);
    eprintln!("implied K, m²/s: {k:.0?}");
    for (got, want) in k.iter().zip([5.6, 32.0, 38.0, 60.0, 97.0]) {
        assert!((got / want - 1.0).abs() < 0.05, "{got} for {want}");
    }
    // The High Plains plumes: an edge 500 m out after 260 s, at three or at two sigma.
    let filled = |sigmas: f64| (500.0 / sigmas).powi(2) / (2.0 * 260.0);
    assert!((filled(3.0) - 53.4).abs() < 0.1 && (filled(2.0) - 120.2).abs() < 0.1);

    let default = Config::from_json(TEXAS).unwrap().diffusion.k_h;
    assert!(k[2] < default && default < filled(3.0), "{default}");
}
