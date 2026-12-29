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
    (
        "v1-wk82-hygroscopic",
        include_str!("../../../examples/v1-wk82-hygroscopic.json"),
        "v1_wk82_hygroscopic.json",
    ),
    (
        "v1-wk82-lifecycle",
        include_str!("../../../examples/v1-wk82-lifecycle.json"),
        "v1_wk82_lifecycle.json",
    ),
    (
        "v1-wk82-downdraft",
        include_str!("../../../examples/v1-wk82-downdraft.json"),
        "v1_wk82_downdraft.json",
    ),
    (
        "v1-texas",
        include_str!("../../../examples/v1-texas.json"),
        "v1_texas.json",
    ),
    (
        "v1-texas-strong",
        include_str!("../../../examples/v1-texas-strong.json"),
        "v1_texas_strong.json",
    ),
    (
        "v1-texas-narrow",
        include_str!("../../../examples/v1-texas-narrow.json"),
        "v1_texas_narrow.json",
    ),
    (
        "v1-texas-downdraft",
        include_str!("../../../examples/v1-texas-downdraft.json"),
        "v1_texas_downdraft.json",
    ),
    (
        "v1-texas-growing",
        include_str!("../../../examples/v1-texas-growing.json"),
        "v1_texas_growing.json",
    ),
    (
        "v1-texas-dying",
        include_str!("../../../examples/v1-texas-dying.json"),
        "v1_texas_dying.json",
    ),
    (
        "v1-texas-elevated",
        include_str!("../../../examples/v1-texas-elevated.json"),
        "v1_texas_elevated.json",
    ),
    (
        "v1-texas-no-updraft",
        include_str!("../../../examples/v1-texas-no-updraft.json"),
        "v1_texas_no_updraft.json",
    ),
    (
        "v1-texas-modest",
        include_str!("../../../examples/v1-texas-modest.json"),
        "v1_texas_modest.json",
    ),
    (
        "v1-texas-new-cell",
        include_str!("../../../examples/v1-texas-new-cell.json"),
        "v1_texas_new_cell.json",
    ),
    (
        "v1-maf-20250804",
        include_str!("../../../examples/v1-maf-20250804.json"),
        "v1_maf_20250804.json",
    ),
    (
        "v1-maf-20250804-hrrr",
        include_str!("../../../examples/v1-maf-20250804-hrrr.json"),
        "v1_maf_20250804_hrrr.json",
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
        // No quantiles when no particle reached the window (v1-maf-20250804).
        match (g.time_to_window_s, w.time_to_window_s) {
            (Some(gt), Some(wt)) => assert!(close(gt.p50, wt.p50), "{name}: time_to_window p50"),
            (gt, wt) => assert_eq!(
                gt.is_some(),
                wt.is_some(),
                "{name}: time_to_window presence"
            ),
        }
        assert_eq!(g.agi.is_some(), w.agi.is_some(), "{name}: agi presence");
        if let (Some(ga), Some(wa)) = (&g.agi, &w.agi) {
            assert!(
                close(ga.activated_total.o24, wa.activated_total.o24),
                "{name}: o24"
            );
            assert!(
                close(ga.activated_total.m25, wa.activated_total.m25),
                "{name}: m25"
            );
            let (gi, wi) = (
                ga.ice_nuclei.as_ref().unwrap(),
                wa.ice_nuclei.as_ref().unwrap(),
            );
            assert!(close(gi.total, wi.total), "{name}: ice nuclei total");
            assert!(
                close(gi.peak_per_litre, wi.peak_per_litre),
                "{name}: ice nuclei peak"
            );
        }
    }
    assert_eq!(
        got.aerosol.is_some(),
        want.aerosol.is_some(),
        "{name}: aerosol presence"
    );
    if let (Some(g), Some(w)) = (&got.aerosol, &want.aerosol) {
        assert!(close(g.total, w.total), "{name}: aerosol total");
        assert!(
            close(g.peak_per_cm3, w.peak_per_cm3),
            "{name}: aerosol peak"
        );
        assert!(
            close(g.mean_per_cm3, w.mean_per_cm3),
            "{name}: aerosol mean"
        );
    }
    let (gs, ws) = (&got.sinks, &want.sinks);
    for (k, g, w) in [
        ("anvil", gs.anvil, ws.anvil),
        ("flank", gs.flank, ws.flank),
        ("in_updraft", gs.in_updraft, ws.in_updraft),
        (
            "not_ingested_below_base",
            gs.not_ingested_below_base,
            ws.not_ingested_below_base,
        ),
    ] {
        assert!(close(g, w), "{name}: sinks.{k}");
    }
    assert_eq!(gs.downdraft.is_some(), ws.downdraft.is_some(), "{name}");
    if let (Some(g), Some(w)) = (gs.ever_in_downdraft, ws.ever_in_downdraft) {
        assert!(close(g, w), "{name}: sinks.ever_in_downdraft");
        assert!(
            close(gs.outflow.unwrap(), ws.outflow.unwrap()),
            "{name}: sinks.outflow"
        );
    }
    assert_eq!(
        got.lifecycle.is_some(),
        want.lifecycle.is_some(),
        "{name}: lifecycle presence"
    );
    if let (Some(g), Some(w)) = (&got.lifecycle, &want.lifecycle) {
        assert!(
            close(
                g.frac_ingested_first_half_life,
                w.frac_ingested_first_half_life
            ),
            "{name}: first half-life"
        );
        assert!(
            close(g.strength_now, w.strength_now),
            "{name}: strength_now"
        );
        let (gq, wq) = (g.age_at_ingestion_s.unwrap(), w.age_at_ingestion_s.unwrap());
        assert!(close(gq.p50, wq.p50), "{name}: age at ingestion p50");
    }
    assert_eq!(
        got.ccn_increment.is_some(),
        want.ccn_increment.is_some(),
        "{name}: ccn presence"
    );
    if let (Some(g), Some(w)) = (&got.ccn_increment, &want.ccn_increment) {
        assert!(
            close(g.frac_entered_cloud, w.frac_entered_cloud),
            "{name}: ccn entered"
        );
        let (gq, wq) = (g.at_entry_per_cm3.unwrap(), w.at_entry_per_cm3.unwrap());
        assert!(close(gq.p50, wq.p50), "{name}: ccn p50");
        assert!(close(gq.p90, wq.p90), "{name}: ccn p90");
        assert!(
            close(g.at_entry_max_per_cm3, w.at_entry_max_per_cm3),
            "{name}: ccn max"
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
