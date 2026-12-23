//! Unit tests for contract inference.

use blood_anything::infer::mine;
use blood_anything::model::{Case, ClauseKind, OriginalOutcome, Sig, Value};

fn ok(args: Vec<Value>, value: Value) -> Case {
    Case {
        func: "f".into(),
        args,
        outcome: OriginalOutcome::Ok(value),
    }
}

fn err(args: Vec<Value>, message: &str) -> Case {
    Case {
        func: "f".into(),
        args,
        outcome: OriginalOutcome::Error(message.into()),
    }
}

#[test]
fn max_gets_bounds_and_choices() {
    let sig: Sig = "(a: u64, b: u64) -> u64".parse().unwrap();
    let cases = vec![
        ok(vec![Value::UInt(0), Value::UInt(0)], Value::UInt(0)),
        ok(vec![Value::UInt(1), Value::UInt(2)], Value::UInt(2)),
        ok(vec![Value::UInt(5), Value::UInt(3)], Value::UInt(5)),
        ok(vec![Value::UInt(7), Value::UInt(7)], Value::UInt(7)),
    ];
    let candidates = mine(&sig, &cases);
    let texts: Vec<&str> = candidates.iter().map(|c| c.text.as_str()).collect();
    assert!(texts.contains(&"r >= a"));
    assert!(texts.contains(&"r >= b"));
    assert!(texts.contains(&"r == a || r == b"));
    assert!(texts.iter().all(|t| !t.contains("r >= 0")));
}

#[test]
fn requires_needs_every_violating_input_to_raise() {
    let sig: Sig = "(a: u64, b: u64) -> u64".parse().unwrap();
    let cases = vec![
        ok(vec![Value::UInt(4), Value::UInt(2)], Value::UInt(2)),
        err(vec![Value::UInt(4), Value::UInt(0)], "ZeroDivisionError"),
    ];
    let candidates = mine(&sig, &cases);
    let requires: Vec<&str> = candidates
        .iter()
        .filter(|c| c.kind == ClauseKind::Requires)
        .map(|c| c.text.as_str())
        .collect();
    assert!(requires.contains(&"b != 0"));
}

#[test]
fn requires_is_not_proposed_when_a_violating_input_succeeds() {
    let sig: Sig = "(a: u64, b: u64) -> u64".parse().unwrap();
    let cases = vec![
        ok(vec![Value::UInt(4), Value::UInt(0)], Value::UInt(4)),
        err(vec![Value::UInt(9), Value::UInt(0)], "ZeroDivisionError"),
    ];
    let candidates = mine(&sig, &cases);
    let requires: Vec<&str> = candidates
        .iter()
        .filter(|c| c.kind == ClauseKind::Requires)
        .map(|c| c.text.as_str())
        .collect();
    assert!(!requires.contains(&"b != 0"));
}

#[test]
fn no_candidates_when_every_result_differs() {
    let sig: Sig = "(a: u64) -> u64".parse().unwrap();
    let cases = vec![
        ok(vec![Value::UInt(1)], Value::UInt(7)),
        ok(vec![Value::UInt(2)], Value::UInt(9)),
    ];
    let candidates = mine(&sig, &cases);
    assert!(candidates.iter().all(|c| c.text != "r == a"));
}

#[test]
fn arithmetic_clauses_are_skipped_when_they_would_overflow() {
    let sig: Sig = "(a: u64, b: u64) -> u64".parse().unwrap();
    let cases = vec![
        ok(vec![Value::UInt(u64::MAX), Value::UInt(1)], Value::UInt(u64::MAX)),
        ok(vec![Value::UInt(1), Value::UInt(2)], Value::UInt(2)),
    ];
    let candidates = mine(&sig, &cases);
    assert!(
        candidates.iter().all(|c| !c.text.contains("+") && !c.text.contains("*")),
        "an arithmetic clause would trap at u64::MAX"
    );
}

#[test]
fn duplicates_collapse() {
    let sig: Sig = "(a: u64, b: u64) -> u64".parse().unwrap();
    let cases = vec![
        ok(vec![Value::UInt(1), Value::UInt(2)], Value::UInt(2)),
        ok(vec![Value::UInt(3), Value::UInt(1)], Value::UInt(3)),
    ];
    let candidates = mine(&sig, &cases);
    let mut texts: Vec<&str> = candidates.iter().map(|c| c.text.as_str()).collect();
    texts.sort();
    let before = texts.len();
    texts.dedup();
    assert_eq!(before, texts.len());
}
