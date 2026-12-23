//! `fuzz`: fresh inputs through both sides, beyond the recording.

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use anyhow::Result;

use crate::cli::{FuzzArgs, Global, EXIT_FAIL, EXIT_PASS, EXIT_USAGE};
use crate::manifest::{Manifest, ResolvedWorker, WorkerKind};
use crate::model::{read_cases, Value};
use crate::scaffold::Paths;
use crate::{domain, drivers, toolchain};

/// Implements `fuzz`.
pub fn run(global: &Global, args: &FuzzArgs) -> Result<i32> {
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
        eprintln!("error: the fake worker cannot fuzz a Blood port");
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
        return Ok(EXIT_FAIL);
    };

    let recorded: HashSet<Vec<Value>> = read_cases(&dir.join(crate::model::CASES_FILE))
        .unwrap_or_default()
        .into_iter()
        .map(|case| case.args)
        .collect();
    let seed = args.seed.unwrap_or_else(domain::random_seed);
    let inputs = domain::held_out_inputs(&manifest.sig, args.count, seed, &recorded);
    let timeout = drivers::batch_timeout(Duration::from_secs(30), inputs.len().max(1));
    let port_run = drivers::run_harness(&binary, &inputs, manifest.sig.result(), timeout)?;
    let original = match drivers::evaluate(dir, &manifest, &inputs) {
        Ok(cases) => cases,
        Err(err) => {
            eprintln!("error: the original failed: {err:#}");
            return Ok(EXIT_FAIL);
        }
    };

    let mut matched = 0usize;
    let mut mismatches = Vec::new();
    for ((input, port), case) in inputs
        .iter()
        .zip(port_run.outcomes.iter())
        .zip(original.iter())
    {
        if port.matches(&case.outcome) {
            matched += 1;
        } else if mismatches.len() < args.show {
            mismatches.push(serde_json::json!({
                "args": input,
                "expected": drivers::describe_outcome(&case.outcome),
                "actual": drivers::describe_port_outcome(port.clone()),
            }));
        }
    }
    let ok = matched == inputs.len();
    if global.json {
        println!(
            "{}",
            serde_json::json!({
                "ok": ok,
                "total": inputs.len(),
                "matched": matched,
                "seed": seed,
                "mismatches": mismatches,
            })
        );
    } else {
        println!(
            "fuzz: {matched}/{} fresh inputs match (seed {seed})",
            inputs.len()
        );
        for mismatch in &mismatches {
            println!(
                "  {}({}) expected {}, got {}",
                manifest.func,
                mismatch["args"],
                mismatch["expected"].as_str().unwrap_or(""),
                mismatch["actual"].as_str().unwrap_or("")
            );
        }
    }
    Ok(if ok { EXIT_PASS } else { EXIT_FAIL })
}
