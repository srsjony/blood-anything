//! Shared status vocabulary for reports.

use std::fmt;

use serde::Serialize;

/// Behaviour status: does the port agree with the original on the inputs checked?
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Behavior {
    Pass,
    Fail,
}

impl fmt::Display for Behavior {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
        })
    }
}

/// Verification status: what the contracts and checks establish.
///
/// Blood's `requires`/`ensures` are runtime entry and exit contracts, not a static proof
/// system. The strongest status this tool reports is therefore `checked`: every accepted
/// clause held at run time on every input replayed. It never reports `proved`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verification {
    /// Every check passed and every accepted clause held on every replayed input.
    Checked,
    /// Behaviour passed but no accepted clause was installed.
    Unchecked,
    /// A check failed.
    Failed,
    /// Contracts were not run (`--simulated`).
    Skipped,
}

impl fmt::Display for Verification {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Checked => "checked",
            Self::Unchecked => "unchecked",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        })
    }
}

/// The sentence every report ends with, so no reader mistakes a check for a proof.
pub const NOT_PROVED: &str = "not proved: equivalence with the original";

/// One named check with its status and evidence.
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub status: &'static str,
    pub detail: String,
}
