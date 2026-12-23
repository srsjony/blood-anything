//! Record original function behavior into `cases.jsonl` and `blood-anything.lock`.

use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::Result;

use crate::cli::{Global, RecordArgs, EXIT_FAIL, EXIT_PASS, EXIT_USAGE};
use crate::manifest::{Lock, Manifest, LOCK_FILE};
use crate::model::{write_cases, CASES_FILE, OriginalOutcome, Value};
use crate::{domain, drivers};

/// Implements the `record` subcommand.
pub fn run(global: &Global, args: &RecordArgs) -> Result<i32> {
    run_with_timeout(global, args, drivers::DEFAULT_TIMEOUT)
}

/// Runs recording with an explicit base driver timeout.
pub fn run_with_timeout(global: &Global, args: &RecordArgs, base: Duration) -> Result<i32> {
    let dir = global.dir.as_deref().unwrap_or_else(|| Path::new("."));
    let manifest = match Manifest::load(dir) {
        Ok(manifest) => manifest,
        Err(err) => {
            eprintln!("error: {err:#}");
            return Ok(EXIT_USAGE);
        }
    };

    if !args.exhaustive && args.cases == 0 {
        eprintln!("error: --cases must be at least 1");
        return Ok(EXIT_USAGE);
    }
    if !args.exhaustive && u128::from(args.cases) > domain::EXHAUSTIVE_LIMIT {
        eprintln!("error: --cases must be at most {} (2^20)", domain::EXHAUSTIVE_LIMIT);
        return Ok(EXIT_USAGE);
    }

    let original_path = manifest.original_path(dir);
    let original_bytes = match fs::read(&original_path) {
        Ok(bytes) => bytes,
        Err(err) => {
            eprintln!("error: reading original {}: {err}", original_path.display());
            return Ok(EXIT_USAGE);
        }
    };

    let seed = args.seed.unwrap_or(domain::DEFAULT_SEED);
    let inputs = match domain::inputs_for_record(&manifest.sig, args.cases, seed, args.exhaustive) {
        Ok(inputs) => inputs,
        Err(err) => {
            eprintln!("error: {err:#}");
            return Ok(EXIT_USAGE);
        }
    };

    let timeout = drivers::batch_timeout(base, inputs.len());
    let first = match drivers::evaluate_with_timeout(dir, &manifest, &inputs, timeout) {
        Ok(cases) => cases,
        Err(err) => {
            eprintln!("error: original failed during recording: {err:#}");
            return Ok(EXIT_FAIL);
        }
    };

    // Run a second pass in reversed order (or duplicated when there is a single input)
    // to detect both cross-process and in-process stateful nondeterminism.
    let second_inputs: Vec<Vec<Value>> = if inputs.len() == 1 {
        vec![inputs[0].clone(), inputs[0].clone()]
    } else {
        inputs.iter().rev().cloned().collect()
    };
    let second = match drivers::evaluate_with_timeout(dir, &manifest, &second_inputs, timeout) {
        Ok(cases) => cases,
        Err(err) => {
            eprintln!("error: original failed on determinism check: {err:#}");
            return Ok(EXIT_FAIL);
        }
    };

    if inputs.len() == 1 {
        for candidate in &second {
            if candidate != &first[0] {
                eprintln!(
                    "error: nondeterminism detected for {}({}): first run returned {}, second run returned {}",
                    manifest.func,
                    drivers::format_args(&first[0].args),
                    drivers::describe_outcome(&first[0].outcome),
                    drivers::describe_outcome(&candidate.outcome),
                );
                return Ok(EXIT_FAIL);
            }
        }
    } else {
        for (c1, c2) in first.iter().zip(second.iter().rev()) {
            if c1 != c2 {
                eprintln!(
                    "error: nondeterminism detected for {}({}): first run returned {}, second run returned {}",
                    manifest.func,
                    drivers::format_args(&c1.args),
                    drivers::describe_outcome(&c1.outcome),
                    drivers::describe_outcome(&c2.outcome),
                );
                return Ok(EXIT_FAIL);
            }
        }
    }

    let driver = drivers::driver_bytes(manifest.lang);
    let lock = Lock::for_cases(&first, &original_bytes, &manifest.sig, driver, seed)?;
    let cases_path = dir.join(CASES_FILE);
    let lock_path = dir.join(LOCK_FILE);
    write_cases(&cases_path, &first)?;
    lock.save(&lock_path)?;

    let errors = first
        .iter()
        .filter(|case| matches!(case.outcome, OriginalOutcome::Error(_)))
        .count();
    if global.json {
        println!(
            "{}",
            serde_json::json!({
                "ok": true,
                "cases": first.len(),
                "errors": errors,
                "seed": seed,
                "exhaustive": args.exhaustive,
                "cases_path": cases_path.display().to_string(),
                "lock_path": lock_path.display().to_string(),
            })
        );
    } else {
        println!(
            "recorded {} cases ({} returned a value, {} raised) with seed {}",
            first.len(),
            first.len() - errors,
            errors,
            seed
        );
        println!("wrote {}", cases_path.display());
        println!("wrote {}", lock_path.display());
        println!();
        println!("next: blood-anything -C {} scaffold", dir.display());
    }
    Ok(EXIT_PASS)
}
