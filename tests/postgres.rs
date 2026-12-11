use qverse::{engine::{Experiment, PostgresEngine, Status}, witness::Witness};
use std::env;

fn experiment() -> Experiment {
    Experiment {
        schema: include_str!("../examples/distinct/schema.sql").into(),
        left: include_str!("../examples/distinct/left.sql").into(),
        right: include_str!("../examples/distinct/right.sql").into(),
        domain: serde_json::from_str(include_str!("../examples/distinct/domain.json")).unwrap(),
        max_rows: 2,
        max_cases: 20,
        timeout_ms: 2000,
    }
}

fn connect() -> PostgresEngine {
    PostgresEngine::connect(&env::var("QVERSE_DSN").expect("set disposable test database DSN")).unwrap()
}

#[test]
#[ignore = "requires a disposable PostgreSQL database"]
fn finds_minimal_duplicate_and_replays() {
    let mut engine = connect();
    let exp = experiment();
    let report = engine.verify(&exp).unwrap();
    assert!(matches!(report.status, Status::Counterexample));
    assert_eq!(report.attempted, 4);
    let diff = report.difference.unwrap();
    assert_eq!(diff.world.len(), 2);
    assert_eq!(diff.left.rows.len(), 1);
    assert_eq!(diff.right.rows.len(), 2);
    let witness = Witness::new(exp, diff);
    assert!(witness.replay(&mut engine).unwrap());
}

#[test]
#[ignore = "requires a disposable PostgreSQL database"]
fn unique_constraint_rejects_duplicate_worlds() {
    let mut engine = connect();
    let mut exp = experiment();
    exp.schema = "CREATE TABLE orders (customer_id integer NOT NULL UNIQUE);".into();
    let report = engine.verify(&exp).unwrap();
    assert!(matches!(report.status, Status::ExhaustedFiniteDomain));
    assert_eq!(report.attempted, 6);
    assert_eq!(report.rejected_constraints, 2);
    assert_eq!(report.valid, 4);
}

#[test]
#[ignore = "requires a disposable PostgreSQL database"]
fn budget_is_not_a_proof() {
    let mut engine = connect();
    let mut exp = experiment();
    exp.max_cases = 1;
    let report = engine.verify(&exp).unwrap();
    assert!(matches!(report.status, Status::BudgetExhausted));
    assert!(report.difference.is_none());
}
