//! Native parallel execution for `sim-core` sweeps.

use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Mutex,
};

use sim_core::{
    dose::MemberDose,
    sweep::{ResponseMap, RunMetrics},
    ConfigError, DoseField, DoseSpec, SweepSpec,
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
