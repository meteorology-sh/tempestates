//! Updraft life cycle: the trapezoid, the flow it scales, and release timing against it.

use sim_core::{Config, Flow, KinematicStorm, Lifecycle, Sim};

const V1: &str = include_str!("../../../examples/v1-wk82.json");
const LC: &str = include_str!("../../../examples/v1-wk82-lifecycle.json");

fn lc(age: f64) -> Lifecycle {
    Lifecycle {
        lifetime_s: 1000.0,
        age_at_start_s: age,
        growth_end: 0.4,
        decay_start: 0.8,
    }
}

#[test]
fn strength_is_a_trapezoid_in_cloud_age() {
    let l = lc(0.0);
    for (age, want) in [
        (-1.0, 0.0),
        (0.0, 0.0),
        (200.0, 0.5),
        (400.0, 1.0),
        (600.0, 1.0),
        (800.0, 1.0),
        (900.0, 0.5),
        (1000.0, 0.0),
        (1500.0, 0.0),
    ] {
        assert!((l.strength(age) - want).abs() < 1e-12, "age {age}");
    }
}

#[test]
fn bad_lifecycles_are_refused() {
    let mut cfg = Config::from_json(LC).unwrap();
    for l in [
        Lifecycle {
            lifetime_s: 0.0,
            ..lc(0.0)
        },
        Lifecycle {
            growth_end: 0.0,
            ..lc(0.0)
        },
        Lifecycle {
            growth_end: 0.9,
            ..lc(0.0)
        },
        Lifecycle {
            decay_start: 1.0,
            ..lc(0.0)
        },
        Lifecycle {
            age_at_start_s: f64::NAN,
            ..lc(0.0)
        },
    ] {
        cfg.storm.lifecycle = Some(l);
        assert!(cfg.validate().is_err());
    }
}

/// The updraft and the inflow scale together, and the flow stays non-divergent at every
/// stage.
#[test]
fn the_flow_scales_and_stays_non_divergent() {
    let mut cfg = Config::from_json(V1).unwrap();
    let steady = KinematicStorm::new(&cfg);
    cfg.storm.lifecycle = Some(lc(100.0)); // strength 0.25 at t = 0
    let growing = KinematicStorm::new(&cfg);
    let p = [1500.0, -700.0, 2500.0];
    let (a, b) = (steady.velocity(p, 0.0), growing.velocity(p, 0.0));
    assert!((b[2] - 0.25 * a[2]).abs() < 1e-12);
    // Opposite points have opposite inflow and the same wind, so half their difference is
    // the inflow alone.
    let q = [-p[0], -p[1], p[2]];
    let (a2, b2) = (steady.velocity(q, 0.0), growing.velocity(q, 0.0));
    for k in 0..2 {
        assert!(((b[k] - b2[k]) - 0.25 * (a[k] - a2[k])).abs() < 1e-12);
    }
    assert!((growing.updraft(p, 0.0) - 0.25 * steady.updraft(p, 0.0)).abs() < 1e-12);
    let h = 1.0;
    for t in [0.0, 300.0, 600.0] {
        let d = |k: usize| {
            let (mut lo, mut hi) = (p, p);
            lo[k] -= h;
            hi[k] += h;
            (growing.velocity(hi, t)[k] - growing.velocity(lo, t)[k]) / (2.0 * h)
        };
        let div = d(0) + d(1) + d(2);
        assert!(div.abs() < 1e-6, "divergence {div} at t {t}");
    }
}

/// On the plateau the life cycle multiplies by exactly 1, so the run matches the steady
/// storm bit for bit.
#[test]
fn a_run_on_the_plateau_matches_the_steady_storm() {
    let mut cfg = Config::from_json(V1).unwrap();
    cfg.particles = 500;
    cfg.duration = 600.0;
    let mut steady = Sim::new(cfg.clone()).unwrap();
    steady.run();
    cfg.storm.lifecycle = Some(Lifecycle {
        lifetime_s: 10_000.0,
        age_at_start_s: 4100.0, // plateau from 4000 to 8000 s; half life at 5000 s
        growth_end: 0.4,
        decay_start: 0.8,
    });
    let mut cycled = Sim::new(cfg).unwrap();
    cycled.run();
    let (a, b) = (steady.summary(), cycled.summary());
    assert_eq!(a.frac_ingested, b.frac_ingested);
    assert_eq!(a.fate, b.fate);
    assert_eq!(a.mean_position, b.mean_position);
    assert_eq!(a.v1, b.v1);
    assert!(a.lifecycle.is_none());
    let l = b.lifecycle.unwrap();
    assert_eq!(l.strength_now, 1.0);
    assert_eq!(l.frac_ingested_first_half_life, b.frac_ingested);
}

#[test]
fn no_cloud_no_ingestion() {
    let mut cfg = Config::from_json(LC).unwrap();
    cfg.particles = 300;
    cfg.storm.lifecycle.as_mut().unwrap().age_at_start_s = 5000.0; // long dead
    let mut sim = Sim::new(cfg).unwrap();
    sim.run();
    let s = sim.summary();
    assert_eq!(s.frac_ingested, 0.0);
    let l = s.lifecycle.unwrap();
    assert_eq!(l.strength_now, 0.0);
    assert!(l.age_at_ingestion_s.is_none());
}

/// The example, released at a quarter of the cloud's life: first-half-life timing is
/// reported, and is bounded by the ingested fraction.
#[test]
fn example_reports_first_half_life_timing() {
    let mut sim = Sim::new(Config::from_json(LC).unwrap()).unwrap();
    sim.run();
    let s = sim.summary();
    let l = s.lifecycle.unwrap();
    assert_eq!(l.age_at_start_s, 640.0);
    assert!(l.frac_ingested_first_half_life <= s.frac_ingested + 1e-12);
    assert!(l.frac_ingested_first_half_life > 0.0);
    assert!((0.0..=1.0).contains(&l.share_of_ingested_in_first_half_life));
    let a = l.age_at_ingestion_s.unwrap();
    assert!(a.p10 >= 640.0 && a.p90 <= 2562.0);
}
