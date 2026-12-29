//! Salt particles becoming droplets (`sim_core::droplet`): κ-Köhler theory, the adiabatic
//! parcel, and the comparison with the parcel model of `roberts2026ccn`.
//!
//! `cargo test --release -p sim-core --test droplet -- --nocapture` prints the tables that
//! docs/research/VALIDATION.md quotes.

use sim_core::droplet::{
    ascend, ascend_with_step, critical_supersaturation_pct, equilibrium_saturation, flare_modes,
    flare_population, kappa_from_critical, seeding_cases, Accommodation, Ascent, Kappa, Mode,
    Population, FLARE_KAPPA, FLARE_KAPPA_KCL,
};
use sim_core::{ccn, flares, Config, Sim};

fn ascent(updraft_ms: f64) -> Ascent {
    Ascent::to_cloud_base(17.2, 892.0, updraft_ms)
}

fn background(id: &str) -> Population {
    ccn::find(id).unwrap().population()
}

fn mode(n_per_cm3: f64, d_um: f64, ln_sigma: f64) -> Mode {
    Mode {
        n_per_cm3,
        d_um,
        ln_sigma,
    }
}

/// Eq. 10 of `petters2007kappa` against the maximum of the full curve, Eq. 6. The paper
/// gives Eq. 10 for κ > 0.2.
#[test]
fn critical_supersaturation_is_the_top_of_the_koehler_curve() {
    for kappa in [0.3, 0.6, 1.1] {
        for d_um in [0.04, 0.1, 0.3] {
            let dd = d_um * 1e-6;
            let top = (0..40_000)
                .map(|i| equilibrium_saturation(dd * (1.01 + i as f64 * 5e-3), dd, kappa, 298.15))
                .fold(0.0, f64::max);
            let exact = (top - 1.0) * 100.0;
            let approx = critical_supersaturation_pct(d_um, kappa, 298.15);
            assert!(
                (approx / exact - 1.0).abs() < 0.06,
                "κ {kappa} D {d_um}: {approx} {exact}"
            );
            let back = kappa_from_critical(d_um, approx, 298.15);
            assert!((back / kappa - 1.0).abs() < 1e-9);
        }
    }
}

/// κ comes from Tables 3 and 4 of `roberts2026ccn`, so the population returns the measured
/// CCN. The mean critical diameters and the mean κ at 0.04 % are independent numbers in
/// that paper's text: 181, 45 and 37 nm, and 1.4 ± 0.3 (its 1.5 ± 0.4 is κ from the
/// optical spectrometer, not from the fitted modes used here).
#[test]
fn texas_background_returns_the_measured_ccn_and_the_papers_diameters() {
    let (mut d_mean, mut kappa_mean) = ([0.0; 3], 0.0);
    for b in ccn::ROBERTS2026 {
        let p = b.population();
        for (k, s) in ccn::SUPERSATURATION_PCT.iter().enumerate() {
            assert!(
                (p.ccn_at(*s, 298.15) / b.ccn[k] - 1.0).abs() < 1e-3,
                "{} {s}",
                b.id
            );
            d_mean[k] += p.critical_dry_d_um(*s, 298.15) * 1000.0 / 6.0;
        }
        kappa_mean += p.kappa.at(p.critical_dry_d_um(0.04, 298.15)) / 6.0;
        // The paper's limits outside the measured sizes.
        assert_eq!((p.kappa.at(0.02), p.kappa.at(1.0)), (0.16, 1.2));
    }
    println!("mean critical diameters {d_mean:.1?} nm, mean κ at 0.04 % {kappa_mean:.2}");
    for (d, paper) in d_mean.iter().zip([181.0, 45.0, 37.0]) {
        assert!((d / paper - 1.0).abs() < 0.03, "{d} {paper}");
    }
    assert!((kappa_mean - 1.4).abs() < 0.3);
}

/// Peak supersaturation, %, and droplets, cm⁻³, read from the plots in `roberts2026ccn`
/// (Figs. 11 and 12a, approximate) at 0.3, 1, 3, 10 and 30 m/s.
const UPDRAFTS: [f64; 5] = [0.3, 1.0, 3.0, 10.0, 30.0];
type Curve = (&'static str, [f64; 5], [f64; 5]);
const ROBERTS_PARCEL: [Curve; 4] = [
    (
        "gulf-marine",
        [0.35, 0.60, 0.98, 2.0, 4.2],
        [150.0, 230.0, 430.0, 440.0, 430.0],
    ),
    (
        "rural-inland",
        [0.28, 0.51, 0.85, 1.5, 2.7],
        [170.0, 280.0, 540.0, 880.0, 1350.0],
    ),
    (
        "houston-ship-channel",
        [0.24, 0.43, 0.68, 1.07, 1.6],
        [260.0, 530.0, 1140.0, 3200.0, 7400.0],
    ),
    (
        "wpgs-4.5h",
        [0.17, 0.30, 0.46, 0.72, 1.1],
        [610.0, 1350.0, 3600.0, 8100.0, 13000.0],
    ),
];

/// A comparison of two models, not a check against a measurement: the paper does not give
/// its parcel's temperature, pressure, or accommodation coefficients. The lower limit on
/// droplets is set by the W. A. Parish plume: the paper plots 13,000 cm⁻³ at 30 m/s, more
/// than its own Table 4 modes hold for that air (11,893).
#[test]
fn parcel_is_close_to_the_parcel_model_of_roberts2026() {
    std::thread::scope(|scope| {
        for (id, s_paper, n_paper) in ROBERTS_PARCEL {
            scope.spawn(move || {
                let p = [background(id)];
                let mut last = 0.0;
                for k in 0..UPDRAFTS.len() {
                    let a = ascend(&ascent(UPDRAFTS[k]), &p);
                    let mut slow = ascent(UPDRAFTS[k]);
                    slow.accommodation.mass = 0.06;
                    let b = ascend(&slow, &p);
                    let (s, n) = (a.peak_supersaturation_pct, a.total());
                    println!(
                        "{id:22} {:4} m/s: peak {s:.2} % (0.06: {:.2}; paper {:.2}), droplets {n:.0} (0.06: {:.0}; paper {:.0})",
                        UPDRAFTS[k], b.peak_supersaturation_pct, s_paper[k], b.total(), n_paper[k]
                    );
                    assert!(s > last, "{id}: a stronger updraft gives a higher peak");
                    last = s;
                    let (rs, rn) = (s / s_paper[k], n / n_paper[k]);
                    assert!((0.6..=1.2).contains(&rs), "{id} {}: {rs}", UPDRAFTS[k]);
                    assert!((0.4..=1.55).contains(&rn), "{id} {}: {rn}", UPDRAFTS[k]);
                }
            });
        }
    });
}

#[test]
fn parcel_converges_with_the_step() {
    std::thread::scope(|scope| {
        for (id, w) in [
            ("rural-inland", 1.0),
            ("rural-inland", 10.0),
            ("wpgs-4.5h", 3.0),
        ] {
            scope.spawn(move || {
                let p = [background(id)];
                let coarse = ascend(&ascent(w), &p);
                let fine = ascend_with_step(&ascent(w), &p, 0.02);
                let r = coarse.peak_supersaturation_pct / fine.peak_supersaturation_pct;
                println!("{id} {w} m/s: peak with the default step / with 0.02 m = {r:.4}");
                assert!((r - 1.0).abs() < 0.01, "{id} {w}: {r}");
            });
        }
    });
}

/// With no particles large enough to matter, saturation is reached where the dry adiabat
/// says, and the supersaturation keeps rising: water and heat are not lost.
#[test]
fn an_almost_empty_parcel_follows_the_dry_adiabat() {
    let one = Population {
        modes: vec![mode(1e-6, 0.1, 0.2)],
        kappa: Kappa::constant(0.6),
    };
    let start = ascent(1.0);
    let a = ascend(&start, &[one]);
    // Nothing takes up the vapour, so the parcel rises to the height limit of 2 km.
    let cooled = start.t_k - a.t_peak_k;
    assert!(
        (cooled - 2000.0 * 9.80665 / 1005.7).abs() < 0.05,
        "{cooled}"
    );
    assert!(a.peak_supersaturation_pct > 50.0);
}

/// The South African flare's spectrum is one lognormal through two published shares; the
/// third share in the same paper, about 1e-5 larger than 5 µm, is not used to build it.
#[test]
fn flare_spectra_match_the_published_shares() {
    let share = |id: &str, d: f64| -> f64 {
        flare_modes(id)
            .unwrap()
            .iter()
            .map(|m| m.n_larger_than(d))
            .sum()
    };
    let sa = flares::find("sa-hygroscopic-1kg").unwrap();
    let id = sa.id;
    assert!((share(id, 1.0) / sa.frac_larger_than_1um.unwrap() - 1.0).abs() < 0.01);
    assert!((share(id, 2.0) / sa.frac_larger_than_2um.unwrap() - 1.0).abs() < 0.01);
    println!("share larger than 5 µm: {:.2e}", share(id, 5.0));
    assert!((share(id, 5.0) / 1e-5 - 1.0).abs() < 0.2);
    for f in flares::FLARES {
        if let Some(m) = flare_modes(f.id) {
            assert!((m.iter().map(|m| m.n_per_cm3).sum::<f64>() - 1.0).abs() < 1e-12);
        }
    }
    assert!(flare_population("zeus-mk2", 1.0, 0.6).is_none());
}

/// Flare particles lower the peak supersaturation and the droplets on natural particles.
/// Whether the total rises depends on how many there are and how clean the air is.
#[test]
fn flare_particles_compete_with_the_background() {
    let n = [1.0, 10.0, 100.0, 1000.0];
    std::thread::scope(|scope| {
        for flare in ["sa-hygroscopic-1kg", "ice-hygroscopic-1kg"] {
            for region in ["gulf-marine", "rural-inland", "wpgs-4.5h"] {
                for kappa in [FLARE_KAPPA, FLARE_KAPPA_KCL] {
                    scope.spawn(move || {
                        let (none, cases) =
                            seeding_cases(&ascent(1.0), &background(region), flare, kappa, &n)
                                .unwrap();
                        let ratios: Vec<String> = cases
                            .iter()
                            .map(|c| format!("{:.3}", c.droplet_ratio))
                            .collect();
                        println!(
                            "{flare} {region} κ {kappa}: ratio at 1, 10, 100, 1000 cm⁻³ {ratios:?}"
                        );
                        let mut before = &none;
                        for c in &cases {
                            assert!(c.peak_supersaturation_pct < before.peak_supersaturation_pct);
                            assert!(
                                c.background_droplets_per_cm3 < before.background_droplets_per_cm3
                            );
                            assert!(c.flare_droplets_per_cm3 <= c.flare_particles_per_cm3);
                            before = c;
                        }
                    });
                }
            }
        }
    });
}

#[test]
fn a_salt_run_reports_its_droplets() {
    let text = include_str!("../../../examples/v1-wk82-hygroscopic.json");
    let mut cfg = Config::from_json(text).unwrap();
    let mut sim = Sim::new(cfg.clone()).unwrap();
    assert!(
        sim.droplet_formation(FLARE_KAPPA).is_none(),
        "nothing has entered yet"
    );
    sim.run();
    let d = sim.droplet_formation(FLARE_KAPPA).unwrap();
    let at_entry = sim
        .summary()
        .ccn_increment
        .unwrap()
        .at_entry_per_cm3
        .unwrap();
    assert_eq!(d.at_entry_p50.flare_particles_per_cm3, at_entry.p50);
    assert_eq!(d.at_entry_p90.flare_particles_per_cm3, at_entry.p90);
    // Two flares in this storm hardly change the droplet number (0.9 % at the median, 1.7 %
    // at the p90), as `rosenfeld2010hygroscopic` concludes for its flight.
    assert!((d.at_entry_p50.droplet_ratio - 1.0).abs() < 0.01);
    assert!((d.at_entry_p90.droplet_ratio - 1.0).abs() < 0.02);
    cfg.background_ccn = None;
    let mut sim = Sim::new(cfg).unwrap();
    sim.run();
    assert!(
        sim.droplet_formation(FLARE_KAPPA).is_none(),
        "no background, no comparison"
    );
}

#[test]
fn accommodation_defaults_to_the_upper_limit() {
    assert_eq!(
        Accommodation::default(),
        Accommodation {
            mass: 1.0,
            thermal: 1.0
        }
    );
}
