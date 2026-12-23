//! `bench`: time the original against the Blood port on the recorded inputs.
//!
//! A whole process is timed twice: once with one case, once with every case. The difference
//! is the cost of the calls themselves, with startup removed. Startup is reported separately
//! because it is usually the larger number for a short run.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::Result;
use serde::Serialize;

use crate::cli::{BenchArgs, Global, EXIT_PASS, EXIT_USAGE};
use crate::manifest::{Manifest, ResolvedWorker, WorkerKind};
use crate::model::{read_cases, Value};
use crate::scaffold::Paths;
use crate::toolchain;

/// The timing result.
#[derive(Debug, Clone, Serialize)]
pub struct BenchReport {
    pub cases: usize,
    pub rounds: u32,
    /// Milliseconds for one process to start and answer one case.
    pub original_startup_ms: f64,
    pub port_startup_ms: f64,
    /// Milliseconds for the calls themselves, startup removed.
    pub original_calls_ms: f64,
    pub port_calls_ms: f64,
    /// Microseconds per case, startup removed.
    pub original_per_case_us: f64,
    pub port_per_case_us: f64,
    /// `original / port` on the calls: above 1 means the port is faster.
    pub speedup: f64,
}

/// Implements `bench`.
pub fn run(global: &Global, args: &BenchArgs) -> Result<i32> {
    let dir = global.dir.as_deref().unwrap_or_else(|| Path::new("."));
    let manifest = match Manifest::load(dir) {
        Ok(manifest) => manifest,
        Err(err) => {
            eprintln!("error: {err:#}");
            return Ok(EXIT_USAGE);
        }
    };
    let worker = match ResolvedWorker::resolve(global, &manifest) {
        Ok(worker) => worker,
        Err(err) => {
            eprintln!("error: {err:#}");
            return Ok(EXIT_USAGE);
        }
    };
    if worker.config.kind == WorkerKind::Fake {
        eprintln!("error: the fake worker cannot benchmark");
        return Ok(EXIT_USAGE);
    }
    let paths = Paths::new(dir);
    let build = match toolchain::build(&worker, &paths) {
        Ok(build) => build,
        Err(err) => {
            eprintln!("error: {err:#}");
            return Ok(EXIT_USAGE);
        }
    };
    let Some(binary) = build.binary else {
        eprintln!("error: blood build failed");
        if !build.stderr.is_empty() {
            eprintln!("{}", build.stderr);
        }
        return Ok(EXIT_USAGE);
    };
    let cases = read_cases(&dir.join(crate::model::CASES_FILE)).unwrap_or_default();
    if cases.is_empty() {
        eprintln!("error: no recorded cases; run `record` first");
        return Ok(EXIT_USAGE);
    }
    let inputs: Vec<Vec<Value>> = cases.iter().map(|case| case.args.clone()).collect();
    let rounds = args.rounds.max(1);
    let one: Vec<Vec<Value>> = inputs.iter().take(1).cloned().collect();

    // Warm up both sides, so the first run does not pay for page faults.
    let _ = run_port(&binary, &inputs, &manifest);
    let _ = run_original(dir, &manifest, &inputs);

    let mut original_one = 0.0f64;
    let mut original_all = 0.0f64;
    let mut port_one = 0.0f64;
    let mut port_all = 0.0f64;
    for _ in 0..rounds {
        original_one += time(|| run_original(dir, &manifest, &one))?;
        original_all += time(|| run_original(dir, &manifest, &inputs))?;
        port_one += time(|| run_port(&binary, &one, &manifest))?;
        port_all += time(|| run_port(&binary, &inputs, &manifest))?;
    }
    let r = rounds as f64;
    let original_startup_ms = original_one / r;
    let port_startup_ms = port_one / r;
    let original_calls_ms = (original_all / r - original_startup_ms).max(0.0);
    let port_calls_ms = (port_all / r - port_startup_ms).max(0.0);
    let n = cases.len().saturating_sub(1).max(1) as f64;
    let original_per_case_us = original_calls_ms * 1000.0 / n;
    let port_per_case_us = port_calls_ms * 1000.0 / n;
    let speedup = if port_per_case_us > 0.0 {
        original_per_case_us / port_per_case_us
    } else {
        f64::INFINITY
    };

    let report = BenchReport {
        cases: cases.len(),
        rounds,
        original_startup_ms,
        port_startup_ms,
        original_calls_ms,
        port_calls_ms,
        original_per_case_us,
        port_per_case_us,
        speedup,
    };
    if global.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("cases:              {}", report.cases);
        println!("rounds:             {}", report.rounds);
        println!();
        println!("{:<12} {:>12} {:>12}", "", "original", "port");
        println!(
            "{:<12} {:>10.1} ms {:>10.1} ms",
            "startup", report.original_startup_ms, report.port_startup_ms
        );
        println!(
            "{:<12} {:>10.2} ms {:>10.2} ms",
            "all calls", report.original_calls_ms, report.port_calls_ms
        );
        println!(
            "{:<12} {:>10.2} us {:>10.2} us",
            "per case", report.original_per_case_us, report.port_per_case_us
        );
        println!();
        println!("speedup:            {:.2}x on the calls (startup excluded)", report.speedup);
        println!();
        println!("note: startup is a whole process; the calls are the difference between");
        println!("      one case and every case, so a short run is mostly startup.");
    }
    Ok(EXIT_PASS)
}

/// Times one run, failing when it fails.
fn time(run: impl FnOnce() -> Result<()>) -> Result<f64> {
    let start = Instant::now();
    run()?;
    Ok(start.elapsed().as_secs_f64() * 1000.0)
}

/// Runs the port binary over every input once.
fn run_port(binary: &Path, inputs: &[Vec<Value>], manifest: &Manifest) -> Result<()> {
    let timeout = crate::drivers::batch_timeout(Duration::from_secs(30), inputs.len().max(1));
    crate::drivers::run_harness(binary, inputs, manifest.sig.result(), timeout)?;
    Ok(())
}

/// Runs the original over every input once.
fn run_original(dir: &Path, manifest: &Manifest, inputs: &[Vec<Value>]) -> Result<()> {
    crate::drivers::evaluate(dir, manifest, inputs)?;
    Ok(())
}
