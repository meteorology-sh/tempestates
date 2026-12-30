//! Release-position response map (WP 4): grid, members, statistics, and the severe screen.

use sim_core::{
    sweep::{Axis, Perturbations, SevereScreen, WindCase, METRICS},
    Config, SweepJob, SweepSpec,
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
        winds: vec![],
        perturb: Perturbations::default(),
        severe_screen: None,
        cloud_age_s: None,
    }
}

#[test]
fn example_spec_parses() {
    let spec = SweepSpec::from_json(EXAMPLE).unwrap();
    assert_eq!(spec.n_points(), 9 * 9 * 5);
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
fn release_points_are_relative_to_the_storm_centre() {
    let mut spec = tiny(V0);
    spec.base.storm.center = [5000.0, -2000.0];
    let cfg = spec.run_config(1, 0);
    // `source.position` is relative to the storm centre at t = 0 (the engine adds the
    // centre), so it is the grid point itself.
    assert_eq!(cfg.source.position, spec.point(1));
    // The exported config reads back to the same run.
    assert_eq!(Config::from_json(&cfg.to_json()).unwrap(), cfg);
}

#[test]
fn run_seeds_survive_javascript() {
    // Seeds above 2^53 - 1 would be rounded by JSON.parse in the viewer, so an exported
    // config would not reproduce its run. Derived seeds stay below; larger inputs are refused.
    let spec = SweepSpec::from_json(EXAMPLE).unwrap();
    for i in 0..spec.n_points() {
        for m in 0..spec.members {
            assert!(spec.run_config(i, m).seed <= sim_core::config::MAX_SEED);
        }
    }
    let mut cfg = spec.base.clone();
    cfg.seed = sim_core::config::MAX_SEED + 1;
    assert!(cfg.validate().is_err());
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
    assert_eq!(map.environment.severe_screen, "unset");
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

/// The committed example maps must come from the committed specs and the current
/// engine: recompute a few points and compare. Regenerate with
/// `tempestates sweep examples/<name>.json -o examples/maps/<name>.map.json`.
#[test]
fn committed_example_maps_are_current() {
    check_map(
        EXAMPLE,
        include_str!("../../../examples/maps/sweep-v1-wk82.map.json"),
    );
    check_map(
        include_str!("../../../examples/sweep-v1-wk82-hygroscopic.json"),
        include_str!("../../../examples/maps/sweep-v1-wk82-hygroscopic.map.json"),
    );
    check_map(
        include_str!("../../../examples/sweep-v1-wk82-lifecycle.json"),
        include_str!("../../../examples/maps/sweep-v1-wk82-lifecycle.map.json"),
    );
    check_map(
        include_str!("../../../examples/sweep-v1-wk82-downdraft.json"),
        include_str!("../../../examples/maps/sweep-v1-wk82-downdraft.map.json"),
    );
    check_map(
        include_str!("../../../examples/sweep-v1-maf-20250804.json"),
        include_str!("../../../examples/maps/sweep-v1-maf-20250804.map.json"),
    );
    check_map(
        include_str!("../../../examples/sweep-v1-maf-20250804-hrrr.json"),
        include_str!("../../../examples/maps/sweep-v1-maf-20250804-hrrr.map.json"),
    );
    check_map(
        include_str!("../../../examples/sweep-v1-maf-20250804-fine.json"),
        include_str!("../../../examples/maps/sweep-v1-maf-20250804-fine.map.json"),
    );
    // The research view's release map of the steady updraft (the spec the page builds).
    check_map(
        include_str!("../../../examples/release-map-v1-texas.json"),
        include_str!("../../../examples/maps/release-map-v1-texas.map.json"),
    );
    // The map the research view opens on: the average over a season's range of
    // storms. The page shows this file instead of computing it.
    check_map(
        include_str!("../../../examples/release-map-v1-texas-season.json"),
        include_str!("../../../examples/maps/release-map-v1-texas-season.map.json"),
    );
    // The main figure of Plume 3D: the typical storm's flare in the winds of the season.
    check_map(
        include_str!("../../../examples/flare-average-v1-texas.json"),
        include_str!("../../../examples/maps/flare-average-v1-texas.map.json"),
    );
}

fn check_map(spec_json: &str, map_json: &str) {
    use sim_core::{sweep::MAP_FORMAT, ResponseMap};
    let map: ResponseMap = serde_json::from_str(map_json).unwrap();
    let spec = SweepSpec::from_json(spec_json).unwrap();
    assert_eq!(map.format, MAP_FORMAT);
    assert_eq!(
        map.spec, spec,
        "map was built from a different spec: regenerate it"
    );
    assert_eq!(map.environment, spec.environment().unwrap());
    let nm = spec.members;
    let rel = |a: f64, b: f64| (a - b).abs() <= 1e-12 * a.abs().max(1.0);
    // A point near the updraft, one far upstream, one at another height (or, with an age
    // axis, another age), one on the last plane of the grid, and one at the east edge
    // (x = +8 km, y = +2 km, the lowest level), which reaches the downdraft in its map.
    for i in [
        4 * 9 + 6,
        0,
        3 * 81 + 4 * 9 + 5,
        spec.n_points().saturating_sub(40),
        5 * 9 + 8,
    ]
    .into_iter()
    .filter(|&i| i < spec.n_points())
    {
        let runs: Vec<_> = (0..nm).map(|m| spec.run(i, m).unwrap()).collect();
        let fresh = spec.assemble(&{
            let mut all = vec![vec![None; METRICS.len()]; spec.n_points() * nm];
            for (m, r) in runs.into_iter().enumerate() {
                all[i * nm + m] = r;
            }
            all
        });
        let fresh = fresh.unwrap();
        assert_eq!(map.notes, fresh.notes, "notes changed: regenerate the map");
        // Member values of the objectives at this point equal the fresh runs'.
        for (name, values) in &fresh.member_values {
            assert_eq!(
                map.member_values[name][i], values[i],
                "{name} member values at {i}; regenerate the map"
            );
        }
        for (name, f) in &fresh.metrics {
            // Near-best shares depend on every point; checked from the stored values below.
            if name.starts_with("near_best.") {
                continue;
            }
            let stored = &map.metrics[name];
            assert_eq!(stored.n[i], f.n[i], "{name} at {i}");
            for (a, b) in [(stored.mean[i], f.mean[i]), (stored.sd[i], f.sd[i])] {
                match (a, b) {
                    (Some(a), Some(b)) => {
                        assert!(rel(a, b), "{name} at {i}: {a} vs {b}; regenerate the map")
                    }
                    (a, b) => assert_eq!(a, b, "{name} at {i}"),
                }
            }
        }
    }
    // The stored near-best shares follow from the stored member values.
    let per_age = spec.n_points() / spec.cloud_age_s.as_ref().map_or(1, Vec::len);
    for (name, values) in &map.member_values {
        let smaller = sim_core::sweep::OBJECTIVES
            .iter()
            .find(|o| o.0 == name)
            .unwrap()
            .1;
        let near =
            sim_core::sweep::near_best(values, per_age, nm, sim_core::sweep::NEAR_BEST, smaller);
        let f = &map.metrics[&format!("near_best.{name}")];
        for (i, row) in near.iter().enumerate() {
            let hits: Vec<f64> = row
                .iter()
                .flatten()
                .map(|&b| f64::from(u8::from(b)))
                .collect();
            assert_eq!(f.n[i] as usize, hits.len(), "near_best.{name} at {i}");
            if !hits.is_empty() {
                let mean = hits.iter().sum::<f64>() / hits.len() as f64;
                assert!(rel(f.mean[i].unwrap(), mean), "near_best.{name} at {i}");
            }
        }
    }
    assert!(
        !map.member_values.is_empty(),
        "map has no member values: regenerate it"
    );
}

#[test]
fn cloud_age_axis_sets_each_runs_age() {
    let spec = SweepSpec::from_json(include_str!(
        "../../../examples/sweep-v1-wk82-lifecycle.json"
    ))
    .unwrap();
    let per_age = 9 * 9 * 3;
    assert_eq!(spec.n_ages(), 3);
    assert_eq!(spec.n_points(), 3 * per_age);
    for (k, want) in [0.0, 640.5, 1281.0].into_iter().enumerate() {
        let i = k * per_age + 7;
        assert_eq!(spec.age(i), Some(want));
        assert_eq!(spec.point(i), spec.point(7), "same position on every age");
        let cfg = spec.run_config(i, 0);
        assert_eq!(cfg.storm.lifecycle.unwrap().age_at_start_s, want);
    }
    // Without a life cycle in the base, an age axis is refused.
    let mut bad = spec.clone();
    bad.base.storm.lifecycle = None;
    assert!(bad.validate().is_err());
}

#[test]
fn a_map_with_ages_is_version_2_and_carries_the_axis() {
    use sim_core::sweep::{MAP_VERSION, MAP_VERSION_WITH_AGES};
    let mut spec = tiny(V1);
    spec.base.storm.lifecycle = Some(sim_core::Lifecycle {
        lifetime_s: 2562.0,
        age_at_start_s: 0.0,
        growth_end: 0.4,
        decay_start: 0.8,
    });
    spec.base.particles = 50;
    spec.cloud_age_s = Some(vec![0.0, 1281.0]);
    let map = spec.run_all().unwrap();
    assert_eq!(map.version, MAP_VERSION_WITH_AGES);
    assert_eq!(map.cloud_age_s, Some(vec![0.0, 1281.0]));
    assert_eq!(map.metrics["frac_ingested"].mean.len(), 2 * 3 * 2);
    assert_eq!(map.below_uav_ignition_limit.len(), 2 * 3 * 2);
    let late = &map.metrics["lifecycle.frac_ingested_first_half_life"].mean;
    // Released at half the lifetime, nothing can be ingested in the first half.
    assert!(late[6..].iter().all(|v| *v == Some(0.0)));
    assert!(map.notes[1].contains("life cycle"));
    spec.cloud_age_s = None;
    spec.base.storm.lifecycle = None;
    assert_eq!(spec.run_all().unwrap().version, MAP_VERSION);
}

/// `source.position` is relative to the storm centre at t = 0, and the flow moves with the
/// centre, so moving the whole storm moves nothing in the storm frame. (The sweep once added
/// the centre to a position the engine also offsets by it; every example starts the storm
/// at the origin, so no map was affected.)
#[test]
fn a_storm_that_starts_elsewhere_gives_the_same_map_point() {
    let spec = SweepSpec::from_json(include_str!("../../../examples/sweep-v1-wk82.json")).unwrap();
    let mut moved = spec.clone();
    moved.base.storm.center = [25_000.0, -12_000.0];
    let i = 4 * 9 + 6;
    let a = spec.run(i, 0).unwrap();
    let b = moved.run(i, 0).unwrap();
    for (k, (x, y)) in a.iter().zip(&b).enumerate() {
        match (x, y) {
            (Some(x), Some(y)) => assert!(
                (x - y).abs() <= 1e-6 * x.abs().max(1.0),
                "metric {k}: {x} vs {y}"
            ),
            _ => assert_eq!(x.is_some(), y.is_some(), "metric {k}"),
        }
    }
}

#[test]
fn near_best_ranks_within_each_member_and_age() {
    use sim_core::sweep::near_best;
    // Two ages of three points, two members.
    let v = |a: f32, b: f32| vec![Some(a), Some(b)];
    let values = vec![
        v(0.5, 0.0),
        v(0.46, 0.0),
        v(0.44, 0.0),
        v(0.1, 0.8),
        v(0.0, 0.9),
        vec![None, Some(0.72)],
    ];
    let near = near_best(&values, 3, 2, 0.9, false);
    // Age 0, member 0: best 0.5, threshold 0.45.
    assert_eq!(
        near[..3].iter().map(|r| r[0]).collect::<Vec<_>>(),
        [Some(true), Some(true), Some(false)]
    );
    // Age 0, member 1 delivers nothing anywhere: undefined.
    assert!(near[..3].iter().all(|r| r[1].is_none()));
    // Age 1 is ranked on its own: member 0 best 0.1; member 1 best 0.9, threshold 0.81.
    assert_eq!(near[3][0], Some(true));
    assert_eq!(near[5][0], Some(false));
    assert_eq!(
        near[3..].iter().map(|r| r[1]).collect::<Vec<_>>(),
        [Some(false), Some(true), Some(false)]
    );
}

#[test]
fn near_best_for_a_time_prefers_the_fastest() {
    use sim_core::sweep::near_best;
    // One age of four points, one member: times 100, 110, 120 s, and never.
    let values = vec![
        vec![Some(100.0)],
        vec![Some(110.0)],
        vec![Some(120.0)],
        vec![None],
    ];
    let near = near_best(&values, 4, 1, 0.9, true);
    // Threshold 100 / 0.9 = 111.1 s.
    assert_eq!(
        near.iter().map(|r| r[0]).collect::<Vec<_>>(),
        [Some(true), Some(true), Some(false), Some(false)]
    );
    // Nothing delivered anywhere: undefined.
    assert!(near_best(&[vec![None], vec![None]], 2, 1, 0.9, true)
        .iter()
        .all(|r| r[0].is_none()));
}

#[test]
fn a_map_computed_in_steps_equals_the_whole_sweep() {
    let spec = tiny(V1);
    let whole = spec.run_all().unwrap();
    for step in [1, 4, 100] {
        let mut job = SweepJob::new(spec.clone()).unwrap();
        let mut last = 0.0;
        while !job.advance(step).unwrap() {
            assert!(job.progress() > last && job.progress() < 1.0);
            last = job.progress();
        }
        assert_eq!(job.progress(), 1.0);
        assert_eq!(job.map().unwrap(), &whole, "step {step}");
    }
}

#[test]
fn each_member_runs_in_its_own_wind() {
    let mut spec = tiny(V1);
    let level = |z, u, v| sim_core::config::WindLevel { z, u, v };
    let case = |u: f64, motion| WindCase {
        wind: vec![level(0.0, u, 1.0), level(8000.0, 3.0 * u, -2.0)],
        motion,
    };
    spec.winds = vec![case(2.0, [3.0, 1.0]), case(-4.0, [-5.0, 2.0])];
    // A drone that follows the storm follows each case's storm.
    let [u, v] = spec.base.storm.motion;
    spec.base.source.platform_velocity = [u, v, 0.0];
    for m in 0..2 {
        let c = spec.member_config(m);
        assert_eq!(c.wind, spec.winds[m].wind);
        assert_eq!(c.storm.motion, spec.winds[m].motion);
        let [mu, mv] = spec.winds[m].motion;
        assert_eq!(c.source.platform_velocity, [mu, mv, 0.0]);
        assert_eq!(c.storm.w_max, spec.base.storm.w_max);
    }
    // A stationary drone stays stationary.
    spec.base.source.platform_velocity = [0.0; 3];
    assert_eq!(spec.member_config(1).source.platform_velocity, [0.0; 3]);
    // The map's runs use those winds, and the spec survives a round trip.
    let again = SweepSpec::from_json(&serde_json::to_string(&spec).unwrap()).unwrap();
    assert_eq!(again, spec);
    assert_eq!(spec.run_config(1, 1).wind, spec.winds[1].wind);
    assert!(spec.run_all().unwrap().spread.contains("spec.winds"));
    // A wind that no member would use is an error, not a silent omission.
    spec.members = 1;
    assert!(spec.validate().is_err());
}
