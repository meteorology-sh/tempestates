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
