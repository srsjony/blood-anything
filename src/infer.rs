//! Mine candidate `requires` and `ensures` clauses from a recording.
//!
//! Every candidate is a template over the signature's scalars. A `requires` candidate is
//! emitted only when at least one recorded input violates it and every such input made the
//! original raise. An `ensures` candidate is emitted only when every recorded result satisfies
//! it. Recorded cases suggest clauses; they never establish them.

use std::path::Path;

use anyhow::Result;
use serde::Serialize;

use crate::cli::{AcceptArgs, Global, EXIT_FAIL, EXIT_PASS, EXIT_USAGE};
use crate::manifest::Manifest;
use crate::model::{
    read_cases, Case, Clause, ClauseKind, ClauseStatus, ContractSet, OriginalOutcome, ScalarType,
    Sig, Value, CONTRACTS_FILE,
};

/// A candidate clause with the evidence that produced it.
#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    pub id: String,
    pub kind: ClauseKind,
    pub text: String,
    pub support: usize,
    pub rejected_by: usize,
}

/// Implements `infer`.
pub fn run(global: &Global, _args: &crate::cli::InferArgs) -> Result<i32> {
    let dir = global.dir.as_deref().unwrap_or_else(|| Path::new("."));
    let manifest = match Manifest::load(dir) {
        Ok(manifest) => manifest,
        Err(err) => {
            eprintln!("error: {err:#}");
            return Ok(EXIT_USAGE);
        }
    };
    let cases = match read_cases(&dir.join(crate::model::CASES_FILE)) {
        Ok(cases) => cases,
        Err(err) => {
            eprintln!("error: {err:#}");
            return Ok(EXIT_USAGE);
        }
    };
    let candidates = mine(&manifest.sig, &cases);
    let contracts_path = dir.join(CONTRACTS_FILE);
    let mut contracts = ContractSet::load(&contracts_path)?;

    // Keep existing clauses; append new candidates that are not already present.
    let existing: Vec<(ClauseKind, String)> = contracts
        .clauses
        .iter()
        .map(|clause| (clause.kind(), clause.text().to_string()))
        .collect();
    let mut added = 0usize;
    for candidate in &candidates {
        if existing
            .iter()
            .any(|(kind, text)| *kind == candidate.kind && *text == candidate.text)
        {
            continue;
        }
        contracts.clauses.push(Clause::candidate(
            candidate.id.clone(),
            candidate.kind,
            candidate.text.clone(),
            candidate.support,
        ));
        added += 1;
    }
    contracts.save(&contracts_path)?;

    if global.json {
        println!(
            "{}",
            serde_json::json!({
                "ok": true,
                "candidates": candidates,
                "added": added,
                "contracts": contracts_path.display().to_string(),
            })
        );
    } else if candidates.is_empty() {
        println!("no candidate clauses: the recording does not suggest any");
    } else {
        println!("{} candidate clauses ({} new):", candidates.len(), added);
        println!();
        println!("{:<8} {:<10} {:>7} {:>8}  {}", "id", "kind", "support", "rejected", "clause");
        for candidate in &candidates {
            let text = match candidate.kind {
                ClauseKind::Requires => format!("requires {}", candidate.text),
                ClauseKind::Ensures => format!("ensures {{ r => {} }}", candidate.text),
            };
            println!(
                "{:<8} {:<10} {:>7} {:>8}  {}",
                candidate.id,
                candidate.kind.as_str(),
                candidate.support,
                candidate.rejected_by,
                text
            );
        }
        println!();
        println!("accept with: blood-anything -C {} accept --all", dir.display());
    }
    Ok(EXIT_PASS)
}

/// Mines candidate clauses for a signature from recorded cases.
pub fn mine(sig: &Sig, cases: &[Case]) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    let ok_cases: Vec<&Case> = cases
        .iter()
        .filter(|case| matches!(case.outcome, OriginalOutcome::Ok(_)))
        .collect();
    let err_cases: Vec<&Case> = cases
        .iter()
        .filter(|case| matches!(case.outcome, OriginalOutcome::Error(_)))
        .collect();
    if ok_cases.is_empty() {
        return out;
    }

    let params = sig.params();
    let mut next_id = 1usize;
    let mut push = |kind: ClauseKind, text: String, support: usize, rejected_by: usize| {
        let id = format!("c{next_id}");
        next_id += 1;
        out.push(Candidate {
            id,
            kind,
            text,
            support,
            rejected_by,
        });
    };

    // --- requires candidates: every recorded input that violates the predicate raised. ---
    if !err_cases.is_empty() {
        for (index, param) in params.iter().enumerate() {
            if param.ty == ScalarType::Bool || param.ty == ScalarType::Str || param.ty.is_float() {
                continue;
            }
            if param.ty.is_signed() {
                // Signed preconditions: a divisor that must not be zero, and bounds.
                let name = param.name.clone();
                let ty = param.ty;
                let mut consider_signed = |text: String, predicate: &dyn Fn(i64) -> bool| {
                    let mut violated = 0usize;
                    let mut violated_ok = 0usize;
                    let mut satisfied = 0usize;
                    for case in cases {
                        let Value::Int(n) = case.args[index] else {
                            continue;
                        };
                        if predicate(n) {
                            satisfied += 1;
                        } else {
                            violated += 1;
                            if matches!(case.outcome, OriginalOutcome::Ok(_)) {
                                violated_ok += 1;
                            }
                        }
                    }
                    if violated > 0 && violated_ok == 0 && satisfied > 0 {
                        push(ClauseKind::Requires, text, satisfied, violated);
                    }
                };
                consider_signed(format!("{name} != 0"), &|n| n != 0);
                consider_signed(format!("{name} > 0"), &|n| n > 0);
                consider_signed(format!("{name} >= 0"), &|n| n >= 0);
                let _ = ty;
                continue;
            }
            let max = param.ty.max();
            let name = &param.name;
            let mut consider = |text: String, predicate: &dyn Fn(u64) -> bool| {
                let mut violated = 0usize;
                let mut violated_ok = 0usize;
                let mut satisfied = 0usize;
                for case in cases {
                    let Value::UInt(n) = case.args[index] else {
                        continue;
                    };
                    if predicate(n) {
                        satisfied += 1;
                    } else {
                        violated += 1;
                        if matches!(case.outcome, OriginalOutcome::Ok(_)) {
                            violated_ok += 1;
                        }
                    }
                }
                if violated > 0 && violated_ok == 0 && satisfied > 0 {
                    push(ClauseKind::Requires, text, satisfied, violated);
                }
            };
            consider(format!("{name} != 0"), &|n| n != 0);
            if max > 1 {
                // `x > 0` is the same predicate as `x != 0` for an unsigned type; only the
                // upper bound adds anything.
                consider(format!("{name} < {max}"), &|n| n < max);
            }
        }
        // Pairwise ordering preconditions.
        for (i, a) in params.iter().enumerate() {
            for (j, b) in params.iter().enumerate() {
                if i == j || a.ty == ScalarType::Bool || b.ty == ScalarType::Bool {
                    continue;
                }
                let mut violated = 0usize;
                let mut violated_ok = 0usize;
                let mut satisfied = 0usize;
                for case in cases {
                    let ordered = match (&case.args[i], &case.args[j]) {
                        (Value::UInt(x), Value::UInt(y)) => x <= y,
                        (Value::Int(x), Value::Int(y)) => x <= y,
                        _ => continue,
                    };
                    if ordered {
                        satisfied += 1;
                    } else {
                        violated += 1;
                        if matches!(case.outcome, OriginalOutcome::Ok(_)) {
                            violated_ok += 1;
                        }
                    }
                }
                if violated > 0 && violated_ok == 0 && satisfied > 0 {
                    push(
                        ClauseKind::Requires,
                        format!("{} <= {}", a.name, b.name),
                        satisfied,
                        violated,
                    );
                }
            }
        }
    }

    // --- ensures candidates: every recorded result satisfies the predicate. ---
    let result_is_bool = sig.result() == ScalarType::Bool;

    let mut consider_ensures = |text: String, predicate: &dyn Fn(&Case, &Value) -> bool| {
        let mut support = 0usize;
        for case in &ok_cases {
            if let OriginalOutcome::Ok(value) = &case.outcome {
                if predicate(case, value) {
                    support += 1;
                }
            }
        }
        if support == ok_cases.len() && support > 0 {
            push(ClauseKind::Ensures, text, support, 0);
        }
    };

    if result_is_bool {
        consider_ensures("r == true".into(), &|_, v| *v == Value::Bool(true));
        consider_ensures("r == false".into(), &|_, v| *v == Value::Bool(false));
    } else {
        for (index, param) in params.iter().enumerate() {
            if param.ty == ScalarType::Bool || param.ty == ScalarType::Str || param.ty.is_float() {
                continue;
            }
            let name = param.name.clone();
            if param.ty.is_signed() {
                consider_ensures(format!("r >= {name}"), &|case, v| {
                    matches!((&case.args[index], v), (Value::Int(a), Value::Int(r)) if r >= a)
                });
                consider_ensures(format!("r <= {name}"), &|case, v| {
                    matches!((&case.args[index], v), (Value::Int(a), Value::Int(r)) if r <= a)
                });
                consider_ensures(format!("r != {name}"), &|case, v| {
                    matches!((&case.args[index], v), (Value::Int(a), Value::Int(r)) if r != a)
                });
                consider_ensures(format!("r == {name}"), &|case, v| {
                    matches!((&case.args[index], v), (Value::Int(a), Value::Int(r)) if r == a)
                });
                continue;
            }
            consider_ensures(format!("r >= {name}"), &|case, v| {
                matches!((&case.args[index], v), (Value::UInt(a), Value::UInt(r)) if r >= a)
            });
            consider_ensures(format!("r <= {name}"), &|case, v| {
                matches!((&case.args[index], v), (Value::UInt(a), Value::UInt(r)) if r <= a)
            });
            consider_ensures(format!("r != {name}"), &|case, v| {
                matches!((&case.args[index], v), (Value::UInt(a), Value::UInt(r)) if r != a)
            });
            consider_ensures(format!("r == {name}"), &|case, v| {
                matches!((&case.args[index], v), (Value::UInt(a), Value::UInt(r)) if r == a)
            });
        }
        // Signed pairwise bounds: `r` is one of the arguments, or sits between two of them.
        for (i, a) in params.iter().enumerate() {
            for (j, b) in params.iter().enumerate() {
                if i == j || !a.ty.is_signed() || !b.ty.is_signed() {
                    continue;
                }
                let an = a.name.clone();
                let bn = b.name.clone();
                consider_ensures(format!("r == {an} || r == {bn}"), &|case, v| {
                    matches!(
                        (&case.args[i], &case.args[j], v),
                        (Value::Int(x), Value::Int(y), Value::Int(r)) if *r == *x || *r == *y
                    )
                });
                consider_ensures(format!("r >= {an} && r >= {bn}"), &|case, v| {
                    matches!(
                        (&case.args[i], &case.args[j], v),
                        (Value::Int(x), Value::Int(y), Value::Int(r)) if *r >= *x && *r >= *y
                    )
                });
                consider_ensures(format!("r <= {an} && r <= {bn}"), &|case, v| {
                    matches!(
                        (&case.args[i], &case.args[j], v),
                        (Value::Int(x), Value::Int(y), Value::Int(r)) if *r <= *x && *r <= *y
                    )
                });
            }
        }
        // A three-argument clamp: the result is one of the three, and sits between two.
        if params.len() == 3 && params.iter().all(|p| p.ty.is_signed()) {
            let names: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
            let (a, b, c) = (names[0].clone(), names[1].clone(), names[2].clone());
            consider_ensures(format!("r == {a} || r == {b} || r == {c}"), &|case, v| {
                matches!(
                    (&case.args[0], &case.args[1], &case.args[2], v),
                    (Value::Int(x), Value::Int(y), Value::Int(z), Value::Int(r))
                        if *r == *x || *r == *y || *r == *z
                )
            });
            consider_ensures(format!("r >= {b} && r <= {c}"), &|case, v| {
                matches!(
                    (&case.args[1], &case.args[2], v),
                    (Value::Int(lo), Value::Int(hi), Value::Int(r)) if *r >= *lo && *r <= *hi
                )
            });
        }
        // Pairwise bounds.
        for (i, a) in params.iter().enumerate() {
            for (j, b) in params.iter().enumerate() {
                if i == j || a.ty == ScalarType::Bool || b.ty == ScalarType::Bool {
                    continue;
                }
                let an = a.name.clone();
                let bn = b.name.clone();
                // Arithmetic clauses are only proposed when the operation cannot overflow
                // anywhere in the domain: a clause that traps on a held-out input would
                // blame the port for arithmetic the original never did.
                let result_max = sig.result().max() as u128;
                let a_max = a.ty.max() as u128;
                let b_max = b.ty.max() as u128;
                let sums_fit = sig.result() != ScalarType::Bool && result_max >= a_max + b_max;
                let products_fit = sig.result() != ScalarType::Bool && result_max >= a_max * b_max;
                if sums_fit {
                    consider_ensures(format!("r >= {an} + {bn}"), &|case, v| {
                        matches!(
                            (&case.args[i], &case.args[j], v),
                            (Value::UInt(x), Value::UInt(y), Value::UInt(r)) if *r >= *x + *y
                        )
                    });
                    consider_ensures(format!("r <= {an} + {bn}"), &|case, v| {
                        matches!(
                            (&case.args[i], &case.args[j], v),
                            (Value::UInt(x), Value::UInt(y), Value::UInt(r)) if *r <= *x + *y
                        )
                    });
                }
                if products_fit {
                    consider_ensures(format!("r >= {an} * {bn}"), &|case, v| {
                        matches!(
                            (&case.args[i], &case.args[j], v),
                            (Value::UInt(x), Value::UInt(y), Value::UInt(r)) if *r >= *x * *y
                        )
                    });
                    consider_ensures(format!("r <= {an} * {bn}"), &|case, v| {
                        matches!(
                            (&case.args[i], &case.args[j], v),
                            (Value::UInt(x), Value::UInt(y), Value::UInt(r)) if *r <= *x * *y
                        )
                    });
                }
                consider_ensures(format!("r == {an} || r == {bn}"), &|case, v| {
                    matches!(
                        (&case.args[i], &case.args[j], v),
                        (Value::UInt(x), Value::UInt(y), Value::UInt(r)) if r == x || r == y
                    )
                });
                consider_ensures(format!("r >= {an} && r >= {bn}"), &|case, v| {
                    matches!(
                        (&case.args[i], &case.args[j], v),
                        (Value::UInt(x), Value::UInt(y), Value::UInt(r)) if r >= x && r >= y
                    )
                });
                consider_ensures(format!("r <= {an} && r <= {bn}"), &|case, v| {
                    matches!(
                        (&case.args[i], &case.args[j], v),
                        (Value::UInt(x), Value::UInt(y), Value::UInt(r)) if r <= x && r <= y
                    )
                });
            }
        }
        consider_ensures("r != 0".into(), &|_, v| *v != Value::UInt(0));
    }

    // Drop trivially true clauses (r >= 0 on unsigned) and duplicates, including the
    // symmetric spellings of the same predicate (`a + b` vs `b + a`, `r >= a && r >= b`).
    let mut seen = std::collections::HashSet::new();
    out.retain(|candidate| {
        if matches!(candidate.text.as_str(), "r >= 0") {
            return false;
        }
        seen.insert((candidate.kind, canonical(&candidate.text)))
    });
    out
}

/// A canonical spelling of a clause text, so symmetric duplicates collapse.
fn canonical(text: &str) -> String {
    let mut parts: Vec<String> = text
        .split(" && ")
        .map(|part| canonical_part(part))
        .collect();
    parts.sort();
    parts.join(" && ")
}

fn canonical_part(part: &str) -> String {
    // `r <= a + b` and `r <= b + a` are the same predicate.
    let tokens: Vec<&str> = part.split_whitespace().collect();
    if tokens.len() == 5 && tokens[3] == "+" {
        let mut operands = [tokens[2], tokens[4]];
        operands.sort();
        return format!("{} {} {} + {}", tokens[0], tokens[1], operands[0], operands[1]);
    }
    // `r == a || r == b` and `r == b || r == a` are the same predicate.
    if part.contains(" || ") {
        let mut alts: Vec<&str> = part.split(" || ").collect();
        alts.sort();
        return alts.join(" || ");
    }
    part.to_string()
}

/// Implements `accept`: install and freeze clauses.
pub fn accept(global: &Global, args: &AcceptArgs) -> Result<i32> {
    let dir = global.dir.as_deref().unwrap_or_else(|| Path::new("."));
    let manifest = match Manifest::load(dir) {
        Ok(manifest) => manifest,
        Err(err) => {
            eprintln!("error: {err:#}");
            return Ok(EXIT_USAGE);
        }
    };
    let contracts_path = dir.join(CONTRACTS_FILE);
    let mut contracts = match ContractSet::load(&contracts_path) {
        Ok(contracts) => contracts,
        Err(err) => {
            eprintln!("error: {err:#}");
            return Ok(EXIT_USAGE);
        }
    };
    if args.ids.is_empty() && !args.all {
        eprintln!("error: give clause ids or --all");
        return Ok(EXIT_USAGE);
    }
    let mut accepted = 0usize;
    if args.all {
        for clause in &mut contracts.clauses {
            if clause.status() == ClauseStatus::Candidate {
                clause.accept();
                accepted += 1;
            }
        }
    } else {
        for id in &args.ids {
            let Some(clause) = contracts.clauses.iter_mut().find(|c| &c.id == id) else {
                eprintln!("error: no clause with id {id:?}");
                return Ok(EXIT_USAGE);
            };
            if clause.status() == ClauseStatus::Candidate {
                clause.accept();
                accepted += 1;
            }
        }
    }
    if accepted == 0 {
        eprintln!("error: no candidate clauses were accepted");
        return Ok(EXIT_FAIL);
    }
    contracts.clauses_sha256 = Some(contracts.accepted_digest());
    contracts.save(&contracts_path)?;

    // Install the accepted clauses into the port source.
    let paths = crate::scaffold::Paths::new(dir);
    let installed = if paths.port.is_file() {
        crate::scaffold::rewrite_contracts(&paths.port, &contracts)?
    } else {
        false
    };

    if global.json {
        println!(
            "{}",
            serde_json::json!({
                "ok": true,
                "accepted": accepted,
                "installed": installed,
                "clauses": contracts.accepted().len(),
            })
        );
    } else {
        println!("accepted {accepted} clauses ({} total)", contracts.accepted().len());
        if installed {
            println!("installed them in {}", paths.port.display());
        } else {
            println!("note: no port file yet; run `scaffold` to write it with these clauses");
        }
    }
    let _ = manifest;
    Ok(EXIT_PASS)
}
