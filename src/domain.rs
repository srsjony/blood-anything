//! Input domains: exhaustive enumeration and seeded sampling.

use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{bail, Result};

use crate::model::{ScalarType, Sig, Value};

/// Default sampling seed.
pub const DEFAULT_SEED: u64 = 0;
/// Largest number of inputs a single recording may hold.
pub const EXHAUSTIVE_LIMIT: u128 = 1 << 20;

/// A small deterministic PRNG (splitmix64), so sampling is reproducible without a dependency.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_add(0x9E37_79B9_7F4A_7C15))
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A value in `0..bound` (bound > 0).
    pub fn below(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            return 0;
        }
        self.next_u64() % bound
    }
}

/// A seed drawn from the clock, for held-out samples that should not be predictable.
pub fn random_seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut rng = Rng::new(nanos ^ (std::process::id() as u64));
    rng.next_u64()
}

/// The size of the full input domain, or None when it exceeds [`EXHAUSTIVE_LIMIT`]
/// or when a parameter's domain is not enumerable (floats and strings).
pub fn domain_size(sig: &Sig) -> Option<u128> {
    let mut size: u128 = 1;
    for param in sig.params() {
        let width = match param.ty {
            ScalarType::Bool => 2u128,
            ScalarType::F32 | ScalarType::F64 | ScalarType::Str => return None,
            ty if ty.is_signed() => {
                let max = ty.max() as i128;
                let min = ty.min_signed() as i128;
                (max - min + 1) as u128
            }
            other => u128::from(other.max()) + 1,
        };
        size = size.saturating_mul(width);
        if size > EXHAUSTIVE_LIMIT {
            return None;
        }
    }
    Some(size)
}

/// Every input in the domain, in a stable order. Only valid when [`domain_size`] is Some.
pub fn exhaustive_inputs(sig: &Sig) -> Vec<Vec<Value>> {
    let mut out: Vec<Vec<Value>> = vec![Vec::new()];
    for param in sig.params() {
        let mut next = Vec::new();
        match param.ty {
            ScalarType::Bool => {
                for prefix in &out {
                    for b in [false, true] {
                        let mut row = prefix.clone();
                        row.push(Value::Bool(b));
                        next.push(row);
                    }
                }
            }
            ty if ty.is_signed() => {
                let min = ty.min_signed();
                let max = ty.max() as i64;
                for prefix in &out {
                    for n in min..=max {
                        let mut row = prefix.clone();
                        row.push(Value::Int(n));
                        next.push(row);
                    }
                }
            }
            ty => {
                let max = ty.max();
                for prefix in &out {
                    for n in 0..=max {
                        let mut row = prefix.clone();
                        row.push(Value::UInt(n));
                        next.push(row);
                    }
                }
            }
        }
        out = next;
    }
    out
}

/// Interesting values for a type: the edges a port is most likely to get wrong.
fn edge_values(ty: ScalarType) -> Vec<Value> {
    match ty {
        ScalarType::Bool => vec![Value::Bool(false), Value::Bool(true)],
        ScalarType::Str => vec![
            Value::Str(String::new()),
            Value::Str("a".into()),
            Value::Str("hello".into()),
            Value::Str("hello world".into()),
            Value::Str("\u{e9}\u{4e2d}".into()),
            Value::Str("a".repeat(64)),
        ],
        ty if ty.is_float() => {
            let mut values = vec![0.0, 1.0, -1.0, 0.5, -0.5, 2.5, 100.0, -100.0, 1e6, 1e-6];
            if ty == ScalarType::F64 {
                values.push(1e300);
                values.push(1e-300);
            }
            values.into_iter().map(Value::Float).collect()
        }
        ty if ty.is_signed() => {
            let min = ty.min_signed();
            let max = ty.max() as i64;
            let mut values = vec![0i64, 1, -1, 2, -2, max / 2, min / 2, max, min, max.saturating_sub(1), min.saturating_add(1)];
            if max >= 10 {
                values.push(3);
                values.push(-7);
                values.push(10);
            }
            if max > 255 {
                values.push(255);
                values.push(-256);
                values.push(1000);
            }
            let mut seen = HashSet::new();
            values
                .into_iter()
                .filter(|n| seen.insert(*n))
                .map(Value::Int)
                .collect()
        }
        other => {
            let max = other.max();
            let mut values = vec![0u64, 1, 2, max / 2, max.saturating_sub(1), max];
            if max >= 10 {
                values.push(3);
                values.push(7);
                values.push(10);
                values.push(max / 3);
            }
            if max > 255 {
                values.push(255);
                values.push(256);
                values.push(1000);
            }
            if max > 65535 {
                values.push(65535);
                values.push(65536);
            }
            if max > 1_000_000 {
                values.push(1_000_000);
                values.push(1_000_000_000);
            }
            values.retain(|n| *n <= max);
            let mut seen = HashSet::new();
            values
                .into_iter()
                .filter(|n| seen.insert(*n))
                .map(Value::UInt)
                .collect()
        }
    }
}

/// A random value of the given type.
fn random_value(ty: ScalarType, rng: &mut Rng) -> Value {
    match ty {
        ScalarType::Bool => Value::Bool(rng.next_u64() & 1 == 1),
        ScalarType::Str => {
            let len = (rng.below(9)) as usize;
            let alphabet = b"abcXYZ 0123-_.,";
            let mut text = String::with_capacity(len);
            for _ in 0..len {
                let i = rng.below(alphabet.len() as u64) as usize;
                text.push(alphabet[i] as char);
            }
            Value::Str(text)
        }
        ty if ty.is_float() => {
            // Mix small integers, fractions and wide magnitudes.
            let pick = rng.below(6);
            let value = match pick {
                0 => rng.below(1000) as f64,
                1 => (rng.below(2000) as f64 - 1000.0) / 8.0,
                2 => (rng.below(1_000_000) as f64) / 1024.0,
                3 => (rng.below(1_000_000) as f64) * 1e6,
                4 => 0.0,
                _ => (rng.below(2_000_000) as f64 - 1_000_000.0) / 3.0,
            };
            Value::Float(if ty == ScalarType::F32 { value as f32 as f64 } else { value })
        }
        ty if ty.is_signed() => {
            let max = ty.max() as i64;
            let min = ty.min_signed();
            let span = (max as i128 - min as i128 + 1) as u128;
            let pick = (rng.next_u64() as u128) % span;
            Value::Int((min as i128 + pick as i128) as i64)
        }
        other => Value::UInt(rng.below(other.max().saturating_add(1))),
    }
}

/// Inputs to record: exhaustive when asked and the domain fits, otherwise seeded sampling
/// that always includes the edge combinations first.
pub fn inputs_for_record(sig: &Sig, count: u64, seed: u64, exhaustive: bool) -> Result<Vec<Vec<Value>>> {
    if exhaustive {
        let Some(size) = domain_size(sig) else {
            bail!(
                "the domain is larger than 2^20 inputs; sample with --cases instead of --exhaustive"
            );
        };
        if size > EXHAUSTIVE_LIMIT {
            bail!("the domain is larger than 2^20 inputs");
        }
        return Ok(exhaustive_inputs(sig));
    }
    if count == 0 {
        bail!("--cases must be at least 1");
    }
    if u128::from(count) > EXHAUSTIVE_LIMIT {
        bail!("--cases must be at most 2^20");
    }
    let count = count as usize;
    let mut rng = Rng::new(seed);
    let mut out: Vec<Vec<Value>> = Vec::with_capacity(count);

    // Edge combinations first, so a small recording still covers the boundaries. When the
    // edge cross product is larger than the budget, take a shuffled half of it (plus the
    // all-minimum and all-maximum rows) and spend the rest on random inputs, so a small
    // recording still varies every parameter and the seed still matters.
    let edges: Vec<Vec<Value>> = sig
        .params()
        .iter()
        .map(|p| edge_values(p.ty))
        .collect();
    let mut edge_rows: Vec<Vec<Value>> = vec![Vec::new()];
    for values in &edges {
        let mut next = Vec::new();
        for prefix in &edge_rows {
            for value in values {
                let mut row = prefix.clone();
                row.push(value.clone());
                next.push(row);
            }
        }
        edge_rows = next;
    }
    let edge_budget = if edge_rows.len() <= count {
        edge_rows.len()
    } else {
        (count / 2).max(2).min(edge_rows.len())
    };
    let chosen_edges: Vec<Vec<Value>> = if edge_rows.len() <= edge_budget {
        edge_rows.clone()
    } else {
        // Shuffle deterministically, then take the budget, keeping the two extremes.
        let mut shuffled = edge_rows.clone();
        for i in (1..shuffled.len()).rev() {
            let j = rng.below((i + 1) as u64) as usize;
            shuffled.swap(i, j);
        }
        let mut chosen: Vec<Vec<Value>> = shuffled.into_iter().take(edge_budget).collect();
        // Always keep the all-minimum and all-maximum rows: they are the boundaries a port
        // is most likely to get wrong.
        let all_min: Vec<Value> = sig
            .params()
            .iter()
            .map(|p| match p.ty {
                ScalarType::Bool => Value::Bool(false),
                _ => Value::UInt(0),
            })
            .collect();
        let all_max: Vec<Value> = sig
            .params()
            .iter()
            .map(|p| match p.ty {
                ScalarType::Bool => Value::Bool(true),
                other => Value::UInt(other.max()),
            })
            .collect();
        for extreme in [all_min, all_max] {
            if !chosen.contains(&extreme) {
                chosen.push(extreme);
            }
        }
        chosen.truncate(count);
        chosen
    };

    let mut seen: HashSet<Vec<Value>> = HashSet::new();
    for row in chosen_edges {
        if out.len() >= count {
            break;
        }
        if seen.insert(row.clone()) {
            out.push(row);
        }
    }

    // Then seeded random inputs, deduplicated.
    let mut guard = 0usize;
    while out.len() < count && guard < count.saturating_mul(64).max(1024) {
        guard += 1;
        let row: Vec<Value> = sig
            .params()
            .iter()
            .map(|p| random_value(p.ty, &mut rng))
            .collect();
        if seen.insert(row.clone()) {
            out.push(row);
        }
    }
    Ok(out)
}

/// Fresh inputs for a held-out check: never recorded, and drawn with `seed`.
pub fn held_out_inputs(
    sig: &Sig,
    count: u64,
    seed: u64,
    recorded: &HashSet<Vec<Value>>,
) -> Vec<Vec<Value>> {
    let mut rng = Rng::new(seed);
    let mut out = Vec::new();
    let mut seen: HashSet<Vec<Value>> = HashSet::new();
    let target = count as usize;
    let mut guard = 0usize;
    let limit = target.saturating_mul(256).max(4096);
    while out.len() < target && guard < limit {
        guard += 1;
        let row: Vec<Value> = sig
            .params()
            .iter()
            .map(|p| random_value(p.ty, &mut rng))
            .collect();
        if recorded.contains(&row) || !seen.insert(row.clone()) {
            continue;
        }
        out.push(row);
    }
    out
}

/// The default number of held-out inputs: every unrecorded input when the domain is small,
/// otherwise 10,000.
pub fn default_held_out(sig: &Sig, recorded: usize) -> u64 {
    match domain_size(sig) {
        Some(size) => {
            let remaining = size.saturating_sub(recorded as u128);
            remaining.min(EXHAUSTIVE_LIMIT).max(1) as u64
        }
        None => 10_000,
    }
}
