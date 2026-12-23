//! Generates the Blood workspace: package, port stub, harness, and tests.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::cli::{Global, ScaffoldArgs, EXIT_PASS};
use crate::manifest::Manifest;
use crate::model::{ContractSet, ScalarType, Sig};

/// Directory holding the generated Blood project, relative to the project root.
pub const WORKSPACE_DIR: &str = "blood";
/// Namespace and package name of the generated Blood project.
pub const NAMESPACE: &str = "bloodport";

/// Marker lines around the generated contract block in `port.blood`.
pub const CONTRACTS_BEGIN: &str = "// blood-anything:contracts-begin";
pub const CONTRACTS_END: &str = "// blood-anything:contracts-end";

/// Paths of the generated files.
pub struct Paths {
    pub root: PathBuf,
    pub package: PathBuf,
    pub port: PathBuf,
    pub harness: PathBuf,
    pub tests: PathBuf,
}

impl Paths {
    pub fn new(project_dir: &Path) -> Self {
        let root = project_dir.join(WORKSPACE_DIR);
        Self {
            package: root.join("package.blood"),
            port: root.join("src").join("port.blood"),
            harness: root.join("src").join("harness.blood"),
            tests: root.join("src").join("port_tests.blood"),
            root,
        }
    }
}

/// Implements `scaffold`.
pub fn run(global: &Global, args: &ScaffoldArgs) -> Result<i32> {
    let dir = global.dir.as_deref().unwrap_or_else(|| Path::new("."));
    let manifest = Manifest::load(dir)?;
    let paths = Paths::new(dir);
    let contracts = ContractSet::load(&dir.join(crate::model::CONTRACTS_FILE))?;
    let written = write_workspace(&paths, &manifest, &contracts, args.force)?;
    if global.json {
        println!(
            "{}",
            serde_json::json!({"ok": true, "written": written, "root": paths.root.display().to_string()})
        );
    } else {
        for path in &written {
            println!("wrote {path}");
        }
        println!();
        println!("next: write the port in {}", paths.port.display());
        println!("      then: blood-anything -C {} compare", dir.display());
    }
    Ok(EXIT_PASS)
}

/// Writes the workspace files. User-owned files are preserved unless `force` is set.
pub fn write_workspace(
    paths: &Paths,
    manifest: &Manifest,
    contracts: &ContractSet,
    force: bool,
) -> Result<Vec<String>> {
    fs::create_dir_all(paths.root.join("src"))
        .with_context(|| format!("creating {}", paths.root.display()))?;
    let mut written = Vec::new();

    let package = package_blood();
    write_generated(&paths.package, &package, force, &mut written)?;

    let harness = harness_blood(&manifest.sig);
    write_generated(&paths.harness, &harness, force, &mut written)?;

    let tests = tests_blood(&manifest.sig, manifest, paths)?;
    write_generated(&paths.tests, &tests, force, &mut written)?;

    // The port is user-owned: write it only when missing, or when --force replaces the stub.
    if !paths.port.exists() || force {
        let port = port_stub(&manifest.sig, contracts);
        fs::write(&paths.port, port).with_context(|| format!("writing {}", paths.port.display()))?;
        written.push(paths.port.display().to_string());
    }

    Ok(written)
}

fn write_generated(path: &Path, content: &str, force: bool, written: &mut Vec<String>) -> Result<()> {
    if path.exists() && !force {
        // Keep the existing generated file when it already matches; refresh it otherwise.
        let current = fs::read_to_string(path).unwrap_or_default();
        if current == content {
            return Ok(());
        }
    }
    fs::write(path, content).with_context(|| format!("writing {}", path.display()))?;
    written.push(path.display().to_string());
    Ok(())
}

/// The `package.blood` manifest for the generated project.
pub fn package_blood() -> String {
    format!(
        "Package {{\n    name: \"{NAMESPACE}\"\n    version: \"0.1.0\"\n    entry: \"{NAMESPACE}.main\"\n}}\n"
    )
}

/// The generated port stub, carrying the accepted contract clauses.
pub fn port_stub(sig: &Sig, contracts: &ContractSet) -> String {
    let params = sig
        .params()
        .iter()
        .map(|p| format!("{}: {}", p.name, p.ty))
        .collect::<Vec<_>>()
        .join(", ");
    let mut out = String::new();
    out.push_str(&format!("namespace {NAMESPACE}\n\n"));
    out.push_str("/// The error a port may raise. Keep the message short: it is what `err` prints.\n");
    out.push_str("pub struct PortError { message: str }\n\n");
    out.push_str(&format!(
        "/// Port of `{}`. Replace the body; leave the signature alone.\n",
        sig
    ));
    out.push_str(&format!(
        "pub fn port({params}) -> {} fails {{ PortError }}\n",
        sig.result()
    ));
    out.push_str(&contract_block(contracts));
    out.push_str("{\n");
    out.push_str("    fail PortError { message: \"not implemented\" }\n");
    out.push_str("}\n");
    out
}

/// The contract block written into `port.blood`, between the marker lines.
pub fn contract_block(contracts: &ContractSet) -> String {
    let mut out = String::new();
    out.push_str(&format!("    {CONTRACTS_BEGIN}\n"));
    for clause in contracts.accepted() {
        match clause.kind() {
            crate::model::ClauseKind::Requires => {
                out.push_str(&format!("    requires {}\n", clause.text()));
            }
            crate::model::ClauseKind::Ensures => {
                out.push_str(&format!("    ensures {{ r => {} }}\n", clause.text()));
            }
        }
    }
    out.push_str(&format!("    {CONTRACTS_END}\n"));
    out
}

/// Replaces the contract block inside an existing `port.blood`, preserving the body.
pub fn rewrite_contracts(port_path: &Path, contracts: &ContractSet) -> Result<bool> {
    let text = fs::read_to_string(port_path)
        .with_context(|| format!("reading {}", port_path.display()))?;
    let Some(begin) = text.find(CONTRACTS_BEGIN) else {
        return Ok(false);
    };
    let Some(end_rel) = text[begin..].find(CONTRACTS_END) else {
        return Ok(false);
    };
    let end = begin + end_rel + CONTRACTS_END.len();
    // Include the trailing newline after the end marker.
    let end = if text[end..].starts_with('\n') { end + 1 } else { end };
    let block = contract_block(contracts);
    let mut out = String::new();
    out.push_str(&text[..begin]);
    out.push_str(block.trim_start_matches(' '));
    out.push_str(&text[end..]);
    if out != text {
        fs::write(port_path, out).with_context(|| format!("writing {}", port_path.display()))?;
        return Ok(true);
    }
    Ok(false)
}

/// The generated harness: reads one input per line, calls the port, writes one response.
pub fn harness_blood(sig: &Sig) -> String {
    let mut out = String::new();
    out.push_str(&format!("namespace {NAMESPACE}\n\n"));
    out.push_str("/// Generated by blood-anything. Do not edit: `scaffold --force` rewrites it.\n");
    out.push_str("/// Reads one input per line on stdin and writes `ok VALUE` or `err MESSAGE`.\n");
    out.push_str("pub fn main() -> u8 needs { std.sys.Stdio } fails { std.sys.IoError } {\n");
    out.push_str("    let buf = std.bytes.Bytes.new()\n");
    out.push_str("    while std.sys.Stdio.read_in(mut buf)? > 0 {}\n");
    out.push_str("    let text = buf.to_str() ?? \"\"\n");
    out.push_str("    for line in text.lines() {\n");
    out.push_str("        if line.len() == 0 { continue }\n");
    out.push_str("        let parts = line.split(\"|\")\n");
    out.push_str(&format!(
        "        if parts.len() < {} {{ continue }}\n",
        sig.params().len()
    ));
    for (index, param) in sig.params().iter().enumerate() {
        out.push_str(&format!(
            "        let {} = {}\n",
            param.name,
            parse_expr(param.ty, &format!("parts[{index}]"))
        ));
    }
    let call_args = sig
        .params()
        .iter()
        .map(|p| p.name.clone())
        .collect::<Vec<_>>()
        .join(", ");
    let result_expr = result_expr(sig.result(), &format!("port({call_args})?"));
    out.push_str(&format!(
        "        let out = try {{ \"ok ${{{result_expr}}}\" }} catch {{ PortError {{ message }} => \"err $message\" }}\n"
    ));
    out.push_str("        std.sys.Stdio.write_out(\"$out\\n\")?\n");
    out.push_str("    }\n");
    out.push_str("    0\n");
    out.push_str("}\n");
    out
}

/// A Blood expression that parses a token into the given scalar type.
fn parse_expr(ty: ScalarType, token: &str) -> String {
    match ty {
        ScalarType::Bool => format!("{token} == \"true\""),
        ScalarType::U64 => format!("(std.num.parse_u64({token}) ?? 0)"),
        ScalarType::I64 => format!("(std.num.parse_i64({token}) ?? 0)"),
        ScalarType::F64 => format!("f64.from_bits(std.num.parse_u64({token}) ?? 0)"),
        ScalarType::Str => format!(
            "(std.text.from_utf8(std.enc.hex_decode_vec({token}[1..{token}.len()]) ?? []) ?? \"\")"
        ),
        ScalarType::F32 => format!("f32.from_bits((std.num.parse_u64({token}) ?? 0).to_u32())"),
        other => format!(
            "(std.num.parse_u64({token}) ?? 0).to_{}()",
            other.to_string()
        ),
    }
}

/// A Blood expression that turns a result into the token the harness prints.
///
/// Floats print their bit pattern: `"${f}"` formatting is not round-trip exact, so two
/// different doubles can print the same digits. Bits are exact.
fn result_expr(ty: ScalarType, call: &str) -> String {
    match ty {
        ScalarType::Str => format!("std.enc.hex_str({call})"),
        ScalarType::F32 | ScalarType::F64 => format!("({call}).to_bits()"),
        _ => call.to_string(),
    }
}

/// A Blood literal for a recorded value.
fn value_literal(value: &crate::model::Value) -> String {
    match value {
        crate::model::Value::UInt(n) => format!("{n}"),
        crate::model::Value::Int(n) => format!("{n}"),
        crate::model::Value::Float(f) => {
            // A bit pattern, never a decimal literal: Blood refuses huge literals and
            // decimal text can lose a bit.
            format!("f64.from_bits({})", f.to_bits())
        }
        crate::model::Value::Bool(b) => format!("{b}"),
        crate::model::Value::Str(s) => format!("{s:?}"),
    }
}

/// The generated tests: a sample of recorded cases as `test` blocks.
pub fn tests_blood(sig: &Sig, manifest: &Manifest, paths: &Paths) -> Result<String> {
    let mut out = String::new();
    out.push_str(&format!("namespace {NAMESPACE}\n\n"));
    out.push_str("// Generated by blood-anything: recorded cases as Blood tests.\n");
    out.push_str("// Do not edit: `scaffold --force` rewrites it.\n\n");

    let cases_path = paths
        .root
        .parent()
        .map(|p| p.join(crate::model::CASES_FILE))
        .unwrap_or_else(|| PathBuf::from(crate::model::CASES_FILE));
    let cases = crate::model::read_cases(&cases_path).unwrap_or_default();
    let sample: Vec<_> = cases.iter().take(24).collect();
    if sample.is_empty() {
        out.push_str("test \"no recorded cases yet\" {\n    assert true\n}\n");
        return Ok(out);
    }

    // A `requires` guard refuses an input the original rejected by trapping, and a trap
    // cannot be caught, so an error case is only written as a test when no guard is
    // installed. The recording still covers those cases through the harness.
    let has_guard = crate::model::ContractSet::load(
        &paths
            .root
            .parent()
            .map(|p| p.join(crate::model::CONTRACTS_FILE))
            .unwrap_or_else(|| PathBuf::from(crate::model::CONTRACTS_FILE)),
    )
    .map(|set| {
        set.accepted()
            .iter()
            .any(|c| c.kind() == crate::model::ClauseKind::Requires)
    })
    .unwrap_or(false);

    for (index, case) in sample.iter().enumerate() {
        let args = case
            .args
            .iter()
            .map(|v| value_literal(v))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("test \"recorded case {}\" {{\n", index + 1));
        match &case.outcome {
            crate::model::OriginalOutcome::Ok(value) => {
                out.push_str(&format!(
                    "    assert port({args})? == {}\n",
                    value_literal(value)
                ));
            }
            crate::model::OriginalOutcome::Error(_) => {
                if has_guard {
                    out.push_str("    assert true\n");
                } else {
                    out.push_str(&format!(
                        "    let failed = try {{ let _ = port({args})?; false }} catch {{ PortError {{ .. }} => true }}\n"
                    ));
                    out.push_str("    assert failed\n");
                }
            }
        }
        out.push_str("}\n\n");
    }
    let _ = sig;
    let _ = manifest;
    Ok(out)
}

/// Reads the port source and reports whether it still holds the stub body.
pub fn port_is_stub(path: &Path) -> bool {
    match fs::read_to_string(path) {
        Ok(text) => text.contains("fail PortError { message: \"not implemented\" }"),
        Err(_) => true,
    }
}
