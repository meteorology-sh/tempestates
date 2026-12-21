//! `data-prep`: observed and model data into the engine's inputs (offline).
//!
//! IGRA v2 files come from
//! <https://www.ncei.noaa.gov/data/integrated-global-radiosonde-archive/access/>
//! (`data-por/` or `data-y2d/` for soundings, `derived-por/` for NCEI's own diagnostics);
//! unzip them first. HRRR columns come from `scripts/hrrr-column.mjs`.

use std::process::ExitCode;

use data_prep::environment::{environment, Environment};
use data_prep::hrrr;
use data_prep::igra2::{parse, parse_derived, Derived, Sounding};
use data_prep::{
    build_case, build_config, engine_diagnostics, hydrostatic_check, BuildOptions, Release,
};

const USAGE: &str = "usage:
  data-prep igra2-list <data.txt> [--derived <drvd.txt>] [--hour HH] [--months 6,7,8]
      one line per sounding: levels, surface pressure, the engine's cloud base and CAPE,
      0-6 km shear, the hydrostatic check, and NCEI's LCL, CAPE and LNB if --derived
  data-prep igra2-extract <data.txt> --at YYYY-MM-DDTHH
      the raw records of one sounding (a test fixture, or a file to keep beside a config)
  data-prep igra2-config <data.txt> --at YYYY-MM-DDTHH --template <config.json>
      [--max-z-m 16000] [--top-m M] [--motion mean-0-6km|U,V] [--release texas-cloud-base]
      [--set path.to.key=JSON ...] [-o out.json]
      a configuration: the template with the observed sounding and wind
      With --case <case.json> [--name TEXT] instead of --template: an operator case for the
      page and `tempestates recommend`, from the case template's settings, with the ground
      elevation from the sounding and the cell motion from --motion (default mean-0-6km)
  data-prep hrrr-config <column.tsv> --template <config.json> [same options as igra2-config, no --at]
      the same from an HRRR model column (scripts/hrrr-column.mjs); --case works the same
  data-prep hrrr-show <column.tsv> [--max-z-m 16000]
      what the column gives: levels, the engine's cloud base and CAPE, and HRRR's own";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("igra2-list") if args.len() >= 2 => list(&args[1..]),
        Some("igra2-extract") if args.len() >= 2 => extract(&args[1..]),
        Some("igra2-config") if args.len() >= 2 => config(&args[1..]),
        Some("hrrr-config") if args.len() >= 2 => hrrr_config(&args[1..]),
        Some("hrrr-show") if args.len() >= 2 => hrrr_show(&args[1..]),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

type Res = Result<(), Box<dyn std::error::Error>>;

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn soundings(path: &str) -> Result<Vec<Sounding>, Box<dyn std::error::Error>> {
    Ok(parse(&std::fs::read_to_string(path)?)?)
}

fn one(path: &str, at: &str) -> Result<Sounding, Box<dyn std::error::Error>> {
    soundings(path)?
        .into_iter()
        .find(|s| s.header.key() == at)
        .ok_or_else(|| format!("no sounding {at} in {path}").into())
}

fn list(args: &[String]) -> Res {
    let all = soundings(&args[0])?;
    let derived: Vec<Derived> = match flag(args, "--derived") {
        Some(p) => parse_derived(&std::fs::read_to_string(p)?)?,
        None => Vec::new(),
    };
    let hour: Option<u32> = flag(args, "--hour").map(str::parse).transpose()?;
    let months: Option<Vec<u32>> = flag(args, "--months")
        .map(|m| m.split(',').map(str::parse).collect())
        .transpose()?;
    println!("sounding        levels  sfc_hPa  top_m  cloud_base_m  CAPE_J/kg  shear06_m/s  max_dp_hPa | NCEI: LCL_m  CAPE  LNB_m");
    for s in &all {
        let h = &s.header;
        if hour.is_some_and(|x| x != h.hour)
            || months.as_ref().is_some_and(|m| !m.contains(&h.month))
        {
            continue;
        }
        let env = match environment(s, 16000.0) {
            Ok(e) if e.sounding.len() >= 2 && e.wind.len() >= 2 => e,
            Ok(_) => {
                println!("{}  (too few usable levels)", h.key());
                continue;
            }
            Err(e) => {
                println!("{}  ({e})", h.key());
                continue;
            }
        };
        let (cb, cape) = engine_diagnostics(&env);
        let top = env.sounding.last().map_or(0.0, |l| l.z);
        let ncei = derived.iter().find(|d| d.key == h.key());
        let f = |x: Option<f64>| x.map_or("-".to_string(), |v| format!("{v:.0}"));
        println!(
            "{}  {:6}  {:7.1}  {:5.0}  {:12.0}  {:9.0}  {:11.1}  {:10.2} | {:>9}  {:>5}  {:>5}",
            h.key(),
            s.levels.len(),
            env.surface_pressure_hpa,
            top,
            cb,
            cape,
            env.bulk_shear(0.0, 6000.0),
            hydrostatic_check(&env),
            f(ncei.and_then(|d| d.lcl_hgt_m)),
            f(ncei.and_then(|d| d.cape_j_kg)),
            f(ncei.and_then(|d| d.lnb_hgt_m)),
        );
    }
    Ok(())
}

fn extract(args: &[String]) -> Res {
    let at = flag(args, "--at").ok_or("--at YYYY-MM-DDTHH is required")?;
    let text = std::fs::read_to_string(&args[0])?;
    let mut inside = false;
    let mut found = false;
    for line in text.lines() {
        if line.starts_with('#') {
            inside = parse(line)?.first().is_some_and(|s| s.header.key() == at);
            found |= inside;
        }
        if inside {
            println!("{line}");
        }
    }
    if !found {
        return Err(format!("no sounding {at} in {}", args[0]).into());
    }
    Ok(())
}

fn config(args: &[String]) -> Res {
    let at = flag(args, "--at").ok_or("--at YYYY-MM-DDTHH is required")?;
    let max_z: f64 = flag(args, "--max-z-m").unwrap_or("16000").parse()?;
    let s = one(&args[0], at)?;
    let env = environment(&s, max_z)?;
    let h = &s.header;
    let reltime = h.reltime.map_or("release time missing".to_string(), |t| {
        format!("released {t:04} UTC")
    });
    let source = format!(
        "observed: IGRA v2 radiosonde {} ({:.4} {}, {:.4} {}, {:.0} m), {:04}-{:02}-{:02} {:02} UTC ({reltime}); \
         {} of {} levels kept up to {max_z:.0} m above ground; {} heights filled hypsometrically",
        h.id,
        h.lat.abs(),
        if h.lat < 0.0 { "S" } else { "N" },
        h.lon.abs(),
        if h.lon < 0.0 { "W" } else { "E" },
        env.surface_gph_m,
        h.year,
        h.month,
        h.day,
        h.hour,
        env.sounding.len(),
        s.levels.len(),
        env.heights_filled
    );
    write_config(args, &env, source, &h.key())
}

fn hrrr_column(path: &str) -> Result<hrrr::Column, Box<dyn std::error::Error>> {
    Ok(hrrr::parse(&std::fs::read_to_string(path)?)?)
}

fn hrrr_config(args: &[String]) -> Res {
    let max_z: f64 = flag(args, "--max-z-m").unwrap_or("16000").parse()?;
    let c = hrrr_column(&args[0])?;
    let env = hrrr::environment(&c, max_z)?;
    let source = hrrr::source_note(&c, &env, max_z);
    write_config(args, &env, source, &format!("HRRR valid {}", c.valid()))
}

fn hrrr_show(args: &[String]) -> Res {
    let max_z: f64 = flag(args, "--max-z-m").unwrap_or("16000").parse()?;
    let c = hrrr_column(&args[0])?;
    let env = hrrr::environment(&c, max_z)?;
    let (cb, cape) = engine_diagnostics(&env);
    let d = c.diagnostics();
    let f = |x: Option<f64>| x.map_or("-".to_string(), |v| format!("{v:.0}"));
    let agl = |x: Option<f64>| f(x.map(|z| z - env.surface_gph_m));
    println!("{}", hrrr::source_note(&c, &env, max_z));
    println!(
        "engine: cloud base {cb:.0} m, CAPE {cape:.0} J/kg, 0-6 km shear {:.1} m/s, 0-6 km mean wind {:.2}, {:.2} m/s; hydrostatic check {:.2} hPa",
        env.bulk_shear(0.0, 6000.0),
        env.mean_wind(0.0, 6000.0).0,
        env.mean_wind(0.0, 6000.0).1,
        hydrostatic_check(&env)
    );
    println!(
        "HRRR: CAPE {} J/kg; LCL {} m and EL {} m above the model surface (stored as heights above sea level)",
        f(d.cape_j_kg),
        agl(d.lcl_gph_m),
        agl(d.el_gph_m)
    );
    println!("z_m      t_c     td_c    p_hPa");
    for (l, p) in env.sounding.iter().zip(&env.sounding_p_hpa) {
        println!("{:7.1}  {:6.2}  {:6.2}  {:7.2}", l.z, l.t_c, l.td_c, p);
    }
    Ok(())
}

fn write_config(args: &[String], env: &Environment, source: String, label: &str) -> Res {
    let case_template = flag(args, "--case")
        .map(std::fs::read_to_string)
        .transpose()?;
    let template = match (&case_template, flag(args, "--template")) {
        (_, Some(t)) => std::fs::read_to_string(t)?,
        (Some(c), None) => {
            let v: serde_json::Value = serde_json::from_str(c)?;
            v["base"].to_string()
        }
        (None, None) => return Err("--template or --case is required".into()),
    };
    let motion_flag = flag(args, "--motion").or(case_template.as_ref().map(|_| "mean-0-6km"));
    let motion = match motion_flag {
        None => None,
        Some("mean-0-6km") => {
            let (u, v) = env.mean_wind(0.0, 6000.0);
            Some([(u * 100.0).round() / 100.0, (v * 100.0).round() / 100.0])
        }
        Some(uv) => {
            let p: Vec<f64> = uv.split(',').map(str::parse).collect::<Result<_, _>>()?;
            if p.len() != 2 {
                return Err("--motion is mean-0-6km or U,V".into());
            }
            Some([p[0], p[1]])
        }
    };
    let release = match flag(args, "--release") {
        None => Release::Template,
        Some("texas-cloud-base") => Release::TexasCloudBase,
        Some(other) => return Err(format!("unknown --release {other}").into()),
    };
    let mut set = Vec::new();
    for (i, a) in args.iter().enumerate() {
        if a == "--set" {
            let kv = args.get(i + 1).ok_or("--set needs path=JSON")?;
            let (k, v) = kv.split_once('=').ok_or("--set needs path=JSON")?;
            set.push((k.to_string(), v.to_string()));
        }
    }
    let opts = BuildOptions {
        set,
        motion,
        top_m: flag(args, "--top-m").map(str::parse).transpose()?,
        release,
        source,
    };
    let text = build_config(&template, env, &opts)?;
    let (cb, cape) = engine_diagnostics(env);
    eprintln!(
        "{label}: {} sounding and {} wind levels; cloud base {cb:.0} m, CAPE {cape:.0} J/kg, 0-6 km shear {:.1} m/s; \
         hydrostatic check {:.2} hPa; left out: {} without humidity, {} without wind, {} not rising, {} height-only, {} below the surface",
        env.sounding.len(),
        env.wind.len(),
        env.bulk_shear(0.0, 6000.0),
        hydrostatic_check(env),
        env.no_humidity,
        env.no_wind,
        env.not_rising,
        env.height_only,
        env.below_surface
    );
    let text = match &case_template {
        Some(c) => {
            let name = flag(args, "--name").unwrap_or(label);
            eprintln!(
                "case: ground elevation {:.0} m, cell motion {:?} m/s (set the radar motion on the page)",
                env.surface_gph_m,
                motion.unwrap_or_default()
            );
            build_case(c, &text, env.surface_gph_m, name)?
        }
        None => text,
    };
    match flag(args, "-o") {
        Some(p) => std::fs::write(p, text)?,
        None => print!("{text}"),
    }
    Ok(())
}
