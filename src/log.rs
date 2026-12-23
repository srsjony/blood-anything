//! Append-only audit log: every record, accept and gate result, in `blood/audit.jsonl`.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

/// Appends one JSON line to `blood/audit.jsonl` under the project directory.
/// Failures are ignored: the log is a convenience, never a gate.
pub fn append(dir: &Path, value: &serde_json::Value) {
    let log_dir = dir.join(crate::scaffold::WORKSPACE_DIR);
    let _ = std::fs::create_dir_all(&log_dir);
    let path = log_dir.join("audit.jsonl");
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) else {
        return;
    };
    let mut entry = value.clone();
    if let Some(obj) = entry.as_object_mut() {
        obj.insert(
            "at".into(),
            serde_json::Value::String(now_iso8601()),
        );
    }
    let _ = writeln!(file, "{}", entry);
}

/// Reads the audit log lines, newest last.
pub fn read(dir: &Path) -> Vec<serde_json::Value> {
    let path = dir.join(crate::scaffold::WORKSPACE_DIR).join("audit.jsonl");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// The current UTC time in ISO-8601, without a dependency.
pub fn now_iso8601() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let (y, mo, d) = civil_from_days(days as i64);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

/// Howard Hinnant's days-from-civil inverse.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}
