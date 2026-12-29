//! Analytic, conservation, well-mixed, and convergence checks for the transport
//! (docs/research/VALIDATION.md, layer V0).

use sim_core::{Config, Flow, KinematicStorm, Sim, UpdraftProfile, Vec3, VerticalDiffusivity};

const BASELINE: &str = include_str!("../../../examples/v0-baseline.json");

fn baseline() -> Config {
    Config::from_json(BASELINE).expect("baseline parses")
}

/// Moments of the emitted particle cloud: mean and variance per axis.
fn moments<F: Flow>(sim: &Sim<F>) -> (Vec3, Vec3) {
    let mut pos = Vec::new();
    sim.storm_relative_positions(&mut pos);
    let n = (pos.len() / 3) as f64;
    let mut mean = [0.0; 3];
    for p in pos.chunks(3) {
        for k in 0..3 {
            mean[k] += f64::from(p[k]) / n;
        }
    }
    let mut var = [0.0; 3];
    for p in pos.chunks(3) {
        for k in 0..3 {
            var[k] += (f64::from(p[k]) - mean[k]).powi(2) / n;
        }
    }
    (mean, var)
}

/// A point release with given diffusivities, for the analytic flows.
fn point_release(pos: Vec3, k_h: f64, k_v: f64, duration: f64) -> Config {
    let mut cfg = baseline();
    cfg.particles = 20_000;
    cfg.source.position = pos;
    cfg.source.burn_duration = 0.0;
    cfg.diffusion.k_h = k_h;
    cfg.diffusion.k_v = k_v;
    cfg.duration = duration;
    cfg.dt = 2.0;
    cfg
}

/// Linear shear `u = alpha z`.
struct Shear {
    alpha: f64,
}

impl Flow for Shear {
    fn velocity(&self, p: Vec3, _t: f64) -> Vec3 {
        [self.alpha * p[2], 0.0, 0.0]
    }
    fn updraft(&self, _p: Vec3, _t: f64) -> f64 {
        0.0
    }
}

/// Solid-body rotation about the origin.
struct Rotation {
    omega: f64,
}

impl Flow for Rotation {
    fn velocity(&self, p: Vec3, _t: f64) -> Vec3 {
        [-self.omega * p[1], self.omega * p[0], 0.0]
    }
    fn updraft(&self, _p: Vec3, _t: f64) -> f64 {
        0.0
    }
}

#[test]
fn uniform_wind_advects_exactly() {
    let mut cfg = baseline();
    cfg.storm.w_max = 0.0;
    cfg.diffusion.k_h = 0.0;
    cfg.diffusion.k_v = 0.0;
    cfg.wind = vec![sim_core::WindLevel {
        z: 0.0,
        u: 5.0,
        v: -2.0,
    }];
    cfg.source.burn_duration = 0.0;
    cfg.duration = 600.0;
    cfg.dt = 3.0;
    let start = cfg.source.position;
    let mut sim = Sim::new(cfg).unwrap();
    sim.run();
    let s = sim.summary();
    // Storm-relative start is `position`; the storm moves, the air moves with the wind.
    let expect = [start[0] + 5.0 * 600.0, start[1] - 2.0 * 600.0, start[2]];
    for (k, (got, want)) in s.mean_position.iter().zip(expect).enumerate() {
        assert!((got - want).abs() < 1e-6, "axis {k}: {got} vs {want}");
    }
    assert_eq!(s.emitted, s.particles);
}

#[test]
fn shear_flow_moments_match_the_analytic_solution() {
    // x(t) = x0 + alpha z0 t; var x = 2 K_h t + (2/3) alpha² K_v t³; var y = var z = 2 K t.
    let (alpha, k, t, z0) = (0.005, 10.0, 600.0, 5000.0);
    let mut sim = Sim::with_flow(point_release([0.0, 0.0, z0], k, k, t), Shear { alpha }).unwrap();
    sim.run();
    let (mean, var) = moments(&sim);
    assert!(
        (mean[0] - alpha * z0 * t).abs() < 10.0,
        "mean x {}",
        mean[0]
    );
    assert!(mean[1].abs() < 10.0 && (mean[2] - z0).abs() < 10.0);
    let var_x = 2.0 * k * t + 2.0 / 3.0 * alpha * alpha * k * t.powi(3);
    let rel = |got: f64, want: f64| (got / want - 1.0).abs();
    eprintln!(
        "shear: mean x {:.1} (want {:.1}); var x/y/z ratio to analytic {:.4} {:.4} {:.4}",
        mean[0],
        alpha * z0 * t,
        var[0] / var_x,
        var[1] / (2.0 * k * t),
        var[2] / (2.0 * k * t)
    );
    assert!(rel(var[0], var_x) < 0.04, "var x {} vs {var_x}", var[0]);
    assert!(rel(var[1], 2.0 * k * t) < 0.04, "var y {}", var[1]);
    assert!(rel(var[2], 2.0 * k * t) < 0.04, "var z {}", var[2]);
}

#[test]
fn solid_body_rotation_returns_the_blob_after_one_period() {
    let period = 1200.0;
    let omega = core::f64::consts::TAU / period;
    let start = [3000.0, 0.0, 5000.0];
    // Without diffusion every particle comes back to the start (Heun phase error ~0.3 m).
    let mut sim =
        Sim::with_flow(point_release(start, 0.0, 0.0, period), Rotation { omega }).unwrap();
    sim.run();
    let (mean, _) = moments(&sim);
    eprintln!(
        "rotation, no diffusion: return error ({:.3}, {:.3}) m",
        mean[0] - start[0],
        mean[1]
    );
    assert!(
        (mean[0] - start[0]).abs() < 1.0 && mean[1].abs() < 1.0,
        "{mean:?}"
    );
    // With diffusion the blob stays centred and spreads isotropically: var = 2 K t per axis.
    let k = 10.0;
    let mut sim = Sim::with_flow(point_release(start, k, k, period), Rotation { omega }).unwrap();
    sim.run();
    let (mean, var) = moments(&sim);
    eprintln!(
        "rotation with K: centre offset ({:.2}, {:.2}) m; var/2Kt {:.4} {:.4}",
        mean[0] - start[0],
        mean[1],
        var[0] / (2.0 * k * period),
        var[1] / (2.0 * k * period)
    );
    assert!(
        (mean[0] - start[0]).abs() < 5.0 && mean[1].abs() < 5.0,
        "{mean:?}"
    );
    for (axis, v) in var.iter().enumerate() {
        assert!(
            (v / (2.0 * k * period) - 1.0).abs() < 0.04,
            "var[{axis}] {v}"
        );
    }
}

/// Run uniformly spread particles in a reflecting slab [0, h] and return the chi-square
/// of their final histogram against uniform (10 bins, 9 degrees of freedom).
fn slab_chi_square(kv: &VerticalDiffusivity, h: f64, with_drift: bool) -> f64 {
    let (n, dt, steps, bins) = (20_000usize, 1.0, 3000, 10usize);
    let mut rng = sim_core::rng::Rng::new(99);
    let mut z: Vec<f64> = (0..n).map(|i| (i as f64 + 0.5) / n as f64 * h).collect();
    for _ in 0..steps {
        for zi in z.iter_mut() {
            let nz = rng.normal();
            let dz = if with_drift {
                kv.displacement(*zi, dt, nz)
            } else {
                let (k, _) = kv.k_and_gradient(*zi);
                (2.0 * k * dt).sqrt() * nz
            };
            let mut znew = *zi + dz;
            if znew < 0.0 {
                znew = -znew;
            }
            if znew > h {
                znew = 2.0 * h - znew;
            }
            *zi = znew;
        }
    }
    let mut counts = vec![0usize; bins];
    for zi in &z {
        counts[((zi / h * bins as f64) as usize).min(bins - 1)] += 1;
    }
    let expect = n as f64 / bins as f64;
    counts
        .iter()
        .map(|&c| (c as f64 - expect).powi(2) / expect)
        .sum()
}

#[test]
fn well_mixed_condition_holds_with_drift_and_fails_without() {
    // A stratified diffusivity: weak near the ground, strong in the middle, weak on top.
    let kv = VerticalDiffusivity::profile(vec![
        (0.0, 0.5),
        (300.0, 30.0),
        (700.0, 30.0),
        (1000.0, 2.0),
    ]);
    let with = slab_chi_square(&kv, 1000.0, true);
    let without = slab_chi_square(&kv, 1000.0, false);
    eprintln!("well-mixed chi² (9 dof): with drift {with:.1}, without {without:.1}");
    // 9 degrees of freedom: chi² < 30 has p ≈ 0.0004 under uniformity.
    assert!(with < 30.0, "chi² with drift {with}");
    assert!(
        without > 300.0,
        "chi² without drift {without}: the test has no power"
    );
}

#[test]
fn constant_diffusivity_has_no_drift() {
    let kv = VerticalDiffusivity::constant(20.0);
    assert_eq!(kv.displacement(1234.0, 2.0, 0.0), 0.0);
    let p = VerticalDiffusivity::profile(vec![(0.0, 1.0), (100.0, 11.0)]);
    assert_eq!(p.k_and_gradient(50.0), (6.0, 0.1));
    assert_eq!(p.k_and_gradient(500.0), (11.0, 0.0));
}

#[test]
fn same_seed_same_run_different_seed_differs() {
    let run = |seed: u64| {
        let mut cfg = baseline();
        cfg.seed = seed;
        cfg.particles = 2000;
        let mut sim = Sim::new(cfg).unwrap();
        sim.run();
        let mut pos = Vec::new();
        sim.storm_relative_positions(&mut pos);
        pos
    };
    assert_eq!(run(1), run(1));
    assert_ne!(run(1), run(2));
}

#[test]
fn mass_is_conserved_once_emission_finishes() {
    let mut cfg = baseline();
    cfg.particles = 3000;
    let mut sim = Sim::new(cfg).unwrap();
    sim.run();
    let s = sim.summary();
    assert_eq!(s.emitted, 3000);
    assert!((s.mass_g - 200.0).abs() < 1e-9);
}

#[test]
fn fate_fractions_partition_the_plume() {
    let mut cfg = baseline();
    cfg.particles = 4000;
    let mut sim = Sim::new(cfg).unwrap();
    for _ in 0..3 {
        for _ in 0..150 {
            sim.step();
        }
        let s = sim.summary();
        let f = &s.fate;
        let total = f.in_updraft
            + f.detrained_aloft
            + f.detrained_below_base
            + f.missed_below_base
            + f.missed_aloft;
        assert!((total - 1.0).abs() < 1e-12, "{f:?}");
        assert!(f.in_updraft <= s.frac_ingested + 1e-12);
        let ever = f.in_updraft + f.detrained_aloft + f.detrained_below_base;
        assert!((ever - s.frac_ingested).abs() < 1e-12);
    }
}

#[test]
fn updraft_flow_is_non_divergent() {
    let cfg = baseline();
    let flow = KinematicStorm::new(&cfg);
    let h = 1.0;
    let div = |p: [f64; 3]| {
        let f = |q: [f64; 3]| flow.velocity(q, 0.0);
        (f([p[0] + h, p[1], p[2]])[0] - f([p[0] - h, p[1], p[2]])[0] + f([p[0], p[1] + h, p[2]])[1]
            - f([p[0], p[1] - h, p[2]])[1]
            + f([p[0], p[1], p[2] + h])[2]
            - f([p[0], p[1], p[2] - h])[2])
            / (2.0 * h)
    };
    for p in [
        [500.0, 300.0, 2000.0],
        [2500.0, -1000.0, 6000.0],
        [-1500.0, 2000.0, 9000.0],
        [10.0, 5.0, 4000.0],
    ] {
        assert!(div(p).abs() < 1e-6, "divergence {} at {:?}", div(p), p);
    }
}

#[test]
fn release_in_the_core_is_ingested_and_far_release_is_not() {
    let run = |pos: [f64; 3]| {
        let mut cfg = baseline();
        cfg.particles = 2000;
        cfg.source.position = pos;
        cfg.source.burn_duration = 0.0;
        let mut sim = Sim::new(cfg).unwrap();
        sim.run();
        sim.summary().frac_ingested
    };
    assert!(run([0.0, 0.0, 3000.0]) > 0.95);
    assert!(run([40_000.0, 40_000.0, 1200.0]) < 0.01);
}

#[test]
fn metrics_converge_in_timestep_and_particle_count() {
    let run = |dt: f64, particles: usize| {
        let mut cfg = baseline();
        cfg.dt = dt;
        cfg.particles = particles;
        let mut sim = Sim::new(cfg).unwrap();
        sim.run();
        sim.summary()
    };
    // Timestep: halving dt from the baseline's 2 s moves the metrics by less than the
    // sampling error of 20 000 particles (about 0.003 in a fraction).
    let (a, b) = (run(2.0, 20_000), run(1.0, 20_000));
    assert!((a.frac_ingested - b.frac_ingested).abs() < 0.01);
    assert!((a.frac_above_cloud_base - b.frac_above_cloud_base).abs() < 0.01);
    assert!((a.mean_position[2] / b.mean_position[2] - 1.0).abs() < 0.02);
    // Particle count: a small run lies within three binomial standard errors of a large one.
    eprintln!(
        "dt 2 vs 1: ingested {:.5} {:.5}; above base {:.5} {:.5}; mean z {:.1} {:.1}",
        a.frac_ingested,
        b.frac_ingested,
        a.frac_above_cloud_base,
        b.frac_above_cloud_base,
        a.mean_position[2],
        b.mean_position[2]
    );
    let (small, large) = (run(2.0, 4000), run(2.0, 64_000));
    eprintln!(
        "N 4000 vs 64000: ingested {:.5} {:.5}",
        small.frac_ingested, large.frac_ingested
    );
    let f = large.frac_ingested;
    let se = (f * (1.0 - f) / 4000.0).sqrt();
    assert!(
        (small.frac_ingested - f).abs() < 3.0 * se,
        "{} vs {f}",
        small.frac_ingested
    );
}

#[test]
fn bad_configs_are_rejected() {
    let mut cfg = baseline();
    cfg.dt = 0.0;
    assert!(Sim::new(cfg).is_err());
    let mut cfg = baseline();
    cfg.wind.reverse();
    assert!(cfg.validate().is_err());
    let mut cfg = baseline();
    cfg.diffusion.k_v_profile = Some(vec![
        sim_core::DiffusivityLevel { z: 100.0, k: 1.0 },
        sim_core::DiffusivityLevel { z: 50.0, k: 1.0 },
    ]);
    assert!(cfg.validate().is_err());
    assert!(Config::from_json("{\"seed\": 1}").is_err());
}

#[test]
fn w_at_release_is_the_updraft_at_the_source_when_the_burn_starts() {
    // The storm starts away from the origin and moves; the source is relative to its centre.
    let mut cfg = Config::from_json(include_str!("../../../examples/v0-baseline.json")).unwrap();
    cfg.storm.center = [1500.0, -700.0];
    cfg.source.position = [1200.0, 900.0, 800.0];
    cfg.particles = 50;
    let (s, r) = (&cfg.storm, cfg.storm.updraft_radius);
    let d2 = 1200.0_f64.powi(2) + 900.0_f64.powi(2);
    // Below cloud base (1500 m): a parabola up to half the peak speed.
    let x = 800.0 / 1500.0;
    let shape = 0.5 * x * (1.5 - 0.5 * x);
    let want = s.w_max * (-d2 / (r * r)).exp() * shape;
    let mut sim = Sim::new(cfg).unwrap();
    sim.run();
    let got = sim.summary().w_at_release_m_s;
    assert!(
        (got - want).abs() < 1e-9 * want.abs().max(1.0),
        "{got} vs {want}"
    );
}

#[test]
fn the_updraft_profile_fits_the_measured_one() {
    // `patil2026supersaturation` Fig. 7d: mean speed of about 44 updraft cores in each of
    // five groups, by height above cloud base, read from the plot. The text gives the first
    // as 3.25 m/s and the last as "up to 6 m/s", which fixes the reading of the axis.
    let measured = [
        (650.0, 3.25),
        (1480.0, 3.91),
        (2400.0, 5.12),
        (3240.0, 5.85),
        (4840.0, 6.00),
    ];
    let p = UpdraftProfile::new(0.0, 1000.0, 12_000.0);
    let share: Vec<f64> = measured.iter().map(|m| p.at(1000.0 + m.0).0).collect();
    let peak = share
        .iter()
        .zip(&measured)
        .map(|(s, m)| s * m.1)
        .sum::<f64>()
        / share.iter().map(|s| s * s).sum::<f64>();
    for (s, (h, w)) in share.iter().zip(measured) {
        assert!(
            (peak * s - w).abs() < 0.15,
            "{h} m: {} vs {w} m/s",
            peak * s
        );
    }
    assert!((6.0..6.2).contains(&peak), "{peak}");
}

#[test]
fn the_updraft_profile_is_smooth_and_bounded() {
    // A deep storm; a cloud base just above the updraft's base; a shallow storm; a cloud
    // base near the storm top.
    for (base, cloud_base, top) in [
        (0.0, 1000.0, 12_000.0),
        (1500.0, 1611.0, 12_000.0),
        (0.0, 800.0, 3000.0),
        (0.0, 2900.0, 3000.0),
        (0.0, 0.0, 600.0),
    ] {
        let p = UpdraftProfile::new(base, cloud_base, top);
        assert_eq!(p.at(base - 1.0), (0.0, 0.0));
        assert_eq!(p.at(top), (0.0, 0.0));
        let (mut z, mut peak) = (base, 0.0_f64);
        while z < top {
            let ((s, d), (next, _)) = (p.at(z), p.at(z + 0.01));
            assert!((0.0..=1.0).contains(&s), "{z}: {s}");
            // The derivative is the slope: the share has no steps, so mass continuity holds.
            assert!((next - s - 0.01 * d).abs() < 1e-5, "{z}: {s} {next} {d}");
            peak = peak.max(s);
            z += 1.0;
        }
        assert!(peak > 0.999, "{base} {cloud_base} {top}: {peak}");
        if cloud_base >= base + UpdraftProfile::MIN_INFLOW_DEPTH_M {
            assert!((p.at(cloud_base).0 - UpdraftProfile::CLOUD_BASE_SHARE).abs() < 1e-12);
        }
    }
}

#[test]
fn an_elevated_updraft_starts_at_its_base_and_stays_non_divergent() {
    let mut cfg = baseline();
    cfg.storm.base = Some(1500.0);
    let flow = KinematicStorm::new(&cfg);
    // No updraft or inflow below the base; updraft above it.
    for z in [10.0, 800.0, 1499.0] {
        let vel = flow.velocity([800.0, 400.0, z], 0.0);
        let (u, v) = flow.env_wind(z);
        assert_eq!(vel, [u, v, 0.0], "at {z} m");
        assert_eq!(flow.updraft([0.0, 0.0, z], 0.0), 0.0);
    }
    assert!(flow.updraft([0.0, 0.0, 3000.0], 0.0) > 1.0);
    let h = 1.0;
    let div = |p: [f64; 3]| {
        let f = |q: [f64; 3]| flow.velocity(q, 0.0);
        (f([p[0] + h, p[1], p[2]])[0] - f([p[0] - h, p[1], p[2]])[0] + f([p[0], p[1] + h, p[2]])[1]
            - f([p[0], p[1] - h, p[2]])[1]
            + f([p[0], p[1], p[2] + h])[2]
            - f([p[0], p[1], p[2] - h])[2])
            / (2.0 * h)
    };
    for p in [
        [500.0, 300.0, 2200.0],
        [2500.0, -1000.0, 6000.0],
        [10.0, 5.0, 4000.0],
    ] {
        assert!(div(p).abs() < 1e-6, "divergence {} at {:?}", div(p), p);
    }
    // A release under the base, beside the column, stays out of the updraft; one just above
    // the base is taken in.
    let run = |z: f64| {
        let mut c = cfg.clone();
        c.particles = 2000;
        c.source.position = [-2000.0, 0.0, z];
        c.source.burn_duration = 0.0;
        let mut sim = Sim::new(c).unwrap();
        sim.run();
        sim.summary().frac_ingested
    };
    assert!(run(500.0) < 0.05, "{}", run(500.0));
    assert!(run(1800.0) > 0.5, "{}", run(1800.0));
}

#[test]
fn a_new_cell_adds_its_own_updraft_and_stays_non_divergent() {
    use sim_core::{Lifecycle, NewCell};
    let mut cfg = baseline();
    // A new cell 8 km west, born at the release start, full strength after 600 s.
    cfg.storm.new_cell = Some(NewCell {
        offset: [-8000.0, 0.0],
        updraft_radius: 2000.0,
        w_max: cfg.storm.w_max,
        lifecycle: Lifecycle {
            lifetime_s: 3000.0,
            age_at_start_s: 0.0,
            growth_end: 0.2,
            decay_start: 0.8,
        },
    });
    let flow = KinematicStorm::new(&cfg);
    let at_new = |t: f64| {
        let c = flow.center_at(t);
        [c[0] - 8000.0, c[1], 3000.0]
    };
    assert_eq!(flow.w_peak_new_cell(0.0), 0.0);
    assert!(flow.updraft(at_new(0.0), 0.0).abs() < 0.05 * cfg.storm.w_max);
    assert!(flow.updraft(at_new(900.0), 900.0) > 0.4 * cfg.storm.w_max);
    let h = 1.0;
    let div = |p: [f64; 3], t: f64| {
        let f = |q: [f64; 3]| flow.velocity(q, t);
        (f([p[0] + h, p[1], p[2]])[0] - f([p[0] - h, p[1], p[2]])[0] + f([p[0], p[1] + h, p[2]])[1]
            - f([p[0], p[1] - h, p[2]])[1]
            + f([p[0], p[1], p[2] + h])[2]
            - f([p[0], p[1], p[2] - h])[2])
            / (2.0 * h)
    };
    for p in [
        [-7000.0, 300.0, 2000.0],
        [-4000.0, -1000.0, 6000.0],
        [500.0, 5.0, 4000.0],
    ] {
        assert!(
            div(p, 900.0).abs() < 1e-6,
            "divergence {} at {:?}",
            div(p, 900.0),
            p
        );
    }
    // A release under the new cell is taken in once the cell has grown.
    let mut c2 = cfg.clone();
    c2.particles = 1000;
    c2.source.position = [-8000.0, 0.0, 1500.0];
    c2.source.burn_duration = 0.0;
    let mut sim = Sim::new(c2).unwrap();
    sim.run();
    assert!(
        sim.summary().frac_ingested > 0.9,
        "{}",
        sim.summary().frac_ingested
    );
    // Without the new cell the same release is not.
    let mut c3 = cfg.clone();
    c3.storm.new_cell = None;
    c3.particles = 1000;
    c3.source.position = [-8000.0, 0.0, 1500.0];
    c3.source.burn_duration = 0.0;
    let mut sim = Sim::new(c3).unwrap();
    sim.run();
    assert!(
        sim.summary().frac_ingested < 0.1,
        "{}",
        sim.summary().frac_ingested
    );
}

#[test]
fn the_updraft_attribute_is_the_speed_at_each_particle() {
    let mut cfg = Config::from_json(include_str!("../../../examples/v1-texas.json")).unwrap();
    cfg.particles = 500;
    let mut sim = Sim::new(cfg.clone()).unwrap();
    for _ in 0..200 {
        sim.step();
    }
    let (mut w, mut pos) = (Vec::new(), Vec::new());
    sim.attribute(sim_core::Attribute::Updraft, &mut w);
    sim.storm_relative_positions(&mut pos);
    assert_eq!(3 * w.len(), pos.len());
    let flow = KinematicStorm::with_cloud_base(&cfg, sim.summary().cloud_base_m);
    let c = flow.center_at(sim.time());
    for (i, &wi) in w.iter().enumerate() {
        let p = [
            c[0] + f64::from(pos[3 * i]),
            c[1] + f64::from(pos[3 * i + 1]),
            f64::from(pos[3 * i + 2]),
        ];
        // The positions are f32, so the speeds agree to about a millimetre per second.
        assert!((f64::from(wi) - flow.updraft(p, sim.time())).abs() < 2e-3);
    }
    assert!(w.iter().any(|&wi| wi > 3.0));
}

#[test]
fn the_updraft_keeps_part_of_the_wind_out_and_the_rest_parts_around_it() {
    let mut cfg = Config::from_json(include_str!("../../../examples/v1-texas.json")).unwrap();
    // An even updraft, so that the speed at a height is the profile's.
    let pulses = cfg.storm.pulses.take();
    let [mx, my] = cfg.storm.motion;
    let (radius, w_max) = (cfg.storm.updraft_radius, cfg.storm.w_max);
    let flow = KinematicStorm::new(&cfg);
    // The wind relative to the storm, averaged over opposite points: that removes the
    // inflow, which is the same on every side.
    let rel = |x: f64, y: f64, z: f64| {
        let (a, b) = (
            flow.velocity([x, y, z], 0.0),
            flow.velocity([-x, -y, z], 0.0),
        );
        [0.5 * (a[0] + b[0]) - mx, 0.5 * (a[1] + b[1]) - my]
    };
    for z in [1000.0, 2200.0, 6000.0, 9000.0] {
        let (u, v) = flow.env_wind(z);
        let wind = [u - mx, v - my];
        let speed = wind[0].hypot(wind[1]);
        let w = w_max * flow.profile().at(z).0;
        // w / (w + wind) stays out of the core.
        let through = 1.0 - w / (w + speed);
        let axis = rel(0.0, 0.0, z);
        for k in 0..2 {
            assert!((axis[k] - through * wind[k]).abs() < 1e-9, "{z} m");
        }
        // It passes the flanks faster than the wind outside, and is gone far away.
        let r = 2.5 * radius / speed;
        let flank = rel(-r * wind[1], r * wind[0], z);
        let along = (flank[0] * wind[0] + flank[1] * wind[1]) / speed;
        assert!(along > speed, "{z} m: {along} vs {speed}");
        let far = rel(20.0 * radius, 0.0, z);
        for k in 0..2 {
            assert!((far[k] - wind[k]).abs() < 1e-6, "{z} m");
        }
    }
    // Air well below cloud base (999 m) is still on its way in: the wind there is untouched.
    let (u, v) = flow.env_wind(450.0);
    let low = rel(0.0, 0.0, 450.0);
    assert!((low[0] + mx - u).abs() < 1e-9 && (low[1] + my - v).abs() < 1e-9);
    // The faster the updraft, the less gets through; without one, all of it does.
    let p = flow.profile();
    assert!(p.shielding(3000.0, 10.0, 5.0) > p.shielding(3000.0, 3.0, 5.0));
    assert!(p.shielding(3000.0, 10.0, 5.0) > p.shielding(3000.0, 10.0, 15.0));
    // In pulses it is the speed of the moment that counts.
    cfg.storm.pulses = Some(pulses.expect("the Texas storms pulse"));
    let pulsing = KinematicStorm::new(&cfg);
    let (u, v) = pulsing.env_wind(6000.0);
    let speed = (u - mx).hypot(v - my);
    for t in [0.0, 120.0, 240.0, 360.0] {
        let w = pulsing.updraft([mx * t, my * t, 6000.0], t);
        let axis = pulsing.velocity([mx * t, my * t, 6000.0], t);
        let through = 1.0 - w / (w + speed);
        assert!((axis[0] - mx - through * (u - mx)).abs() < 1e-9, "{t} s");
        assert!((axis[1] - my - through * (v - my)).abs() < 1e-9, "{t} s");
    }
    cfg.storm.w_max = 0.0;
    let calm = KinematicStorm::new(&cfg);
    let (u, v) = calm.env_wind(3000.0);
    assert_eq!(calm.velocity([300.0, 200.0, 3000.0], 0.0), [u, v, 0.0]);
}
