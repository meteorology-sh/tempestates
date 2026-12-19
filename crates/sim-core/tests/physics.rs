//! Analytic and conservation checks for the V0 engine (docs/ARCHITECTURE.md, validation table).

use sim_core::{Config, Flow, KinematicStorm, Sim};

const BASELINE: &str = include_str!("../../../examples/v0-baseline.json");

fn baseline() -> Config {
    Config::from_json(BASELINE).expect("baseline parses")
}

#[test]
fn uniform_wind_advects_exactly() {
    let mut cfg = baseline();
    cfg.storm.w_max = 0.0;
    cfg.diffusion.k_h = 0.0;
    cfg.diffusion.k_v = 0.0;
    cfg.wind = vec![sim_core::WindLevel {
        z: 0.0,
        u: 5.0,
        v: -2.0,
    }];
    cfg.source.burn_duration = 0.0;
    cfg.duration = 600.0;
    cfg.dt = 3.0;
    let start = cfg.source.position;
    let mut sim = Sim::new(cfg).unwrap();
    sim.run();
    let s = sim.summary();
    // Storm-relative start is `position`; the storm moves, the air moves with the wind.
    let expect = [start[0] + 5.0 * 600.0, start[1] - 2.0 * 600.0, start[2]];
    for (k, (got, want)) in s.mean_position.iter().zip(expect).enumerate() {
        assert!((got - want).abs() < 1e-6, "axis {k}: {got} vs {want}");
    }
    assert_eq!(s.emitted, s.particles);
}

#[test]
fn same_seed_same_run_different_seed_differs() {
    let run = |seed: u64| {
        let mut cfg = baseline();
        cfg.seed = seed;
        cfg.particles = 2000;
        let mut sim = Sim::new(cfg).unwrap();
        sim.run();
        let mut pos = Vec::new();
        sim.storm_relative_positions(&mut pos);
        pos
    };
    assert_eq!(run(1), run(1));
    assert_ne!(run(1), run(2));
}

#[test]
fn mass_is_conserved_once_emission_finishes() {
    let mut cfg = baseline();
    cfg.particles = 3000;
    let mut sim = Sim::new(cfg).unwrap();
    sim.run();
    let s = sim.summary();
    assert_eq!(s.emitted, 3000);
    assert!((s.mass_g - 200.0).abs() < 1e-9);
}

#[test]
fn updraft_flow_is_non_divergent() {
    let cfg = baseline();
    let flow = KinematicStorm::new(&cfg);
    let h = 1.0;
    let div = |p: [f64; 3]| {
        let f = |q: [f64; 3]| flow.velocity(q, 0.0);
        (f([p[0] + h, p[1], p[2]])[0] - f([p[0] - h, p[1], p[2]])[0] + f([p[0], p[1] + h, p[2]])[1]
            - f([p[0], p[1] - h, p[2]])[1]
            + f([p[0], p[1], p[2] + h])[2]
            - f([p[0], p[1], p[2] - h])[2])
            / (2.0 * h)
    };
    for p in [
        [500.0, 300.0, 2000.0],
        [2500.0, -1000.0, 6000.0],
        [-1500.0, 2000.0, 9000.0],
        [10.0, 5.0, 4000.0],
    ] {
        assert!(div(p).abs() < 1e-6, "divergence {} at {:?}", div(p), p);
    }
}

#[test]
fn release_in_the_core_is_ingested_and_far_release_is_not() {
    let run = |pos: [f64; 3]| {
        let mut cfg = baseline();
        cfg.particles = 2000;
        cfg.source.position = pos;
        cfg.source.burn_duration = 0.0;
        let mut sim = Sim::new(cfg).unwrap();
        sim.run();
        sim.summary().frac_ingested
    };
    assert!(run([0.0, 0.0, 3000.0]) > 0.95);
    assert!(run([40_000.0, 40_000.0, 1200.0]) < 0.01);
}

#[test]
fn bad_configs_are_rejected() {
    let mut cfg = baseline();
    cfg.dt = 0.0;
    assert!(Sim::new(cfg).is_err());
    let mut cfg = baseline();
    cfg.wind.reverse();
    assert!(cfg.validate().is_err());
    assert!(Config::from_json("{\"seed\": 1}").is_err());
}
