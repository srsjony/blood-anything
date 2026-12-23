//! Shared signatures, recording formats, and contract lifecycle.

use std::fmt;
use std::fs;
use std::path::Path;
use std::str::FromStr;

use anyhow::{anyhow, bail, ensure, Context, Result};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Recording filename relative to the project directory.
pub const CASES_FILE: &str = "cases.jsonl";
/// Contract filename relative to the project directory.
pub const CONTRACTS_FILE: &str = "contracts.toml";

/// Types available to the original function and the port.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScalarType {
    U8,
    U16,
    U32,
    U64,
    Bool,
}

impl ScalarType {
    /// Tests the value's JSON type and, for integers, its width.
    pub fn accepts(self, value: Value) -> bool {
        match (self, value) {
            (Self::U8, Value::UInt(n)) => u8::try_from(n).is_ok(),
            (Self::U16, Value::UInt(n)) => u16::try_from(n).is_ok(),
            (Self::U32, Value::UInt(n)) => u32::try_from(n).is_ok(),
            (Self::U64, Value::UInt(_)) | (Self::Bool, Value::Bool(_)) => true,
            _ => false,
        }
    }

    /// The largest value this type can hold, for integer types.
    pub fn max(self) -> u64 {
        match self {
            Self::U8 => u8::MAX as u64,
            Self::U16 => u16::MAX as u64,
            Self::U32 => u32::MAX as u64,
            Self::U64 => u64::MAX,
            Self::Bool => 1,
        }
    }

    /// Parses the decimal or Boolean token used by the harness.
    pub fn parse_value(self, token: &str) -> Result<Value> {
        let value = if self == Self::Bool {
            Value::Bool(token.parse().context("expected true or false")?)
        } else {
            ensure!(
                !token.is_empty() && token.bytes().all(|byte| byte.is_ascii_digit()),
                "expected an unsigned decimal integer"
            );
            Value::UInt(token.parse().context("expected an unsigned 64-bit integer")?)
        };
        ensure!(self.accepts(value), "value {value} is out of range for {self}");
        Ok(value)
    }
}

impl fmt::Display for ScalarType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::U8 => "u8",
            Self::U16 => "u16",
            Self::U32 => "u32",
            Self::U64 => "u64",
            Self::Bool => "bool",
        })
    }
}

impl FromStr for ScalarType {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "u8" => Ok(Self::U8),
            "u16" => Ok(Self::U16),
            "u32" => Ok(Self::U32),
            "u64" => Ok(Self::U64),
            "bool" => Ok(Self::Bool),
            _ => Err(anyhow!(
                "unsupported scalar type {s:?}; expected u8, u16, u32, u64, or bool"
            )),
        }
    }
}

/// A recording value, represented as a JSON unsigned integer or Boolean.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(untagged)]
pub enum Value {
    UInt(u64),
    Bool(bool),
}

impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ValueVisitor;

        impl serde::de::Visitor<'_> for ValueVisitor {
            type Value = Value;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "an unsigned integer up to {} or a boolean", u64::MAX)
            }

            fn visit_bool<E: serde::de::Error>(self, b: bool) -> Result<Value, E> {
                Ok(Value::Bool(b))
            }

            fn visit_u64<E: serde::de::Error>(self, n: u64) -> Result<Value, E> {
                Ok(Value::UInt(n))
            }

            fn visit_i64<E: serde::de::Error>(self, n: i64) -> Result<Value, E> {
                u64::try_from(n).map(Value::UInt).map_err(|_| {
                    E::custom(format_args!(
                        "negative number {n}: only unsigned integers (u8 to u64) and booleans are supported"
                    ))
                })
            }

            fn visit_f64<E: serde::de::Error>(self, n: f64) -> Result<Value, E> {
                Err(E::custom(format_args!(
                    "{n} is not an unsigned 64-bit integer: write a whole number"
                )))
            }

            fn visit_str<E: serde::de::Error>(self, s: &str) -> Result<Value, E> {
                Err(E::custom(format_args!(
                    "string {s:?}: write numbers and booleans without quotes"
                )))
            }
        }

        deserializer.deserialize_any(ValueVisitor)
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UInt(n) => n.fmt(f),
            Self::Bool(b) => b.fmt(f),
        }
    }
}

/// A named parameter in signature order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parameter {
    /// Name used in the signature and clauses.
    pub name: String,
    /// The parameter's scalar type.
    pub ty: ScalarType,
}

/// A validated signature, serialized as `(x: u8, y: u8) -> u8`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sig {
    params: Vec<Parameter>,
    result: ScalarType,
}

impl Sig {
    /// Returns the one to three parameters, in call order.
    pub fn params(&self) -> &[Parameter] {
        &self.params
    }

    /// Returns the result type.
    pub fn result(&self) -> ScalarType {
        self.result
    }

    /// Checks the argument count and each argument's type and range.
    pub fn validate_args(&self, args: &[Value]) -> Result<()> {
        ensure!(
            args.len() == self.params.len(),
            "expected {} arguments, got {}",
            self.params.len(),
            args.len()
        );
        for (param, value) in self.params.iter().zip(args) {
            ensure!(
                param.ty.accepts(*value),
                "argument {} ({value}) does not fit {}",
                param.name,
                param.ty
            );
        }
        Ok(())
    }
}

// Names a parameter cannot have: keywords of Blood and of the generated harness.
const RESERVED_NAMES: &[&str] = &[
    "Self", "as", "break", "const", "continue", "else", "ensures", "enum", "false", "fn", "for",
    "if", "impl", "in", "let", "loop", "match", "move", "mut", "priv", "pub", "requires", "return",
    "self", "struct", "true", "type", "where", "while", "namespace", "test", "provide", "needs",
    "fails", "fail", "defer", "errdefer", "is", "and", "or", "not", "line", "parts", "out", "buf",
    "text", "args", "port", "result", "r", "s", "v", "x",
];

/// Accepts a function name usable in generated Blood code.
pub fn is_identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    name != "_"
        && !RESERVED_NAMES.contains(&name)
        && bytes
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

impl FromStr for Sig {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        let (params, result) = s
            .split_once("->")
            .context("expected '(name: type, ...) -> type'")?;
        let params = params.trim();
        let params = params
            .strip_prefix('(')
            .and_then(|inner| inner.strip_suffix(')'))
            .context("expected parenthesized parameters")?
            .trim();
        let params = params.strip_suffix(',').unwrap_or(params);
        let mut parsed: Vec<Parameter> = Vec::new();
        for param in params.split(',') {
            let (name, ty) = param
                .split_once(':')
                .context("expected a named parameter 'name: type'")?;
            let name = name.trim();
            ensure!(is_identifier(name), "invalid parameter name {name:?}");
            ensure!(
                !parsed.iter().any(|param| param.name == name),
                "duplicate parameter name {name:?}"
            );
            parsed.push(Parameter {
                name: name.to_owned(),
                ty: ty.trim().parse()?,
            });
            ensure!(parsed.len() <= 3, "expected one to three parameters");
        }
        ensure!(!parsed.is_empty(), "expected at least one parameter");
        Ok(Self {
            params: parsed,
            result: result.trim().parse()?,
        })
    }
}

impl fmt::Display for Sig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("(")?;
        for (index, param) in self.params.iter().enumerate() {
            if index > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{}: {}", param.name, param.ty)?;
        }
        write!(f, ") -> {}", self.result)
    }
}

impl Serialize for Sig {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Sig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

/// The two outcomes that can be recorded from the original.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OriginalOutcome {
    /// A returned scalar.
    Ok(Value),
    /// An error reported by the original.
    Error(String),
}

/// One original call, represented by one JSON object in the recording.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "CaseFields")]
pub struct Case {
    /// Function name, stored under the `fn` key.
    #[serde(rename = "fn")]
    pub func: String,
    /// Arguments in signature order.
    pub args: Vec<Value>,
    /// Exactly one of the `ok` and `error` keys.
    #[serde(flatten)]
    pub outcome: OriginalOutcome,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CaseFields {
    #[serde(rename = "fn")]
    func: String,
    args: Vec<Value>,
    #[serde(default, deserialize_with = "present")]
    ok: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    error: Option<String>,
}

fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

impl TryFrom<CaseFields> for Case {
    type Error = anyhow::Error;

    fn try_from(fields: CaseFields) -> Result<Self> {
        let outcome = match (fields.ok, fields.error) {
            (Some(value), None) => OriginalOutcome::Ok(value),
            (None, Some(error)) => OriginalOutcome::Error(error),
            _ => return Err(anyhow!("a case must contain exactly one of 'ok' or 'error'")),
        };
        Ok(Self {
            func: fields.func,
            args: fields.args,
            outcome,
        })
    }
}

impl Case {
    /// Decodes one original call from a recording or a command driver response.
    pub fn from_json_line(line: &str) -> serde_json::Result<Self> {
        serde_json::from_str(line)
    }

    /// Encodes one original call without a trailing newline.
    pub fn to_json_line(&self) -> serde_json::Result<String> {
        serde_json::to_string(self)
    }

    /// Checks the function name and all scalars against the manifest signature.
    pub fn validate(&self, func: &str, sig: &Sig) -> Result<()> {
        ensure!(
            self.func == func,
            "expected function {func:?}, got {:?}",
            self.func
        );
        sig.validate_args(&self.args)?;
        if let OriginalOutcome::Ok(value) = self.outcome {
            ensure!(
                sig.result().accepts(value),
                "result {value} does not fit {}",
                sig.result()
            );
        }
        Ok(())
    }
}

/// A port invocation result as seen by the replay runner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// The harness returned a scalar.
    Ok(Value),
    /// The port reported an error.
    Error,
    /// The port panicked or trapped (for example a contract violation).
    Trap,
    /// The harness could not parse the response.
    Malformed,
    /// The invocation exceeded its deadline.
    Timeout,
}

impl Outcome {
    /// Compares a port outcome against the original outcome.
    ///
    /// When the original raised an error, the port may either report an error itself or
    /// trap because a `requires` guard refused the input: both mean the input was rejected.
    /// A trap on an input the original answered is a difference.
    pub fn matches(self, original: &OriginalOutcome) -> bool {
        match (original, self) {
            (OriginalOutcome::Ok(expected), Self::Ok(actual)) => *expected == actual,
            (OriginalOutcome::Error(_), Self::Error | Self::Trap) => true,
            _ => false,
        }
    }
}

/// Encodes harness stdin as whitespace-separated scalars without the line ending.
pub fn wire_args(args: &[Value]) -> String {
    args.iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Reads a recording file, one case per line.
pub fn read_cases(path: &Path) -> Result<Vec<Case>> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut cases = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let case = Case::from_json_line(line)
            .with_context(|| format!("{}:{}: invalid case", path.display(), index + 1))?;
        cases.push(case);
    }
    Ok(cases)
}

/// Writes a recording file, one case per line.
pub fn write_cases(path: &Path, cases: &[Case]) -> Result<()> {
    let mut out = String::new();
    for case in cases {
        out.push_str(&case.to_json_line()?);
        out.push('\n');
    }
    fs::write(path, out).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

/// The location and role of a clause in a function contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClauseKind {
    /// An input precondition.
    Requires,
    /// An output postcondition.
    Ensures,
}

impl ClauseKind {
    /// Returns the Blood keyword for the clause.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Requires => "requires",
            Self::Ensures => "ensures",
        }
    }
}

/// The lifecycle state of a contract clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClauseStatus {
    /// Suggested by inference.
    Candidate,
    /// Selected by a human for installation.
    Accepted,
    /// The port ran every recorded and held-out case with this clause installed and no violation.
    Checked,
}

/// A named requires or ensures clause and its recording evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ClauseFields")]
pub struct Clause {
    /// Stable identifier used by `accept`.
    pub id: String,
    kind: ClauseKind,
    text: String,
    /// Number of supporting cases, or None for an opaque hand-written clause.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub support: Option<usize>,
    status: ClauseStatus,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClauseFields {
    id: String,
    kind: ClauseKind,
    text: String,
    #[serde(default)]
    support: Option<usize>,
    status: ClauseStatus,
}

impl TryFrom<ClauseFields> for Clause {
    type Error = anyhow::Error;

    fn try_from(fields: ClauseFields) -> Result<Self> {
        Ok(Self {
            id: fields.id,
            kind: fields.kind,
            text: fields.text,
            support: fields.support,
            status: fields.status,
        })
    }
}

impl Clause {
    /// Creates an inference candidate with its recording support count.
    pub fn candidate(
        id: impl Into<String>,
        kind: ClauseKind,
        text: impl Into<String>,
        support: usize,
    ) -> Self {
        Self {
            id: id.into(),
            kind,
            text: text.into(),
            support: Some(support),
            status: ClauseStatus::Candidate,
        }
    }

    /// Whether the clause constrains inputs or results.
    pub fn kind(&self) -> ClauseKind {
        self.kind
    }

    /// Predicate text inside the clause braces.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Returns the clause's current lifecycle state.
    pub fn status(&self) -> ClauseStatus {
        self.status
    }

    /// Moves a candidate to accepted, preserving an already accepted or checked clause.
    pub fn accept(&mut self) {
        if self.status == ClauseStatus::Candidate {
            self.status = ClauseStatus::Accepted;
        }
    }

    /// Marks an accepted clause checked by a full replay under installed contracts.
    pub fn mark_checked(&mut self) {
        if self.status == ClauseStatus::Accepted {
            self.status = ClauseStatus::Checked;
        }
    }

    /// Returns a checked clause to accepted, e.g. after a later check fails.
    pub fn demote(&mut self) {
        if self.status == ClauseStatus::Checked {
            self.status = ClauseStatus::Accepted;
        }
    }
}

/// The ordered set stored as `contracts.toml`.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContractSet {
    /// Frozen digest of the accepted clauses recorded when clauses were accepted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clauses_sha256: Option<String>,
    /// Clauses in their deterministic emission order.
    #[serde(default)]
    pub clauses: Vec<Clause>,
}

impl ContractSet {
    /// Loads a contract set, or an empty one when the file does not exist.
    pub fn load(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).with_context(|| format!("parsing {}", path.display())),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(err).with_context(|| format!("reading {}", path.display())),
        }
    }

    /// Writes the contract set.
    pub fn save(&self, path: &Path) -> Result<()> {
        let text = toml::to_string_pretty(self)?;
        fs::write(path, text).with_context(|| format!("writing {}", path.display()))?;
        Ok(())
    }

    /// Accepted (or checked) clauses, in emission order.
    pub fn accepted(&self) -> Vec<&Clause> {
        self.clauses
            .iter()
            .filter(|clause| clause.status() != ClauseStatus::Candidate)
            .collect()
    }

    /// The digest of the accepted clauses, used to detect edits after acceptance.
    pub fn accepted_digest(&self) -> String {
        let mut text = String::new();
        for clause in self.accepted() {
            text.push_str(clause.kind().as_str());
            text.push('\n');
            text.push_str(clause.text());
            text.push('\n');
        }
        crate::manifest::sha256(text.as_bytes())
    }
}

/// Writes a file atomically (write to a temp path, then rename).
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data).with_context(|| format!("writing {}", tmp.display()))?;
    fs::rename(&tmp, path).with_context(|| format!("renaming {}", tmp.display()))?;
    Ok(())
}

/// Ensures a directory exists.
pub fn ensure_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path).with_context(|| format!("creating {}", path.display()))?;
    Ok(())
}

/// Fails with a message naming the missing manifest.
pub fn missing_manifest(dir: &Path) -> anyhow::Error {
    anyhow!(
        "no {} in {}. Run `blood-anything init` or pass -C DIR",
        crate::manifest::MANIFEST_FILE,
        dir.display()
    )
}

/// Returns an error when the path is not a file.
pub fn require_file(path: &Path, what: &str) -> Result<()> {
    if !path.is_file() {
        bail!("{what} not found: {}", path.display());
    }
    Ok(())
}
