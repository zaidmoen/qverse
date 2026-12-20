use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn run(sql: &Path, fixture: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qverse"))
        .env_remove("QVERSE_DSN")
        .arg("eval-fixture")
        .arg(sql)
        .arg("--fixture")
        .arg(fixture)
        .output()
        .unwrap()
}

#[test]
fn cli_evaluates_a_typed_bag_without_postgres() {
    let output = run(
        Path::new("examples/typed-fixture/query.sql"),
        Path::new("examples/typed-fixture/fixture.json"),
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        json!({
            "scope": "single_supplied_fixture",
            "types": ["text", "bigint", "text"],
            "rows": [["", 1, ""], ["", 1, ""], ["نابلس", 2, "نابلس"]]
        })
    );
}

#[test]
fn cli_rejects_bad_inputs_without_emitting_a_result() {
    let temp = std::env::temp_dir().join(format!("qverse-eval-fixture-{}", std::process::id()));
    fs::create_dir(&temp).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(temp.clone());
    let sql = temp.join("query.sql");
    let fixture = temp.join("fixture.json");
    let base = json!({"table":"t","columns":[{"name":"id","type":"bigint"}],"rows":[[0]]});
    let check = |query: &str, data: &str, diagnostic: &str| {
        fs::write(&sql, query).unwrap();
        fs::write(&fixture, data).unwrap();
        let o = run(&sql, &fixture);
        assert_eq!(o.status.code(), Some(3), "{o:?}");
        assert!(o.stdout.is_empty(), "{o:?}");
        assert!(
            String::from_utf8_lossy(&o.stderr).contains(diagnostic),
            "{o:?}"
        );
    };
    let data = base.to_string();
    check("SELECT * FROM t", &data, "explicit unaliased");
    check(
        "SELECT id FROM t",
        &" ".repeat(65537),
        "exceeds 65536 bytes",
    );
    check(&" ".repeat(4097), &data, "exceeds 4096 bytes");
    check(
        &format!("SELECT {} FROM t", vec!["id"; 33].join(",")),
        &data,
        "projection exceeds",
    );
    let mut oversized = base.clone();
    oversized["rows"] = json!(vec![vec![0]; 1025]);
    check(
        "SELECT id FROM t",
        &oversized.to_string(),
        "exceeds 1024 rows",
    );
    for cell in [json!(1.0), json!("1"), json!(9223372036854775808_u64)] {
        let mut bad = base.clone();
        bad["rows"] = json!([[cell]]);
        check("SELECT id FROM t", &bad.to_string(), "invalid value");
    }
    let mut unknown = base;
    unknown["extra"] = json!(true);
    check("SELECT id FROM t", &unknown.to_string(), "unknown field");
}
