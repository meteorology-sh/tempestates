//! The operator's answer (docs/EPIC-SIMPLIFY.md): a case gives the same recommendation
//! however it is computed; the aim is the point with the highest expected share; the
//! margins and offsets agree with the share field; and the drone envelope, the cell's
//! stage, the severe limits, and the Go threshold set the decision.

use sim_core::recommend::{
    leading_edge_release, Case, Decision, Job, LatLon, Search, Stage, MARGIN_FRACTION, M_PER_FT,
};
use sim_core::sweep::{metrics_of, METRICS};
use sim_core::{Recommendation, Sim};

fn case_from(path: &str) -> Case {
    let text =
        std::fs::read_to_string(format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    Case::from_json(&text).unwrap()
}

/// The Midland case on a small, fast search.
fn small() -> Case {
    let mut c = case_from("examples/cases/maf-20250804.case.json");
    c.search = Search {
        ahead_m: 3000.0,
        behind_m: 3000.0,
        side_m: 3000.0,
        spacing_m: 1500.0,
        levels: 2,
        members: 3,
        particles: 60,
        check_particles: 120,
        ..Search::default()
    };
    c
}

fn run(c: &Case) -> Recommendation {
    Job::new(c.clone()).unwrap().run().unwrap()
}

#[test]
fn example_cases_parse() {
    for name in ["maf-20250804", "maf-20250804-hrrr", "wk82"] {
        let c = case_from(&format!("examples/cases/{name}.case.json"));
        assert!(!c.levels().is_empty(), "{name}");
        assert!(c.lattice().unwrap().n_points() > 0, "{name}");
    }
}

#[test]
fn same_answer_for_any_step_size() {
    let c = small();
    let whole = run(&c);
    let mut job = Job::new(c).unwrap();
    while !job.advance(7).unwrap() {}
    assert_eq!(job.recommendation().unwrap(), &whole);
    let json = serde_json::to_string(&whole).unwrap();
    let back: Recommendation = serde_json::from_str(&json).unwrap();
    assert_eq!(back, whole);
}

/// The grid runs along the cell motion: "ahead" points the way the cell moves, "left" is
/// 90° counterclockwise from it, and the two frames convert back and forth.
#[test]
fn grid_is_aligned_with_the_cell_motion() {
    let c = small();
    let lat = c.lattice().unwrap();
    let [u, v] = c.cell.motion_m_s;
    let s = u.hypot(v);
    let en = lat.east_north(1000.0, 0.0);
    assert!((en[0] - 1000.0 * u / s).abs() < 1e-9 && (en[1] - 1000.0 * v / s).abs() < 1e-9);
    let left = lat.east_north(0.0, 1000.0);
    assert!((left[0] + 1000.0 * v / s).abs() < 1e-9 && (left[1] - 1000.0 * u / s).abs() < 1e-9);
    let back = lat.along_across(lat.east_north(1234.0, -567.0));
    assert!((back[0] - 1234.0).abs() < 1e-9 && (back[1] + 567.0).abs() < 1e-9);
}

/// The share field is the mean of the search runs, and with no position error the aim is
/// the reachable point with the highest share.
#[test]
fn aim_is_the_best_point_of_the_share_field() {
    let mut c = small();
    c.cell.position_error_m = 0.0;
    let rec = run(&c);
    let job = Job::new(c.clone()).unwrap();
    let nm = c.search.members;
    let col = METRICS
        .iter()
        .position(|&m| m == "frac_reached_window")
        .unwrap();
    let share: Vec<f64> = (0..job.lattice().n_points())
        .map(|i| {
            (0..nm)
                .map(|m| {
                    let mut sim = Sim::new(job.search_config(i * nm + m)).unwrap();
                    sim.run();
                    metrics_of(&sim.summary())[col].unwrap_or(0.0)
                })
                .sum::<f64>()
                / nm as f64
        })
        .collect();
    for (i, v) in share.iter().enumerate() {
        assert!((rec.grid.share[i] - v).abs() < 1e-4, "point {i}");
        assert_eq!(rec.grid.expected[i], rec.grid.share[i], "point {i}");
    }
    let best = (0..share.len())
        .filter(|&i| rec.grid.reachable[i])
        .max_by(|&a, &b| share[a].total_cmp(&share[b]).then(b.cmp(&a)))
        .unwrap();
    let r = rec.release.as_ref().expect("the Midland case delivers");
    assert_eq!([r.east_m, r.north_m, r.agl_m], job.lattice().point(best));
    assert_eq!(rec.choices[0].position, Some(job.lattice().point(best)));
    assert_eq!(rec.decision, Decision::Go);
}

/// With a position error the expected share is an average over the disc: never above the
/// best share on the level, and the aim's is the one the answer reports.
#[test]
fn expected_share_averages_over_the_position_error() {
    let c = small();
    let rec = run(&c);
    let g = &rec.grid;
    let per_level = g.along.len() * g.across.len();
    for k in 0..g.z.len() {
        let lvl = k * per_level..(k + 1) * per_level;
        let top = g.share[lvl.clone()].iter().copied().fold(0.0, f64::max);
        for i in lvl {
            assert!(g.expected[i] <= top + 1e-4, "point {i}");
        }
    }
    let r = rec.release.as_ref().unwrap();
    let i = (0..g.share.len())
        .find(|&i| {
            let a = g.along[i % g.along.len()];
            let cc = g.across[(i / g.along.len()) % g.across.len()];
            a == r.ahead_m && cc == r.left_m && g.z[i / per_level] == r.agl_m
        })
        .unwrap();
    assert_eq!(rec.expected.unwrap().mean, g.expected[i]);
}

/// Every offset closer than a direction's margin keeps at least the margin fraction of the
/// aim's share.
#[test]
fn offsets_agree_with_the_margins() {
    let rec = run(&small());
    let g = &rec.grid;
    let r = rec.release.as_ref().unwrap();
    let per_level = g.along.len() * g.across.len();
    let ia = g.along.iter().position(|&a| a == r.ahead_m).unwrap();
    let ic = g.across.iter().position(|&c| c == r.left_m).unwrap();
    let aim_share = g.share[ia + g.along.len() * ic + g.level * per_level];
    for m in &rec.margins {
        let limit = m.distance_m.unwrap_or(f64::INFINITY);
        for o in rec.offsets.iter().filter(|o| o.direction == m.direction) {
            if let Some(s) = o.share {
                if o.distance_m < limit - 50.0 {
                    assert!(
                        s >= MARGIN_FRACTION * aim_share - 1e-4,
                        "{} {} m: {s} vs {aim_share}",
                        o.direction,
                        o.distance_m
                    );
                }
            }
        }
    }
    assert!(rec.text.margin.contains("ahead") && rec.text.margin.contains("lower"));
}

#[test]
fn ceiling_caps_the_release_height() {
    let mut c = small();
    let ceiling_agl = 1500.0;
    c.drone.ceiling_ft_msl = (ceiling_agl + c.ground_elevation_m) / M_PER_FT;
    assert!(c.cloud_base_m() > ceiling_agl);
    let levels = c.levels();
    assert_eq!(levels.last().copied(), Some(1500.0));
    let rec = run(&c);
    if let Some(r) = &rec.release {
        assert!(r.agl_m <= ceiling_agl + 1e-6);
    }
    assert_eq!(rec.choices[2].id, "under");
    assert_eq!(rec.choices[2].position, Some([0.0, 0.0, 1500.0]));
    // A ceiling below the lowest ignition height is not a case.
    c.drone.ceiling_ft_msl = (50.0 + c.ground_elevation_m) / M_PER_FT;
    assert!(c.validate().is_err());
}

#[test]
fn stage_limits_range_and_threshold_set_the_decision() {
    let mut c = small();
    c.cell.stage = Stage::Decaying;
    let rec = run(&c);
    assert_eq!(rec.decision, Decision::Hold);
    assert!(rec.release.is_some());

    let mut c = small();
    c.severe_limits = Some(serde_json::from_str(r#"{"max_cape_j_kg": 1000}"#).unwrap());
    let rec = run(&c);
    assert_eq!(rec.decision, Decision::NoGo);
    assert!(rec.text.reason.contains("severe-storm limits"));

    // Launch 30 km west of the cell with a 5 km range: nothing is reachable.
    let mut c = small();
    let cell = c.cell.position.unwrap();
    c.drone.launch = Some(cell.offset([-30_000.0, 0.0]));
    c.drone.range_km = Some(5.0);
    let rec = run(&c);
    assert_eq!(rec.decision, Decision::NoGo);
    assert!(rec.release.is_none());
    assert!(rec.text.reason.contains("range"), "{}", rec.text.reason);

    // A threshold no point meets.
    let mut c = small();
    c.go_min_share = 1.0;
    let rec = run(&c);
    assert_eq!(rec.decision, Decision::NoGo);
    assert!(rec.release.is_none());
    assert!(
        rec.text.reason.contains("Go needs 100 %"),
        "{}",
        rec.text.reason
    );
}

#[test]
fn lat_lon_offsets_round_trip() {
    let a = LatLon {
        lat: 31.9425,
        lon: -102.1891,
    };
    let b = a.offset([1500.0, -2500.0]);
    let d = a.to(&b);
    assert!(
        (d[0] - 1500.0).abs() < 0.5 && (d[1] + 2500.0).abs() < 0.5,
        "{d:?}"
    );
}

#[test]
fn leading_edge_rule_lies_on_the_threshold() {
    let c = case_from("examples/cases/maf-20250804.case.json");
    let mut cfg = c.base.clone();
    cfg.storm.motion = c.cell.motion_m_s;
    let p = leading_edge_release(&cfg).unwrap();
    // Along the motion, at cloud base.
    let [u, v] = cfg.storm.motion;
    let cross = p[0] * v - p[1] * u;
    assert!(cross.abs() < 15.0 * u.hypot(v), "{p:?}");
    assert_eq!(p[2], (c.cloud_base_m() / 10.0).floor() * 10.0);
}

/// The small Midland case reproduces its golden recommendation. The same file is checked
/// from WebAssembly by `scripts/check-wasm-golden.mjs`. Regenerate deliberately with
/// `UPDATE_GOLDEN=1 cargo test -p sim-core --test recommend`.
#[test]
fn small_case_matches_golden_file() {
    let dir = format!("{}/tests/golden", env!("CARGO_MANIFEST_DIR"));
    let case = Case::from_json(
        &std::fs::read_to_string(format!("{dir}/recommend_small.case.json")).unwrap(),
    )
    .unwrap();
    let rec = Job::new(case).unwrap().run().unwrap();
    let path = format!("{dir}/recommend_small.json");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, serde_json::to_string_pretty(&rec).unwrap() + "\n").unwrap();
    }
    let want: Recommendation =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(rec, want);
}

#[test]
fn updraft_from_cape_scales_parcel_theory_across_the_storm_variations() {
    use sim_core::recommend::{UpdraftFromCape, CAPE_UPDRAFT_FACTOR};
    let mut c = small();
    c.updraft_from_cape = Some(UpdraftFromCape {
        factor: CAPE_UPDRAFT_FACTOR,
    });
    let r = run(&c);
    let u = r.setting.updraft.as_ref().expect("updraft from CAPE");
    let cape = r.setting.cape_j_kg.expect("a sounding");
    assert!(
        (u.cape_j_kg - cape).abs() <= 0.5,
        "{} vs {cape}",
        u.cape_j_kg
    );
    assert!((u.parcel_w_m_s - (2.0 * u.cape_j_kg).sqrt()).abs() < 0.5);
    assert_eq!(u.factor, [0.42, 0.89]);
    assert!((u.w_max_m_s[0] - 0.42 * u.parcel_w_m_s).abs() < 1e-9);
    assert!((u.w_max_m_s[1] - 0.89 * u.parcel_w_m_s).abs() < 1e-9);
    // The search ran with that updraft: the base is parcel theory, each member a factor
    // in the range.
    assert!((r.case.base.storm.w_max - u.parcel_w_m_s).abs() < 1e-9);
    assert_eq!(r.case.perturb.w_max, Some(CAPE_UPDRAFT_FACTOR));
    assert!(
        r.text.why.iter().any(|w| w.contains("supercell")),
        "{:?}",
        r.text.why
    );
    // A bad range is refused.
    let mut bad = small();
    bad.updraft_from_cape = Some(UpdraftFromCape { factor: [0.9, 0.4] });
    assert!(Job::new(bad).and_then(|j| j.run()).is_err());
}

#[test]
fn a_sounding_without_cape_is_no_go_when_the_updraft_comes_from_cape() {
    use sim_core::recommend::UpdraftFromCape;
    let mut c = small();
    // A dry column: no parcel from any level reaches saturation with positive buoyancy.
    for l in &mut c.base.thermo.as_mut().unwrap().sounding {
        l.td_c = l.t_c - 40.0;
    }
    c.updraft_from_cape = Some(UpdraftFromCape {
        factor: [0.42, 0.89],
    });
    let r = run(&c);
    assert_eq!(r.decision, Decision::NoGo);
    assert!(
        r.text.reason.contains("0 J/kg of CAPE"),
        "{}",
        r.text.reason
    );
    assert!(r.release.is_none());
}
