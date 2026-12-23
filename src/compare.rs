//! Replay recorded cases against the Blood port.

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use anyhow::{bail, Result};
use serde::Serialize;

use crate::cli::{CompareArgs, Global, EXIT_FAIL, EXIT_PASS, EXIT_USAGE, EXIT_WORKER};
use crate::manifest::{Manifest, ResolvedWorker, WorkerKind};
use crate::model::{read_cases, Case, OriginalOutcome, Outcome, Value};
use crate::scaffold::{self, Paths};
use crate::toolchain;

/// The result of replaying one batch of inputs against the port.
#[derive(Debug, Clone, Serialize)]
pub struct Replay {
    /// Total inputs replayed.
    pub total: usize,
    /// Inputs where the port matched the original.
    pub matched: usize,
    /// Inputs where the port differed, with the first few shown.
    pub mismatches: Vec<Mismatch>,
    /// Inputs the port refused (an error where the original returned a value, or vice versa).
    pub errors: usize,
    /// True when the harness trapped or died during the batch.
    pub trapped: bool,
    /// The harness stderr, trimmed.
    pub stderr: String,
}

/// One differing input.
#[derive(Debug, Clone, Serialize)]
pub struct Mismatch {
    pub index: usize,
    pub args: Vec<Value>,
    pub expected: String,
    pub actual: String,
}

impl Replay {
    /// True when every input matched.
    pub fn ok(&self) -> bool {
        self.mismatches.is_empty() && !self.trapped
    }
}

/// Replays `cases` against the built harness binary.
pub fn replay(
    binary: &Path,
    cases: &[Case],
    sig: &crate::model::Sig,
    timeout: Duration,
    show: usize,
) -> Result<Replay> {
    // JSON has one number type, so a recorded `255` reads back as unsigned even when the
    // signature says i64. Normalize every case to the signature before comparing.
    let cases: Vec<Case> = cases
        .iter()
        .map(|case| case.normalized(sig).unwrap_or_else(|_| case.clone()))
        .collect();
    let cases = &cases[..];
    let result_type = sig.result();
    let inputs: Vec<Vec<Value>> = cases.iter().map(|case| case.args.clone()).collect();
    let run = crate::drivers::run_harness(binary, &inputs, result_type, timeout)?;
    let mut matched = 0usize;
    let mut mismatches = Vec::new();
    let mut errors = 0usize;
    let mut trapped = false;

    for (index, (case, outcome)) in cases.iter().zip(run.outcomes.iter()).enumerate() {
        if outcome.matches(&case.outcome) {
            matched += 1;
        } else {
            // A trap only counts when it is a difference: a `requires` guard refusing an
            // input the original also rejected is a match, not a trap.
            if outcome == &Outcome::Trap {
                trapped = true;
            }
            if *outcome == Outcome::Error || matches!(case.outcome, OriginalOutcome::Error(_)) {
                errors += 1;
            }
            if mismatches.len() < show {
                mismatches.push(Mismatch {
                    index: index + 1,
                    args: case.args.clone(),
                    expected: crate::drivers::describe_outcome(&case.outcome),
                    actual: crate::drivers::describe_port_outcome(outcome.clone()),
                });
            }
        }
    }

    Ok(Replay {
        total: cases.len(),
        matched,
        mismatches,
        errors,
        trapped,
        stderr: run.stderr,
    })
}

/// Implements `compare`.
pub fn run(global: &Global, args: &CompareArgs) -> Result<i32> {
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
    let cases_path = dir.join(crate::model::CASES_FILE);
    let mut cases = match read_cases(&cases_path) {
        Ok(cases) => cases,
        Err(err) => {
            eprintln!("error: {err:#}");
            return Ok(EXIT_USAGE);
        }
    };
    if cases.is_empty() {
        eprintln!("error: {} has no cases; run `record` first", cases_path.display());
        return Ok(EXIT_USAGE);
    }
    if let Some(number) = args.case {
        if number == 0 || number as usize > cases.len() {
            eprintln!("error: --case {number} is out of range (1..={})", cases.len());
            return Ok(EXIT_USAGE);
        }
        cases = vec![cases[number as usize - 1].clone()];
    }

    let paths = Paths::new(dir);
    if worker.config.kind == WorkerKind::Fake {
        eprintln!("error: the fake worker cannot replay a Blood port; use the local worker");
        return Ok(EXIT_WORKER);
    }
    let build = match toolchain::build(&worker, &paths) {
        Ok(build) => build,
        Err(err) => {
            eprintln!("error: {err:#}");
            return Ok(EXIT_WORKER);
        }
    };
    if !build.ok {
        eprintln!("error: blood build failed");
        if !build.stderr.is_empty() {
            eprintln!("{}", build.stderr);
        }
        if !build.stdout.is_empty() {
            eprintln!("{}", build.stdout);
        }
        return Ok(EXIT_FAIL);
    }
    let Some(binary) = build.binary else {
        eprintln!("error: blood build produced no binary");
        return Ok(EXIT_FAIL);
    };

    let timeout = crate::drivers::batch_timeout(Duration::from_secs(30), cases.len());
    let replay = replay(&binary, &cases, &manifest.sig, timeout, args.show)?;

    if global.json {
        println!(
            "{}",
            serde_json::json!({
                "ok": replay.ok(),
                "total": replay.total,
                "matched": replay.matched,
                "mismatches": replay.mismatches,
                "trapped": replay.trapped,
                "stderr": replay.stderr,
            })
        );
    } else {
        println!(
            "behavior: {} ({}/{} cases match)",
            if replay.ok() { "pass" } else { "fail" },
            replay.matched,
            replay.total
        );
        for mismatch in &replay.mismatches {
            println!(
                "  case {}: {}({}) expected {}, got {}",
                mismatch.index,
                manifest.func,
                crate::drivers::format_args(&mismatch.args),
                mismatch.expected,
                mismatch.actual
            );
        }
        if replay.mismatches.len() < replay.total - replay.matched {
            println!(
                "  ... and {} more",
                replay.total - replay.matched - replay.mismatches.len()
            );
        }
        if replay.trapped && !replay.stderr.is_empty() {
            println!("  trap: {}", replay.stderr.lines().next().unwrap_or(""));
        }
    }
    Ok(if replay.ok() { EXIT_PASS } else { EXIT_FAIL })
}

/// Loads recorded cases and the set of their argument tuples, for held-out exclusion.
pub fn recorded_args(cases: &[Case]) -> HashSet<Vec<Value>> {
    cases.iter().map(|case| case.args.clone()).collect()
}

/// Checks that the port source exists.
pub fn require_port(paths: &Paths) -> Result<()> {
    if !paths.port.is_file() {
        bail!(
            "no port at {}; run `scaffold` first",
            paths.port.display()
        );
    }
    Ok(())
}

/// Reports whether the port is still the generated stub.
pub fn port_is_stub(paths: &Paths) -> bool {
    scaffold::port_is_stub(&paths.port)
}
