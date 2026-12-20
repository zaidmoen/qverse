use serde_json::{json, Value};
use std::process::Command;

fn run_plan(max_rows: &str, max_cases: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_qverse"))
        .env_remove("QVERSE_DSN")
        .args([
            "plan",
            "--domain",
            "examples/distinct/domain.json",
            "--max-rows",
            max_rows,
            "--max-cases",
            max_cases,
        ])
        .output()
        .expect("run CLI")
}

#[test]
fn plan_runs_without_database_and_reports_search_coverage() {
    let output = run_plan("2", "5");
    assert!(output.status.success(), "{output:?}");
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        plan,
        json!({
            "candidate_rows": 2,
            "max_rows": 2,
            "max_cases": 5,
            "total_worlds": 6,
            "budget_covers_domain": false
        })
    );
    let exact = run_plan("2", "6");
    assert!(exact.status.success(), "{exact:?}");
    let exact: Value = serde_json::from_slice(&exact.stdout).unwrap();
    assert_eq!(exact["budget_covers_domain"], true);
}

#[test]
fn plan_rejects_invalid_bounds() {
    for (max_rows, max_cases) in [("9", "2"), ("2", "0"), ("2", "100001")] {
        let output = run_plan(max_rows, max_cases);
        assert_eq!(output.status.code(), Some(3), "{output:?}");
        assert!(output.stdout.is_empty());
    }
}
