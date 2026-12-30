//! How fast a plume spreads inside a cloud, against measurements in real cumuli. They set the
//! Texas storms' `k_h_cloud` (170 m²/s) and are checked here.
//!
//! - `weil1993dispersion`: the mean spread of seeded ice in 30 Montana cumuli (Fig. 9). The
//!   value comes from this one: the constant that fits its four ages best.
//! - `stith1995buoyancy`: SF6 followed for 18 min in an Illinois cumulus (Table 1).
//! - `stith1986transport`: SF6 in North Dakota cumuli (Tables 1 and 2, Fig. 1).

use sim_core::{Attribute, Config, Flow, Sim, Vec3};

const TEXAS: &str = include_str!("../../../examples/v1-texas.json");

/// Age (s) and mean rms spread (m), read off Fig. 9 with its scales of 281 s and 533 m.
const WEIL: [(f64, f64); 4] = [
    (146.0, 165.0),
    (309.0, 310.0),
    (506.0, 480.0),
    (731.0, 615.0),
];

/// Still air in a cloud: full strength everywhere, or falling off sideways along x.
struct StillCloud {
    falloff: Option<f64>,
    gradient: bool,
}

impl Flow for StillCloud {
    fn velocity(&self, _p: Vec3, _t: f64) -> Vec3 {
        [0.0; 3]
    }
    fn updraft(&self, _p: Vec3, _t: f64) -> f64 {
        0.0
    }
    fn cloud_weight(&self, p: Vec3, _t: f64) -> (f64, [f64; 2]) {
        let Some(l) = self.falloff else {
            return (1.0, [0.0, 0.0]);
        };
        let g = (-(p[0] / l).powi(2)).exp();
        let slope = if self.gradient {
            -2.0 * p[0] / (l * l) * g
        } else {
            0.0
        };
        (g, [slope, 0.0])
    }
}

/// A release at once, 4 km up, with the Texas storms' mixing.
fn still(particles: usize, duration: f64) -> Config {
    let mut cfg = Config::from_json(TEXAS).unwrap();
    cfg.particles = particles;
    cfg.duration = duration;
    cfg.storm.motion = [0.0, 0.0];
    cfg.source.flare = None;
    cfg.source.position = [0.0, 0.0, 4000.0];
    cfg.source.platform_velocity = [0.0; 3];
    cfg.source.burn_duration = 0.0;
    cfg
}

/// One constant cannot follow a spread that is slow at first: it is too wide at 2.4 min and
/// too narrow at 12, and close in between, when most smoke is on its way to the seeding band.
#[test]
fn spreads_like_the_mean_of_thirty_clouds() {
    let k = Config::from_json(TEXAS)
        .unwrap()
        .diffusion
        .k_h_cloud
        .unwrap();
    let best = WEIL
        .iter()
        .map(|(t, s)| (s * s / (2.0 * t)).ln())
        .sum::<f64>()
        / 4.0;
    assert!(
        (k / best.exp() - 1.0).abs() < 0.02,
        "{k} for {}",
        best.exp()
    );

    let flow = StillCloud {
        falloff: None,
        gradient: true,
    };
    let mut sim = Sim::with_flow(still(20_000, 800.0), flow).unwrap();
    let mut pos = Vec::new();
    for (age, measured) in WEIL {
        while sim.time() < age {
            sim.step();
        }
        sim.storm_relative_positions(&mut pos);
        let n = (pos.len() / 3) as f64;
        let sigma = (pos.chunks(3).map(|p| f64::from(p[0]).powi(2)).sum::<f64>() / n).sqrt();
        eprintln!("{age} s: {sigma:.0} m, measured {measured}");
        assert!(
            (0.8..1.4).contains(&(sigma / measured)),
            "{sigma} m at {age} s"
        );
    }
}

/// Smoke spread evenly along a line through the cloud stays even: the drift dK/dx keeps it
/// from collecting outside, where mixing is weak.
#[test]
fn smoke_does_not_collect_at_the_edge_of_the_cloud() {
    let chi_square = |gradient: bool| {
        let mut cfg = still(80_000, 1200.0);
        cfg.diffusion.k_h = 5.0; // a sharper edge than the storms have, to give the test power
        cfg.source.position[0] = -20_000.0;
        cfg.source.platform_velocity[0] = 10_000.0;
        cfg.source.burn_duration = 4.0;
        let flow = StillCloud {
            falloff: Some(1000.0),
            gradient,
        };
        let mut sim = Sim::with_flow(cfg, flow).unwrap();
        sim.run();
        let mut pos = Vec::new();
        sim.storm_relative_positions(&mut pos);
        let mut bins = [0.0f64; 8];
        for p in pos.chunks(3) {
            let b = (f64::from(p[0]) + 2000.0) / 500.0;
            if (0.0..8.0).contains(&b) {
                bins[b as usize] += 1.0;
            }
        }
        // 80,000 particles over 40 km.
        bins.iter()
            .map(|c| (c - 1000.0).powi(2) / 1000.0)
            .sum::<f64>()
    };
    let (with, without) = (chi_square(true), chi_square(false));
    eprintln!("chi² (8 dof): with drift {with:.1}, without {without:.1}");
    assert!(with < 30.0, "{with}");
    assert!(without > 100.0, "{without}: the test has no power");
}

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

/// Two young plumes lit at cloud base and crossed at midlevels: pass 2-1, 132 s old, 0.3 km wide
/// at half its peak (read off Fig. 1), and pass 4-1, 168 s old, "extremely narrow (<0.2 km)".
/// The model is wider than both: the price of one constant (above).
#[test]
fn a_young_plume_is_wider_than_two_measured_ones() {
    let (first, second) = (width_at(132.0), width_at(168.0));
    eprintln!("wide at half the peak: {first:.0} m at 132 s, {second:.0} m at 168 s");
    assert!((450.0..550.0).contains(&first), "{first} m");
    assert!((550.0..700.0).contains(&second), "{second} m");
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

/// Released in one line below the 4 August cloud and followed up. Heights from the pressures and
/// temperatures of a standard atmosphere 10 °C warmer; 1 °C changes K by 0.3 %.
#[test]
fn a_tracer_followed_for_18_minutes_thins_at_the_same_rate() {
    let k = [
        implied_k(1705.0, 0.5, 1240.0, 17.0, 174.0),
        implied_k(171.0, 0.5, 1830.0, 13.0, 360.0),
        implied_k(62.0, 0.5, 1850.0, 13.0, 684.0),
        implied_k(35.0, 0.5, 2160.0, 11.0, 870.0),
        implied_k(25.0, 0.5, 2810.0, 7.0, 1068.0),
    ];
    eprintln!("implied K, m²/s: {k:.0?}");
    for (got, want) in k.iter().zip([25.0, 128.0, 187.0, 268.0, 330.0]) {
        assert!((got / want - 1.0).abs() < 0.05, "{got} for {want}");
    }
    let default = Config::from_json(TEXAS)
        .unwrap()
        .diffusion
        .k_h_cloud
        .unwrap();
    assert!(k[1] < default && default < k[2], "{default}");
}

/// The small North Dakota clouds imply less, as young plumes do in Weil's.
#[test]
fn small_young_clouds_imply_less() {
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
    let texas = Config::from_json(TEXAS).unwrap().diffusion;
    assert!(k[4] < texas.k_h_cloud.unwrap() && k[2] < texas.k_h && texas.k_h < k[3]);
}
