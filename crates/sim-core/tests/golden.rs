//! Golden file: the baseline run must reproduce `tests/golden/v0_baseline.json`.
//! The same file is checked from WebAssembly by `scripts/check-wasm-golden.mjs`.
//! Regenerate deliberately with `UPDATE_GOLDEN=1 cargo test -p sim-core --test golden`.

use sim_core::{Config, Sim, Summary};

const BASELINE: &str = include_str!("../../../examples/v0-baseline.json");
const GOLDEN_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/v0_baseline.json");

#[test]
fn baseline_matches_golden() {
    let mut sim = Sim::new(Config::from_json(BASELINE).unwrap()).unwrap();
    sim.run();
    let got = sim.summary();
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(GOLDEN_PATH, sim.summary_json() + "\n").unwrap();
        return;
    }
    let want: Summary =
        serde_json::from_str(&std::fs::read_to_string(GOLDEN_PATH).unwrap()).unwrap();
    assert_eq!(got.fidelity, want.fidelity);
    assert_eq!(got.emitted, want.emitted);
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * b.abs().max(1.0);
    for (k, (g, w)) in got.mean_position.iter().zip(want.mean_position).enumerate() {
        assert!(close(*g, w), "mean_position[{k}]");
    }
    assert!(close(got.frac_ingested, want.frac_ingested));
    assert!(close(got.frac_above_cloud_base, want.frac_above_cloud_base));
    assert!(close(got.max_height_m, want.max_height_m));
}
