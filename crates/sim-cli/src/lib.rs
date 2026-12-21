//! Native parallel execution for `sim-core` sweeps.

use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Mutex,
};

use sim_core::{
    dose::MemberDose,
    recommend::Job,
    sweep::{metrics_of, ResponseMap, RunMetrics},
    Case, ConfigError, DoseField, DoseSpec, Recommendation, Sim, SweepSpec,
};

/// Compute a sweep on `threads` worker threads. Each run is seeded from its point and
/// member alone, so the map is identical for any thread count (tested). `progress` is
/// called with the number of finished runs.
pub fn run_sweep(
    spec: &SweepSpec,
    threads: usize,
    progress: impl Fn(usize) + Sync,
) -> Result<ResponseMap, ConfigError> {
    let nm = spec.members;
    let total = spec.n_points() * nm;
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Result<RunMetrics, ConfigError>>>> =
        Mutex::new((0..total).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..threads.clamp(1, total.max(1)) {
            s.spawn(|| loop {
                let k = next.fetch_add(1, Ordering::Relaxed);
                if k >= total {
                    break;
                }
                let r = spec.run(k / nm, k % nm);
                results.lock().expect("no poisoned lock")[k] = Some(r);
                progress(done.fetch_add(1, Ordering::Relaxed) + 1);
            });
        }
    });
    let results: Vec<RunMetrics> = results
        .into_inner()
        .expect("no poisoned lock")
        .into_iter()
        .map(|r| r.expect("every run executed"))
        .collect::<Result<_, _>>()?;
    spec.assemble(&results)
}

/// Compute a dose field with its members spread over `threads` worker threads. Each
/// member's runs are seeded from the member and release alone, so the file is identical
/// for any thread count (tested). `progress` is called with the number of finished members.
pub fn run_dose(
    spec: &DoseSpec,
    threads: usize,
    progress: impl Fn(usize) + Sync,
) -> Result<DoseField, ConfigError> {
    let total = spec.members;
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Result<MemberDose, ConfigError>>>> =
        Mutex::new((0..total).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..threads.clamp(1, total.max(1)) {
            s.spawn(|| loop {
                let m = next.fetch_add(1, Ordering::Relaxed);
                if m >= total {
                    break;
                }
                let r = spec.run_member(m);
                results.lock().expect("no poisoned lock")[m] = Some(r);
                progress(done.fetch_add(1, Ordering::Relaxed) + 1);
            });
        }
    });
    let members: Vec<MemberDose> = results
        .into_inner()
        .expect("no poisoned lock")
        .into_iter()
        .map(|r| r.expect("every member executed"))
        .collect::<Result<_, _>>()?;
    Ok(spec.assemble(members))
}

/// Apply `f` to `0..total` on `threads` worker threads and return the results in order.
fn par_map<T: Send>(
    total: usize,
    threads: usize,
    f: impl Fn(usize) -> T + Sync,
    progress: impl Fn(usize) + Sync,
) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<T>>> = Mutex::new((0..total).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..threads.clamp(1, total.max(1)) {
            s.spawn(|| loop {
                let k = next.fetch_add(1, Ordering::Relaxed);
                if k >= total {
                    break;
                }
                let r = f(k);
                results.lock().expect("no poisoned lock")[k] = Some(r);
                progress(done.fetch_add(1, Ordering::Relaxed) + 1);
            });
        }
    });
    results
        .into_inner()
        .expect("no poisoned lock")
        .into_iter()
        .map(|r| r.expect("every item executed"))
        .collect()
}

/// Compute a case's recommendation on `threads` worker threads: the search sweep, then
/// the comparison runs. Identical to [`Job::run`] for any thread count (tested).
/// `progress` is called with the share of work done.
pub fn run_recommendation(
    case: Case,
    threads: usize,
    progress: impl Fn(f64) + Sync,
) -> Result<Recommendation, ConfigError> {
    let mut job = Job::new(case)?;
    let search_total = job.search_total();
    let configs: Vec<_> = (0..search_total).map(|k| job.search_config(k)).collect();
    let results: Vec<RunMetrics> = par_map(
        search_total,
        threads,
        |k| {
            let mut sim = Sim::new(configs[k].clone())?;
            sim.run();
            Ok(metrics_of(&sim.summary()))
        },
        |d| progress(d as f64 / search_total as f64 * 0.9),
    )
    .into_iter()
    .collect::<Result<_, ConfigError>>()?;
    job.set_search(results)?;
    let configs = job.check_configs();
    let n = configs.len();
    let checks: Vec<RunMetrics> = par_map(
        n,
        threads,
        |k| {
            let mut sim = Sim::new(configs[k].clone())?;
            sim.run();
            Ok(metrics_of(&sim.summary()))
        },
        |d| progress(0.9 + 0.1 * d as f64 / n.max(1) as f64),
    )
    .into_iter()
    .collect::<Result<_, ConfigError>>()?;
    if n > 0 {
        job.set_checks(checks)?;
    }
    Ok(job.into_recommendation().expect("finished"))
}
