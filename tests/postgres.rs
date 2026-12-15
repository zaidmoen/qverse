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

#[test]
#[ignore = "requires a disposable PostgreSQL database"]
fn observes_exact_result_cap_and_rejects_one_extra_row_without_poisoning_connection() {
    let mut engine = connect();
    let mut exp = experiment();
    exp.max_rows = 0;
    exp.timeout_ms = 10_000;
    exp.left = "SELECT n % 2 FROM generate_series(1, 100000) AS n".into();
    exp.right = exp.left.clone();
    let report = engine.verify(&exp).unwrap();
    assert!(matches!(report.status, Status::ExhaustedFiniteDomain));
    assert_eq!(report.valid, 1);

    exp.right = "SELECT n % 2 FROM generate_series(1, 100001) AS n".into();
    let error = format!("{:#}", engine.verify(&exp).unwrap_err());
    assert!(error.contains("execute right query: result row limit exceeded"), "{error}");

    exp.left = "SELECT NULL::text; -- a comment following the statement".into();
    exp.right = "VALUES ('NULL'::text)".into();
    let difference = engine.verify(&exp).unwrap().difference.unwrap();
    assert_eq!(difference.left.rows, vec![vec![None]]);
    assert_eq!(difference.right.rows, vec![vec![Some("NULL".into())]]);
}

#[test]
#[ignore = "requires a disposable PostgreSQL database"]
fn retains_types_for_empty_results_and_duplicates_across_fetch_batches() {
    let mut engine = connect();
    let mut exp = experiment();
    exp.max_rows = 0;
    exp.left = "SELECT NULL::integer WHERE false".into();
    exp.right = "SELECT NULL::text WHERE false".into();
    let difference = engine.verify(&exp).unwrap().difference.unwrap();
    assert_eq!(difference.left.column_types, [r#""pg_catalog"."int4""#]);
    assert_eq!(difference.right.column_types, [r#""pg_catalog"."text""#]);
    assert!(difference.left.rows.is_empty() && difference.right.rows.is_empty());

    exp.left = "SELECT NULL::text FROM generate_series(1, 513)".into();
    exp.right = "SELECT NULL::text FROM generate_series(1, 512)".into();
    let difference = engine.verify(&exp).unwrap().difference.unwrap();
    assert_eq!(difference.left.rows, vec![vec![None]; 513]);
    assert_eq!(difference.right.rows, vec![vec![None]; 512]);
}

#[test]
#[ignore = "requires a disposable PostgreSQL database"]
fn times_out_during_fetch_without_reporting_a_partial_result() {
    let mut engine = connect();
    let mut exp = experiment();
    exp.max_rows = 0;
    exp.timeout_ms = 500;
    exp.left = "SELECT 1 FROM pg_sleep(5)".into();
    exp.right = "SELECT 1".into();

    let error = engine.verify(&exp).unwrap_err();
    assert!(format!("{error:#}").contains("execute left query"));
    assert!(
        error.chain().any(|cause| cause
            .downcast_ref::<postgres::Error>()
            .and_then(|pg| pg.code())
            .is_some_and(|code| code == &postgres::error::SqlState::QUERY_CANCELED)),
        "{error:#}"
    );

    exp.timeout_ms = 2000;
    exp.left = exp.right.clone();
    assert!(matches!(
        engine.verify(&exp).unwrap().status,
        Status::ExhaustedFiniteDomain
    ));
}

#[test]
#[ignore = "requires a disposable PostgreSQL database"]
fn caps_utf8_payload_bytes_across_batches_and_columns_without_a_partial_verdict() {
    let mut engine = connect();
    let mut exp = experiment();
    exp.max_rows = 0;
    exp.timeout_ms = 15_000;
    // 1024 rows x 8192 bytes; str length is measured in bytes, not characters.
    exp.left = "SELECT repeat('é', 4096), NULL::text, ''::text FROM generate_series(1, 1024)".into();
    exp.right = exp.left.clone();
    assert!(matches!(
        engine.verify(&exp).unwrap().status,
        Status::ExhaustedFiniteDomain
    ));

    // One extra byte, in a separate column, on the final row.
    exp.right = "SELECT repeat('é', 4096), NULL::text, CASE WHEN n = 1024 THEN 'x' ELSE '' END FROM generate_series(1, 1024) AS n".into();
    let error = format!("{:#}", engine.verify(&exp).unwrap_err());
    assert!(error.contains("execute right query: result text byte limit exceeded"), "{error}");

    // One wide value can also exceed the same limit in the first batch.
    exp.left = "SELECT repeat('x', 8388609)".into();
    exp.right = "SELECT ''::text".into();
    let error = format!("{:#}", engine.verify(&exp).unwrap_err());
    assert!(error.contains("execute left query: result text byte limit exceeded"), "{error}");

    exp.left = "SELECT NULL::text".into();
    let diff = engine.verify(&exp).unwrap().difference.unwrap();
    assert_eq!(diff.left.rows, vec![vec![None]]);
    assert_eq!(diff.right.rows, vec![vec![Some(String::new())]]);
}

#[test]
#[ignore = "requires a disposable PostgreSQL database"]
fn compares_schema_qualified_types_and_replays_with_fresh_fixture_names() {
    let mut engine = connect();
    let mut exp = experiment();
    exp.max_rows = 0;
    exp.schema += r#" CREATE TYPE "text" AS ENUM ('same');"#;
    exp.left = "SELECT 'same'::text".into();
    exp.right = "SELECT 'same'::pg_catalog.text".into();
    let difference = engine.verify(&exp).unwrap().difference.unwrap();
    assert_eq!(difference.left.rows, difference.right.rows);
    assert_eq!(difference.left.column_types, [r#"@fixture."text""#]);
    assert_eq!(difference.right.column_types, [r#""pg_catalog"."text""#]);
    let witness = Witness::new(exp, difference);
    assert_eq!(witness.version, 2);
    assert!(witness.replay(&mut engine).unwrap());
}

#[test]
#[ignore = "requires a disposable PostgreSQL database"]
fn replays_v1_with_bare_type_names_and_does_not_normalize_numeric_text() {
    let mut engine = connect();
    let mut exp = experiment();
    exp.max_rows = 0;
    exp.left = "SELECT 1.0::numeric".into();
    exp.right = "SELECT 1.00::numeric".into();
    let difference = engine.verify(&exp).unwrap().difference.unwrap();
    assert_eq!(difference.left.column_types, [r#""pg_catalog"."numeric""#]);
    assert_eq!(difference.left.column_types, difference.right.column_types);
    assert_eq!(difference.left.rows, vec![vec![Some("1.0".into())]]);
    assert_eq!(difference.right.rows, vec![vec![Some("1.00".into())]]);
    let mut old = Witness { version: 1, experiment: exp, difference };
    old.difference.left.column_types = vec!["numeric".into()];
    old.difference.right.column_types = vec!["numeric".into()];
    assert!(old.replay(&mut engine).unwrap());
}
