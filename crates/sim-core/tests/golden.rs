//! Golden files: each example run must reproduce its file under `tests/golden/`.
//! The same files are checked from WebAssembly by `scripts/check-wasm-golden.mjs`.
//! Regenerate deliberately with `UPDATE_GOLDEN=1 cargo test -p sim-core --test golden`.

use sim_core::{Config, Sim, Summary};

const CASES: &[(&str, &str, &str)] = &[
    (
        "v0-baseline",
        include_str!("../../../examples/v0-baseline.json"),
        "v0_baseline.json",
    ),
    (
        "v1-wk82",
        include_str!("../../../examples/v1-wk82.json"),
        "v1_wk82.json",
    ),
];

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

fn check(name: &str, got: &Summary, want: &Summary) {
    assert_eq!(got.fidelity, want.fidelity, "{name}: fidelity");
    assert_eq!(got.emitted, want.emitted, "{name}: emitted");
    for (k, (g, w)) in got.mean_position.iter().zip(want.mean_position).enumerate() {
        assert!(close(*g, w), "{name}: mean_position[{k}]");
    }
    assert!(
        close(got.frac_ingested, want.frac_ingested),
        "{name}: frac_ingested"
    );
    assert!(
        close(got.frac_above_cloud_base, want.frac_above_cloud_base),
        "{name}: frac_above_cloud_base"
    );
    assert!(
        close(got.max_height_m, want.max_height_m),
        "{name}: max_height_m"
    );
    assert!(
        close(got.cloud_base_m, want.cloud_base_m),
        "{name}: cloud_base_m"
    );
    assert!(
        close(got.fate.in_updraft, want.fate.in_updraft),
        "{name}: fate"
    );
    assert!(
        close(got.fate.missed_aloft, want.fate.missed_aloft),
        "{name}: fate"
    );
    assert_eq!(got.v1.is_some(), want.v1.is_some(), "{name}: v1 presence");
    if let (Some(g), Some(w)) = (&got.v1, &want.v1) {
        assert!(close(g.lcl_m, w.lcl_m), "{name}: lcl_m");
        assert!(
            close(g.frac_reached_window, w.frac_reached_window),
            "{name}: reached"
        );
        let (gt, wt) = (g.time_to_window_s.unwrap(), w.time_to_window_s.unwrap());
        assert!(close(gt.p50, wt.p50), "{name}: time_to_window p50");
        let (ga, wa) = (g.agi.as_ref().unwrap(), w.agi.as_ref().unwrap());
        assert!(
            close(ga.activated_total.o24, wa.activated_total.o24),
            "{name}: o24"
        );
        assert!(
            close(ga.activated_total.m25, wa.activated_total.m25),
            "{name}: m25"
        );
    }
}

#[test]
fn examples_match_golden_files() {
    for (name, config, file) in CASES {
        let path = format!("{}/tests/golden/{file}", env!("CARGO_MANIFEST_DIR"));
        let mut sim = Sim::new(Config::from_json(config).unwrap()).unwrap();
        sim.run();
        if std::env::var_os("UPDATE_GOLDEN").is_some() {
            std::fs::write(&path, sim.summary_json() + "\n").unwrap();
            continue;
        }
        let want: Summary = serde_json::from_str(&std::fs::read_to_string(&path).unwrap())
            .unwrap_or_else(|e| panic!("{name}: golden file {path}: {e}"));
        check(name, &sim.summary(), &want);
    }
}
