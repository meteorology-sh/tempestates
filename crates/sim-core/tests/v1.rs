//! Layer V1: sounding thermodynamics, seeding-window timing, and AgI activation.

use sim_core::{Agent, Config, Sim, Thermo};

const V0: &str = include_str!("../../../examples/v0-baseline.json");
const V1: &str = include_str!("../../../examples/v1-wk82.json");

fn v1() -> Config {
    Config::from_json(V1).expect("v1 example parses")
}

fn run(cfg: Config) -> sim_core::Summary {
    let mut sim = Sim::new(cfg).unwrap();
    sim.run();
    sim.summary()
}

#[test]
fn fidelity_label_follows_the_thermo_block() {
    let v0 = Config::from_json(V0).unwrap();
    assert_eq!(v0.fidelity(), "V0");
    let mut small = v0.clone();
    small.particles = 100;
    let s = run(small);
    assert_eq!(s.fidelity, "V0");
    assert!(s.v1.is_none());
    let mut cfg = v1();
    cfg.particles = 100;
    let s = run(cfg);
    assert_eq!(s.fidelity, "V1");
    assert!(s.v1.is_some());
}

#[test]
fn cloud_base_has_exactly_one_source() {
    let mut both = v1();
    both.storm.cloud_base = Some(1500.0);
    assert!(both.validate().is_err());
    let mut neither = Config::from_json(V0).unwrap();
    neither.storm.cloud_base = None;
    assert!(neither.validate().is_err());
    // The sounding must cover the updraft column.
    let mut short = v1();
    short.storm.top = 20_000.0;
    assert!(short.validate().is_err());
}

#[test]
fn cloud_base_is_the_lcl() {
    let mut cfg = v1();
    cfg.particles = 100;
    let sim = Sim::new(cfg).unwrap();
    let th = sim.thermo().unwrap();
    assert_eq!(sim.cloud_base(), th.lcl_m());
    // WK82 surface parcel: 26.85 °C over a 19.04 °C dew point, so the LCL is near 1 km.
    assert!(
        (800.0..1200.0).contains(&sim.cloud_base()),
        "{}",
        sim.cloud_base()
    );
}

#[test]
fn particle_temperature_is_parcel_on_axis_and_environment_outside() {
    let cfg = v1();
    let sim = Sim::new(cfg).unwrap();
    let th = sim.thermo().unwrap();
    for z in [500.0, 3000.0, 6000.0, 9000.0] {
        assert_eq!(th.particle_t_c(z, 1.0, true), th.parcel_t_c(z));
        assert_eq!(th.particle_t_c(z, 0.0, true), th.env_t_c(z));
        assert_eq!(th.particle_t_c(z, 1.0, false), th.env_t_c(z));
    }
    // A buoyant parcel is warmer than the environment above cloud base.
    assert!(th.parcel_t_c(6000.0) > th.env_t_c(6000.0) + 1.0);
}

#[test]
fn release_on_axis_inside_the_window_is_in_it_at_once() {
    let mut cfg = v1();
    let probe = Sim::new(cfg.clone()).unwrap();
    let th = probe.thermo().unwrap().clone();
    let w = th.window_core();
    let z = 0.5 * (w.warm_edge_m.unwrap() + w.cold_edge_m.unwrap());
    cfg.particles = 500;
    cfg.source.position = [0.0, 0.0, z];
    cfg.source.burn_duration = 0.0;
    cfg.source.flare = None; // an instantaneous release is no catalogue flare
    cfg.diffusion.k_h = 0.0;
    cfg.diffusion.k_v = 0.0;
    cfg.duration = 60.0;
    let s = run(cfg);
    let v = s.v1.unwrap();
    assert_eq!(v.frac_reached_window, 1.0);
    assert_eq!(v.time_to_window_s.unwrap().p50, 2.0); // the first step
}

#[test]
fn no_updraft_means_no_cloud_and_no_activation() {
    let mut cfg = v1();
    cfg.particles = 1000;
    cfg.storm.w_max = 0.0;
    cfg.duration = 600.0;
    let s = run(cfg);
    let v = s.v1.unwrap();
    assert_eq!(v.frac_reached_window, 0.0);
    assert!(v.time_to_window_s.is_none() && v.time_in_window_s.is_none());
    let a = v.agi.unwrap();
    assert_eq!(a.activated_total.o24, 0.0);
    assert_eq!(a.activated_total.m25, 0.0);
}

#[test]
fn hygroscopic_release_has_window_timing_but_no_agi_activation() {
    let mut cfg = v1();
    cfg.particles = 1000;
    cfg.source.agent = Agent::Hygroscopic;
    cfg.source.flare = None;
    let v = run(cfg).v1.unwrap();
    assert!(v.agi.is_none());
    assert!(v.frac_reached_window > 0.0);
}

#[test]
fn activation_is_bounded_and_the_schemes_disagree() {
    let mut cfg = v1();
    cfg.particles = 4000;
    let s = run(cfg);
    let v = s.v1.unwrap();
    let a = v.agi.unwrap();
    // In-window activation cannot exceed the reached fraction times the scheme maximum.
    assert!(a.activated_in_window.o24 <= 0.97 * v.frac_reached_window + 1e-12);
    assert!(a.activated_in_window.o24 <= a.activated_total.o24 + 1e-12);
    assert!(a.activated_in_window.m25 <= a.activated_total.m25 + 1e-12);
    // The laboratory curve sits far above the field fit: this is a reported gap, not a bug.
    assert!(a.activated_total.o24 > 5.0 * a.activated_total.m25);
    // A deep updraft carries nearly all agent colder than the measured range.
    assert!(a.frac_total_extrapolated > 0.5);
}

#[test]
fn core_window_sits_above_the_environment_window() {
    let mut cfg = v1();
    cfg.particles = 100;
    let v = run(cfg).v1.unwrap();
    let (env, core) = (v.window_env_m, v.window_core_m);
    assert!(core[0].unwrap() > env[0].unwrap());
    assert!(core[1].unwrap() > env[1].unwrap());
}

/// Weisman and Klemp (1982), p. 506 (`weisman1982` in Oracle, checked against the scanned article):
/// with their sounding the surface parcel has 0.5 to 3 °C negative buoyancy at cloud base
/// and 4 to 10 °C of buoyancy at 500 mb, depending on q_v0 (11 to 16 g/kg), and the
/// positive area ranges from about 1000 to 3500 m²/s². The example uses q_v0 = 14 g/kg.
#[test]
fn wk82_sounding_matches_the_papers_stated_buoyancy() {
    let cfg = Config::from_json(include_str!("../../../examples/v1-wk82.json")).unwrap();
    let th = Thermo::new(cfg.thermo.as_ref().unwrap());
    let lcl = th.lcl_m();
    let at_base = th.parcel_t_c(lcl + 1.0) - th.env_t_c(lcl + 1.0);
    let z500 = (0..15_000)
        .map(|z| z as f64)
        .find(|&z| th.pressure_hpa(z) <= 500.0)
        .unwrap();
    let at_500 = th.parcel_t_c(z500) - th.env_t_c(z500);
    let cape = th.cape_j_kg();
    eprintln!("cloud base {lcl:.0} m: parcel - env {at_base:.2} K; 500 hPa at {z500:.0} m: {at_500:.2} K; CAPE {cape:.0} J/kg");
    assert!((-3.0..=-0.5).contains(&at_base), "{at_base}");
    assert!((4.0..=10.0).contains(&at_500), "{at_500}");
    assert!((1000.0..=3500.0).contains(&cape), "{cape}");
}

/// Every particle released at one point on the updraft axis with no turbulence sits in
/// one place after one step, so the nuclei count is mass × yield at its temperature and
/// they all fall in one cell.
#[test]
fn ice_nuclei_from_a_point_release_match_the_yield_by_hand() {
    use sim_core::thermo::agi;
    let mut cfg = v1();
    let th = Sim::new(cfg.clone()).unwrap().thermo().unwrap().clone();
    let z = (5000..8000)
        .map(|z| z as f64)
        .find(|&z| th.parcel_t_c(z) <= -7.0)
        .unwrap();
    cfg.particles = 400;
    cfg.source.position = [0.0, 0.0, z];
    cfg.source.burn_duration = 0.0;
    cfg.source.flare = None; // an instantaneous release is no catalogue flare
    cfg.diffusion.k_h = 0.0;
    cfg.diffusion.k_v = 0.0;
    cfg.duration = cfg.dt; // one step
    let mut sim = Sim::new(cfg.clone()).unwrap();
    sim.run();
    let mut temps = Vec::new();
    sim.attribute(sim_core::Attribute::Temperature, &mut temps);
    let t = f64::from(temps[0]);
    assert!(temps.iter().all(|&x| x == temps[0]));
    assert!((-10.5..-4.0).contains(&t), "{t}");
    let n = sim.summary().v1.unwrap().agi.unwrap().ice_nuclei.unwrap();
    let expected = cfg.source.mass_g * agi::ice_yield_per_g(t);
    assert!(
        (n.total / expected - 1.0).abs() < 1e-4,
        "{} vs {expected}",
        n.total
    );
    assert_eq!(n.particles_in_peak_cell, 400);
    let litres = 500.0f64.powi(3) * 1000.0;
    assert!((n.peak_per_litre - n.total / litres).abs() <= 1e-9 * n.peak_per_litre);
    assert!((n.mean_per_litre - n.peak_per_litre).abs() <= 1e-9 * n.peak_per_litre);
    assert_eq!(n.frac_held_at_cold_limit, 0.0);
    // A cell half the size holds the same nuclei in an eighth of the volume.
    cfg.concentration_cell_m = Some(250.0);
    let mut sim = Sim::new(cfg).unwrap();
    sim.run();
    let m = sim.summary().v1.unwrap().agi.unwrap().ice_nuclei.unwrap();
    assert_eq!(m.total, n.total);
    assert!((m.peak_per_litre / n.peak_per_litre - 8.0).abs() < 1e-9);
}

#[test]
fn ice_nuclei_need_cloud_colder_than_minus_four() {
    let mut cfg = v1();
    cfg.particles = 500;
    cfg.storm.w_max = 0.0;
    cfg.duration = 600.0;
    let n = run(cfg).v1.unwrap().agi.unwrap().ice_nuclei.unwrap();
    assert_eq!(
        (n.total, n.peak_per_litre, n.particles_in_peak_cell),
        (0.0, 0.0, 0)
    );
    assert!(n.peak_cell_center_m.is_none());
}

#[test]
fn ice_nuclei_in_the_example_are_bounded() {
    let mut cfg = v1();
    cfg.particles = 2000;
    let n = run(cfg).v1.unwrap().agi.unwrap().ice_nuclei.unwrap();
    eprintln!(
        "per gram {:.3e}, peak {:.0}/L ({} particles), mean {:.0}/L, held {:.3}",
        n.per_gram_emitted,
        n.peak_per_litre,
        n.particles_in_peak_cell,
        n.mean_per_litre,
        n.frac_held_at_cold_limit
    );
    assert!(n.per_gram_emitted > 0.0 && n.per_gram_emitted <= 3.07e13);
    assert!(n.peak_per_litre >= n.mean_per_litre && n.mean_per_litre > 0.0);
    for f in [n.frac_held_at_cold_limit, n.frac_mass_warmer_than_measured] {
        assert!((0.0..=1.0).contains(&f));
    }
    assert!(Config {
        concentration_cell_m: Some(0.0),
        ..v1()
    }
    .validate()
    .is_err());
}

#[test]
fn half_delivery_time_is_the_median_over_all_emitted() {
    // Over all emitted particles, those that never reach the window counting as never: defined
    // only when at least half reach it, and then no earlier than the median over those that do.
    for (path, json) in [
        ("v1-wk82", include_str!("../../../examples/v1-wk82.json")),
        (
            "v1-maf-20250804",
            include_str!("../../../examples/v1-maf-20250804.json"),
        ),
    ] {
        let mut cfg = sim_core::Config::from_json(json).unwrap();
        cfg.particles = 2000;
        let mut sim = sim_core::Sim::new(cfg).unwrap();
        sim.run();
        let v1 = sim.summary().v1.unwrap();
        match v1.time_to_half_in_window_s {
            Some(t) => {
                assert!(v1.frac_reached_window >= 0.5, "{path}");
                assert!(t >= v1.time_to_window_s.unwrap().p50, "{path}");
            }
            None => assert!(v1.frac_reached_window < 0.5, "{path}"),
        }
    }
}
