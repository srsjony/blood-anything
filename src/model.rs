//! Shared signatures, recording formats, and contract lifecycle.

use std::fmt;
use std::fs;
use std::hash::{Hash, Hasher};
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
    I8,
    I16,
    I32,
    I64,
    F32,
    F64,
    Bool,
    Str,
}

impl ScalarType {
    /// True for the unsigned integer types.
    pub fn is_unsigned(self) -> bool {
        matches!(self, Self::U8 | Self::U16 | Self::U32 | Self::U64)
    }

    /// True for the signed integer types.
    pub fn is_signed(self) -> bool {
        matches!(self, Self::I8 | Self::I16 | Self::I32 | Self::I64)
    }

    /// True for the floating-point types.
    pub fn is_float(self) -> bool {
        matches!(self, Self::F32 | Self::F64)
    }

    /// True for the integer types.
    pub fn is_int(self) -> bool {
        self.is_unsigned() || self.is_signed()
    }

    /// The largest value an unsigned type can hold.
    pub fn max(self) -> u64 {
        match self {
            Self::U8 => u8::MAX as u64,
            Self::U16 => u16::MAX as u64,
            Self::U32 => u32::MAX as u64,
            Self::U64 => u64::MAX,
            Self::I8 => i8::MAX as u64,
            Self::I16 => i16::MAX as u64,
            Self::I32 => i32::MAX as u64,
            Self::I64 => i64::MAX as u64,
            Self::Bool => 1,
            Self::F32 | Self::F64 | Self::Str => 0,
        }
    }

    /// The smallest value a signed type can hold.
    pub fn min_signed(self) -> i64 {
        match self {
            Self::I8 => i8::MIN as i64,
            Self::I16 => i16::MIN as i64,
            Self::I32 => i32::MIN as i64,
            Self::I64 => i64::MIN,
            _ => 0,
        }
    }

    /// Converts a recorded value into the variant this type uses, checking its range.
    pub fn coerce(self, value: Value) -> Result<Value> {
        match (self, value) {
            (Self::U8, Value::UInt(n)) if u8::try_from(n).is_ok() => Ok(Value::UInt(n)),
            (Self::U16, Value::UInt(n)) if u16::try_from(n).is_ok() => Ok(Value::UInt(n)),
            (Self::U32, Value::UInt(n)) if u32::try_from(n).is_ok() => Ok(Value::UInt(n)),
            (Self::U64, Value::UInt(n)) => Ok(Value::UInt(n)),
            (ty, Value::Int(n)) if ty.is_unsigned() && n >= 0 => {
                ty.coerce(Value::UInt(n as u64))
            }
            (Self::I8, Value::Int(n)) if i8::try_from(n).is_ok() => Ok(Value::Int(n)),
            (Self::I16, Value::Int(n)) if i16::try_from(n).is_ok() => Ok(Value::Int(n)),
            (Self::I32, Value::Int(n)) if i32::try_from(n).is_ok() => Ok(Value::Int(n)),
            (Self::I64, Value::Int(n)) => Ok(Value::Int(n)),
            (ty, Value::UInt(n)) if ty.is_signed() && n <= i64::MAX as u64 => {
                Ok(Value::Int(n as i64))
            }
            (Self::F32, Value::Float(f)) => Ok(Value::Float(f as f32 as f64)),
            (Self::F64, Value::Float(f)) => Ok(Value::Float(f)),
            (ty, Value::UInt(n)) if ty.is_float() => Ok(Value::Float(n as f64)),
            (ty, Value::Int(n)) if ty.is_float() => Ok(Value::Float(n as f64)),
            (Self::Bool, Value::Bool(b)) => Ok(Value::Bool(b)),
            (Self::Str, Value::Str(s)) => Ok(Value::Str(s)),
            (ty, value) => bail!("value {value} does not fit {ty}"),
        }
    }

    /// Tests whether a value fits this type, after coercion.
    pub fn accepts(self, value: Value) -> bool {
        self.coerce(value).is_ok()
    }

    /// Parses the text token a harness prints for a result of this type.
    pub fn parse_token(self, token: &str) -> Result<Value> {
        let value = match self {
            Self::Bool => Value::Bool(token.parse().context("expected true or false")?),
            Self::Str => {
                let bytes = hex_decode(token).context("expected hex-encoded text")?;
                Value::Str(String::from_utf8(bytes).context("result is not UTF-8")?)
            }
            ty if ty.is_float() => {
                // The harness prints a float as its bit pattern (exact). Accept the plain
                // spellings too, for hand-written harnesses.
                let f: f64 = match token {
                    "NaN" | "nan" => f64::NAN,
                    "inf" | "Infinity" | "infinity" => f64::INFINITY,
                    "-inf" | "-Infinity" | "-infinity" => f64::NEG_INFINITY,
                    other => match other.parse::<u64>() {
                        Ok(bits) if ty == ScalarType::F32 => {
                            f32::from_bits(bits as u32) as f64
                        }
                        Ok(bits) => f64::from_bits(bits),
                        Err(_) => other.parse().context("expected a float")?,
                    },
                };
                Value::Float(f)
            }
            ty if ty.is_signed() => Value::Int(token.parse().context("expected a signed integer")?),
            _ => {
                ensure!(
                    !token.is_empty() && token.bytes().all(|b| b.is_ascii_digit()),
                    "expected an unsigned decimal integer"
                );
                Value::UInt(token.parse().context("expected an unsigned 64-bit integer")?)
            }
        };
        self.coerce(value)
    }
}

/// Decodes a lowercase hex string into bytes.
pub fn hex_decode(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let bytes = text.as_bytes();
    for pair in bytes.chunks(2) {
        let hi = (pair[0] as char).to_digit(16)?;
        let lo = (pair[1] as char).to_digit(16)?;
        out.push((hi * 16 + lo) as u8);
    }
    Some(out)
}

/// Encodes bytes as lowercase hex.
pub fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

impl fmt::Display for ScalarType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::U8 => "u8",
            Self::U16 => "u16",
            Self::U32 => "u32",
            Self::U64 => "u64",
            Self::I8 => "i8",
            Self::I16 => "i16",
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::F32 => "f32",
            Self::F64 => "f64",
            Self::Bool => "bool",
            Self::Str => "str",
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
            "i8" => Ok(Self::I8),
            "i16" => Ok(Self::I16),
            "i32" => Ok(Self::I32),
            "i64" => Ok(Self::I64),
            "f32" => Ok(Self::F32),
            "f64" => Ok(Self::F64),
            "bool" => Ok(Self::Bool),
            "str" => Ok(Self::Str),
            _ => Err(anyhow!(
                "unsupported scalar type {s:?}; expected u8, u16, u32, u64, i8, i16, i32, i64, f32, f64, bool, or str"
            )),
        }
    }
}

/// A recording value.
#[derive(Debug, Clone)]
pub enum Value {
    /// An unsigned integer.
    UInt(u64),
    /// A signed integer.
    Int(i64),
    /// A floating-point number.
    Float(f64),
    /// A Boolean.
    Bool(bool),
    /// A string.
    Str(String),
}

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::UInt(n) => serializer.serialize_u64(*n),
            Self::Int(n) => serializer.serialize_i64(*n),
            Self::Float(f) => {
                // Exact bits, never a decimal: see the deserializer's note.
                serializer.serialize_str(&format!("f64:{:016x}", f.to_bits()))
            }
            Self::Bool(b) => serializer.serialize_bool(*b),
            Self::Str(s) => serializer.serialize_str(s),
        }
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::UInt(a), Self::UInt(b)) => a == b,
            (Self::Int(a), Self::Int(b)) => a == b,
            (Self::Float(a), Self::Float(b)) => {
                (a.is_nan() && b.is_nan()) || a == b
            }
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Str(a), Self::Str(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for Value {}

impl Hash for Value {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            Self::UInt(n) => {
                0u8.hash(state);
                n.hash(state);
            }
            Self::Int(n) => {
                1u8.hash(state);
                n.hash(state);
            }
            Self::Float(f) => {
                2u8.hash(state);
                if f.is_nan() {
                    f64::NAN.to_bits().hash(state)
                } else if *f == 0.0 {
                    0u64.hash(state)
                } else {
                    f.to_bits().hash(state)
                }
            }
            Self::Bool(b) => {
                3u8.hash(state);
                b.hash(state);
            }
            Self::Str(s) => {
                4u8.hash(state);
                s.hash(state);
            }
        }
    }
}

impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ValueVisitor;

        impl serde::de::Visitor<'_> for ValueVisitor {
            type Value = Value;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "a number, a boolean, or a string")
            }

            fn visit_bool<E: serde::de::Error>(self, b: bool) -> Result<Value, E> {
                Ok(Value::Bool(b))
            }

            fn visit_u64<E: serde::de::Error>(self, n: u64) -> Result<Value, E> {
                Ok(Value::UInt(n))
            }

            fn visit_i64<E: serde::de::Error>(self, n: i64) -> Result<Value, E> {
                if n < 0 {
                    Ok(Value::Int(n))
                } else {
                    Ok(Value::UInt(n as u64))
                }
            }

            fn visit_f64<E: serde::de::Error>(self, n: f64) -> Result<Value, E> {
                Ok(Value::Float(n))
            }

            fn visit_str<E: serde::de::Error>(self, s: &str) -> Result<Value, E> {
                // Floats travel as `f64:<16 hex digits>` so no decimal round-trip can
                // lose a bit: serde_json's own float parser is not correctly rounded.
                if let Some(hex) = s.strip_prefix("f64:") {
                    if let Ok(bits) = u64::from_str_radix(hex, 16) {
                        return Ok(Value::Float(f64::from_bits(bits)));
                    }
                }
                if let Some(hex) = s.strip_prefix("f32:") {
                    if let Ok(bits) = u32::from_str_radix(hex, 16) {
                        return Ok(Value::Float(f32::from_bits(bits) as f64));
                    }
                }
                match s {
                    "NaN" | "nan" => Ok(Value::Float(f64::NAN)),
                    "Infinity" | "inf" => Ok(Value::Float(f64::INFINITY)),
                    "-Infinity" | "-inf" => Ok(Value::Float(f64::NEG_INFINITY)),
                    other => Ok(Value::Str(other.to_string())),
                }
            }
        }

        deserializer.deserialize_any(ValueVisitor)
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UInt(n) => n.fmt(f),
            Self::Int(n) => n.fmt(f),
            Self::Float(v) => {
                if v.is_nan() {
                    f.write_str("NaN")
                } else if v.is_infinite() {
                    f.write_str(if *v > 0.0 { "inf" } else { "-inf" })
                } else {
                    write!(f, "{v}")
                }
            }
            Self::Bool(b) => b.fmt(f),
            Self::Str(s) => write!(f, "{s:?}"),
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

    /// Coerces every argument to its parameter's type and checks the count.
    pub fn coerce_args(&self, args: &[Value]) -> Result<Vec<Value>> {
        ensure!(
            args.len() == self.params.len(),
            "expected {} arguments, got {}",
            self.params.len(),
            args.len()
        );
        let mut out = Vec::with_capacity(args.len());
        for (param, value) in self.params.iter().zip(args) {
            out.push(
                param
                    .ty
                    .coerce(value.clone())
                    .with_context(|| format!("argument {} ({value})", param.name))?,
            );
        }
        Ok(out)
    }

    /// Checks the argument count and each argument's type and range.
    pub fn validate_args(&self, args: &[Value]) -> Result<()> {
        self.coerce_args(args).map(|_| ())
    }
}

// Names a parameter cannot have: keywords of Blood, plus the locals the generated
// harness declares (`line`, `parts`, `out`, `buf`, `text`) and the port function itself.
// Short names like `x`, `a`, `b`, `r` are fine: they are the commonest parameter names.
const RESERVED_NAMES: &[&str] = &[
    "Self", "as", "break", "const", "continue", "else", "ensures", "enum", "false", "fn", "for",
    "if", "impl", "in", "let", "loop", "match", "move", "mut", "priv", "pub", "requires", "return",
    "self", "struct", "true", "type", "where", "while", "namespace", "test", "provide", "needs",
    "fails", "fail", "defer", "errdefer", "is", "and", "or", "not", "line", "parts", "out", "buf",
    "text", "args", "port",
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
        if let OriginalOutcome::Ok(value) = &self.outcome {
            ensure!(
                sig.result().accepts(value.clone()),
                "result {value} does not fit {}",
                sig.result()
            );
        }
        Ok(())
    }

    /// Coerces the arguments and result to the signature's types.
    pub fn normalized(&self, sig: &Sig) -> Result<Self> {
        let args = sig.coerce_args(&self.args)?;
        let outcome = match &self.outcome {
            OriginalOutcome::Ok(value) => {
                OriginalOutcome::Ok(sig.result().coerce(value.clone()).context("result")?)
            }
            OriginalOutcome::Error(message) => OriginalOutcome::Error(message.clone()),
        };
        Ok(Self {
            func: self.func.clone(),
            args,
            outcome,
        })
    }
}

/// A port invocation result as seen by the replay runner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    pub fn matches(&self, original: &OriginalOutcome) -> bool {
        match (original, self) {
            (OriginalOutcome::Ok(expected), Self::Ok(actual)) => expected == actual,
            (OriginalOutcome::Error(_), Self::Error | Self::Trap) => true,
            _ => false,
        }
    }
}

/// Encodes harness stdin as `|`-separated tokens without the line ending.
///
/// Strings travel as hex bytes and floats as hex bit patterns, so a token never contains
/// the separator and no decimal round-trip can lose a bit.
pub fn wire_args(args: &[Value]) -> String {
    args.iter()
        .map(|value| match value {
            Value::Str(s) => format!("s{}", hex_encode(s.as_bytes())),
            Value::Float(f) => format!("{}", f.to_bits()),
            other => other.to_string(),
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// Encodes a float for the JSONL driver request: as a hex bit pattern string, so the
/// driver reads the exact double Python computed.
pub fn wire_float(f: f64) -> String {
    format!("{:016x}", f.to_bits())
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

/// Returns an error when the path is not a file.
pub fn require_file(path: &Path, what: &str) -> Result<()> {
    if !path.is_file() {
        bail!("{what} not found: {}", path.display());
    }
    Ok(())
}
