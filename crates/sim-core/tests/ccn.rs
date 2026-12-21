//! The hygroscopic CCN increment (WP 6): flare particles entering cloud base in the
//! updraft, against a measured Texas background.

use sim_core::{ccn, Config, Flow, Sim, Vec3};

const HYGRO: &str = include_str!("../../../examples/v1-wk82-hygroscopic.json");
const V1: &str = include_str!("../../../examples/v1-wk82.json");

/// id, N4, CCN0.8, CCN0.4, CCN0.04, each as mean and 1 σ.
type Row = (&'static str, [f64; 2], [f64; 2], [f64; 2], [f64; 2]);

/// The background is `roberts2026ccn` Table 3, reordered to increasing supersaturation.
#[test]
fn background_reproduces_roberts2026_table_3() {
    assert_eq!(ccn::SUPERSATURATION_PCT, [0.04, 0.4, 0.8]);
    // Table 3 rows as printed: N4, N70, CCN0.8, CCN0.4, CCN0.04 (mean ± 1σ).
    let rows: [Row; 6] = [
        (
            "gulf-marine",
            [621.0, 16.0],
            [485.0, 16.0],
            [339.0, 26.0],
            [29.9, 4.0],
        ),
        (
            "rural-inland",
            [1466.0, 201.0],
            [580.0, 29.0],
            [389.0, 16.0],
            [32.0, 7.3],
        ),
        (
            "houston-urban-core",
            [4340.0, 1140.0],
            [735.0, 53.0],
            [451.0, 17.0],
            [51.0, 11.0],
        ),
        (
            "wpgs-1.5h",
            [17850.0, 16630.0],
            [7432.0, 7860.0],
            [1462.0, 1550.0],
            [30.2, 3.8],
        ),
        (
            "wpgs-4.5h",
            [12790.0, 4540.0],
            [4145.0, 3270.0],
            [2466.0, 2180.0],
            [60.0, 11.0],
        ),
        (
            "houston-ship-channel",
            [24130.0, 5830.0],
            [1922.0, 562.0],
            [788.0, 246.0],
            [42.3, 8.9],
        ),
    ];
    assert_eq!(ccn::ROBERTS2026.len(), rows.len());
    for (b, (id, n4, c08, c04, c004)) in ccn::ROBERTS2026.iter().zip(rows) {
        assert_eq!(b.id, id);
        assert_eq!(b.n4, n4);
        assert_eq!(b.ccn, [c004[0], c04[0], c08[0]], "{id}");
        assert_eq!(b.ccn_sd, [c004[1], c04[1], c08[1]], "{id}");
    }
}

#[test]
fn background_needs_a_known_region_and_a_numbered_flare() {
    let mut cfg = Config::from_json(HYGRO).unwrap();
    assert_eq!(cfg.background_ccn.as_deref(), Some("rural-inland"));
    cfg.background_ccn = Some("galveston".into());
    assert!(cfg.validate().unwrap_err().0.contains("known: gulf-marine"));
    let mut agi = Config::from_json(V1).unwrap();
    agi.background_ccn = Some("rural-inland".into());
    assert!(agi.validate().is_err(), "zeus-mk2 gives no particle number");
}

/// Still air with a uniform updraft: nothing moves, and every particle enters the cloud
/// on its first step.
struct StillUpdraft;

impl Flow for StillUpdraft {
    fn velocity(&self, _p: Vec3, _t: f64) -> Vec3 {
        [0.0; 3]
    }
    fn updraft(&self, _p: Vec3, _t: f64) -> f64 {
        10.0
    }
}

fn point_release() -> Config {
    let mut cfg = Config::from_json(HYGRO).unwrap();
    cfg.thermo = None;
    cfg.storm.cloud_base = Some(500.0);
    cfg.particles = 600;
    cfg.duration = 400.0;
    cfg.diffusion.k_h = 0.0;
    cfg.diffusion.k_v = 0.0;
    cfg.diffusion.k_v_profile = None;
    cfg.source.position = [0.0, 0.0, 1000.0];
    cfg.source.platform_velocity = [0.0; 3];
    cfg
}

/// Each particle enters on the step after its emission, counting every particle emitted
/// by then at the same point. The last ones see the whole release.
#[test]
fn entry_concentration_from_a_point_release_matches_by_hand() {
    let cfg = point_release();
    let mut sim = Sim::with_flow(cfg.clone(), StillUpdraft).unwrap();
    sim.run();
    let c = sim.summary().ccn_increment.unwrap();
    assert_eq!(c.frac_entered_cloud, 1.0);
    let total = cfg.source.mass_g * 6.4e12;
    let cube_cm3 = 500.0f64.powi(3) * 1e6;
    let whole = total / cube_cm3;
    assert!((c.at_entry_max_per_cm3 / whole - 1.0).abs() < 1e-12);
    assert!((c.one_particle_per_cm3 * cfg.particles as f64 / whole - 1.0).abs() < 1e-12);
    // Emission is uniform over the burn, so the median entrant sees about half the
    // release. A particle first moves in the step that starts after its emission (up to
    // one step later), and the count covers that step's end: up to two steps (4 s of
    // 300 s) emitted after it, plus the quantile index rounding up one particle.
    let q = c.at_entry_per_cm3.unwrap();
    let half = q.p50 / whole;
    assert!(
        (0.5..=0.5 + 4.0 / 300.0 + 1.0 / 600.0).contains(&half),
        "{half}"
    );
    let q1 = c.at_entry_larger_than_1um_per_cm3.unwrap();
    let q2 = c.at_entry_larger_than_2um_per_cm3.unwrap();
    assert!((q1.p50 / q.p50 - 0.005).abs() < 1e-15);
    assert!((q2.p50 / q.p50 - 0.0005).abs() < 1e-15);
    let b = c.background.unwrap();
    assert_eq!(b.ccn_per_cm3, [32.0, 389.0, 580.0]);
    for k in 0..3 {
        assert!((b.upper_bound_ratio_p50[k] * b.ccn_per_cm3[k] / q.p50 - 1.0).abs() < 1e-12);
    }
    // Every particle entered on its first step: within two steps of emission.
    let t = c.time_to_entry_s.unwrap();
    assert!(t.p90 <= 2.0 * cfg.dt && t.p10 > 0.0);
}

#[test]
fn nothing_enters_below_cloud_base() {
    let mut cfg = point_release();
    cfg.source.position[2] = 200.0;
    let mut sim = Sim::with_flow(cfg, StillUpdraft).unwrap();
    sim.run();
    let c = sim.summary().ccn_increment.unwrap();
    assert_eq!(c.frac_entered_cloud, 0.0);
    assert!(c.at_entry_per_cm3.is_none() && c.time_to_entry_s.is_none());
    assert_eq!(c.at_entry_max_per_cm3, 0.0);
}

#[test]
fn only_a_numbered_flare_reports_an_increment() {
    let mut s = Sim::new(Config::from_json(V1).unwrap()).unwrap();
    s.step();
    assert!(s.summary().ccn_increment.is_none());
}

/// The example: the increment is resolved (well above one particle) and converged in
/// particle number to a few per cent (docs/research/VALIDATION.md has the table).
#[test]
fn example_increment_is_resolved() {
    let mut sim = Sim::new(Config::from_json(HYGRO).unwrap()).unwrap();
    sim.run();
    let c = sim.summary().ccn_increment.unwrap();
    let q = c.at_entry_per_cm3.unwrap();
    assert!(q.p10 > 50.0 * c.one_particle_per_cm3);
    assert!(q.p10 <= q.p50 && q.p50 <= q.p90 && q.p90 <= c.at_entry_max_per_cm3);
    assert!(c.frac_entered_cloud > 0.5);
}
