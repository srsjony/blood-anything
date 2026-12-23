//! `mcp`: a stdio Model Context Protocol server, so a coding agent can drive the tool.
//!
//! Speaks JSON-RPC 2.0 over stdin/stdout: `initialize`, `tools/list`, `tools/call`.
//! Read-only tools run without asking; `gate` and `mutate` build and run code, so they are
//! listed as such in their description.

use std::io::{BufRead, Write};
use std::path::PathBuf;

use anyhow::Result;
use serde_json::{json, Value};

use crate::cli::{Global, EXIT_PASS, EXIT_USAGE};

/// One tool the server exposes.
struct Tool {
    name: &'static str,
    description: &'static str,
    /// JSON schema properties for arguments.
    props: Value,
    required: &'static [&'static str],
}

fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "status",
            description: "Where the project stands: cases, port state, clauses. Read-only.",
            props: json!({}),
            required: &[],
        },
        Tool {
            name: "record",
            description: "Sample inputs, run the original, write cases.jsonl and the lock.",
            props: json!({
                "cases": {"type": "integer", "description": "Number of inputs (default 256)"},
                "seed": {"type": "integer", "description": "Sampling seed (default 0)"},
                "exhaustive": {"type": "boolean", "description": "Enumerate the whole domain"}
            }),
            required: &[],
        },
        Tool {
            name: "scaffold",
            description: "Generate the blood/ workspace: package, harness, tests, port stub.",
            props: json!({"force": {"type": "boolean"}}),
            required: &[],
        },
        Tool {
            name: "infer",
            description: "Mine candidate requires/ensures clauses from the recording.",
            props: json!({}),
            required: &[],
        },
        Tool {
            name: "accept",
            description: "Install and freeze candidate clauses into port.blood.",
            props: json!({
                "ids": {"type": "array", "items": {"type": "string"}},
                "all": {"type": "boolean"}
            }),
            required: &[],
        },
        Tool {
            name: "compare",
            description: "Replay the recording against the built port. Builds and runs the port.",
            props: json!({"case": {"type": "integer", "description": "Replay one case number"}}),
            required: &[],
        },
        Tool {
            name: "gate",
            description: "Run every check: recording, behavior, held-out, contracts, build, tests, sources. Builds and runs the port.",
            props: json!({
                "held_out": {"type": "integer", "description": "Held-out inputs (default: domain or 10,000)"},
                "held_out_seed": {"type": "integer"},
                "simulated": {"type": "boolean", "description": "Skip the contract check"}
            }),
            required: &[],
        },
        Tool {
            name: "explain",
            description: "Show what the original and the port do for one input. Builds and runs the port.",
            props: json!({
                "case": {"type": "integer", "description": "Case number in cases.jsonl"},
                "args": {"type": "array", "items": {"type": "string"}, "description": "Arguments to check"}
            }),
            required: &[],
        },
        Tool {
            name: "fuzz",
            description: "Fresh inputs through both sides, beyond the recording. Builds and runs the port.",
            props: json!({
                "count": {"type": "integer", "description": "Number of fresh inputs (default 1000)"},
                "seed": {"type": "integer"}
            }),
            required: &[],
        },
        Tool {
            name: "doctor",
            description: "Check tools and worker. Read-only.",
            props: json!({}),
            required: &[],
        },
    ]
}

/// Implements `mcp`.
pub fn run(global: &Global) -> Result<i32> {
    let dir: PathBuf = global
        .dir
        .clone()
        .unwrap_or_else(|| PathBuf::from("."));
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(line) => line,
            Err(_) => break,
        };
        if line.trim().is_empty() {
            continue;
        }
        let request: Value = match serde_json::from_str(&line) {
            Ok(value) => value,
            Err(_) => continue,
        };
        let id = request.get("id").cloned();
        let method = request.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let response = match method {
            "initialize" => Some(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "blood-anything", "version": env!("CARGO_PKG_VERSION")}
            })),
            "tools/list" => Some(json!({
                "tools": tools().iter().map(|t| json!({
                    "name": t.name,
                    "description": t.description,
                    "inputSchema": {
                        "type": "object",
                        "properties": t.props,
                        "required": t.required
                    }
                })).collect::<Vec<_>>()
            })),
            "tools/call" => {
                let name = request
                    .get("params")
                    .and_then(|p| p.get("name"))
                    .and_then(|n| n.as_str())
                    .unwrap_or("");
                let args = request
                    .get("params")
                    .and_then(|p| p.get("arguments"))
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                Some(call_tool(&dir, name, &args))
            }
            "notifications/initialized" | "notifications/cancelled" => None,
            _ => Some(json!({"error": {"code": -32601, "message": "method not found"}})),
        };
        let Some(result) = response else { continue };
        let envelope = match id {
            Some(id) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            None => json!({"jsonrpc": "2.0", "result": result}),
        };
        if writeln!(stdout, "{envelope}").is_err() {
            break;
        }
        let _ = stdout.flush();
    }
    Ok(EXIT_PASS)
}

/// Runs one tool as a subprocess of this same binary, so its output is captured and
/// never leaks into the JSON-RPC stream.
fn call_tool(dir: &std::path::Path, name: &str, args: &Value) -> Value {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(err) => {
            return json!({
                "content": [{"type": "text", "text": format!("cannot find this binary: {err}")}],
                "isError": true
            });
        }
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("-C").arg(dir).arg("--json");
    match name {
        "status" => {
            cmd.arg("status");
        }
        "record" => {
            cmd.arg("record");
            if let Some(n) = args.get("cases").and_then(|v| v.as_u64()) {
                cmd.arg("--cases").arg(n.to_string());
            }
            if let Some(n) = args.get("seed").and_then(|v| v.as_u64()) {
                cmd.arg("--seed").arg(n.to_string());
            }
            if args.get("exhaustive").and_then(|v| v.as_bool()).unwrap_or(false) {
                cmd.arg("--exhaustive");
            }
        }
        "scaffold" => {
            cmd.arg("scaffold");
            if args.get("force").and_then(|v| v.as_bool()).unwrap_or(false) {
                cmd.arg("--force");
            }
        }
        "infer" => {
            cmd.arg("infer");
        }
        "accept" => {
            cmd.arg("accept");
            if args.get("all").and_then(|v| v.as_bool()).unwrap_or(false) {
                cmd.arg("--all");
            }
            if let Some(ids) = args.get("ids").and_then(|v| v.as_array()) {
                for id in ids {
                    if let Some(id) = id.as_str() {
                        cmd.arg(id);
                    }
                }
            }
        }
        "compare" => {
            cmd.arg("compare");
            if let Some(n) = args.get("case").and_then(|v| v.as_u64()) {
                cmd.arg("--case").arg(n.to_string());
            }
        }
        "gate" => {
            cmd.arg("gate");
            if let Some(n) = args.get("held_out").and_then(|v| v.as_u64()) {
                cmd.arg("--held-out").arg(n.to_string());
            }
            if let Some(n) = args.get("held_out_seed").and_then(|v| v.as_u64()) {
                cmd.arg("--held-out-seed").arg(n.to_string());
            }
            if args.get("simulated").and_then(|v| v.as_bool()).unwrap_or(false) {
                cmd.arg("--simulated");
            }
        }
        "explain" => {
            cmd.arg("explain");
            if let Some(n) = args.get("case").and_then(|v| v.as_u64()) {
                cmd.arg("--case").arg(n.to_string());
            }
            if let Some(list) = args.get("args").and_then(|v| v.as_array()) {
                cmd.arg("--");
                for a in list {
                    if let Some(a) = a.as_str() {
                        cmd.arg(a);
                    }
                }
            }
        }
        "fuzz" => {
            cmd.arg("fuzz");
            if let Some(n) = args.get("count").and_then(|v| v.as_u64()) {
                cmd.arg("--count").arg(n.to_string());
            }
            if let Some(n) = args.get("seed").and_then(|v| v.as_u64()) {
                cmd.arg("--seed").arg(n.to_string());
            }
        }
        "doctor" => {
            cmd.arg("doctor");
        }
        other => {
            return json!({
                "content": [{"type": "text", "text": format!("unknown tool {other:?}")}],
                "isError": true
            });
        }
    }
    match cmd.output() {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let mut text = stdout;
            if !stderr.is_empty() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&stderr);
            }
            json!({
                "content": [{"type": "text", "text": text}],
                "isError": !output.status.success()
            })
        }
        Err(err) => json!({
            "content": [{"type": "text", "text": format!("error: {err}")}],
            "isError": true
        }),
    }
}

/// Prints the client configuration for this server.
pub fn config_hint() -> String {
    json!({
        "mcpServers": {
            "blood-anything": {
                "command": "blood-anything",
                "args": ["-C", "/absolute/path/to/project", "mcp"]
            }
        }
    })
    .to_string()
}

/// Exit code for a bad invocation.
pub fn usage_exit() -> i32 {
    EXIT_USAGE
}
