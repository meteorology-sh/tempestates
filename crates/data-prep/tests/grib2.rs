//! The GRIB2 reader against ECMWF eccodes on a real HRRR record.

use data_prep::grib2::{messages, needed_len, Message};
use data_prep::hrrr::{self, ColumnBuilder};

const RECORD: &[u8] = include_bytes!("data/hrrr-2025080400-f00-dpt125.grib2");

fn rows(text: &str) -> Vec<Vec<f64>> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| l.split('\t').map(|x| x.parse().unwrap()).collect())
        .collect()
}

#[test]
fn reads_the_hrrr_grid() {
    let m = &messages(RECORD).unwrap()[0];
    let g = m.grid;
    assert_eq!((g.nx, g.ny), (1799, 1059));
    assert_eq!((g.lov_deg, g.latin1_deg, g.latin2_deg), (262.5, 38.5, 38.5));
    assert_eq!((g.dx_m, g.dy_m), (3000.0, 3000.0));
    assert_eq!(g.radius_m, 6_371_229.0);
    assert!(g.uv_relative_to_grid);
    assert_eq!((m.discipline, m.category, m.number), (0, 0, 6), "dew point");
    assert_eq!((m.surface_type, m.surface_value), (100, 12500.0), "125 hPa");
    assert_eq!(m.n_points, 1799 * 1059);
    // The first grid point, as the file states it.
    let (lat, lon) = g.point(0, 0);
    assert!((lat - g.la1_deg).abs() < 1e-9 && (lon + 360.0 - g.lo1_deg).abs() < 1e-9);
}

#[test]
fn values_match_eccodes() {
    let m = Message::read(RECORD).unwrap();
    let pts = rows(include_str!("data/hrrr-2025080400-f00-dpt125-points.tsv"));
    assert!(pts.len() > 50);
    let mut varied = 0;
    for p in &pts {
        let v = m.value_at(p[0] as usize).unwrap().unwrap();
        assert_eq!(hrrr::g9(v), hrrr::g9(p[1]), "index {}", p[0]);
        varied += usize::from(p[1] > 192.2);
    }
    assert!(varied >= 40, "the points cover values away from the floor");
}

#[test]
fn nearest_point_matches_eccodes() {
    let g = Message::read(RECORD).unwrap().grid;
    for p in rows(include_str!("data/hrrr-nearest-points.tsv")) {
        let (index, (lat, lon), d) = g.nearest(p[0], p[1]).unwrap();
        assert_eq!(index, p[2] as usize, "{p:?}");
        assert!((lat - p[3]).abs() <= 0.005 + 1e-9, "{p:?}: {lat}");
        assert!((lon + 360.0 - p[4]).abs() <= 0.005 + 1e-9, "{p:?}: {lon}");
        assert!((d - p[5]).abs() <= 0.005 + 1e-9, "{p:?}: {d}");
    }
    assert!(g.nearest(10.0, -150.0).is_none(), "outside the grid");
}

#[test]
fn a_prefix_reads_the_same_value() {
    let full = Message::read(RECORD).unwrap();
    for index in [0usize, 105241, 520662, 1051302, 1905140] {
        // Ask as the page does: start short and grow until the answer holds.
        let mut len = 4096;
        let mut asks = 0;
        loop {
            let need = needed_len(&RECORD[..len.min(RECORD.len())], index).unwrap();
            asks += 1;
            if need <= len {
                break;
            }
            len = need;
        }
        assert!(asks <= 3, "index {index}: {asks} asks");
        let len = len.min(RECORD.len());
        let part = Message::read(&RECORD[..len]).unwrap();
        assert_eq!(part.value_at(index).unwrap(), full.value_at(index).unwrap());
        // One octet fewer is not enough once the values need any.
        if len < RECORD.len() && len > 1000 {
            let short = Message::read(&RECORD[..len - 1]).unwrap();
            assert!(
                short.value_at(index).is_err()
                    || short.value_at(index).unwrap() == full.value_at(index).unwrap()
            );
        }
        if index == 0 {
            assert!(
                len < RECORD.len() * 9 / 10,
                "the first point needs {len} bytes"
            );
        }
        if index == 520662 {
            assert!(
                len < RECORD.len(),
                "Midland needs {len} of {} bytes",
                RECORD.len()
            );
        }
    }
}

#[test]
fn column_builder_writes_what_the_column_script_writes() {
    let mut b = ColumnBuilder::new(
        "https://noaa-hrrr-bdp-pds.s3.amazonaws.com/hrrr.20250804/conus/hrrr.t00z.wrfprsf00.grib2",
        "2025-08-04T00",
        0,
        31.9425,
        -102.1891,
    );
    b.add(80, "DPT", "125 mb", RECORD).unwrap();
    let text = b.tsv().unwrap();
    let fixture = include_str!("data/hrrr-2025080400-f00-midland.tsv");
    // Header lines as the script wrote them.
    for line in text.lines().take(7) {
        assert!(fixture.lines().any(|l| l == line), "{line}");
    }
    let row = text.lines().nth(7).unwrap();
    assert!(fixture.lines().any(|l| l == row), "{row}");
    assert!(
        b.add(81, "RH", "125 mb", RECORD).is_err(),
        "not a column record"
    );

    // The page's way: ask with a short prefix and grow it.
    let mut b = ColumnBuilder::new("u", "2025-08-04T00", 0, 31.9425, -102.1891);
    let mut have = 16;
    loop {
        let need = b.needed(&RECORD[..have]).unwrap();
        if need <= have {
            break;
        }
        have = need;
    }
    assert!(have < RECORD.len());
    assert_eq!(b.index(), Some(520662));
    b.add(80, "DPT", "125 mb", &RECORD[..have]).unwrap();
    assert!(b
        .tsv()
        .unwrap()
        .ends_with("dpt\tisobaricInhPa\t125\t192.124786\n"));
}

#[test]
fn case_from_a_column_matches_the_committed_example() {
    // The committed HRRR example case was written from the fixture column with the
    // radiosonde case as template, then given the radiosonde case's motion, ground
    // elevation and updraft position so the two answers compare. Everything else matches.
    let template = include_str!("../../../examples/cases/maf-20250804.case.json");
    let mut want: serde_json::Value = serde_json::from_str(include_str!(
        "../../../examples/cases/maf-20250804-hrrr.case.json"
    ))
    .unwrap();
    let name = want["name"].as_str().unwrap().to_string();
    let got = data_prep::case_from_hrrr(
        template,
        include_str!("data/hrrr-2025080400-f00-midland.tsv"),
        &name,
    )
    .unwrap();
    let mut got: serde_json::Value = serde_json::from_str(&got).unwrap();
    assert_eq!(got["ground_elevation_m"], 873.5, "the model surface");
    assert_eq!(
        got["cell"]["motion_m_s"],
        serde_json::json!([4.69, -4.38]),
        "mean 0-6 km wind"
    );
    assert_eq!(got["base"]["storm"]["motion"], got["cell"]["motion_m_s"]);
    assert!(
        got["cell"].get("position").is_none(),
        "the template's position is dropped"
    );
    for v in [&mut got, &mut want] {
        v["ground_elevation_m"] = serde_json::json!(0);
        v["cell"]["motion_m_s"] = serde_json::json!(0);
        v["base"]["storm"]["motion"] = serde_json::json!(0);
        v["cell"].as_object_mut().unwrap().remove("position");
    }
    assert_eq!(got, want);
}

#[test]
fn a_sounding_with_no_cape_says_so() {
    // Midland, 2026-12-21 19 UTC (HRRR 1 h forecast, read by the page's reader): CAPE 0.
    let template = include_str!("../../../examples/cases/maf-20250804.case.json");
    let mut case: serde_json::Value = serde_json::from_str(
        &data_prep::case_from_hrrr(
            template,
            include_str!("data/hrrr-2026122118-f01-midland.tsv"),
            "winter",
        )
        .unwrap(),
    )
    .unwrap();
    case["search"] = serde_json::json!({
        "ahead_m": 3000, "behind_m": 3000, "side_m": 3000, "spacing_m": 1500,
        "levels": 2, "members": 3, "particles": 60, "check_particles": 120
    });
    let case = sim_core::Case::from_json(&case.to_string()).unwrap();
    let r = sim_core::recommend::Job::new(case).unwrap().run().unwrap();
    assert_eq!(r.setting.cape_j_kg, Some(0.0));
    assert_eq!(r.text.decision, "Go");
    assert!(
        r.text.reason.contains("CAPE in this sounding is 0 J/kg"),
        "{}",
        r.text.reason
    );
}

#[test]
fn an_elevated_storm_is_searched_from_its_inflow_height() {
    // Near Austin, 2026-12-13 21 UTC (HRRR analysis): cool air at the ground under a warm,
    // moist layer; a storm here feeds from above that layer. Two dew points above the
    // temperature are capped at it.
    let template = include_str!("../../../examples/cases/maf-20250804.case.json");
    let mut case: serde_json::Value = serde_json::from_str(
        &data_prep::case_from_hrrr(
            template,
            include_str!("data/hrrr-2026121321-f00-austin.tsv"),
            "elevated",
        )
        .unwrap(),
    )
    .unwrap();
    assert!(case["base"]["thermo"]["source"]
        .as_str()
        .unwrap()
        .ends_with("2 dew points above the temperature set to it"));
    case["search"] = serde_json::json!({
        "ahead_m": 3000, "behind_m": 3000, "side_m": 3000, "spacing_m": 1500,
        "levels": 2, "members": 3, "particles": 60, "check_particles": 120
    });
    let case = sim_core::Case::from_json(&case.to_string()).unwrap();
    let r = sim_core::recommend::Job::new(case).unwrap().run().unwrap();
    let e = r.setting.elevated.as_ref().expect("elevated");
    assert_eq!(e.from_agl_m, 1300.0);
    assert!(
        e.cape_j_kg > 500.0 && e.cape_j_kg < 800.0,
        "{}",
        e.cape_j_kg
    );
    // The search used the elevated parcel: its CAPE, a cloud base above the inflow height,
    // and no release below it.
    assert_eq!(r.case.base.storm.base, Some(1300.0));
    assert!((r.setting.cape_j_kg.unwrap() - e.cape_j_kg).abs() <= 0.5);
    assert!(
        r.setting.cloud_base_agl_m >= 1300.0,
        "{}",
        r.setting.cloud_base_agl_m
    );
    assert!(r.grid.z.iter().all(|&z| z >= 1300.0), "{:?}", r.grid.z);
    assert!(
        r.text
            .reason
            .starts_with("This storm feeds from about 4,270 ft"),
        "{}",
        r.text.reason
    );
}
