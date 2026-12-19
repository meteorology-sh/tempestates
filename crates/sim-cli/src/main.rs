//! `tempestates run <config.json>` prints the run summary as JSON.

use std::process::ExitCode;

use sim_core::{Config, Sim};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, path] if cmd == "run" => match run(path) {
            Ok(s) => {
                println!("{s}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("usage: tempestates run <config.json>");
            ExitCode::from(2)
        }
    }
}

fn run(path: &str) -> Result<String, Box<dyn std::error::Error>> {
    let text = std::fs::read_to_string(path)?;
    let mut sim = Sim::new(Config::from_json(&text)?)?;
    sim.run();
    Ok(serde_json::to_string_pretty(&sim.summary())?)
}
