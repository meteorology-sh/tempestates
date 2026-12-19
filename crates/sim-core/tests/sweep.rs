//! Release-position response map (WP 4): grid, members, statistics, and the severe screen.

use sim_core::{
    sweep::{Axis, Perturbations, SevereScreen, METRICS},
    Config, SweepSpec,
};

const V0: &str = include_str!("../../../examples/v0-baseline.json");
const V1: &str = include_str!("../../../examples/v1-wk82.json");
const EXAMPLE: &str = include_str!("../../../examples/sweep-v1-wk82.json");

fn tiny(base: &str) -> SweepSpec {
    let mut cfg = Config::from_json(base).unwrap();
    cfg.particles = 200;
    cfg.duration = 600.0;
    SweepSpec {
        base: cfg,
        x: Axis {
            start: -2000.0,
            stop: 40_000.0,
            count: 3,
        },
        y: Axis {
            start: 0.0,
            stop: 1000.0,
            count: 2,
        },
        z: Axis {
            start: 800.0,
            stop: 800.0,
            count: 1,
        },
        members: 2,
        perturb: Perturbations::default(),
        severe_screen: None,
    }
}

#[test]
fn example_spec_parses() {
    let spec = SweepSpec::from_json(EXAMPLE).unwrap();
    assert_eq!(spec.n_points(), 9 * 9 * 2);
    assert_eq!(spec.base.fidelity(), "V1");
}

#[test]
fn points_follow_the_documented_order() {
    let spec = tiny(V0);
    let [nx, ny, _] = spec.shape();
    let (xs, ys, zs) = (spec.x.values(), spec.y.values(), spec.z.values());
    assert_eq!(xs, vec![-2000.0, 19_000.0, 40_000.0]);
    for i in 0..spec.n_points() {
        let (ix, iy, iz) = (i % nx, (i / nx) % ny, i / (nx * ny));
        assert_eq!(spec.point(i), [xs[ix], ys[iy], zs[iz]]);
    }
}

#[test]
fn members_share_perturbations_across_points_and_stay_in_range() {
    let mut spec = tiny(V1);
    assert_eq!(
        spec.member_config(0),
        spec.base,
        "no perturbation, no change"
    );
    spec.perturb.w_max = Some([0.5, 1.5]);
    spec.perturb.wind = Some([0.9, 1.1]);
    let base_w = spec.base.storm.w_max;
    let mut seen = Vec::new();
    for m in 0..8 {
        let c = spec.member_config(m);
        let f = c.storm.w_max / base_w;
        assert!((0.5..=1.5).contains(&f), "{f}");
        assert_eq!(c.storm.updraft_radius, spec.base.storm.updraft_radius);
        assert_eq!(c, spec.member_config(m), "deterministic");
        // Every point of a member sees the same storm; only position and seed differ.
        let (a, b) = (spec.run_config(0, m), spec.run_config(5, m));
        assert_eq!(a.storm, b.storm);
        assert_eq!(a.wind, b.wind);
        assert_ne!(a.seed, b.seed);
        seen.push(f);
    }
    seen.dedup();
    assert!(seen.len() > 1, "members differ");
}

#[test]
fn statistics_handle_missing_values() {
    let spec = tiny(V0);
    let nm = spec.members;
    let k = 0; // frac_ingested
    let mut results = vec![vec![None; METRICS.len()]; spec.n_points() * nm];
    results[0][k] = Some(0.2); // point 0, member 0
    results[1][k] = Some(0.6); // point 0, member 1
    results[2][k] = Some(0.5); // point 1, member 0; member 1 undefined
    let map = spec.assemble(&results).unwrap();
    let f = &map.metrics["frac_ingested"];
    assert_eq!(f.n[0], 2);
    assert!((f.mean[0].unwrap() - 0.4).abs() < 1e-12);
    assert!((f.sd[0].unwrap() - (0.08f64).sqrt()).abs() < 1e-12);
    assert_eq!((f.min[0], f.max[0]), (Some(0.2), Some(0.6)));
    assert_eq!((f.n[1], f.mean[1], f.sd[1]), (1, Some(0.5), Some(0.0)));
    assert_eq!((f.n[2], f.mean[2]), (0, None));
    // A metric defined nowhere is left out of the file.
    assert!(!map.metrics.contains_key("frac_reached_window"));
    assert!(spec.assemble(&results[1..]).is_err());
}

#[test]
fn v0_sweep_has_no_v1_metrics_and_separates_near_from_far() {
    let map = tiny(V0).run_all().unwrap();
    assert_eq!(map.fidelity, "V0");
    assert!(map.environment.cape_j_kg.is_none());
    assert!(!map.metrics.keys().any(|k| k.starts_with("agi.")));
    let ing = &map.metrics["frac_ingested"].mean;
    // x = -2 km is near the updraft; x = 40 km never meets it.
    assert!(ing[0].unwrap() > 0.5, "{:?}", ing[0]);
    assert_eq!(ing[2], Some(0.0));
    assert!(map.spread.starts_with("particle sampling only"));
    assert!(map.below_uav_ignition_limit.iter().all(|&b| !b));
}

#[test]
fn v1_sweep_reports_activation_and_the_environment() {
    let mut spec = tiny(V1);
    spec.base.duration = 1500.0;
    spec.x.count = 1;
    spec.y.count = 1;
    let map = spec.run_all().unwrap();
    assert_eq!(map.fidelity, "V1");
    let cape = map.environment.cape_j_kg.unwrap();
    assert!(cape > 1000.0 && cape < 4000.0, "{cape}");
    assert!(map.metrics.contains_key("agi.activated_total.o24"));
    assert_eq!(map.environment.severe_screen, "not set");
}

#[test]
fn severe_screen_reports_exceedance_without_a_default() {
    let mut spec = tiny(V1);
    spec.severe_screen = Some(SevereScreen {
        max_cape_j_kg: Some(1000.0),
        max_bulk_shear_0_6km_m_s: Some(50.0),
    });
    let env = spec.environment().unwrap();
    assert!(
        env.severe_screen.starts_with("exceeded: CAPE"),
        "{}",
        env.severe_screen
    );
    spec.severe_screen = Some(SevereScreen {
        max_cape_j_kg: Some(5000.0),
        max_bulk_shear_0_6km_m_s: None,
    });
    assert_eq!(spec.environment().unwrap().severe_screen, "passed");
}

#[test]
fn invalid_specs_are_rejected() {
    let mut spec = tiny(V0);
    spec.members = 0;
    assert!(spec.validate().is_err());
    let mut spec = tiny(V0);
    spec.perturb.updraft_radius = Some([1.2, 0.8]);
    assert!(spec.validate().is_err());
    let mut spec = tiny(V0);
    spec.z.start = -10.0;
    assert!(spec.validate().is_err());
}
