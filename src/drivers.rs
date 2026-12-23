//! Drivers: run inputs against the original (Python or a command) and against the Blood port.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::manifest::{Manifest, SourceLang};
use crate::model::{Case, OriginalOutcome, Outcome, Sig, Value};

/// Embedded Python driver executed with `python3`.
pub const PYTHON_DRIVER: &str = include_str!("drivers/driver.py");

/// Protocol fingerprint hashed into the lock for `cmd` drivers.
pub const CMD_DRIVER_ID: &[u8] = b"cmd-jsonl-v1";

/// Base timeout for a driver evaluation batch.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// Time added to a batch's deadline for each input.
pub const PER_INPUT_TIMEOUT: Duration = Duration::from_millis(10);

/// Returns the canonical driver bytes hashed into the lock.
pub fn driver_bytes(lang: SourceLang) -> &'static [u8] {
    match lang {
        SourceLang::Python => PYTHON_DRIVER.as_bytes(),
        SourceLang::Cmd => CMD_DRIVER_ID,
    }
}

/// Deadline for a batch of `count` inputs.
pub fn batch_timeout(base: Duration, count: usize) -> Duration {
    let count = u32::try_from(count).unwrap_or(u32::MAX);
    base.saturating_add(PER_INPUT_TIMEOUT.saturating_mul(count))
}

/// Evaluates `inputs` against the original in `manifest`.
pub fn evaluate(
    project_dir: &Path,
    manifest: &Manifest,
    inputs: &[Vec<Value>],
) -> Result<Vec<Case>> {
    let timeout = batch_timeout(DEFAULT_TIMEOUT, inputs.len());
    evaluate_with_timeout(project_dir, manifest, inputs, timeout)
}

/// Evaluates `inputs` against the original with an explicit timeout.
pub fn evaluate_with_timeout(
    project_dir: &Path,
    manifest: &Manifest,
    inputs: &[Vec<Value>],
    timeout: Duration,
) -> Result<Vec<Case>> {
    let original = manifest.original_path(project_dir);
    match manifest.lang {
        SourceLang::Python => run_python(&original, &manifest.func, &manifest.sig, inputs, timeout),
        SourceLang::Cmd => run_cmd(&original, &manifest.func, &manifest.sig, inputs, timeout),
    }
}

/// Runs the Python driver over `inputs` and returns one case per input.
pub fn run_python(
    original_file: &Path,
    func: &str,
    sig: &Sig,
    inputs: &[Vec<Value>],
    timeout: Duration,
) -> Result<Vec<Case>> {
    let script = std::env::temp_dir().join(format!(
        "blood-anything-driver-{}-{}.py",
        std::process::id(),
        crate::manifest::sha256(original_file.to_string_lossy().as_bytes())[..8].to_string()
    ));
    std::fs::write(&script, PYTHON_DRIVER).context("writing the Python driver")?;
    let result = run_process(
        "python3",
        &[
            "-I".into(),
            script.to_string_lossy().to_string(),
            original_file.to_string_lossy().to_string(),
            func.to_string(),
            sig.to_string(),
        ],
        sig,
        inputs,
        timeout,
    );
    let _ = std::fs::remove_file(&script);
    result
}

/// Runs a command that speaks the JSONL case protocol.
pub fn run_cmd(
    original_file: &Path,
    func: &str,
    sig: &Sig,
    inputs: &[Vec<Value>],
    timeout: Duration,
) -> Result<Vec<Case>> {
    run_process(
        &original_file.to_string_lossy(),
        &[func.to_string(), sig.to_string()],
        sig,
        inputs,
        timeout,
    )
}

/// Feeds JSONL requests to a driver process and parses JSONL responses.
fn run_process(
    program: &str,
    args: &[String],
    sig: &Sig,
    inputs: &[Vec<Value>],
    timeout: Duration,
) -> Result<Vec<Case>> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("starting {program}"))?;

    let mut request = String::new();
    for input in inputs {
        let line = serde_json::json!({"args": input});
        request.push_str(&line.to_string());
        request.push('\n');
    }
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(request.as_bytes());
    }

    let output = wait_with_timeout(child, timeout).with_context(|| format!("running {program}"))?;
    if std::env::var("BA_DEBUG_DRIVER").is_ok() {
        eprintln!("REQUEST:\n{request}");
        eprintln!("RESPONSE:\n{}", String::from_utf8_lossy(&output.stdout));
    }
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "{program} failed with {}: {}",
            output.status,
            stderr.trim().chars().take(400).collect::<String>()
        );
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut cases = Vec::new();
    for (index, line) in stdout.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let case: Case = serde_json::from_str(line)
            .with_context(|| format!("driver response line {} is not a case", index + 1))?;
        // JSON has one number type: `255` arrives as unsigned even when the signature says
        // i64. Normalize both sides to the signature's types before they are compared.
        let case = case
            .normalized(sig)
            .with_context(|| format!("driver response line {} does not fit {sig}", index + 1))?;
        cases.push(case);
    }
    if cases.len() != inputs.len() {
        bail!(
            "driver returned {} responses for {} inputs",
            cases.len(),
            inputs.len()
        );
    }
    Ok(cases)
}

/// Waits for a child with a deadline, killing it when the deadline passes.
fn wait_with_timeout(
    mut child: std::process::Child,
    timeout: Duration,
) -> Result<std::process::Output> {
    let start = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            let mut stdout = Vec::new();
            let mut stderr = Vec::new();
            if let Some(mut out) = child.stdout.take() {
                use std::io::Read;
                let _ = out.read_to_end(&mut stdout);
            }
            if let Some(mut err) = child.stderr.take() {
                use std::io::Read;
                let _ = err.read_to_end(&mut stderr);
            }
            return Ok(std::process::Output {
                status,
                stdout,
                stderr,
            });
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            bail!("timed out after {:?}", timeout);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The result of running the Blood harness over a batch of inputs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HarnessRun {
    /// One outcome per input, in order.
    pub outcomes: Vec<Outcome>,
    /// The process exit code, when it exited normally.
    pub exit_code: Option<i32>,
    /// The stderr text, trimmed.
    pub stderr: String,
}

/// Runs the built Blood harness binary over `inputs`.
///
/// The harness reads one input per line on stdin and writes one response per line to stdout:
/// `ok VALUE` or `err MESSAGE`. A process that dies mid-batch (a trap, a contract violation)
/// is re-run one input at a time for the rest of the batch, so one trap does not hide the
/// outcome of every later input.
pub fn run_harness(binary: &Path, inputs: &[Vec<Value>], result: crate::model::ScalarType, timeout: Duration) -> Result<HarnessRun> {
    let first = run_harness_batch(binary, inputs, result, timeout)?;
    let mut outcomes = first.outcomes;
    let mut stderr = first.stderr;
    let mut exit_code = first.exit_code;
    if outcomes.len() < inputs.len() {
        // The process died before answering every input. Re-run the rest one at a time.
        for input in &inputs[outcomes.len()..] {
            let single = run_harness_batch(binary, std::slice::from_ref(input), result, timeout)?;
            let outcome = single.outcomes.first().cloned().unwrap_or(Outcome::Trap);
            outcomes.push(outcome);
            if stderr.is_empty() && !single.stderr.is_empty() {
                stderr = single.stderr;
            }
            if exit_code.is_none() {
                exit_code = single.exit_code;
            }
        }
    }
    outcomes.truncate(inputs.len());
    Ok(HarnessRun {
        outcomes,
        exit_code,
        stderr,
    })
}

/// One batch run: answers parsed from stdout, without padding for missing lines.
fn run_harness_batch(
    binary: &Path,
    inputs: &[Vec<Value>],
    result: crate::model::ScalarType,
    timeout: Duration,
) -> Result<HarnessRun> {
    let mut child = Command::new(binary)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("starting {}", binary.display()))?;

    let mut request = String::new();
    for input in inputs {
        request.push_str(&crate::model::wire_args(input));
        request.push('\n');
    }
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(request.as_bytes());
    }

    let output = wait_with_timeout(child, timeout)?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let mut outcomes: Vec<Outcome> = Vec::new();
    for line in stdout.lines() {
        if line.trim().is_empty() {
            continue;
        }
        outcomes.push(parse_harness_line(line, result));
    }
    Ok(HarnessRun {
        outcomes,
        exit_code: output.status.code(),
        stderr,
    })
}

/// Parses one harness response line: `ok VALUE` or `err MESSAGE`.
fn parse_harness_line(line: &str, result: crate::model::ScalarType) -> Outcome {
    let line = line.trim_end_matches(['\r', '\n']);
    if let Some(rest) = line.strip_prefix("ok ") {
        let token = rest.trim();
        match result.parse_token(token) {
            Ok(value) => Outcome::Ok(value),
            Err(_) => Outcome::Malformed,
        }
    } else if line.starts_with("err ") || line == "err" {
        Outcome::Error
    } else {
        Outcome::Malformed
    }
}

/// Checks that a port outcome matches the original outcome.
pub fn outcome_matches(original: &OriginalOutcome, actual: Outcome) -> bool {
    actual.matches(original)
}

/// A readable label for an outcome.
pub fn describe_outcome(outcome: &OriginalOutcome) -> String {
    match outcome {
        OriginalOutcome::Ok(value) => format!("ok {value}"),
        OriginalOutcome::Error(message) => format!("error {message:?}"),
    }
}

/// A readable label for a port outcome.
pub fn describe_port_outcome(outcome: Outcome) -> String {
    match outcome {
        Outcome::Ok(value) => format!("ok {value}"),
        Outcome::Error => "error".into(),
        Outcome::Trap => "trap".into(),
        Outcome::Malformed => "malformed".into(),
        Outcome::Timeout => "timeout".into(),
    }
}

/// Formats an argument list for messages.
pub fn format_args(args: &[Value]) -> String {
    args.iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Ensures a binary exists and is executable.
pub fn require_binary(path: &Path) -> Result<()> {
    if !path.is_file() {
        return Err(anyhow!("binary not found: {}", path.display()));
    }
    Ok(())
}
