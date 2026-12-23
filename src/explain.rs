//! `explain`: show what the original and the port do for one input, and why they differ.

use std::path::Path;

use anyhow::Result;

use crate::cli::{ExplainArgs, Global, EXIT_FAIL, EXIT_PASS, EXIT_USAGE};
use crate::manifest::{Manifest, ResolvedWorker};
use crate::model::{read_cases, Case, OriginalOutcome, Value};

/// Implements `explain`.
pub fn run(global: &Global, args: &ExplainArgs) -> Result<i32> {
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

    // Either a case number from the recording, or an explicit argument list.
    let case: Case = if let Some(number) = args.case {
        let cases = match read_cases(&dir.join(crate::model::CASES_FILE)) {
            Ok(cases) => cases,
            Err(err) => {
                eprintln!("error: {err:#}");
                return Ok(EXIT_USAGE);
            }
        };
        if number == 0 || number as usize > cases.len() {
            eprintln!("error: --case {number} is out of range (1..={})", cases.len());
            return Ok(EXIT_USAGE);
        }
        cases[number as usize - 1].clone()
    } else if !args.args.is_empty() {
        let values: Result<Vec<Value>> = args
            .args
            .iter()
            .map(|token| {
                if token == "true" {
                    Ok(Value::Bool(true))
                } else if token == "false" {
                    Ok(Value::Bool(false))
                } else {
                    token
                        .parse::<u64>()
                        .map(Value::UInt)
                        .map_err(|_| anyhow::anyhow!("not an unsigned integer or boolean: {token:?}"))
                }
            })
            .collect();
        let values = match values {
            Ok(values) => values,
            Err(err) => {
                eprintln!("error: {err}");
                return Ok(EXIT_USAGE);
            }
        };
        if let Err(err) = manifest.sig.validate_args(&values) {
            eprintln!("error: {err}");
            return Ok(EXIT_USAGE);
        }
        // Ask the original what it does with these arguments.
        let outcome = match crate::drivers::evaluate(dir, &manifest, std::slice::from_ref(&values)) {
            Ok(cases) => cases[0].outcome.clone(),
            Err(err) => {
                eprintln!("error: the original failed: {err:#}");
                return Ok(EXIT_FAIL);
            }
        };
        Case {
            func: manifest.func.clone(),
            args: values,
            outcome,
        }
    } else {
        eprintln!("error: give --case N or an argument list after --");
        return Ok(EXIT_USAGE);
    };

    let text = crate::gate::explain_case(dir, &manifest, &worker, &case)?;
    if global.json {
        println!(
            "{}",
            serde_json::json!({
                "ok": true,
                "func": manifest.func,
                "args": case.args,
                "original": crate::drivers::describe_outcome(&case.outcome),
                "explanation": text,
            })
        );
    } else {
        print!("{text}");
    }
    let _ = OriginalOutcome::Ok(Value::UInt(0));
    Ok(EXIT_PASS)
}
