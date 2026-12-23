//! Unit tests for the shared model: signatures, values, cases, clauses.

use blood_anything::model::{
    Case, Clause, ClauseKind, ClauseStatus, ContractSet, OriginalOutcome, ScalarType, Sig, Value,
};

#[test]
fn sig_parses_and_prints() {
    let sig: Sig = "(a: u64, b: u64) -> u64".parse().unwrap();
    assert_eq!(sig.params().len(), 2);
    assert_eq!(sig.params()[0].name, "a");
    assert_eq!(sig.result(), ScalarType::U64);
    assert_eq!(sig.to_string(), "(a: u64, b: u64) -> u64");
}

#[test]
fn sig_rejects_bad_input() {
    assert!("(a: u64, b: u64)".parse::<Sig>().is_err());
    assert!("(a: u64, a: u64) -> u64".parse::<Sig>().is_err());
    assert!("(a: f128) -> u64".parse::<Sig>().is_err());
    assert!("(a: f64) -> u64".parse::<Sig>().is_ok());
    assert!("(a: i64, b: str) -> bool".parse::<Sig>().is_ok());
    assert!("(a: u64, b: u64, c: u64, d: u64) -> u64".parse::<Sig>().is_err());
    assert!("(if: u64) -> u64".parse::<Sig>().is_err());
}

#[test]
fn scalar_types_accept_their_range() {
    assert!(ScalarType::U8.accepts(Value::UInt(255)));
    assert!(!ScalarType::U8.accepts(Value::UInt(256)));
    assert!(ScalarType::Bool.accepts(Value::Bool(true)));
    assert!(!ScalarType::Bool.accepts(Value::UInt(1)));
    assert!(ScalarType::U64.accepts(Value::UInt(u64::MAX)));
}

#[test]
fn case_round_trips_and_validates() {
    let sig: Sig = "(a: u64, b: u64) -> u64".parse().unwrap();
    let case = Case {
        func: "max_u64".into(),
        args: vec![Value::UInt(3), Value::UInt(4)],
        outcome: OriginalOutcome::Ok(Value::UInt(4)),
    };
    let line = case.to_json_line().unwrap();
    let back = Case::from_json_line(&line).unwrap();
    assert_eq!(case, back);
    assert!(case.validate("max_u64", &sig).is_ok());
    assert!(case.validate("other", &sig).is_err());
}

#[test]
fn case_rejects_both_ok_and_error() {
    let line = r#"{"fn":"f","args":[1],"ok":1,"error":"x"}"#;
    assert!(Case::from_json_line(line).is_err());
    let line = r#"{"fn":"f","args":[1]}"#;
    assert!(Case::from_json_line(line).is_err());
}

#[test]
fn case_error_round_trips() {
    let case = Case {
        func: "f".into(),
        args: vec![Value::UInt(1)],
        outcome: OriginalOutcome::Error("ValueError: zero".into()),
    };
    let line = case.to_json_line().unwrap();
    assert!(line.contains("\"error\""));
    assert!(!line.contains("\"ok\""));
    assert_eq!(Case::from_json_line(&line).unwrap(), case);
}

#[test]
fn clause_lifecycle() {
    let mut clause = Clause::candidate("c1", ClauseKind::Ensures, "r >= a", 10);
    assert_eq!(clause.status(), ClauseStatus::Candidate);
    clause.accept();
    assert_eq!(clause.status(), ClauseStatus::Accepted);
    clause.mark_checked();
    assert_eq!(clause.status(), ClauseStatus::Checked);
    clause.demote();
    assert_eq!(clause.status(), ClauseStatus::Accepted);
}

#[test]
fn contract_set_digest_changes_with_clauses() {
    let mut set = ContractSet::default();
    let mut a = Clause::candidate("c1", ClauseKind::Ensures, "r >= a", 1);
    a.accept();
    set.clauses.push(a);
    let first = set.accepted_digest();
    let mut b = Clause::candidate("c2", ClauseKind::Requires, "b != 0", 1);
    b.accept();
    set.clauses.push(b);
    assert_ne!(first, set.accepted_digest());
}
