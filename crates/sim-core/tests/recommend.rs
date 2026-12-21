//! The operator's answer (docs/EPIC-SIMPLIFY.md, S1): a case gives the same recommendation
//! however it is computed, the release point is the search's fastest point, and the
//! drone envelope, the cell's stage, and the severe limits set the decision.

use sim_core::recommend::{
    leading_edge_release, Case, Decision, Job, LatLon, Search, Stage, M_PER_FT,
};
use sim_core::sweep::{near_best, NEAR_BEST};
use sim_core::Recommendation;

fn case_from(path: &str) -> Case {
    let text =
        std::fs::read_to_string(format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    Case::from_json(&text).unwrap()
}

/// The Midland case on a small, fast search.
fn small() -> Case {
    let mut c = case_from("examples/cases/maf-20250804.case.json");
    c.search = Search {
        half_width_m: 3000.0,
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
        c.search_spec().unwrap();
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

#[test]
fn release_is_the_searchs_fastest_point() {
    let c = small();
    let rec = run(&c);
    let spec = c.search_spec().unwrap();
    let map = spec.run_all().unwrap();
    let times = &map.member_values["time_to_half_in_window_s"];
    let nm = spec.members;
    // Median over the variations, a variation that does not deliver counting as slowest.
    let median = |i: usize| {
        let mut v: Vec<f64> = times[i]
            .iter()
            .map(|t| t.map_or(f64::INFINITY, f64::from))
            .collect();
        v.sort_by(f64::total_cmp);
        if nm % 2 == 1 {
            v[nm / 2]
        } else {
            0.5 * (v[nm / 2 - 1] + v[nm / 2])
        }
    };
    let best = (0..spec.n_points())
        .filter(|&i| median(i).is_finite())
        .min_by(|&a, &b| median(a).total_cmp(&median(b)).then(a.cmp(&b)))
        .expect("the Midland case delivers");
    let r = rec.release.as_ref().expect("a release point");
    assert_eq!([r.east_m, r.north_m, r.agl_m], spec.point(best));
    assert_eq!(rec.guidance[0].position, Some(spec.point(best)));
    // The zone holds the release point, and each zone point is near the best in at least
    // half of the variations.
    let near = near_best(times, spec.n_points(), nm, NEAR_BEST, true);
    assert!(rec.zone.contains(&[r.east_m, r.north_m]));
    for z in &rec.zone {
        let i = (0..spec.n_points())
            .find(|&i| {
                let p = spec.point(i);
                p[0] == z[0] && p[1] == z[1] && p[2] == r.agl_m
            })
            .unwrap();
        let n = near[i].iter().filter(|b| **b == Some(true)).count();
        assert!(2 * n >= nm, "zone point {z:?} near the best in {n} of {nm}");
    }
    assert_eq!(rec.decision, Decision::Go);
    assert!(rec.text.altitude.contains("ft above ground"));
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
    // A ceiling below the lowest ignition height is not a case.
    c.drone.ceiling_ft_msl = (50.0 + c.ground_elevation_m) / M_PER_FT;
    assert!(c.validate().is_err());
}

#[test]
fn stage_severe_limits_and_range_set_the_decision() {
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
    assert!(rec.text.reason.contains("range"));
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
