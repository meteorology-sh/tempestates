//! With the `parallel` feature, a run is identical for any number of threads, and equal
//! to the committed golden files (checked by `golden.rs` under the same feature).
#![cfg(feature = "parallel")]

use sim_core::{Config, Sim};

fn run_on(threads: usize, json: &str, particles: usize) -> (String, Vec<f32>) {
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .unwrap();
    pool.install(|| {
        let mut cfg = Config::from_json(json).unwrap();
        cfg.particles = particles;
        cfg.duration = 900.0;
        let mut sim = Sim::new(cfg).unwrap();
        sim.run();
        let mut xyz = Vec::new();
        sim.storm_relative_positions(&mut xyz);
        (sim.summary_json(), xyz)
    })
}

#[test]
fn thread_count_does_not_change_a_run() {
    for json in [
        include_str!("../../../examples/v1-wk82.json"),
        include_str!("../../../examples/v1-wk82-hygroscopic.json"),
        include_str!("../../../examples/v1-wk82-downdraft.json"),
    ] {
        // More particles than one chunk, so several chunks run at once.
        let reference = run_on(1, json, 20_000);
        for threads in [2, 3, 8] {
            let got = run_on(threads, json, 20_000);
            assert_eq!(got.0, reference.0, "{threads} threads: summary");
            assert!(got.1 == reference.1, "{threads} threads: positions");
        }
    }
}
