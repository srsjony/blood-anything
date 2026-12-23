//! Command line surface and dispatch.

use std::ffi::OsString;
use std::path::PathBuf;

use anyhow::Result;
use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::{
    audit, bench, compare, contract, doctor, explain, fuzz, gate, guide, infer, manifest, mcp,
    mutate, record, report_cmd, scaffold, selftest,
};

/// Exit code: every check passed.
pub const EXIT_PASS: i32 = 0;
/// Exit code: a check failed.
pub const EXIT_FAIL: i32 = 1;
/// Exit code: usage or configuration error.
pub const EXIT_USAGE: i32 = 2;
/// Exit code: the Blood compiler is unavailable.
pub const EXIT_WORKER: i32 = 3;

#[derive(Parser, Debug)]
#[command(
    name = "blood-anything",
    version,
    about = "Port code to Blood, compare it against the original, then check its contracts."
)]
pub struct Cli {
    #[command(flatten)]
    pub global: Global,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Args, Debug, Clone)]
pub struct Global {
    /// Project directory.
    #[arg(short = 'C', global = true, value_name = "DIR")]
    pub dir: Option<PathBuf>,
    /// Worker name from the configuration: local or fake.
    #[arg(long, global = true, value_name = "NAME")]
    pub worker: Option<String>,
    /// Machine-readable output.
    #[arg(long, global = true)]
    pub json: bool,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Write blood-anything.toml.
    Init(InitArgs),
    /// Write cases.jsonl and the lock.
    Record(RecordArgs),
    /// Generate the blood/ workspace.
    Scaffold(ScaffoldArgs),
    /// Replay recorded cases against the port.
    Compare(CompareArgs),
    /// Mine candidate contracts from the recording.
    Infer(InferArgs),
    /// Install and freeze clauses.
    Accept(AcceptArgs),
    /// Run every check: recording, behavior, held-out, contracts, build, tests.
    Gate(GateArgs),
    /// Check tools and worker.
    Doctor(DoctorArgs),
    /// Honest port plus cheats, checked by the gate.
    Selftest(SelftestArgs),
    /// Print the current status of the project.
    Status(StatusArgs),
    /// Show what the original and the port do for one input.
    Explain(ExplainArgs),
    /// Fresh inputs through both sides, beyond the recording.
    Fuzz(FuzzArgs),
    /// The recorded history of record, accept and gate runs.
    Audit(AuditArgs),
    /// Write REPORT.md and a pull-request card from the last gate.
    Report(ReportArgs),
    /// Plant mistakes in the port and check that the gate catches each one.
    Mutate(MutateArgs),
    /// Time the original against the port.
    Bench(BenchArgs),
    /// Run a stdio MCP server so a coding agent can drive the tool.
    Mcp(McpArgs),
    /// Print the pages that teach an agent this tool and Blood.
    Guide(GuideArgs),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Lang {
    Python,
    Cmd,
}

#[derive(Args, Debug)]
pub struct InitArgs {
    /// Directory to initialise.
    #[arg(id = "init_dir", value_name = "DIR")]
    pub dir: PathBuf,
    #[arg(long, value_enum)]
    pub lang: Option<Lang>,
    /// Original source file.
    #[arg(long)]
    pub file: Option<PathBuf>,
    /// Function name.
    #[arg(long = "fn", value_name = "NAME")]
    pub func: Option<String>,
    /// Signature, e.g. "(x: u64, y: u64) -> u64".
    #[arg(long)]
    pub sig: Option<String>,
}

#[derive(Args, Debug)]
pub struct RecordArgs {
    /// Number of inputs to sample (1 to 2^20), capped by the domain size.
    #[arg(long, default_value_t = 256)]
    pub cases: u64,
    /// Seed for reproducible sampling (default: 0).
    #[arg(long)]
    pub seed: Option<u64>,
    /// Record every input instead of sampling (domain limit: 2^20 inputs).
    #[arg(long)]
    pub exhaustive: bool,
}

#[derive(Args, Debug)]
pub struct ScaffoldArgs {
    /// Replace modified generated files. User-owned files are preserved.
    #[arg(long)]
    pub force: bool,
}

#[derive(Args, Debug)]
pub struct CompareArgs {
    /// Replay one case by its 1-based line number in cases.jsonl.
    #[arg(long, value_name = "N")]
    pub case: Option<u64>,
    /// Show at most this many mismatches.
    #[arg(long, default_value_t = 10, value_name = "N")]
    pub show: usize,
}

#[derive(Args, Debug)]
pub struct InferArgs {}

#[derive(Args, Debug)]
pub struct AcceptArgs {
    /// Candidate ids.
    pub ids: Vec<String>,
    /// Accept every candidate.
    #[arg(long)]
    pub all: bool,
}

#[derive(Args, Debug)]
pub struct GateArgs {
    /// Check behaviour only; contracts are not run.
    #[arg(long)]
    pub simulated: bool,
    /// Held-out inputs to check, 1 to 2^20 (default: every unrecorded input up to 2^20, else 10,000).
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u64).range(1..=1 << 20))]
    pub held_out: Option<u64>,
    /// Seed for the held-out sample (default: drawn at random and printed).
    #[arg(long, value_name = "N")]
    pub held_out_seed: Option<u64>,
    /// Show at most this many mismatches per check.
    #[arg(long, default_value_t = 10, value_name = "N")]
    pub show: usize,
}

#[derive(Args, Debug)]
pub struct DoctorArgs {}

#[derive(Args, Debug)]
pub struct SelftestArgs {
    /// Run a single scenario by name, e.g. wrong.
    #[arg(long, value_name = "NAME")]
    pub only: Option<String>,
}

#[derive(Args, Debug)]
pub struct StatusArgs {}

#[derive(Args, Debug)]
pub struct ExplainArgs {
    /// Case number in cases.jsonl (1-based).
    #[arg(long, value_name = "N")]
    pub case: Option<u64>,
    /// Arguments to check, e.g. `-- 3 4`.
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    pub args: Vec<String>,
}

#[derive(Args, Debug)]
pub struct FuzzArgs {
    /// Number of fresh inputs.
    #[arg(long, default_value_t = 1000, value_name = "N")]
    pub count: u64,
    /// Seed for the sample (default: drawn at random and printed).
    #[arg(long, value_name = "N")]
    pub seed: Option<u64>,
    /// Show at most this many mismatches.
    #[arg(long, default_value_t = 10, value_name = "N")]
    pub show: usize,
}

#[derive(Args, Debug)]
pub struct AuditArgs {}

#[derive(Args, Debug)]
pub struct ReportArgs {
    /// Skip the pull-request card.
    #[arg(long)]
    pub no_card: bool,
}

#[derive(Args, Debug)]
pub struct MutateArgs {
    /// Held-out inputs to check each mutant against.
    #[arg(long, default_value_t = 100, value_name = "N")]
    pub held_out: u64,
    /// Seed for the held-out sample.
    #[arg(long, value_name = "N")]
    pub held_out_seed: Option<u64>,
    /// Stop after this many mutants (0 = all).
    #[arg(long, default_value_t = 0, value_name = "N")]
    pub limit: usize,
}

#[derive(Args, Debug)]
pub struct BenchArgs {
    /// Rounds to time (the median round is reported).
    #[arg(long, default_value_t = 5, value_name = "N")]
    pub rounds: u32,
}

#[derive(Args, Debug)]
pub struct McpArgs {
    /// Print the client configuration and exit.
    #[arg(long)]
    pub config: bool,
}

#[derive(Args, Debug)]
pub struct GuideArgs {
    /// Page to print: loop, blood, errors, porting.
    pub page: Option<String>,
    /// List the pages.
    #[arg(long)]
    pub list: bool,
}

/// Run a parsed command line and return the exit code.
pub fn dispatch(cli: &Cli) -> Result<i32> {
    let g = &cli.global;
    match &cli.command {
        Command::Init(a) => manifest::init(g, a),
        Command::Record(a) => record::run(g, a),
        Command::Scaffold(a) => scaffold::run(g, a),
        Command::Compare(a) => compare::run(g, a),
        Command::Infer(a) => infer::run(g, a),
        Command::Accept(a) => contract::accept(g, a),
        Command::Gate(a) => gate::run(g, a),
        Command::Doctor(a) => doctor::run(g, a),
        Command::Selftest(a) => selftest::run(g, a),
        Command::Status(_) => crate::status::run(g),
        Command::Explain(a) => explain::run(g, a),
        Command::Fuzz(a) => fuzz::run(g, a),
        Command::Audit(_) => audit::run(g),
        Command::Report(a) => report_cmd::run(g, a),
        Command::Mutate(a) => mutate::run(g, a),
        Command::Bench(a) => bench::run(g, a),
        Command::Mcp(a) => {
            if a.config {
                println!("{}", mcp::config_hint());
                Ok(EXIT_PASS)
            } else {
                mcp::run(g)
            }
        }
        Command::Guide(a) => guide::run(g, a),
    }
}

/// Parse `args` (including argv[0]) and run; clap handles usage errors and help.
pub fn run_args<I, T>(args: I) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(e) => e.exit(),
    };
    match dispatch(&cli) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            EXIT_USAGE
        }
    }
}

/// Entry point used by `main`.
pub fn main_exit() -> i32 {
    run_args(std::env::args_os())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    fn parse(args: &[&str]) -> Cli {
        Cli::try_parse_from(std::iter::once("blood-anything").chain(args.iter().copied()))
            .expect("parse")
    }

    #[test]
    fn clap_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn global_flags_parse_anywhere() {
        let c = parse(&["record", "-C", "p", "--worker", "w", "--json"]);
        assert_eq!(c.global.dir, Some(PathBuf::from("p")));
        assert_eq!(c.global.worker.as_deref(), Some("w"));
        assert!(c.global.json);
    }

    #[test]
    fn init_flags() {
        let c = parse(&[
            "init",
            "d",
            "--lang",
            "python",
            "--file",
            "a.py",
            "--fn",
            "max",
            "--sig",
            "(x: u64, y: u64) -> u64",
        ]);
        let Command::Init(a) = c.command else {
            panic!()
        };
        assert_eq!(a.lang, Some(Lang::Python));
        assert_eq!(a.func.as_deref(), Some("max"));
        assert_eq!(a.sig.as_deref(), Some("(x: u64, y: u64) -> u64"));
    }

    #[test]
    fn record_defaults_and_flags() {
        let Command::Record(a) = parse(&["record"]).command else {
            panic!()
        };
        assert_eq!(a.cases, 256);
        let Command::Record(a) =
            parse(&["record", "--cases", "9", "--seed", "3", "--exhaustive"]).command
        else {
            panic!()
        };
        assert_eq!((a.cases, a.seed, a.exhaustive), (9, Some(3), true));
    }

    #[test]
    fn gate_rejects_zero_held_out() {
        let zero = Cli::try_parse_from(["blood-anything", "gate", "--held-out", "0"]);
        assert!(zero.is_err());
        let huge = Cli::try_parse_from(["blood-anything", "gate", "--held-out", "1048577"]);
        assert!(huge.is_err());
    }
}
