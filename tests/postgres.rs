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
    assert_eq!(report.plan.total_worlds, 6);
    assert!(!report.plan.budget_covers_domain);
    assert!(report.difference.is_none());
}

#[test]
#[ignore = "requires a disposable PostgreSQL database"]
fn nullable_not_in_differs_from_not_exists_and_replays() {
    let mut engine = connect();
    let mut exp = experiment();
    exp.schema = "CREATE TABLE exclusions (blocked_id integer);".into();
    exp.left = "SELECT 1 WHERE 1 NOT IN (SELECT blocked_id FROM exclusions)".into();
    exp.right = "SELECT 1 WHERE NOT EXISTS (SELECT 1 FROM exclusions WHERE blocked_id = 1)".into();
    exp.domain = serde_json::from_str(
        r#"{"tables":[{"name":"exclusions","columns":["blocked_id"],"candidates":[{"blocked_id":1},{"blocked_id":null}]}]}"#,
    )
    .unwrap();
    exp.max_rows = 1;

    let report = engine.verify(&exp).unwrap();
    assert!(matches!(report.status, Status::Counterexample));
    assert_eq!(report.attempted, 3);
    let difference = report.difference.unwrap();
    assert_eq!(difference.world.len(), 1);
    assert_eq!(difference.world[0].row, 1);
    assert!(difference.left.rows.is_empty());
    assert_eq!(difference.right.rows, vec![vec![Some("1".into())]]);
    let witness = Witness::new(exp, difference);
    assert!(witness.replay(&mut engine).unwrap());
}

#[test]
#[ignore = "requires a disposable PostgreSQL database"]
fn finishing_at_exactly_the_case_budget_is_not_truncation() {
    let mut engine = connect();
    let mut exp = experiment();
    exp.right = exp.left.clone();
    exp.max_rows = 1;
    exp.max_cases = 3; // empty world plus the two singleton candidates
    let report = engine.verify(&exp).unwrap();
    assert!(matches!(report.status, Status::ExhaustedFiniteDomain));
    assert_eq!(report.attempted, exp.max_cases);
    assert_eq!(report.plan.total_worlds, 3);
    assert!(report.plan.budget_covers_domain);
    assert_eq!(report.valid, exp.max_cases);
}

#[test]
#[ignore = "requires a disposable PostgreSQL database"]
fn cli_writes_and_replays_a_witness_with_documented_exit_codes() {
    use std::process::Command;

    let bin = env!("CARGO_BIN_EXE_qverse");
    let path = env::temp_dir().join(format!("qverse-test-{}.qwitness", uuid::Uuid::new_v4()));
    let run_verify = || {
        Command::new(bin)
            .args([
                "--disposable-db", "verify", "examples/distinct/left.sql",
                "examples/distinct/right.sql", "--schema", "examples/distinct/schema.sql",
                "--domain", "examples/distinct/domain.json", "--max-rows", "2", "--witness",
            ])
            .arg(&path)
            .output()
            .unwrap()
    };

    let verified = run_verify();
    let initial = std::fs::read(&path);
    let replay = Command::new(bin)
        .args(["--disposable-db", "replay"])
        .arg(&path)
        .output()
        .unwrap();
    let collision = run_verify();
    let after_collision = std::fs::read(&path);
    let _ = std::fs::remove_file(&path);

    assert_eq!(verified.status.code(), Some(1), "{verified:?}");
    let report: serde_json::Value = serde_json::from_slice(&verified.stdout).unwrap();
    assert_eq!(report["status"], "counterexample");
    assert_eq!(replay.status.code(), Some(0), "{replay:?}");
    let replay_report: serde_json::Value = serde_json::from_slice(&replay.stdout).unwrap();
    assert_eq!(replay_report["reproduced"], true);
    assert_eq!(collision.status.code(), Some(3), "{collision:?}");
    assert_eq!(initial.unwrap(), after_collision.unwrap());
}
