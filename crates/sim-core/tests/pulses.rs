//! An updraft that comes in pulses: how strong, how fast they rise, and that the air is
//! conserved.

use sim_core::{
    sweep::{perturb_member, Perturbations},
    Config, Flow, KinematicStorm, Pulses, Sim,
};

const TEXAS: &str = include_str!("../../../examples/v1-texas.json");

fn storm(lull: f64) -> Config {
    let mut cfg = Config::from_json(TEXAS).unwrap();
    cfg.storm.pulses = Some(Pulses {
        period_s: 480.0,
        lull,
        phase: 0.0,
    });
    cfg
}

/// Updraft speed on the axis.
fn on_axis(flow: &KinematicStorm, z: f64, t: f64) -> f64 {
    let c = flow.center_at(t);
    flow.updraft([c[0], c[1], z], t)
}

#[test]
fn cloud_base_swings_between_the_lull_and_the_peak() {
    let cfg = storm(0.4);
    let flow = KinematicStorm::new(&cfg);
    let peak = cfg.storm.w_max * flow.profile().at(999.0).0;
    for (t, want) in [(0.0, 0.4), (120.0, 0.7), (240.0, 1.0), (480.0, 0.4)] {
        let got = on_axis(&flow, 999.0, t) / peak;
        assert!((got - want).abs() < 1e-3, "{got} at {t} s");
    }
    // The speed that tells cloud from clear air does not pulse.
    let c = flow.center_at(480.0);
    assert!((flow.updraft_at_pulse_peak([c[0], c[1], 999.0], 480.0) - peak).abs() < 1e-9);
}

#[test]
fn a_pulse_rises_at_half_the_speed_of_its_air() {
    let cfg = storm(0.4);
    let flow = KinematicStorm::new(&cfg);
    // The time at which the pulse that leaves cloud base at 240 s passes a height: the
    // strongest updraft there after it left.
    let passes = |z: f64, from: usize| {
        (from..from + 480)
            .max_by(|&a, &b| on_axis(&flow, z, a as f64).total_cmp(&on_axis(&flow, z, b as f64)))
            .unwrap()
    };
    let (z0, z1) = (5500.0, 7500.0);
    let t0 = passes(z0, 1000);
    let t1 = passes(z1, t0);
    let rise = (z1 - z0) / (t1 - t0) as f64;
    // Between these heights the profile has its full peak.
    assert_eq!(flow.profile().at(z0).0, 1.0);
    assert!((rise / cfg.storm.w_max - 0.5).abs() < 0.01, "{rise} m/s");
}

#[test]
fn a_pulsing_updraft_is_non_divergent() {
    let mut cfg = storm(0.4);
    cfg.storm.new_cell =
        Config::from_json(include_str!("../../../examples/v1-texas-new-cell.json"))
            .unwrap()
            .storm
            .new_cell;
    let flow = KinematicStorm::new(&cfg);
    let h = 0.5;
    for t in [0.0, 130.0, 700.0] {
        let c = flow.center_at(t);
        for p in [
            [300.0, 200.0, 700.0],
            [500.0, -300.0, 2010.0],
            [-900.0, 700.0, 6010.0],
            [10.0, 5.0, 4010.0],
            [-3300.0, -3300.0, 3010.0],
        ] {
            let v = |i: usize, s: f64| {
                let mut q = [p[0] + c[0], p[1] + c[1], p[2]];
                q[i] += s * h;
                flow.velocity(q, t)[i]
            };
            let div: f64 = (0..3).map(|i| (v(i, 1.0) - v(i, -1.0)) / (2.0 * h)).sum();
            assert!(div.abs() < 1e-6, "divergence {div} at {p:?}, {t} s");
        }
    }
}

#[test]
fn a_lull_as_strong_as_the_peak_is_the_even_updraft() {
    let mut even = storm(1.0);
    let pulsing = KinematicStorm::new(&even);
    even.storm.pulses = None;
    let steady = KinematicStorm::new(&even);
    for (p, t) in [
        ([300.0, 200.0, 800.0], 50.0),
        ([1500.0, 900.0, 5000.0], 400.0),
    ] {
        let (a, b) = (pulsing.velocity(p, t), steady.velocity(p, t));
        for i in 0..3 {
            assert!((a[i] - b[i]).abs() < 1e-9);
        }
    }
}

/// Sulfur hexafluoride lit at the base of a North Dakota congestus passed 1 km up after 4 to
/// 8 min and 2 km up after 8 to 11 min (`huston1991seeded`, §4a). An even updraft with the
/// cloud's measured peak of 7 m/s is there after 4.1 and 6.7 min.
#[test]
fn the_first_tracer_arrives_when_it_did_in_a_real_cloud() {
    let first = |period_s: f64, lull: f64, phase: f64| {
        let mut cfg =
            Config::from_json(include_str!("../../../examples/v0-baseline.json")).unwrap();
        cfg.storm.w_max = 7.0;
        cfg.storm.updraft_radius = 1750.0;
        cfg.storm.cloud_base = Some(2000.0);
        cfg.storm.top = 4900.0;
        cfg.storm.motion = [0.0, 0.0];
        cfg.wind.truncate(1);
        cfg.wind[0].u = 0.0;
        cfg.wind[0].v = 0.0;
        cfg.storm.pulses = Some(Pulses {
            period_s,
            lull,
            phase,
        });
        let flow = KinematicStorm::new(&cfg);
        let mut first = [f64::INFINITY; 2];
        // Released on the axis for 15 min.
        for lit in (0..900).step_by(20) {
            let (mut z, mut t) = (2000.0, f64::from(lit));
            while t < 2400.0 && z < 4000.0 {
                z += 2.0 * flow.velocity([0.0, 0.0, z], t)[2];
                t += 2.0;
                for (k, up) in [3000.0, 4000.0].iter().enumerate() {
                    if z >= *up {
                        first[k] = first[k].min(t / 60.0);
                    }
                }
            }
        }
        first
    };
    let median = |period_s: f64, lull: f64, k: usize| {
        let mut v: Vec<f64> = (0..12)
            .map(|i| first(period_s, lull, f64::from(i) / 12.0)[k])
            .collect();
        v.sort_by(f64::total_cmp);
        0.5 * (v[5] + v[6])
    };
    // The Texas scenarios, then the Midland cases.
    for (period_s, lull) in [(300.0, 0.5), (480.0, 0.4)] {
        let m = |lull, k| median(period_s, lull, k);
        let (low, high) = (m(lull, 0), m(lull, 1));
        println!(
            "every {period_s} s: {low:.1} and {high:.1} min; even: {:.1} and {:.1} min; with a full stop: {:.1} and {:.1} min",
            m(1.0, 0),
            m(1.0, 1),
            m(0.0, 0),
            m(0.0, 1)
        );
        assert!((4.0..=8.0).contains(&low), "{low} min");
        assert!((8.0..=12.0).contains(&high), "{high} min");
        assert!(m(1.0, 1) < 7.0);
    }
}

#[test]
fn pulses_are_checked_and_spread_over_the_members() {
    for (period_s, lull, phase) in [
        (0.0, 0.4, 0.0),
        (480.0, -0.1, 0.0),
        (480.0, 1.1, 0.0),
        (480.0, 0.4, 1.0),
        (f64::NAN, 0.4, 0.0),
    ] {
        let mut cfg = storm(0.4);
        cfg.storm.pulses = Some(Pulses {
            period_s,
            lull,
            phase,
        });
        assert!(Sim::new(cfg).is_err());
    }
    let cfg = storm(0.4);
    let mut phases: Vec<f64> = (0..8)
        .map(|m| perturb_member(&cfg, &Perturbations::default(), m).0)
        .map(|c| c.storm.pulses.unwrap().phase)
        .collect();
    assert_eq!(phases[0], 0.0);
    phases.sort_by(f64::total_cmp);
    // No part of the period longer than a quarter without a member.
    assert!(phases.windows(2).all(|w| w[1] - w[0] < 0.25));
}
