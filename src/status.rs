//! Print the current status of a project.

use std::path::Path;

use anyhow::Result;

use crate::cli::{Global, EXIT_PASS, EXIT_USAGE};
use crate::manifest::{Lock, Manifest, LOCK_FILE};
use crate::model::{read_cases, ContractSet, CASES_FILE, CONTRACTS_FILE};
use crate::scaffold::Paths;

/// Implements `status`.
pub fn run(global: &Global) -> Result<i32> {
    let dir = global.dir.as_deref().unwrap_or_else(|| Path::new("."));
    let manifest = match Manifest::load(dir) {
        Ok(manifest) => manifest,
        Err(err) => {
            eprintln!("error: {err:#}");
            return Ok(EXIT_USAGE);
        }
    };
    let cases = read_cases(&dir.join(CASES_FILE)).unwrap_or_default();
    let lock = Lock::load(&dir.join(LOCK_FILE)).ok();
    let contracts = ContractSet::load(&dir.join(CONTRACTS_FILE)).unwrap_or_default();
    let paths = Paths::new(dir);
    let port_exists = paths.port.is_file();
    let stub = crate::scaffold::port_is_stub(&paths.port);
    let accepted = contracts.accepted().len();
    let candidates = contracts
        .clauses
        .iter()
        .filter(|c| c.status() == crate::model::ClauseStatus::Candidate)
        .count();

    let original_ok = lock.as_ref().is_some_and(|lock| {
        std::fs::read(manifest.original_path(dir))
            .map(|bytes| crate::manifest::sha256(&bytes) == lock.original_sha256)
            .unwrap_or(false)
    });

    if global.json {
        println!(
            "{}",
            serde_json::json!({
                "ok": true,
                "func": manifest.func,
                "sig": manifest.sig.to_string(),
                "cases": cases.len(),
                "recording_fresh": original_ok,
                "port_exists": port_exists,
                "port_is_stub": stub,
                "accepted_clauses": accepted,
                "candidate_clauses": candidates,
            })
        );
    } else {
        println!("project:  {} {}", manifest.func, manifest.sig);
        println!("original: {} ({})", manifest.file.display(), if original_ok { "unchanged" } else { "changed or not recorded" });
        println!("cases:    {}", cases.len());
        println!(
            "port:     {}",
            if !port_exists {
                "missing (run `scaffold`)"
            } else if stub {
                "stub (write the port)"
            } else {
                "implemented"
            }
        );
        println!("clauses:  {accepted} accepted, {candidates} candidates");
        println!();
        println!("next: blood-anything -C {} gate", dir.display());
    }
    Ok(EXIT_PASS)
}
