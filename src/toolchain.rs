//! Building and testing the generated Blood workspace.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde::Serialize;

use crate::manifest::{ResolvedWorker, WorkerKind};
use crate::scaffold::Paths;

/// The result of a `blood build`.
#[derive(Debug, Clone, Serialize)]
pub struct BuildReport {
    pub ok: bool,
    pub binary: Option<PathBuf>,
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<i32>,
}

/// The result of a `blood test`.
#[derive(Debug, Clone, Serialize)]
pub struct TestReport {
    pub ok: bool,
    pub passed: u64,
    pub failed: u64,
    pub refused: u64,
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<i32>,
}

/// A worker that could not run.
#[derive(Debug)]
pub struct WorkerUnavailable(pub String);

impl std::fmt::Display for WorkerUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for WorkerUnavailable {}

/// Checks that the worker's Blood compiler is present and runnable.
pub fn check_worker(worker: &ResolvedWorker) -> Result<String> {
    if worker.config.kind == WorkerKind::Fake {
        return Ok("fake worker: no Blood compiler is run".into());
    }
    let program = worker.blood_program();
    let output = Command::new(&program)
        .arg("--version")
        .output()
        .with_context(|| format!("running {program} --version (is Blood installed and on PATH?)"))?;
    if !output.status.success() {
        bail!("{program} --version failed: {}", String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Builds the generated Blood workspace and returns the path to the binary.
pub fn build(worker: &ResolvedWorker, paths: &Paths) -> Result<BuildReport> {
    if worker.config.kind == WorkerKind::Fake {
        return Ok(BuildReport {
            ok: true,
            binary: None,
            stdout: "fake worker: build skipped".into(),
            stderr: String::new(),
            exit_code: Some(0),
        });
    }
    let program = worker.blood_program();
    let output = Command::new(&program)
        .arg("build")
        .current_dir(&paths.root)
        .output()
        .with_context(|| format!("running {program} build in {}", paths.root.display()))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let ok = output.status.success();
    let binary = if ok {
        let candidate = paths.root.join(crate::scaffold::NAMESPACE);
        if candidate.is_file() {
            Some(candidate)
        } else {
            None
        }
    } else {
        None
    };
    Ok(BuildReport {
        ok,
        binary,
        stdout,
        stderr,
        exit_code: output.status.code(),
    })
}

/// Runs `blood test` in the generated workspace.
pub fn test(worker: &ResolvedWorker, paths: &Paths) -> Result<TestReport> {
    if worker.config.kind == WorkerKind::Fake {
        return Ok(TestReport {
            ok: true,
            passed: 0,
            failed: 0,
            refused: 0,
            stdout: "fake worker: tests skipped".into(),
            stderr: String::new(),
            exit_code: Some(0),
        });
    }
    let program = worker.blood_program();
    let output = Command::new(&program)
        .arg("test")
        .current_dir(&paths.root)
        .output()
        .with_context(|| format!("running {program} test in {}", paths.root.display()))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    // The summary line can arrive on either stream.
    let (passed, failed, refused) = parse_test_counts(&format!("{stdout}\n{stderr}"));
    let ok = output.status.success() && failed == 0 && refused == 0 && passed > 0;
    Ok(TestReport {
        ok,
        passed,
        failed,
        refused,
        stdout,
        stderr,
        exit_code: output.status.code(),
    })
}

/// Parses the `passed=N failed=N refused=N` summary `blood test` prints.
fn parse_test_counts(stdout: &str) -> (u64, u64, u64) {
    let mut passed = 0;
    let mut failed = 0;
    let mut refused = 0;
    for line in stdout.lines() {
        for token in line.split_whitespace() {
            if let Some(rest) = token.strip_prefix("passed=") {
                passed = rest.parse().unwrap_or(passed);
            } else if let Some(rest) = token.strip_prefix("failed=") {
                failed = rest.parse().unwrap_or(failed);
            } else if let Some(rest) = token.strip_prefix("refused=") {
                refused = rest.parse().unwrap_or(refused);
            }
        }
    }
    (passed, failed, refused)
}

/// Runs a built binary with a deadline, returning its exit code and stderr.
pub fn run_binary(binary: &Path, args: &[String], timeout: Duration) -> Result<(Option<i32>, String)> {
    let mut child = Command::new(binary)
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .with_context(|| format!("starting {}", binary.display()))?;
    let start = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            let mut stderr = String::new();
            if let Some(mut err) = child.stderr.take() {
                use std::io::Read;
                let _ = err.read_to_string(&mut stderr);
            }
            return Ok((status.code(), stderr));
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Ok((None, "timed out".into()));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
