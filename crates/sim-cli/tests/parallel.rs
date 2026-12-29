//! The parallel sweep gives the same map for any thread count, and the same map as the
//! single-threaded reference in `sim-core`.

use sim_cli::run_sweep;
use sim_core::{
    sweep::{Axis, Perturbations},
    Config, SweepSpec,
};

#[test]
fn thread_count_does_not_change_the_map() {
    let mut base = Config::from_json(include_str!("../../../examples/v1-wk82.json")).unwrap();
    base.particles = 150;
    base.duration = 400.0;
    base.storm.lifecycle = Some(sim_core::Lifecycle {
        lifetime_s: 2562.0,
        age_at_start_s: 0.0,
        growth_end: 0.4,
        decay_start: 0.8,
    });
    let spec = SweepSpec {
        base,
        x: Axis {
            start: -3000.0,
            stop: 3000.0,
            count: 3,
        },
        y: Axis {
            start: -1000.0,
            stop: 1000.0,
            count: 2,
        },
        z: Axis {
            start: 400.0,
            stop: 1200.0,
            count: 2,
        },
        members: 3,
        winds: vec![],
        perturb: Perturbations {
            w_max: Some([0.8, 1.2]),
            ..Perturbations::default()
        },
        severe_screen: None,
        cloud_age_s: Some(vec![0.0, 900.0]),
    };
    let reference = spec.run_all().unwrap();
    for threads in [1, 3, 8] {
        let map = run_sweep(&spec, threads, |_| {}).unwrap();
        assert_eq!(map, reference, "{threads} threads");
    }
}

#[test]
fn thread_count_does_not_change_the_dose_field() {
    use sim_cli::run_dose;
    use sim_core::DoseSpec;
    let mut spec =
        DoseSpec::from_json(include_str!("../../../examples/dose-v1-wk82.json")).unwrap();
    spec.base.particles = 200;
    spec.base.duration = 600.0;
    spec.releases.truncate(2);
    spec.members = 4;
    spec.validate().unwrap();
    let reference = spec.run_all().unwrap();
    for threads in [1, 3, 8] {
        assert_eq!(
            run_dose(&spec, threads, |_| {}).unwrap(),
            reference,
            "{threads} threads"
        );
    }
}

#[test]
fn recommendation_is_identical_for_any_thread_count() {
    use sim_core::recommend::{Case, Job, Search};
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/cases/maf-20250804.case.json"
    ))
    .unwrap();
    let mut case = Case::from_json(&text).unwrap();
    case.search = Search {
        ahead_m: 2000.0,
        behind_m: 2000.0,
        side_m: 2000.0,
        spacing_m: 1000.0,
        levels: 2,
        members: 3,
        particles: 40,
        check_particles: 80,
        ..Search::default()
    };
    let serial = Job::new(case.clone()).unwrap().run().unwrap();
    for threads in [1, 3] {
        let par = sim_cli::run_recommendation(case.clone(), threads, |_| {}).unwrap();
        assert_eq!(par, serial, "{threads} threads");
    }
}

/// The committed example answers (read by the operator page's browser check) are what the
/// engine computes for the example cases. Regenerate deliberately with
/// `UPDATE_ANSWERS=1 cargo test --release -p sim-cli --test parallel`.
#[test]
fn committed_example_answers_are_current() {
    use sim_core::recommend::Case;
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/cases");
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    for name in ["maf-20250804", "wk82"] {
        let case =
            Case::from_json(&std::fs::read_to_string(format!("{dir}/{name}.case.json")).unwrap())
                .unwrap();
        let rec = sim_cli::run_recommendation(case, threads, |_| {}).unwrap();
        let path = format!("{dir}/answers/{name}.answer.json");
        if std::env::var_os("UPDATE_ANSWERS").is_some() {
            std::fs::write(&path, serde_json::to_string(&rec).unwrap() + "\n").unwrap();
        }
        let want: sim_core::Recommendation =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(rec, want, "{name}: regenerate with UPDATE_ANSWERS=1");
    }
}
