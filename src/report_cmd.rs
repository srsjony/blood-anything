//! `report`: write REPORT.md and a pull-request card from the last gate.

use std::path::Path;

use anyhow::Result;

use crate::cli::{Global, ReportArgs, EXIT_PASS, EXIT_USAGE};
use crate::manifest::Manifest;
use crate::model::{read_cases, ContractSet, CASES_FILE, CONTRACTS_FILE};
use crate::scaffold::Paths;

/// Implements `report`.
pub fn run(global: &Global, args: &ReportArgs) -> Result<i32> {
    let dir = global.dir.as_deref().unwrap_or_else(|| Path::new("."));
    let manifest = match Manifest::load(dir) {
        Ok(manifest) => manifest,
        Err(err) => {
            eprintln!("error: {err:#}");
            return Ok(EXIT_USAGE);
        }
    };
    let cases = read_cases(&dir.join(CASES_FILE)).unwrap_or_default();
    let contracts = ContractSet::load(&dir.join(CONTRACTS_FILE)).unwrap_or_default();
    let paths = Paths::new(dir);
    let entries = crate::log::read(dir);
    let last_gate = entries
        .iter()
        .rev()
        .find(|entry| entry["event"] == "gate")
        .cloned();

    let mut out = String::new();
    out.push_str(&format!("# blood-anything report: `{}`\n\n", manifest.func));
    out.push_str(&format!("- signature: `{}`\n", manifest.sig));
    out.push_str(&format!("- original: `{}`\n", manifest.file.display()));
    out.push_str(&format!("- recorded cases: {}\n", cases.len()));
    out.push_str(&format!(
        "- accepted clauses: {}\n",
        contracts.accepted().len()
    ));
    out.push_str(&format!(
        "- port: `{}`\n\n",
        paths.port.strip_prefix(dir).unwrap_or(&paths.port).display()
    ));

    if let Some(gate) = &last_gate {
        out.push_str("## Last gate\n\n");
        out.push_str(&format!(
            "- behavior: **{}**\n",
            gate["behavior"].as_str().unwrap_or("?")
        ));
        out.push_str(&format!(
            "- verification: **{}**\n",
            gate["verification"].as_str().unwrap_or("?")
        ));
        out.push_str(&format!("- held-out inputs: {}\n", gate["held_out"]));
        out.push_str(&format!("- held-out seed: {}\n", gate["held_out_seed"]));
        out.push_str(&format!("- at: {}\n\n", gate["at"].as_str().unwrap_or("")));
    }

    out.push_str("## Accepted clauses\n\n");
    let accepted = contracts.accepted();
    if accepted.is_empty() {
        out.push_str("None. Run `infer` and `accept --all` to install clauses.\n\n");
    } else {
        for clause in &accepted {
            match clause.kind() {
                crate::model::ClauseKind::Requires => {
                    out.push_str(&format!("- `requires {}`\n", clause.text()));
                }
                crate::model::ClauseKind::Ensures => {
                    out.push_str(&format!("- `ensures {{ r => {} }}`\n", clause.text()));
                }
            }
        }
        out.push('\n');
    }

    out.push_str("## What this does not show\n\n");
    out.push_str(
        "Blood's `requires` and `ensures` are runtime entry and exit contracts, not a static\n\
         proof system. `checked` means every accepted clause held while the port ran the\n\
         recorded and held-out inputs above. It does not mean the port is equivalent to the\n\
         original on inputs nobody ran.\n\n",
    );
    out.push_str(&format!("{}\n", crate::report::NOT_PROVED));

    let report_path = dir.join("REPORT.md");
    std::fs::write(&report_path, &out)?;

    if !args.no_card {
        let card = format!(
            "blood-anything: `{}`\n\nbehavior: {}\nverification: {}\ncases: {}\nclauses: {}\n\n{}\n",
            manifest.func,
            last_gate
                .as_ref()
                .and_then(|g| g["behavior"].as_str())
                .unwrap_or("not run"),
            last_gate
                .as_ref()
                .and_then(|g| g["verification"].as_str())
                .unwrap_or("not run"),
            cases.len(),
            contracts.accepted().len(),
            crate::report::NOT_PROVED
        );
        std::fs::write(dir.join("REPORT.card.txt"), card)?;
    }

    if global.json {
        println!(
            "{}",
            serde_json::json!({"ok": true, "report": report_path.display().to_string()})
        );
    } else {
        println!("wrote {}", report_path.display());
    }
    Ok(EXIT_PASS)
}
