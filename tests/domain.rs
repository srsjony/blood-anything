//! Unit tests for input domains: exhaustive enumeration and seeded sampling.

use std::collections::HashSet;

use blood_anything::domain::{
    default_held_out, domain_size, exhaustive_inputs, held_out_inputs, inputs_for_record, Rng,
};
use blood_anything::model::{Sig, Value};

#[test]
fn rng_is_deterministic() {
    let mut a = Rng::new(7);
    let mut b = Rng::new(7);
    for _ in 0..10 {
        assert_eq!(a.next_u64(), b.next_u64());
    }
}

#[test]
fn domain_size_counts_bool_as_two() {
    let sig: Sig = "(a: bool, b: bool) -> bool".parse().unwrap();
    assert_eq!(domain_size(&sig), Some(4));
    let sig: Sig = "(a: u8, b: bool) -> u8".parse().unwrap();
    assert_eq!(domain_size(&sig), Some(512));
    let sig: Sig = "(a: u64, b: u64) -> u64".parse().unwrap();
    assert_eq!(domain_size(&sig), None);
}

#[test]
fn exhaustive_covers_the_whole_small_domain() {
    let sig: Sig = "(a: bool, b: u8) -> bool".parse().unwrap();
    let inputs = exhaustive_inputs(&sig);
    assert_eq!(inputs.len(), 512);
    let unique: HashSet<_> = inputs.iter().cloned().collect();
    assert_eq!(unique.len(), 512);
    assert!(inputs.contains(&vec![Value::Bool(false), Value::UInt(0)]));
    assert!(inputs.contains(&vec![Value::Bool(true), Value::UInt(255)]));
}

#[test]
fn record_inputs_are_unique_and_include_edges() {
    let sig: Sig = "(a: u64, b: u64) -> u64".parse().unwrap();
    let inputs = inputs_for_record(&sig, 64, 1, false).unwrap();
    assert_eq!(inputs.len(), 64);
    let unique: HashSet<_> = inputs.iter().cloned().collect();
    assert_eq!(unique.len(), 64);
    assert!(inputs.contains(&vec![Value::UInt(0), Value::UInt(0)]));
    assert!(inputs.contains(&vec![Value::UInt(u64::MAX), Value::UInt(u64::MAX)]));
}

#[test]
fn record_inputs_are_reproducible() {
    let sig: Sig = "(a: u32, b: u32) -> u32".parse().unwrap();
    let a = inputs_for_record(&sig, 32, 9, false).unwrap();
    let b = inputs_for_record(&sig, 32, 9, false).unwrap();
    assert_eq!(a, b);
    let c = inputs_for_record(&sig, 32, 10, false).unwrap();
    assert_ne!(a, c);
}

#[test]
fn record_refuses_zero_and_too_many() {
    let sig: Sig = "(a: u64) -> u64".parse().unwrap();
    assert!(inputs_for_record(&sig, 0, 0, false).is_err());
    assert!(inputs_for_record(&sig, (1 << 20) + 1, 0, false).is_err());
    assert!(inputs_for_record(&sig, 1, 0, true).is_err());
}

#[test]
fn exhaustive_record_uses_the_domain() {
    let sig: Sig = "(a: u8) -> u8".parse().unwrap();
    let inputs = inputs_for_record(&sig, 0, 0, true).unwrap();
    assert_eq!(inputs.len(), 256);
}

#[test]
fn held_out_excludes_recorded_and_is_unique() {
    let sig: Sig = "(a: u8) -> u8".parse().unwrap();
    let recorded: HashSet<Vec<Value>> = (0..200u64)
        .map(|n| vec![Value::UInt(n)])
        .collect();
    let held = held_out_inputs(&sig, 56, 3, &recorded);
    assert_eq!(held.len(), 56);
    let unique: HashSet<_> = held.iter().cloned().collect();
    assert_eq!(unique.len(), 56);
    for row in &held {
        assert!(!recorded.contains(row));
    }
}

#[test]
fn default_held_out_covers_small_domains() {
    let sig: Sig = "(a: u8) -> u8".parse().unwrap();
    assert_eq!(default_held_out(&sig, 200), 56);
    let sig: Sig = "(a: u64) -> u64".parse().unwrap();
    assert_eq!(default_held_out(&sig, 200), 10_000);
}
