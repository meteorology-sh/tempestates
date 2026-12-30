//! Near-source plume spread against the CLOUDLAB clear-sky dispersion experiment
//! (`henneberger2023seeding`, 25 March 2022): the seeding UAV hovered 500 m above the
//! main site while two flares burned one after the other for 6 min each, in a 7 m/s
//! wind. At 350 m downwind (50 s after emission) "the mean horizontal dispersion of the
//! plume was around 50 m ..., though in single transects, the plume widths were smaller
//! (20-30 m)". The paper gives no particle number per gram, so only the spread is
//! compared. The engine's diffusivity rests on plumes in clouds (`in_cloud_spread.rs`) and is
//! not tuned to this.

use sim_core::{Attribute, Config, Sim};

const HOVER: &str = include_str!("../../../examples/v0-cloudlab-hover.json");

/// Crosswind spread of particles 48-52 s old (about 350 m downwind), pooled over
/// snapshots every 100 s during the burn.
fn crosswind_sigma(cfg: Config) -> (f64, usize) {
    let mut sim = Sim::new(cfg).unwrap();
    let (mut pos, mut age, mut ys) = (Vec::new(), Vec::new(), Vec::new());
    for snapshot in [200.0, 300.0, 400.0, 500.0, 600.0, 700.0] {
        while sim.time() < snapshot {
            sim.step();
        }
        sim.storm_relative_positions(&mut pos);
        sim.attribute(Attribute::Age, &mut age);
        ys.extend(
            pos.chunks(3)
                .zip(&age)
                .filter(|(_, &a)| (48.0..=52.0).contains(&a))
                .map(|(p, _)| f64::from(p[1])),
        );
    }
    let n = ys.len() as f64;
    let mean = ys.iter().sum::<f64>() / n;
    let var = ys.iter().map(|y| (y - mean).powi(2)).sum::<f64>() / n;
    (var.sqrt(), ys.len())
}

#[test]
fn hover_release_matches_the_cloudlab_setup() {
    let cfg = Config::from_json(HOVER).unwrap();
    let s = &cfg.source;
    assert_eq!(s.flare.as_deref(), Some("zeus-mk2"));
    // Two 200 g flares in sequence, 6 min each, hovering 500 m above ground.
    assert_eq!(
        (s.mass_g, s.burn_duration, s.position[2]),
        (400.0, 720.0, 500.0)
    );
    assert_eq!(s.platform_velocity, [0.0; 3]);
    assert!(cfg.wind.iter().all(|l| l.u == 7.0 && l.v == 0.0));
    assert_eq!(cfg.storm.w_max, 0.0, "clear sky: no updraft");
}

/// With constant K the crosswind spread is sqrt(2 K t): 70.7 m at 50 s for the default
/// 50 m²/s. That is wider than the measured spread however "dispersion" is read: as a
/// standard deviation (50 m) or as a full width (50 m mean, 20-30 m single transects,
/// i.e. sigma about 9-21 m). docs/research/VALIDATION.md records the gap; it is not tuned away.
#[test]
fn default_diffusivity_spreads_wider_than_measured() {
    let cfg = Config::from_json(HOVER).unwrap();
    let k = cfg.diffusion.k_h;
    let (sigma, n) = crosswind_sigma(cfg);
    eprintln!("crosswind sigma at 50 s: {sigma:.1} m from {n} particles");
    assert!(n > 1000, "{n} particles in the age window");
    let analytic = (2.0 * k * 50.0f64).sqrt();
    assert!(
        (sigma / analytic - 1.0).abs() < 0.06,
        "{sigma} vs {analytic}"
    );
    assert!(
        sigma > 50.0,
        "the documented disagreement holds: sigma {sigma} m"
    );
    // Full width at half maximum of the Gaussian profile.
    assert!(2.3548 * sigma > 3.0 * 50.0);
}

/// The diffusivities each reading of the measurement would imply at 50 s, K = sigma²/2t.
/// Reported, not used: a constant K cannot represent the short-time regime, where the
/// spread grows linearly with time (Taylor), so no single K fits near and far field.
#[test]
fn implied_diffusivities_are_documented() {
    let k = |sigma: f64| sigma * sigma / (2.0 * 50.0);
    assert!((k(50.0) - 25.0).abs() < 1e-12);
    let fwhm = |w: f64| w / 2.3548;
    assert!((k(fwhm(50.0)) - 4.51).abs() < 0.01);
    assert!((k(fwhm(20.0)) - 0.72).abs() < 0.01);
    assert!((k(fwhm(30.0)) - 1.62).abs() < 0.01);
}
