//! Prescribed downdraft and outflow pool, and the sink partition.

use sim_core::{Config, Downdraft, Flow, KinematicStorm, Sim, Summary};

const V0: &str = include_str!("../../../examples/v0-baseline.json");
const V1: &str = include_str!("../../../examples/v1-wk82.json");
const DD: &str = include_str!("../../../examples/v1-wk82-downdraft.json");

fn dd() -> Downdraft {
    Downdraft {
        offset: [6000.0, 1000.0],
        radius: 2000.0,
        w_max: 8.0,
        top: 5000.0,
    }
}

fn sum_of_classes(s: &Summary) -> f64 {
    let k = &s.sinks;
    k.in_updraft
        + k.downdraft.unwrap_or(0.0)
        + k.outflow.unwrap_or(0.0)
        + k.anvil
        + k.detrained_mid_level
        + k.detrained_below_base
        + k.flank
        + k.not_ingested_below_base
}

#[test]
fn bad_downdrafts_are_refused() {
    let mut cfg = Config::from_json(DD).unwrap();
    for d in [
        Downdraft {
            radius: 0.0,
            ..dd()
        },
        Downdraft {
            w_max: -1.0,
            ..dd()
        },
        Downdraft { top: 0.0, ..dd() },
        Downdraft {
            offset: [f64::NAN, 0.0],
            ..dd()
        },
    ] {
        cfg.storm.downdraft = Some(d);
        assert!(cfg.validate().is_err());
    }
}

/// On the downdraft axis the flow sinks at the prescribed profile; near the ground it
/// spreads outward (the outflow pool); aloft it converges; and the superposed field
/// stays non-divergent.
#[test]
fn downdraft_sinks_spreads_at_the_ground_and_is_non_divergent() {
    let mut cfg = Config::from_json(V1).unwrap();
    let steady = KinematicStorm::new(&cfg);
    cfg.storm.downdraft = Some(dd());
    let storm = KinematicStorm::new(&cfg);
    let axis = [6000.0, 1000.0];
    // On the axis at mid-depth: the downdraft adds exactly -w_max to the updraft's tail.
    let p = [axis[0], axis[1], 2500.0];
    let dw = storm.velocity(p, 0.0)[2] - steady.velocity(p, 0.0)[2];
    assert!((dw + 8.0).abs() < 1e-9, "{dw}");
    assert!((storm.downdraft(p, 0.0) - 8.0).abs() < 1e-9);
    assert_eq!(storm.updraft(p, 0.0), steady.updraft(p, 0.0));
    // 3 km east of the axis: outward (eastward) near the ground, inward aloft.
    let east = |z: f64| {
        let q = [axis[0] + 3000.0, axis[1], z];
        storm.velocity(q, 0.0)[0] - steady.velocity(q, 0.0)[0]
    };
    assert!(east(200.0) > 0.5, "outflow {}", east(200.0));
    assert!(east(4800.0) < -0.5, "inflow aloft {}", east(4800.0));
    // Above its top the downdraft has no vertical motion and is not felt as one.
    assert_eq!(storm.downdraft([axis[0], axis[1], 5200.0], 0.0), 0.0);
    let h = 1.0;
    for q in [
        [7500.0, 0.0, 300.0],
        [4000.0, 2500.0, 2600.0],
        [6200.0, 1100.0, 4900.0],
    ] {
        let d = |k: usize| {
            let (mut lo, mut hi) = (q, q);
            lo[k] -= h;
            hi[k] += h;
            (storm.velocity(hi, 0.0)[k] - storm.velocity(lo, 0.0)[k]) / (2.0 * h)
        };
        let div = d(0) + d(1) + d(2);
        assert!(div.abs() < 1e-6, "divergence {div} at {q:?}");
    }
}

/// The downdraft moves with the storm.
#[test]
fn downdraft_moves_with_the_storm() {
    let mut cfg = Config::from_json(V1).unwrap();
    cfg.storm.downdraft = Some(dd());
    let storm = KinematicStorm::new(&cfg);
    let t = 600.0;
    let c = storm.center_at(t);
    let p = [c[0] + 6000.0, c[1] + 1000.0, 2500.0];
    assert!((storm.downdraft(p, t) - 8.0).abs() < 1e-9);
}

/// Without a downdraft the sinks are the fate classes, with detrained-aloft split at the
/// anvil base, and the downdraft classes are absent.
#[test]
fn without_a_downdraft_sinks_refine_the_fates() {
    for (name, json) in [("v0", V0), ("v1", V1)] {
        let mut cfg = Config::from_json(json).unwrap();
        cfg.particles = 2000;
        let mut sim = Sim::new(cfg).unwrap();
        sim.run();
        let s = sim.summary();
        let (k, f) = (&s.sinks, &s.fate);
        assert_eq!(k.downdraft, None, "{name}");
        assert_eq!(k.outflow, None, "{name}");
        assert_eq!(k.ever_in_downdraft, None, "{name}");
        assert_eq!(k.in_updraft, f.in_updraft, "{name}");
        assert!(
            (k.anvil + k.detrained_mid_level - f.detrained_aloft).abs() < 1e-12,
            "{name}"
        );
        assert_eq!(k.detrained_below_base, f.detrained_below_base, "{name}");
        assert_eq!(k.flank, f.missed_aloft, "{name}");
        assert_eq!(k.not_ingested_below_base, f.missed_below_base, "{name}");
        assert!((sum_of_classes(&s) - 1.0).abs() < 1e-12, "{name}");
        assert_eq!(k.anvil_base_m, 6000.0);
    }
}

/// A release straight into the downdraft below its top: agent is carried down and out
/// into the outflow, and the classes still partition the agent at every snapshot.
#[test]
fn a_release_into_the_downdraft_reaches_the_outflow() {
    let mut cfg = Config::from_json(DD).unwrap();
    cfg.particles = 2000;
    cfg.storm.motion = [0.0, 0.0];
    cfg.storm.w_max = 0.0; // no updraft: isolate the downdraft
    for l in &mut cfg.wind {
        l.u = 0.0;
        l.v = 0.0;
    }
    cfg.source.position = [6000.0, 1000.0, 3000.0];
    cfg.source.flare = None;
    cfg.source.burn_duration = 0.0;
    cfg.duration = 1200.0;
    let mut sim = Sim::new(cfg).unwrap();
    let mut seen_in = false;
    while !sim.finished() {
        sim.step();
        let s = sim.summary();
        assert!((sum_of_classes(&s) - 1.0).abs() < 1e-12);
        seen_in |= s.sinks.downdraft.unwrap() > 0.5;
    }
    let s = sim.summary();
    let k = &s.sinks;
    assert!(seen_in, "the plume should first be in the downdraft");
    assert_eq!(s.frac_ingested, 0.0);
    assert!(k.ever_in_downdraft.unwrap() > 0.99);
    assert!(k.outflow.unwrap() > 0.5, "outflow {:?}", k.outflow);
    // Carried down and spread away from the axis near the ground: the storm is still,
    // so storm-relative positions are ground positions.
    let mut xyz = Vec::new();
    sim.storm_relative_positions(&mut xyz);
    let n = xyz.len() / 3;
    let (mut r, mut z) = (0.0, 0.0);
    for p in xyz.chunks(3) {
        r += ((p[0] as f64 - 6000.0).powi(2) + (p[1] as f64 - 1000.0).powi(2)).sqrt();
        z += p[2] as f64;
    }
    let (r, z) = (r / n as f64, z / n as f64);
    assert!(z < 1000.0, "mean height {z}");
    // Diffusion alone (k_h = 50 m²/s for 1200 s) gives a mean distance of about 430 m.
    assert!(r > 1000.0, "mean distance from the axis {r}");
}

#[test]
fn example_runs_and_reports_downdraft_sinks() {
    let mut sim = Sim::new(Config::from_json(DD).unwrap()).unwrap();
    sim.run();
    let s = sim.summary();
    assert!(s.sinks.downdraft.is_some() && s.sinks.outflow.is_some());
    assert!((sum_of_classes(&s) - 1.0).abs() < 1e-12);
}
