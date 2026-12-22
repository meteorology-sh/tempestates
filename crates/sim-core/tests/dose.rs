//! Dose field (WP 11): bookkeeping, time shifts, agreement with the run summary, the new
//! perturbations, validation, and the committed example.

use sim_core::{
    dose::{DoseRelease, DoseSpec, DOSE_FORMAT},
    flares,
    sweep::{perturb_member, Perturbations},
    Agent, Config, DoseField, Sim,
};

const SPEC: &str = include_str!("../../../examples/dose-v1-wk82.json");
const FIELD: &str = include_str!("../../../examples/dose/dose-v1-wk82.dose.json");
const LIFECYCLE: &str = include_str!("../../../examples/v1-wk82-lifecycle.json");
const HYGRO: &str = include_str!("../../../examples/v1-wk82-hygroscopic.json");

/// A small, unperturbed spec on the v1-wk82 storm.
fn small(releases: Vec<DoseRelease>, duration: f64) -> DoseSpec {
    let mut spec = DoseSpec::from_json(SPEC).unwrap();
    spec.base.particles = 600;
    spec.base.duration = duration;
    spec.releases = releases;
    spec.members = 1;
    spec.perturb = Perturbations::default();
    spec.validate().unwrap();
    spec
}

fn release(t_s: f64) -> DoseRelease {
    DoseRelease {
        t_s,
        position: [-4000.0, -1000.0, 700.0],
        mass_g: 200.0,
        burn_duration: 330.0,
    }
}

fn sum(cells: &[Vec<f32>], field: usize) -> f64 {
    cells.iter().map(|c| f64::from(c[2 + field])).sum()
}

#[test]
fn mass_is_conserved_and_emission_follows_the_burns() {
    let spec = small(vec![release(0.0), release(360.0)], 960.0);
    let field = spec.run_all().unwrap();
    let area = spec.grid.cell_m * spec.grid.cell_m;
    let per_particle = 200.0 / spec.base.particles as f64;
    for f in &field.members[0].frames {
        let on_grid = sum(&f.cells, 0) * area;
        assert!(
            (on_grid + f.outside_g - f.emitted_g).abs() <= 1e-5 * f.emitted_g,
            "t = {}: grid {on_grid} + outside {} vs emitted {}",
            f.t_s,
            f.outside_g,
            f.emitted_g
        );
        // Uniform emission over each 330 s burn, to within one particle per release.
        let want: f64 = spec
            .releases
            .iter()
            .map(|r| r.mass_g * ((f.t_s - r.t_s) / r.burn_duration).clamp(0.0, 1.0))
            .sum();
        assert!(
            (f.emitted_g - want).abs() <= 2.0 * per_particle + 1e-9,
            "t = {}: emitted {} vs {want}",
            f.t_s,
            f.emitted_g
        );
        // In cloud and in the window are parts of the column.
        for c in &f.cells {
            assert!(c[3] <= c[2] * (1.0 + 1e-6) && c[4] <= c[3] * (1.0 + 1e-6));
        }
    }
    let last = field.members[0].frames.last().unwrap();
    assert_eq!(last.t_s, 960.0);
    assert!((last.emitted_g - 400.0).abs() < 1e-9);
}

/// In a steady storm the storm-relative flow does not depend on time, so a release that
/// starts 600 s later gives the same storm-relative field 600 s later.
#[test]
fn a_later_release_in_a_steady_storm_is_the_same_field_later() {
    let a = small(vec![release(0.0)], 600.0).run_all().unwrap();
    let b = small(vec![release(600.0)], 1200.0).run_all().unwrap();
    let fa = &a.members[0].frames;
    let fb = &b.members[0].frames;
    for f in fa {
        let g = fb.iter().find(|g| g.t_s == f.t_s + 600.0).unwrap();
        assert_eq!(f.cells.len(), g.cells.len(), "t = {}", f.t_s);
        for (c, d) in f.cells.iter().zip(&g.cells) {
            assert_eq!((c[0], c[1]), (d[0], d[1]));
            for k in 2..c.len() {
                let (x, y) = (f64::from(c[k]), f64::from(d[k]));
                assert!(
                    (x - y).abs() <= 1e-4 * x.abs().max(1e-12),
                    "t = {}, field {k}: {x} vs {y}",
                    f.t_s
                );
            }
        }
    }
    // Nothing before the later release.
    assert!(fb
        .iter()
        .take_while(|g| g.t_s <= 600.0)
        .all(|g| g.cells.is_empty()));
}

#[test]
fn a_release_run_starts_where_and_when_the_storm_is() {
    let mut spec = small(vec![release(0.0), release(360.0)], 900.0);
    let base: Config = Config::from_json(LIFECYCLE).unwrap();
    spec.base.storm = base.storm.clone();
    spec.validate().unwrap();
    let cfg = spec.release_config(0, 1);
    let v = spec.base.storm.motion;
    assert_eq!(cfg.storm.center, [v[0] * 360.0, v[1] * 360.0]);
    assert_eq!(
        cfg.storm.lifecycle.unwrap().age_at_start_s,
        base.storm.lifecycle.unwrap().age_at_start_s + 360.0
    );
    // Relative to the run's storm centre, which is already moved.
    assert_eq!(cfg.source.position, [-4000.0, -1000.0, 700.0]);
    assert_eq!(cfg.duration, 540.0);
    assert_ne!(cfg.seed, spec.release_config(0, 0).seed);
}

#[test]
fn ice_nuclei_on_the_grid_match_the_run_summary() {
    let spec = small(vec![release(0.0)], 1800.0);
    let field = spec.run_all().unwrap();
    let last = field.members[0].frames.last().unwrap();
    assert_eq!(last.outside_g, 0.0);
    let on_grid = sum(&last.cells, 3) * spec.grid.cell_m * spec.grid.cell_m;
    let mut sim = Sim::new(spec.release_config(0, 0)).unwrap();
    sim.run();
    let agi = sim.summary().v1.unwrap().agi.unwrap();
    let total = agi.ice_nuclei.unwrap().total;
    assert!(total > 0.0);
    assert!((on_grid / total - 1.0).abs() < 1e-5, "{on_grid} vs {total}");
    // Activated mass under each scheme: the summary's fraction of the emitted mass.
    let area = spec.grid.cell_m * spec.grid.cell_m;
    for (field, frac) in [(4, agi.activated_total.o24), (5, agi.activated_total.m25)] {
        let got = sum(&last.cells, field) * area;
        let want = frac * last.emitted_g;
        assert!(
            want > 0.0 && (got / want - 1.0).abs() < 1e-5,
            "field {field}: {got} vs {want}"
        );
    }
}

#[test]
fn hygroscopic_particle_columns_follow_the_flare_number() {
    let mut spec = small(vec![release(0.0)], 600.0);
    let h: Config = Config::from_json(HYGRO).unwrap();
    spec.base.source = h.source.clone();
    spec.releases[0].mass_g = h.source.mass_g;
    spec.releases[0].burn_duration = h.source.burn_duration;
    spec.validate().unwrap();
    let field = spec.run_all().unwrap();
    assert_eq!(field.agent, Agent::Hygroscopic);
    assert_eq!(
        &field.cell_fields[field.cell_fields.len() - 2..],
        ["particles_m2", "particles_peak_per_cm3"]
    );
    let ppg = flares::find(h.source.flare.as_deref().unwrap())
        .unwrap()
        .particles_per_g
        .unwrap();
    for f in &field.members[0].frames {
        for c in &f.cells {
            assert!((f64::from(c[10]) / (f64::from(c[2]) * ppg) - 1.0).abs() < 1e-6);
            // The densest layer holds at most the column: peak per cm³ times the layer
            // depth in cm is at most the column per cm².
            let layer_cm = spec.layer() * 100.0;
            assert!(f64::from(c[11]) * layer_cm <= f64::from(c[10]) / 1e4 * (1.0 + 1e-5));
            // No AgI, so no ice nuclei.
            assert_eq!(c[5], 0.0);
        }
    }
}

#[test]
fn wind_and_release_offsets() {
    let cfg = DoseSpec::from_json(SPEC).unwrap().base;
    let p = Perturbations {
        wind_offset_m_s: Some(3.0),
        release_offset_m: Some([200.0, 50.0]),
        ..Perturbations::default()
    };
    let mut rms = 0.0;
    for m in 0..200 {
        let (c, d) = perturb_member(&cfg, &p, m);
        let [du, dv] = d.wind_offset_m_s;
        assert!(du.hypot(dv) <= 3.0);
        rms += du * du + dv * dv;
        // Every level moves by the same vector; the storm motion does not.
        for (a, b) in c.wind.iter().zip(&cfg.wind) {
            assert!((a.u - b.u - du).abs() < 1e-12 && (a.v - b.v - dv).abs() < 1e-12);
        }
        assert_eq!(c.storm.motion, cfg.storm.motion);
        let [ox, oy, oz] = d.release_offset_m;
        assert!(ox.hypot(oy) <= 200.0 && oz.abs() <= 50.0);
        assert_eq!((d.w_max, d.wind), (1.0, 1.0));
    }
    // Uniform in a disc of radius r: rms r/√2 = 2.12 m/s.
    let rms = (rms / 200.0_f64).sqrt();
    assert!((rms - 3.0 / 2f64.sqrt()).abs() < 0.15, "{rms}");
    // The release offset moves a dose release.
    let mut spec = small(vec![release(0.0)], 600.0);
    spec.perturb = p;
    let (_, d) = perturb_member(&spec.base, &spec.perturb, 0);
    let pos = spec.release_config(0, 0).source.position;
    let o = d.release_offset_m;
    assert_eq!(pos, [-4000.0 + o[0], -1000.0 + o[1], 700.0 + o[2]]);
}

#[test]
fn invalid_specs_are_refused() {
    let ok = small(vec![release(0.0)], 600.0);
    let refuse = |f: &dyn Fn(&mut DoseSpec), what: &str| {
        let mut s = ok.clone();
        f(&mut s);
        assert!(s.validate().is_err(), "{what} accepted");
    };
    refuse(&|s| s.releases.clear(), "no releases");
    refuse(&|s| s.releases[0].t_s = 1.0, "start between steps");
    refuse(&|s| s.releases[0].t_s = 600.0, "start at the end");
    refuse(&|s| s.releases[0].mass_g = 150.0, "not a whole flare");
    refuse(&|s| s.output_every_s = 3.0, "output between steps");
    refuse(&|s| s.grid.half_width_m = 1e6, "grid too wide");
    refuse(&|s| s.members = 0, "no members");
    refuse(
        &|s| s.perturb.wind_offset_m_s = Some(-1.0),
        "negative wind offset",
    );
}

#[test]
fn committed_examples_are_current() {
    for (spec, field, path) in [
        (SPEC, FIELD, "examples/dose/dose-v1-wk82.dose.json"),
        (
            include_str!("../../../examples/dose-v1-maf-20250804-hrrr.json"),
            include_str!("../../../examples/dose/dose-v1-maf-20250804-hrrr.dose.json"),
            "examples/dose/dose-v1-maf-20250804-hrrr.dose.json",
        ),
        // The research view's several-flares field of the steady updraft.
        (
            include_str!("../../../examples/several-flares-v1-wk82.json"),
            include_str!("../../../examples/dose/several-flares-v1-wk82.dose.json"),
            "examples/dose/several-flares-v1-wk82.dose.json",
        ),
    ] {
        let spec = DoseSpec::from_json(spec).unwrap();
        let field: DoseField = serde_json::from_str(field).unwrap();
        assert_eq!(field.format, DOSE_FORMAT);
        assert_eq!(
            field.spec, spec,
            "{path} was built from a different spec: regenerate it"
        );
        // Members are independent; recompute two and compare exactly.
        for m in [0, spec.members - 1] {
            assert_eq!(
                spec.run_member(m).unwrap(),
                field.members[m],
                "member {m} differs: regenerate {path}"
            );
        }
        assert_eq!(spec.assemble(field.members.clone()), field, "{path}");
    }
}

#[test]
fn one_deep_layer_makes_the_peak_the_column_mean() {
    // With a single layer deeper than the plume, the peak concentration is the column over
    // the layer depth.
    let mut spec = small(vec![release(0.0)], 1800.0);
    spec.layer_m = Some(1e5);
    spec.validate().unwrap();
    let field = spec.run_all().unwrap();
    let k = field
        .cell_fields
        .iter()
        .position(|f| f == "ice_nuclei_peak_per_l")
        .unwrap();
    let mut n = 0;
    for f in &field.members[0].frames {
        for c in &f.cells {
            let column = f64::from(c[5]);
            let peak = f64::from(c[2 + k]);
            assert!(
                (peak * 1e5 * 1e3 - column).abs() <= 1e-5 * column.max(1e-30),
                "{peak} vs {column}"
            );
            n += usize::from(column > 0.0);
        }
    }
    assert!(n > 0);
    // With 500 m layers, the densest layer holds at most the column and at least its share
    // of the 30 layers below 15 km.
    spec.layer_m = Some(500.0);
    let thin = spec.run_all().unwrap();
    for (f, g) in field.members[0].frames.iter().zip(&thin.members[0].frames) {
        for (c, d) in f.cells.iter().zip(&g.cells) {
            let (layer, column) = (f64::from(d[2 + k]) * 500.0, f64::from(c[2 + k]) * 1e5);
            assert!(layer <= column * (1.0 + 1e-5) && layer * 30.0 >= column * (1.0 - 1e-5));
        }
    }
}
