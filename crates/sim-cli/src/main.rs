//! Native runner.
//!
//! `tempestates run <config.json>` prints the run summary as JSON.
//! `tempestates droplets <config.json> [flare κ]` runs a salt flare and prints the droplets
//! at cloud base with and without it (docs/ARCHITECTURE.md, "Salt droplets").
//! `tempestates sweep <spec.json> [-o map.json] [-j threads]` computes a release-position
//! response map on all cores and writes it as JSON (to stdout without `-o`).
//! `tempestates dose <spec.json> [-o dose.json] [-j threads]` computes the dose field of a
//! burn sequence for the attribution epic (docs/ARCHITECTURE.md, "Dose field").
//! `tempestates recommend <case.json> [-o recommendation.json] [-j threads]` prints where
//! and when to light a flare under one cell (docs/EPIC-SIMPLIFY.md), and writes the full
//! recommendation as JSON with `-o`.

use std::process::ExitCode;

use sim_cli::{run_dose, run_recommendation, run_sweep};
use sim_core::{droplet::FLARE_KAPPA, Case, Config, DoseSpec, Sim, SweepSpec};

const USAGE: &str = "usage:
  tempestates run <config.json>
  tempestates droplets <config.json> [flare κ, 0.6 by default]
  tempestates sweep <spec.json> [-o map.json] [-j threads]
  tempestates dose <spec.json> [-o dose.json] [-j threads]
  tempestates recommend <case.json> [-o recommendation.json] [-j threads]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("run") if args.len() == 2 => run(&args[1]),
        Some("droplets") if matches!(args.len(), 2 | 3) => droplets(&args[1], args.get(2)),
        Some("sweep") if args.len() >= 2 => sweep(&args[1..]),
        Some("dose") if args.len() >= 2 => dose(&args[1..]),
        Some("recommend") if args.len() >= 2 => recommend(&args[1..]),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let text = std::fs::read_to_string(path)?;
    let mut sim = Sim::new(Config::from_json(&text)?)?;
    sim.run();
    println!("{}", serde_json::to_string_pretty(&sim.summary())?);
    Ok(())
}

fn droplets(path: &str, kappa: Option<&String>) -> Result<(), Box<dyn std::error::Error>> {
    let kappa = kappa.map_or(Ok(FLARE_KAPPA), |k| k.parse())?;
    if !(0.2..=2.0).contains(&kappa) {
        return Err("the flare κ must be 0.2 to 2".into());
    }
    let mut sim = Sim::new(Config::from_json(&std::fs::read_to_string(path)?)?)?;
    sim.run();
    let d = sim.droplet_formation(kappa).ok_or(
        "needs a sounding, a background_ccn, a salt flare with a known particle number and \
         size distribution, and particles that entered the cloud",
    )?;
    println!("{}", serde_json::to_string_pretty(&d)?);
    Ok(())
}

fn sweep(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut path = None;
    let mut out = None;
    let mut threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" => out = Some(it.next().ok_or("-o needs a path")?.clone()),
            "-j" => threads = it.next().ok_or("-j needs a number")?.parse()?,
            _ if path.is_none() => path = Some(a.clone()),
            _ => return Err(format!("unexpected argument {a}\n{USAGE}").into()),
        }
    }
    let path = path.ok_or(USAGE)?;
    let spec = SweepSpec::from_json(&std::fs::read_to_string(&path)?)?;
    let total = spec.n_points() * spec.members;
    eprintln!(
        "sweep: {} points x {} members = {total} runs of {} particles on {threads} threads",
        spec.n_points(),
        spec.members,
        spec.base.particles
    );
    let started = std::time::Instant::now();
    let map = run_sweep(&spec, threads, |done| {
        if done % (total / 20).max(1) == 0 || done == total {
            eprintln!(
                "  {done}/{total} runs, {:.0} s",
                started.elapsed().as_secs_f64()
            );
        }
    })?;
    let json = serde_json::to_string(&map)? + "\n";
    match out {
        Some(o) => {
            std::fs::write(&o, json)?;
            eprintln!("wrote {o}");
        }
        None => print!("{json}"),
    }
    Ok(())
}

fn dose(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut path = None;
    let mut out = None;
    let mut threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" => out = Some(it.next().ok_or("-o needs a path")?.clone()),
            "-j" => threads = it.next().ok_or("-j needs a number")?.parse()?,
            _ if path.is_none() => path = Some(a.clone()),
            _ => return Err(format!("unexpected argument {a}\n{USAGE}").into()),
        }
    }
    let path = path.ok_or(USAGE)?;
    let spec = DoseSpec::from_json(&std::fs::read_to_string(&path)?)?;
    eprintln!(
        "dose: {} releases x {} members of {} particles on {threads} threads",
        spec.releases.len(),
        spec.members,
        spec.base.particles
    );
    let started = std::time::Instant::now();
    let field = run_dose(&spec, threads, |done| {
        eprintln!(
            "  {done}/{} members, {:.0} s",
            spec.members,
            started.elapsed().as_secs_f64()
        );
    })?;
    let json = serde_json::to_string(&field)? + "\n";
    match out {
        Some(o) => {
            std::fs::write(&o, json)?;
            eprintln!("wrote {o}");
        }
        None => print!("{json}"),
    }
    Ok(())
}

fn recommend(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut path = None;
    let mut out = None;
    let mut threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" => out = Some(it.next().ok_or("-o needs a path")?.clone()),
            "-j" => threads = it.next().ok_or("-j needs a number")?.parse()?,
            _ if path.is_none() => path = Some(a.clone()),
            _ => return Err(format!("unexpected argument {a}\n{USAGE}").into()),
        }
    }
    let path = path.ok_or(USAGE)?;
    let case = Case::from_json(&std::fs::read_to_string(&path)?)?;
    let started = std::time::Instant::now();
    let rec = run_recommendation(case, threads, |_| {})?;
    let t = &rec.text;
    println!("{}: {}", t.decision, t.reason);
    if rec.release.is_some() {
        println!("Plan:       {}", t.plan);
        println!("Where:      {}", t.location);
        println!("Altitude:   {}", t.altitude);
    }
    println!("When:       {}", t.when);
    if rec.release.is_some() {
        println!("Effect:     {}", t.effect);
        println!("Margin:     {}", t.margin);
    }
    if !t.compare.is_empty() {
        println!("Compare:    {}", t.compare);
    }
    if !t.confidence.is_empty() {
        println!("Confidence: {}", t.confidence);
    }
    println!("Basis:      {}", t.basis);
    eprintln!(
        "computed in {:.1} s on {threads} threads",
        started.elapsed().as_secs_f64()
    );
    if let Some(o) = out {
        std::fs::write(&o, serde_json::to_string(&rec)? + "\n")?;
        eprintln!("wrote {o}");
    }
    Ok(())
}
