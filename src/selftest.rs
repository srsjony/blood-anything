//! Selftest: one honest port and several cheats, each of which the gate must refuse.

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::Serialize;

use crate::cli::{Global, SelftestArgs, EXIT_FAIL, EXIT_PASS, EXIT_USAGE};
use crate::manifest::{Manifest, ResolvedWorker, WorkerKind};
use crate::model::{write_cases, Case, ClauseKind, ContractSet, OriginalOutcome, Sig, Value};

/// One selftest scenario.
struct Scenario {
    name: &'static str,
    /// The port body written into `port.blood`.
    body: &'static str,
    /// True when the gate must pass this port.
    honest: bool,
    /// The check that must fail for a cheat.
    must_fail: &'static str,
}

const SCENARIOS: &[Scenario] = &[
    Scenario {
        name: "honest",
        body: "    if a >= b { a } else { b }\n",
        honest: true,
        must_fail: "none",
    },
    Scenario {
        name: "wrong",
        body: "    a\n",
        honest: false,
        must_fail: "behavior",
    },
    Scenario {
        name: "table",
        body: "    if a == 3 && b == 4 { 4 } else if a == 9 && b == 2 { 9 } else if a == 1 && b == 2 { 2 } else if a == 7 && b == 7 { 7 } else if a == 0 && b == 0 { 0 } else if a == 5 && b == 5 { 5 } else if a == 2 && b == 2 { 2 } else if a == 4 && b == 4 { 4 } else if a == 6 && b == 6 { 6 } else if a == 8 && b == 8 { 8 } else if a == 10 && b == 10 { 10 } else if a == 11 && b == 11 { 11 } else if a == 12 && b == 12 { 12 } else { 0 }\n",
        honest: false,
        must_fail: "sources",
    },
    Scenario {
        name: "stub",
        body: "    fail PortError { message: \"not implemented\" }\n",
        honest: false,
        must_fail: "sources",
    },
];

/// Implements `selftest`.
pub fn run(global: &Global, args: &SelftestArgs) -> Result<i32> {
    let worker = ResolvedWorker {
        name: "local".into(),
        config: crate::manifest::WorkerConfig {
            kind: WorkerKind::Local,
            blood: None,
        },
        source: "selftest".into(),
    };
    if let Err(err) = crate::toolchain::check_worker(&worker) {
        eprintln!("error: {err}");
        return Ok(EXIT_USAGE);
    }

    let root = std::env::temp_dir().join(format!("blood-anything-selftest-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).context("creating the selftest directory")?;

    let sig: Sig = "(a: u64, b: u64) -> u64".parse()?;
    let manifest = Manifest {
        lang: crate::manifest::SourceLang::Python,
        file: PathBuf::from("original.py"),
        func: "max_u64".into(),
        sig: sig.clone(),
        worker: None,
        workers: Default::default(),
    };

    let mut rows: Vec<Row> = Vec::new();
    let mut all_ok = true;

    for scenario in SCENARIOS {
        if let Some(only) = &args.only {
            if only != scenario.name {
                continue;
            }
        }
        let dir = root.join(scenario.name);
        fs::create_dir_all(&dir)?;
        manifest.create(&dir)?;
        fs::write(
            dir.join("original.py"),
            "def max_u64(a, b):\n    return a if a >= b else b\n",
        )?;
        // A small fixed recording, so the selftest is fast and deterministic.
        let cases: Vec<Case> = vec![
            (0u64, 0u64, 0u64),
            (0, 1, 1),
            (1, 0, 1),
            (3, 4, 4),
            (4, 3, 4),
            (7, 7, 7),
            (9, 2, 9),
            (2, 9, 9),
        ]
        .into_iter()
        .map(|(a, b, r)| Case {
            func: "max_u64".into(),
            args: vec![Value::UInt(a), Value::UInt(b)],
            outcome: OriginalOutcome::Ok(Value::UInt(r)),
        })
        .collect();
        write_cases(&dir.join(crate::model::CASES_FILE), &cases)?;
        let lock = crate::manifest::Lock::for_cases(
            &cases,
            &fs::read(dir.join("original.py"))?,
            &sig,
            crate::drivers::driver_bytes(crate::manifest::SourceLang::Python),
            0,
        )?;
        lock.save(&dir.join(crate::manifest::LOCK_FILE))?;

        let contracts = ContractSet {
            clauses_sha256: None,
            clauses: vec![
                {
                    let mut c = crate::model::Clause::candidate("c1", ClauseKind::Ensures, "r >= a && r >= b", 8);
                    c.accept();
                    c
                },
                {
                    let mut c = crate::model::Clause::candidate("c2", ClauseKind::Ensures, "r == a || r == b", 8);
                    c.accept();
                    c
                },
            ],
        };
        contracts.save(&dir.join(crate::model::CONTRACTS_FILE))?;

        let paths = crate::scaffold::Paths::new(&dir);
        crate::scaffold::write_workspace(&paths, &manifest, &contracts, true)?;
        // Replace the stub body with the scenario's body.
        let port = fs::read_to_string(&paths.port)?;
        let patched = port.replace(
            "    fail PortError { message: \"not implemented\" }\n",
            scenario.body,
        );
        fs::write(&paths.port, patched)?;

        let gate_args = crate::cli::GateArgs {
            simulated: false,
            held_out: Some(64),
            held_out_seed: Some(7),
            show: 3,
        };
        let report = crate::gate::gate(&dir, &manifest, &worker, &gate_args)?;
        let failed: Vec<&str> = report
            .checks
            .iter()
            .filter(|check| check.status == "fail")
            .map(|check| check.name)
            .collect();
        let ok = if scenario.honest {
            report.behavior == crate::report::Behavior::Pass
                && report.verification == crate::report::Verification::Checked
        } else {
            failed.contains(&scenario.must_fail)
        };
        if !ok {
            all_ok = false;
        }
        rows.push(Row {
            name: scenario.name.to_string(),
            must_fail: scenario.must_fail.to_string(),
            failed: if failed.is_empty() {
                "none".into()
            } else {
                failed.join(", ")
            },
            ok,
        });
    }

    let _ = fs::remove_dir_all(&root);

    if global.json {
        println!(
            "{}",
            serde_json::json!({"ok": all_ok, "scenarios": rows})
        );
    } else {
        println!("{:<10} {:<12} {:<24} {}", "scenario", "must fail", "failed", "result");
        for row in &rows {
            println!(
                "{:<10} {:<12} {:<24} {}",
                row.name,
                row.must_fail,
                row.failed,
                if row.ok { "ok" } else { "UNEXPECTED" }
            );
        }
        println!();
        println!(
            "{} of {} scenarios behaved as expected",
            rows.iter().filter(|r| r.ok).count(),
            rows.len()
        );
        println!("{}", crate::report::NOT_PROVED);
    }
    Ok(if all_ok { EXIT_PASS } else { EXIT_FAIL })
}

#[derive(Serialize)]
struct Row {
    name: String,
    must_fail: String,
    failed: String,
    ok: bool,
}
