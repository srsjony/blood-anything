//! `mutate`: plant mistakes in the port and check that the gate catches each one.
//!
//! A mutant is a small edit to the port body: an operator swapped, a constant changed, a
//! branch flipped. Each mutant is built and replayed against the recording and the held-out
//! inputs. A mutant that still passes every case is a *survivor*: the checks did not notice
//! the mistake, so the recording or the clauses are too weak there.

use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use serde::Serialize;

use crate::cli::{Global, MutateArgs, EXIT_FAIL, EXIT_PASS, EXIT_USAGE};
use crate::manifest::{Manifest, ResolvedWorker, WorkerKind};
use crate::model::{read_cases, Case, OriginalOutcome, Value};
use crate::scaffold::Paths;
use crate::{domain, drivers, toolchain};

/// One planted mistake and what happened to it.
#[derive(Debug, Clone, Serialize)]
pub struct Mutant {
    /// What was changed, e.g. `>= -> >`.
    pub edit: String,
    /// The line the edit was applied to.
    pub line: usize,
    /// True when every recorded and held-out case still matched: the checks missed it.
    pub survived: bool,
    /// How many cases differed (0 for a survivor).
    pub caught_by: usize,
}

/// Implements `mutate`.
pub fn run(global: &Global, args: &MutateArgs) -> Result<i32> {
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
        eprintln!("error: the fake worker cannot run mutants");
        return Ok(EXIT_USAGE);
    }

    let paths = Paths::new(dir);
    let original = match fs::read_to_string(&paths.port) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("error: reading {}: {err}", paths.port.display());
            return Ok(EXIT_USAGE);
        }
    };
    let cases = read_cases(&dir.join(crate::model::CASES_FILE)).unwrap_or_default();
    if cases.is_empty() {
        eprintln!("error: no recorded cases; run `record` first");
        return Ok(EXIT_USAGE);
    }

    let mutants = plan(&original);
    if mutants.is_empty() {
        eprintln!("no mutable operators found in {}", paths.port.display());
        return Ok(EXIT_USAGE);
    }

    let recorded: std::collections::HashSet<Vec<Value>> =
        cases.iter().map(|case| case.args.clone()).collect();
    let held = domain::held_out_inputs(&manifest.sig, args.held_out, args.held_out_seed.unwrap_or(7), &recorded);

    let mut results: Vec<Mutant> = Vec::new();
    let mut survivors = 0usize;
    for (index, mutant) in mutants.iter().enumerate() {
        if args.limit > 0 && results.len() >= args.limit {
            break;
        }
        let mutated = apply(&original, mutant);
        if mutated == original {
            continue;
        }
        if fs::write(&paths.port, &mutated).is_err() {
            continue;
        }
        let build = toolchain::build(&worker, &paths)?;
        let Some(binary) = build.binary else {
            // A mutant that does not compile is caught by the build check.
            results.push(Mutant {
                edit: mutant.edit.clone(),
                line: mutant.line,
                survived: false,
                caught_by: 0,
            });
            continue;
        };
        let timeout = drivers::batch_timeout(Duration::from_secs(30), cases.len().max(1));
        let run = drivers::run_harness(&binary, &cases.iter().map(|c| c.args.clone()).collect::<Vec<_>>(), manifest.sig.result(), timeout)?;
        let mut caught = 0usize;
        for (case, outcome) in cases.iter().zip(run.outcomes.iter()) {
            if !outcome.matches(&case.outcome) {
                caught += 1;
            }
        }
        if caught == 0 && !held.is_empty() {
            let held_run = drivers::run_harness(&binary, &held, manifest.sig.result(), timeout)?;
            let original_held = drivers::evaluate(dir, &manifest, &held).unwrap_or_default();
            for (outcome, case) in held_run.outcomes.iter().zip(original_held.iter()) {
                if !outcome.matches(&case.outcome) {
                    caught += 1;
                }
            }
        }
        if caught == 0 {
            survivors += 1;
        }
        results.push(Mutant {
            edit: mutant.edit.clone(),
            line: mutant.line,
            survived: caught == 0,
            caught_by: caught,
        });
        let _ = index;
    }

    // Put the port back exactly as it was.
    let _ = fs::write(&paths.port, &original);

    let total = results.len();
    let killed = total - survivors;
    if global.json {
        println!(
            "{}",
            serde_json::json!({
                "ok": survivors == 0,
                "total": total,
                "killed": killed,
                "survivors": survivors,
                "mutants": results,
            })
        );
    } else {
        println!("{:<28} {:<8} {}", "edit", "line", "result");
        for mutant in &results {
            println!(
                "{:<28} {:<8} {}",
                mutant.edit,
                mutant.line,
                if mutant.survived {
                    "SURVIVED".to_string()
                } else {
                    format!("caught ({} cases differ)", mutant.caught_by)
                }
            );
        }
        println!();
        println!("{killed} of {total} mutants caught, {survivors} survived");
        if survivors > 0 {
            println!("a survivor means the checks did not notice that edit: add cases or clauses there");
        }
    }
    Ok(if survivors == 0 { EXIT_PASS } else { EXIT_FAIL })
}

/// A planned edit: the text to replace, the replacement, and the line it sits on.
struct Planned {
    edit: String,
    line: usize,
    from: String,
    to: String,
}

/// Finds simple mutations in the port body: operator swaps and constant changes.
fn plan(source: &str) -> Vec<Planned> {
    let mut out = Vec::new();
    let swaps: [(&str, &str); 12] = [
        (">=", ">"),
        ("<=", "<"),
        ("==", "!="),
        ("!=", "=="),
        ("&&", "||"),
        ("||", "&&"),
        (" + ", " - "),
        (" - ", " + "),
        (" * ", " + "),
        (" / ", " * "),
        (" % ", " / "),
        (" > ", " >= "),
    ];
    for (index, line) in source.lines().enumerate() {
        // Only mutate the body: skip comments and the signature/contract block.
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with("///") || trimmed.starts_with("pub fn") {
            continue;
        }
        for (from, to) in swaps {
            if line.contains(from) {
                out.push(Planned {
                    edit: format!("{from} -> {to}"),
                    line: index + 1,
                    from: from.to_string(),
                    to: to.to_string(),
                });
            }
        }
    }
    out
}

/// Applies one planned edit to the first matching line.
fn apply(source: &str, planned: &Planned) -> String {
    let mut lines: Vec<String> = source.lines().map(|l| l.to_string()).collect();
    if planned.line == 0 || planned.line > lines.len() {
        return source.to_string();
    }
    let line = &mut lines[planned.line - 1];
    if let Some(pos) = line.find(&planned.from) {
        line.replace_range(pos..pos + planned.from.len(), &planned.to);
    }
    let mut out = lines.join("\n");
    if source.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// The case outcomes a mutant must match, for callers that want them.
pub fn expected(cases: &[Case]) -> Vec<OriginalOutcome> {
    cases.iter().map(|case| case.outcome.clone()).collect()
}
