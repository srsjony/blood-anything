//! `audit`: the recorded history of record, accept and gate runs.

use std::path::Path;

use anyhow::Result;

use crate::cli::{Global, EXIT_PASS, EXIT_USAGE};
use crate::manifest::Manifest;

/// Implements `audit`.
pub fn run(global: &Global) -> Result<i32> {
    let dir = global.dir.as_deref().unwrap_or_else(|| Path::new("."));
    if let Err(err) = Manifest::load(dir) {
        eprintln!("error: {err:#}");
        return Ok(EXIT_USAGE);
    }
    let entries = crate::log::read(dir);
    if global.json {
        println!("{}", serde_json::json!({"ok": true, "entries": entries}));
    } else if entries.is_empty() {
        println!("no audit entries yet; run `record`, `accept` or `gate`");
    } else {
        println!("{:<22} {:<10} {}", "at", "event", "detail");
        for entry in &entries {
            let at = entry["at"].as_str().unwrap_or("");
            let event = entry["event"].as_str().unwrap_or("");
            let detail = match event {
                "gate" => format!(
                    "behavior={} verification={} held_out={} seed={}",
                    entry["behavior"].as_str().unwrap_or("?"),
                    entry["verification"].as_str().unwrap_or("?"),
                    entry["held_out"],
                    entry["held_out_seed"]
                ),
                "record" => format!(
                    "cases={} seed={}",
                    entry["cases"], entry["seed"]
                ),
                "accept" => format!(
                    "accepted={} total={}",
                    entry["accepted"], entry["clauses"]
                ),
                _ => String::new(),
            };
            println!("{:<22} {:<10} {}", at, event, detail);
        }
    }
    Ok(EXIT_PASS)
}
