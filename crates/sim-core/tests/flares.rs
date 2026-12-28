//! Flare types (WP 5): the catalogue reproduces the cited per-flare numbers, releases are
//! checked against it, and a per-gram particle number gives aerosol concentrations.

use sim_core::{flares, Agent, Config, Sim};

const V1: &str = include_str!("../../../examples/v1-wk82.json");
const HYGRO: &str = include_str!("../../../examples/v1-wk82-hygroscopic.json");

/// WP 5 exit criterion: the inputs are the cited numbers. Each line quotes its source.
#[test]
fn catalogue_reproduces_the_cited_numbers() {
    let mk2 = flares::find("zeus-mk2").unwrap();
    // miller2024uav: "200 g of material ... of which around 20 g is ice-active material
    // ... One seeding flare burns for 5-6 min".
    assert_eq!(mk2.agent, Agent::Agi);
    assert_eq!(mk2.mass_g, 200.0);
    assert_eq!(mk2.active_mass_fraction, Some(20.0 / 200.0));
    assert_eq!(mk2.burn_s, Some([5.0 * 60.0, 6.0 * 60.0]));
    assert!(mk2.particles_per_g.is_none() && !mk2.ice_yield_formulation);

    // gilbert2016alberta: "150 gram glaciogenic pyrotechnics, which are burned while
    // remaining affixed to the aircraft wings"; ICE yields in its Table 2.
    // slocounty2020cloudseeding: "emit fast-acting silver iodide complexes during a burn time
    // of approximately four minutes. These flares are referred to as 150-gram flares but this
    // weight includes all the components of the flare ... The amount of silver iodide in the
    // flare has been determined to be 16.2 grams"; for its sites, "approximately 3-4 minutes".
    // tessendorf2019snowie, in flight: "typically burning for about 4.5 min and releasing
    // 16.2 g of AgI per flare".
    let bip = flares::find("ice-bip-150").unwrap();
    assert_eq!(
        (bip.agent, bip.mass_g, bip.burn_s),
        (Agent::Agi, 150.0, Some([3.0 * 60.0, 4.5 * 60.0]))
    );
    assert_eq!(bip.agi_g, Some(16.2));
    // AgI content is not the "ice-active" share some sources give; they stay separate.
    assert_eq!(bip.active_mass_fraction, None);
    assert!(bip.ice_yield_formulation);
    // Only the ICE 150 g flare has a sourced AgI content.
    assert!(flares::FLARES
        .iter()
        .all(|f| f.id == "ice-bip-150" || f.agi_g.is_none()));

    // rosenfeld2010hygroscopic: "1-kg flares, each producing 6.4 x 10^15 particles
    // throughout their burn"; "The burning time of the flares was 5 min"; "0.5% of the
    // particles in the South African flare exceed 1 um".
    let sa = flares::find("sa-hygroscopic-1kg").unwrap();
    assert_eq!((sa.agent, sa.mass_g), (Agent::Hygroscopic, 1000.0));
    assert_eq!(sa.burn_s, Some([300.0, 300.0]));
    assert_eq!(sa.particles_per_g.unwrap() * sa.mass_g, 6.4e15);
    assert_eq!(sa.frac_larger_than_1um, Some(0.005));
    // "About 0.05% of the particles produced by the flare are GCCN (i.e., >2 um)".
    assert_eq!(sa.frac_larger_than_2um, Some(0.0005));

    // laroche2017texas: "Flares used by each project include individual 27 gram flares with
    // glaciogenic (AgI) material developed by the Texas Weather Modification Association,
    // and 1 kilogram flares with hygroscopic material made by Ice Crystal Engineering LLC."
    // No burn time, active fraction, or particle number: all None.
    let tx = flares::find("twma-agi-27").unwrap();
    assert_eq!((tx.agent, tx.mass_g, tx.burn_s), (Agent::Agi, 27.0, None));
    let txh = flares::find("ice-hygroscopic-1kg").unwrap();
    assert_eq!(
        (txh.agent, txh.mass_g, txh.burn_s),
        (Agent::Hygroscopic, 1000.0, None)
    );
    for f in [tx, txh] {
        assert!(
            f.active_mass_fraction.is_none()
                && f.particles_per_g.is_none()
                && !f.ice_yield_formulation
        );
        assert!(f.source.starts_with("laroche2017texas"));
    }

    let mut ids: Vec<_> = flares::FLARES.iter().map(|f| f.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), flares::FLARES.len(), "ids are unique");
}

#[test]
fn releases_are_checked_against_the_flare() {
    let mk2 = flares::find("zeus-mk2").unwrap();
    assert_eq!(flares::check_release(mk2, Agent::Agi, 200.0, 330.0), Ok(1));
    // Two flares at once (one burn) or in sequence (two burns).
    assert_eq!(flares::check_release(mk2, Agent::Agi, 400.0, 330.0), Ok(2));
    assert_eq!(flares::check_release(mk2, Agent::Agi, 400.0, 700.0), Ok(2));
    assert!(flares::check_release(mk2, Agent::Agi, 200.0, 700.0).is_err());
    assert!(flares::check_release(mk2, Agent::Agi, 200.0, 60.0).is_err());
    assert!(flares::check_release(mk2, Agent::Agi, 250.0, 330.0).is_err());
    assert!(flares::check_release(mk2, Agent::Hygroscopic, 200.0, 330.0).is_err());
    // No burn time in the source: any burn duration passes.
    let tx = flares::find("twma-agi-27").unwrap();
    assert_eq!(flares::check_release(tx, Agent::Agi, 54.0, 10.0), Ok(2));
    // Two 150 g flares in sequence.
    let bip = flares::find("ice-bip-150").unwrap();
    assert_eq!(flares::check_release(bip, Agent::Agi, 300.0, 480.0), Ok(2));
    assert!(flares::check_release(bip, Agent::Agi, 300.0, 10.0).is_err());

    let mut cfg = Config::from_json(V1).unwrap();
    cfg.source.flare = Some("no-such-flare".into());
    assert!(cfg.validate().unwrap_err().0.contains("known: zeus-mk2"));
    cfg.source.flare = Some("zeus-mk2".into());
    cfg.source.mass_g = 150.0;
    assert!(cfg.validate().is_err());
}

#[test]
fn examples_name_their_flares() {
    let v1 = Config::from_json(V1).unwrap();
    assert_eq!(v1.source.flare.as_deref(), Some("zeus-mk2"));
    let h = Config::from_json(HYGRO).unwrap();
    assert_eq!(h.source.flare.as_deref(), Some("sa-hygroscopic-1kg"));
    assert_eq!(h.source.agent, Agent::Hygroscopic);
}

/// All particles at one point with no turbulence after one step: the aerosol number is
/// mass × particles per gram, in one cell.
#[test]
fn aerosol_from_a_point_release_matches_by_hand() {
    let mut cfg = Config::from_json(HYGRO).unwrap();
    cfg.particles = 300;
    cfg.source.burn_duration = 300.0;
    cfg.diffusion.k_h = 0.0;
    cfg.diffusion.k_v = 0.0;
    cfg.source.platform_velocity = [0.0, 0.0, 0.0];
    cfg.storm.w_max = 0.0;
    cfg.wind.iter_mut().for_each(|l| {
        l.u = 0.0;
        l.v = 0.0;
    });
    cfg.storm.motion = [0.0, 0.0];
    cfg.duration = 400.0; // the whole burn, nothing moves
    let mut sim = Sim::new(cfg.clone()).unwrap();
    sim.run();
    let a = sim.summary().aerosol.unwrap();
    let expected = cfg.source.mass_g * 6.4e12;
    assert!((a.total / expected - 1.0).abs() < 1e-12);
    assert_eq!(a.particles_in_peak_cell, 300);
    let cm3 = 500.0f64.powi(3) * 1e6;
    assert!((a.peak_per_cm3 / (expected / cm3) - 1.0).abs() < 1e-12);
    assert!((a.mean_per_cm3 / a.peak_per_cm3 - 1.0).abs() < 1e-12);
    assert!((a.peak_larger_than_1um_per_cm3.unwrap() / a.peak_per_cm3 - 0.005).abs() < 1e-15);
    // A glaciogenic flare without a number per gram has no aerosol block.
    let mut s = Sim::new(Config::from_json(V1).unwrap()).unwrap();
    s.step();
    assert!(s.summary().aerosol.is_none());
}

#[test]
fn ice_yield_transfer_is_flagged_by_flare_type() {
    let mut cfg = Config::from_json(V1).unwrap();
    cfg.particles = 300;
    cfg.duration = 600.0;
    let run = |c: Config| {
        let mut s = Sim::new(c).unwrap();
        s.run();
        s.summary().v1.unwrap().agi.unwrap().ice_nuclei.unwrap()
    };
    let mk2 = run(cfg.clone());
    assert!(mk2.formulation_transfer);
    assert!(mk2.yield_source.contains("than zeus-mk2"));
    cfg.source.flare = Some("ice-bip-150".into());
    cfg.source.mass_g = 150.0;
    cfg.source.burn_duration = 240.0;
    let bip = run(cfg.clone());
    assert!(!bip.formulation_transfer);
    assert!(bip.yield_source.contains("no transfer"));
    cfg.source.flare = None;
    assert!(run(cfg).formulation_transfer);
}

/// The engine's three-point ICE yield (`gilbert2016alberta` Table 2, from DeMott 1999) is
/// three rows of the fuller CSU table for the same flare in `slocounty2020cloudseeding`
/// Table 3-2 (corrected yield per gram of pyrotechnic). Against that table's other rows at
/// LWC 1.5 g m⁻³, the log-linear interpolation reads 0.64 to 1.06 of the measured yield.
#[test]
fn three_point_yield_against_the_full_chamber_table() {
    use sim_core::thermo::agi;
    // (°C, corrected yield per gram of pyrotechnic), LWC 1.5 g m⁻³, as printed.
    let table: [(f64, f64); 9] = [
        (-3.8, 4.18e10),
        (-4.0, 1.04e11),
        (-4.2, 1.84e11),
        (-4.3, 2.39e11),
        (-6.1, 6.62e12),
        (-6.3, 6.00e12),
        (-6.4, 6.85e12),
        (-10.5, 3.07e13),
        (-10.5, 2.91e13),
    ];
    for (t, y) in agi::ICE_YIELD_TABLE {
        assert!(table.contains(&(t, y)), "{t} °C, {y} not in Table 3-2");
    }
    let mut lo = f64::INFINITY;
    let mut hi: f64 = 0.0;
    for (t, y) in table.iter().filter(|(t, _)| *t <= -4.0) {
        let r = agi::ice_yield_per_g(*t) / y;
        lo = lo.min(r);
        hi = hi.max(r);
    }
    assert!(
        (lo - 0.638).abs() < 0.005 && (hi - 1.055).abs() < 0.005,
        "{lo} {hi}"
    );
    // The warmest row (-3.8 °C) is measured, but the engine counts no nuclei warmer than
    // -4.0 °C: an undercount there, reported in the run's summary as mass held warm.
    assert_eq!(agi::ice_yield_per_g(-3.8), 0.0);
}
