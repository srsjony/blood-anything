//! Check tools and worker.

use std::path::Path;
use std::process::Command;

use anyhow::Result;

use crate::cli::{DoctorArgs, Global, EXIT_PASS, EXIT_USAGE, EXIT_WORKER};
use crate::manifest::{Manifest, ResolvedWorker, WorkerKind};

/// One tool check.
struct Tool {
    name: String,
    found: bool,
    version: String,
    hint: &'static str,
}

/// Implements `doctor`.
pub fn run(global: &Global, _args: &DoctorArgs) -> Result<i32> {
    let dir = global.dir.as_deref().unwrap_or_else(|| Path::new("."));
    let manifest = Manifest::load(dir).ok();
    let worker = match manifest.as_ref() {
        Some(manifest) => ResolvedWorker::resolve(global, manifest).ok(),
        None => None,
    };

    let mut tools = Vec::new();
    tools.push(check_tool("blood", &["--version"], "install Blood: https://github.com/anomalyco/blood"));
    tools.push(check_tool("python3", &["--version"], "needed for Python originals"));
    tools.push(check_tool("rustc", &["--version"], "only needed to build blood-anything from source"));

    let mut ok = true;
    if global.json {
        let entries: Vec<_> = tools
            .iter()
            .map(|t| {
                serde_json::json!({
                    "name": t.name,
                    "found": t.found,
                    "version": t.version,
                    "hint": t.hint,
                })
            })
            .collect();
        println!("{}", serde_json::json!({"ok": ok, "tools": entries}));
    } else {
        println!("{:<10} {:<8} {}", "tool", "status", "version");
        for tool in &tools {
            println!(
                "{:<10} {:<8} {}",
                tool.name,
                if tool.found { "ok" } else { "missing" },
                tool.version
            );
            if !tool.found {
                println!("           {}", tool.hint);
            }
        }
        println!();
        match (&manifest, &worker) {
            (Some(manifest), Some(worker)) => {
                println!(
                    "project: {} ({} -> {})",
                    manifest.func, manifest.sig, manifest.file.display()
                );
                println!(
                    "worker: {} ({:?}, from {})",
                    worker.name, worker.config.kind, worker.source
                );
                if worker.config.kind == WorkerKind::Local && !tools[0].found {
                    println!("worker unavailable: the local worker needs `blood` on PATH");
                    ok = false;
                }
            }
            (None, _) => println!("project: no {} in {}", crate::manifest::MANIFEST_FILE, dir.display()),
            _ => {}
        }
    }

    if !tools[0].found && worker.as_ref().is_some_and(|w| w.config.kind == WorkerKind::Local) {
        return Ok(EXIT_WORKER);
    }
    let _ = &mut ok;
    Ok(EXIT_PASS)
}

fn check_tool(program: &str, args: &[&str], hint: &'static str) -> Tool {
    match Command::new(program).args(args).output() {
        Ok(output) if output.status.success() => {
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let text = if text.is_empty() {
                String::from_utf8_lossy(&output.stderr).trim().to_string()
            } else {
                text
            };
            Tool {
                name: program.to_string(),
                found: true,
                version: text.lines().next().unwrap_or("").to_string(),
                hint,
            }
        }
        _ => Tool {
            name: program.to_string(),
            found: false,
            version: String::new(),
            hint,
        },
    }
}

/// Ensures the project directory exists.
pub fn require_dir(dir: &Path) -> Result<()> {
    if !dir.is_dir() {
        anyhow::bail!("not a directory: {}", dir.display());
    }
    Ok(())
}

/// Exit code helper for a missing project.
pub fn usage_exit() -> i32 {
    EXIT_USAGE
}
