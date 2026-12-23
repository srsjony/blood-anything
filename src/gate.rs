//! The gate: every check in order, with separate behavior and verification statuses.

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use serde::Serialize;

use crate::cli::{GateArgs, Global, EXIT_FAIL, EXIT_PASS, EXIT_USAGE, EXIT_WORKER};
use crate::compare;
use crate::manifest::{Lock, Manifest, ResolvedWorker, WorkerKind, LOCK_FILE};
use crate::model::{
    read_cases, Case, ClauseKind, ClauseStatus, ContractSet, Outcome, Value,
    CASES_FILE, CONTRACTS_FILE,
};
use crate::report::{Behavior, Check, Verification, NOT_PROVED};
use crate::scaffold::{self, Paths};
use crate::toolchain::{self, TestReport};
use crate::{domain, drivers};

/// Names of the gate's checks, in the order they run.
pub const CHECKS: [&str; 7] = [
    "recording",
    "behavior",
    "held-out",
    "contracts",
    "build",
    "tests",
    "sources",
];

/// The outcome of one gate run.
#[derive(Debug, Clone, Serialize)]
pub struct GateReport {
    pub behavior: Behavior,
    pub verification: Verification,
    pub checks: Vec<Check>,
    pub held_out: usize,
    pub held_out_seed: u64,
    pub held_out_fixed: bool,
    pub not_proved: &'static str,
}

/// Implements `gate`.
pub fn run(global: &Global, args: &GateArgs) -> Result<i32> {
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
        eprintln!("error: the fake worker cannot gate a real port; use the local worker");
        return Ok(EXIT_WORKER);
    }

    let report = match gate(dir, &manifest, &worker, args) {
        Ok(report) => report,
        Err(err) => {
            eprintln!("error: {err:#}");
            return Ok(EXIT_FAIL);
        }
    };

    crate::log::append(
        dir,
        &serde_json::json!({
            "event": "gate",
            "behavior": report.behavior,
            "verification": report.verification,
            "held_out": report.held_out,
            "held_out_seed": report.held_out_seed,
        }),
    );

    if global.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_report(&report);
    }
    Ok(if report.behavior == Behavior::Pass && report.verification != Verification::Failed {
        EXIT_PASS
    } else {
        EXIT_FAIL
    })
}

/// Runs every check and returns the report.
pub fn gate(
    dir: &Path,
    manifest: &Manifest,
    worker: &ResolvedWorker,
    args: &GateArgs,
) -> Result<GateReport> {
    let mut checks: Vec<Check> = Vec::new();
    let paths = Paths::new(dir);

    // 1. recording: cases exist, match the lock, and the original is unchanged.
    let cases_path = dir.join(CASES_FILE);
    let lock_path = dir.join(LOCK_FILE);
    let cases = read_cases(&cases_path).unwrap_or_default();
    let lock = Lock::load(&lock_path).ok();
    let original_bytes = std::fs::read(manifest.original_path(dir)).unwrap_or_default();
    let recording_ok = !cases.is_empty()
        && lock.as_ref().is_some_and(|lock| {
            lock.original_sha256 == crate::manifest::sha256(&original_bytes)
                && lock.cases == cases.len()
                && lock.sig == manifest.sig
        });
    checks.push(Check {
        name: "recording",
        status: if recording_ok { "pass" } else { "fail" },
        detail: if recording_ok {
            format!("{} cases, original unchanged since recording", cases.len())
        } else if cases.is_empty() {
            "no cases.jsonl; run `record`".into()
        } else if lock.is_none() {
            "no blood-anything.lock; run `record`".into()
        } else {
            "the original or the signature changed since recording; run `record` again".into()
        },
    });

    // 2. behavior: replay the recording.
    let timeout = drivers::batch_timeout(Duration::from_secs(30), cases.len().max(1));
    let build = toolchain::build(worker, &paths)?;
    let binary = build.binary.clone();
    let mut behavior_ok = false;
    if !build.ok {
        checks.push(Check {
            name: "behavior",
            status: "fail",
            detail: "the port did not build".into(),
        });
    } else if let Some(binary) = &binary {
        let r = compare::replay(binary, &cases, &manifest.sig, timeout, args.show)?;
        behavior_ok = r.ok();
        checks.push(Check {
            name: "behavior",
            status: if r.ok() { "pass" } else { "fail" },
            detail: if r.ok() {
                format!("{}/{} recorded cases match", r.matched, r.total)
            } else {
                format!(
                    "{}/{} recorded cases match; first mismatch: {}",
                    r.matched,
                    r.total,
                    r.mismatches
                        .first()
                        .map(|m| format!(
                            "{}({}) expected {}, got {}",
                            manifest.func,
                            drivers::format_args(&m.args),
                            m.expected,
                            m.actual
                        ))
                        .unwrap_or_else(|| "trap".into())
                )
            },
        });
    } else {
        checks.push(Check {
            name: "behavior",
            status: "fail",
            detail: "no binary produced".into(),
        });
    }

    // 3. held-out: fresh inputs the recording never saw, evaluated in one batch each side.
    let recorded: HashSet<Vec<Value>> = cases.iter().map(|case| case.args.clone()).collect();
    let held_out_count = args
        .held_out
        .unwrap_or_else(|| domain::default_held_out(&manifest.sig, cases.len()));
    let seed = args.held_out_seed.unwrap_or_else(domain::random_seed);
    let held = domain::held_out_inputs(&manifest.sig, held_out_count, seed, &recorded);
    let mut held_out_ok = false;
    // What the original did for each held-out input, so the contracts check can tell a
    // legitimate guard refusal (the original rejected the input too) from a real violation.
    let mut held_original: Vec<crate::model::OriginalOutcome> = Vec::new();
    if let Some(binary) = &binary {
        let held_timeout = drivers::batch_timeout(Duration::from_secs(30), held.len().max(1));
        let port_run = drivers::run_harness(binary, &held, manifest.sig.result(), held_timeout)?;
        let original = drivers::evaluate(dir, manifest, &held)?;
        held_original = original.iter().map(|case| case.outcome.clone()).collect();
        let mut matched = 0usize;
        let mut first_bad: Option<String> = None;
        for ((input, port), case) in held.iter().zip(port_run.outcomes.iter()).zip(original.iter()) {
            if port.matches(&case.outcome) {
                matched += 1;
            } else if first_bad.is_none() {
                first_bad = Some(format!(
                    "{}({}) expected {}, got {}",
                    manifest.func,
                    drivers::format_args(input),
                    drivers::describe_outcome(&case.outcome),
                    drivers::describe_port_outcome(port.clone())
                ));
            }
        }
        held_out_ok = matched == held.len();
        checks.push(Check {
            name: "held-out",
            status: if held_out_ok { "pass" } else { "fail" },
            detail: if held_out_ok {
                format!("{matched}/{} fresh inputs match (seed {seed})", held.len())
            } else {
                format!(
                    "{matched}/{} fresh inputs match (seed {seed}); first: {}",
                    held.len(),
                    first_bad.unwrap_or_else(|| "unknown".into())
                )
            },
        });
    } else {
        checks.push(Check {
            name: "held-out",
            status: "fail",
            detail: "no binary produced".into(),
        });
    }

    // 4. contracts: every accepted clause must hold on every input replayed.
    let contracts = ContractSet::load(&dir.join(CONTRACTS_FILE)).unwrap_or_default();
    let accepted = contracts.accepted();
    let mut contracts_ok = true;
    let contracts_detail;
    if args.simulated {
        contracts_detail = "skipped (--simulated)".into();
    } else if accepted.is_empty() {
        contracts_ok = false;
        contracts_detail = "no accepted clauses; run `infer` then `accept --all`".into();
    } else if let Some(binary) = &binary {
        // Each input paired with what the original did for it. A trap on an input the
        // original rejected (a `requires` guard refusing it) is a legitimate refusal, not
        // a violation; a trap on an input the original answered is a violation.
        let mut all_inputs: Vec<(Vec<Value>, Option<crate::model::OriginalOutcome>)> = cases
            .iter()
            .map(|case| (case.args.clone(), Some(case.outcome.clone())))
            .collect();
        all_inputs.extend(
            held.iter()
                .cloned()
                .zip(held_original.iter().cloned().map(Some)),
        );
        let plain: Vec<Vec<Value>> = all_inputs.iter().map(|(input, _)| input.clone()).collect();
        let run = drivers::run_harness(binary, &plain, manifest.sig.result(), timeout)?;
        let trapped = run.outcomes.iter().any(|o| *o == Outcome::Trap);
        if !trapped {
            contracts_ok = true;
            contracts_detail = format!(
                "{} accepted clauses held on {} replayed inputs",
                accepted.len(),
                all_inputs.len()
            );
        } else {
            // A trap ends the batch. Re-run the inputs one at a time to find the violators.
            let mut violations = 0usize;
            let mut first_violation: Option<String> = None;
            for (input, original) in &all_inputs {
                let single = drivers::run_harness(binary, std::slice::from_ref(input), manifest.sig.result(), timeout)?;
                let trapped = single.outcomes.iter().any(|o| *o == Outcome::Trap);
                let refused_by_original = matches!(
                    original,
                    Some(crate::model::OriginalOutcome::Error(_))
                );
                if trapped && !refused_by_original {
                    violations += 1;
                    if first_violation.is_none() {
                        first_violation = Some(format!(
                            "{}({}) trapped: {}",
                            manifest.func,
                            drivers::format_args(input),
                            single
                                .stderr
                                .lines()
                                .find(|line| line.contains("violation"))
                                .unwrap_or("contract violation")
                        ));
                    }
                }
            }
            contracts_ok = violations == 0;
            contracts_detail = if contracts_ok {
                format!(
                    "{} accepted clauses held on {} replayed inputs (guards refused inputs the original rejected)",
                    accepted.len(),
                    all_inputs.len()
                )
            } else {
                format!(
                    "{violations} inputs violated a clause; first: {}",
                    first_violation.unwrap_or_else(|| "unknown".into())
                )
            };
        }
    } else {
        contracts_ok = false;
        contracts_detail = "no binary produced".into();
    }
    checks.push(Check {
        name: "contracts",
        status: if args.simulated {
            "skip"
        } else if contracts_ok {
            "pass"
        } else {
            "fail"
        },
        detail: contracts_detail,
    });

    // 5. build: the port must compile.
    checks.push(Check {
        name: "build",
        status: if build.ok { "pass" } else { "fail" },
        detail: if build.ok {
            "blood build succeeded".into()
        } else {
            first_line(&build.stderr)
                .or_else(|| first_line(&build.stdout))
                .unwrap_or_else(|| "blood build failed".into())
        },
    });

    // 6. tests: the generated Blood tests must pass.
    let tests: TestReport = toolchain::test(worker, &paths)?;
    checks.push(Check {
        name: "tests",
        status: if tests.ok { "pass" } else { "fail" },
        detail: if tests.ok {
            format!(
                "{} passed, {} failed, {} refused",
                tests.passed, tests.failed, tests.refused
            )
        } else {
            format!(
                "{} passed, {} failed, {} refused: {}",
                tests.passed,
                tests.failed,
                tests.refused,
                first_line(&tests.stderr)
                    .or_else(|| first_line(&tests.stdout))
                    .unwrap_or_else(|| "blood test failed".into())
            )
        },
    });

    // 7. sources: the port must not be the stub, and must not hard-code the recording.
    let stub = scaffold::port_is_stub(&paths.port);
    let literals = count_literals(&paths.port);
    let sources_ok = !stub && literals < 12;
    checks.push(Check {
        name: "sources",
        status: if sources_ok { "pass" } else { "fail" },
        detail: if stub {
            "the port is still the generated stub".into()
        } else if literals >= 12 {
            format!("{literals} integer literals in the port: looks like a hard-coded table")
        } else {
            format!("port implemented, {literals} integer literals")
        },
    });

    let behavior = if behavior_ok && held_out_ok && checks[0].status == "pass" {
        Behavior::Pass
    } else {
        Behavior::Fail
    };
    let verification = if behavior != Behavior::Pass {
        Verification::Failed
    } else if args.simulated {
        Verification::Skipped
    } else if contracts_ok && !accepted.is_empty() {
        Verification::Checked
    } else {
        Verification::Failed
    };

    // Mark accepted clauses checked when the whole gate passed with contracts on.
    if verification == Verification::Checked {
        let mut updated = contracts.clone();
        for clause in &mut updated.clauses {
            if clause.status() == ClauseStatus::Accepted {
                clause.mark_checked();
            }
        }
        let _ = updated.save(&dir.join(CONTRACTS_FILE));
    }

    Ok(GateReport {
        behavior,
        verification,
        checks,
        held_out: held.len(),
        held_out_seed: seed,
        held_out_fixed: args.held_out_seed.is_some(),
        not_proved: NOT_PROVED,
    })
}

fn first_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(200).collect())
}

/// Counts integer literals in the port, to catch a hard-coded answer table.
fn count_literals(path: &Path) -> usize {
    let Ok(text) = std::fs::read_to_string(path) else {
        return 0;
    };
    let mut count = 0usize;
    let mut in_number = false;
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            if !in_number {
                count += 1;
                in_number = true;
            }
        } else {
            in_number = false;
        }
    }
    count
}

fn print_report(report: &GateReport) {
    println!("behavior: {}", report.behavior);
    println!("verification: {}", report.verification);
    println!();
    for check in &report.checks {
        println!("{:<10} {:<5} {}", check.name, check.status, check.detail);
    }
    println!();
    println!(
        "held-out: {} inputs, seed {} ({})",
        report.held_out,
        report.held_out_seed,
        if report.held_out_fixed { "fixed" } else { "random" }
    );
    println!("{}", report.not_proved);
}

/// Checks a single case against the port, for `explain`.
pub fn explain_case(
    dir: &Path,
    manifest: &Manifest,
    worker: &ResolvedWorker,
    case: &Case,
) -> Result<String> {
    let paths = Paths::new(dir);
    let build = toolchain::build(worker, &paths)?;
    let Some(binary) = build.binary else {
        return Ok("the port did not build".into());
    };
    let run = drivers::run_harness(
        &binary,
        std::slice::from_ref(&case.args),
        manifest.sig.result(),
        Duration::from_secs(30),
    )?;
    let port = run.outcomes.first().cloned().unwrap_or(Outcome::Trap);
    let mut out = String::new();
    out.push_str(&format!(
        "{}({})\n",
        manifest.func,
        drivers::format_args(&case.args)
    ));
    out.push_str(&format!(
        "  original: {}\n",
        drivers::describe_outcome(&case.outcome)
    ));
    out.push_str(&format!(
        "  port:     {} ({})\n",
        drivers::describe_port_outcome(port.clone()),
        if port.matches(&case.outcome) { "match" } else { "DIFFERENT" }
    ));
    if !run.stderr.is_empty() {
        out.push_str(&format!("  stderr:   {}\n", run.stderr.lines().next().unwrap_or("")));
    }
    Ok(out)
}

/// Reads the accepted clauses for display.
pub fn accepted_clauses(dir: &Path) -> Vec<(ClauseKind, String)> {
    ContractSet::load(&dir.join(CONTRACTS_FILE))
        .map(|set| {
            set.accepted()
                .into_iter()
                .map(|clause| (clause.kind(), clause.text().to_string()))
                .collect()
        })
        .unwrap_or_default()
}
