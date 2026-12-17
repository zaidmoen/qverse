use postgres::{Client, NoTls};
use qverse::typed_ir::{Predicate, Row, Select, Type, Value};

#[test]
#[ignore = "requires a disposable PostgreSQL database"]
fn typed_fragment_agrees_with_postgres_for_bags_and_nulls() {
    use Value::{BigInt, Boolean, Null, Text};

    let input = vec![
        vec![BigInt(0), Boolean(true), Text("same".into())],
        vec![BigInt(0), Boolean(true), Text("same".into())],
        vec![BigInt(-1), Boolean(false), Text(String::new())],
        vec![Null, Null, Text("missing".into())],
        vec![BigInt(2), Null, Null],
    ];
    let mut client = Client::connect(
        &std::env::var("QVERSE_DSN").expect("use disposable database"),
        NoTls,
    )
    .unwrap();
    let fixture = "SELECT label, id, label FROM (VALUES
        (0::bigint, true, 'same'::text), (0, true, 'same'), (-1, false, ''),
        (NULL, NULL, 'missing'), (2, NULL, NULL)
    ) AS fixture(id, enabled, label)";
    let cases = [
        (None, ""),
        (
            Some(Predicate::Equals {
                column: 0,
                value: BigInt(0),
            }),
            " WHERE id = 0::bigint",
        ),
        (
            Some(Predicate::Equals {
                column: 1,
                value: Boolean(false),
            }),
            " WHERE enabled = false",
        ),
        (
            Some(Predicate::Equals {
                column: 0,
                value: Null,
            }),
            " WHERE id = NULL::bigint",
        ),
        (
            Some(Predicate::IsNull { column: 1 }),
            " WHERE enabled IS NULL",
        ),
        (
            Some(Predicate::IsNull { column: 2 }),
            " WHERE label IS NULL",
        ),
    ];
    for (predicate, filter) in cases {
        let plan = Select::new(
            vec![Type::BigInt, Type::Boolean, Type::Text],
            vec![2, 0, 2],
            predicate,
        )
        .unwrap();
        let actual = plan.evaluate(&input).unwrap();
        let query = format!("{fixture}{filter}");
        let statement = client.prepare(&query).unwrap();
        assert_eq!(
            statement
                .columns()
                .iter()
                .map(|c| c.type_().name())
                .collect::<Vec<_>>(),
            ["text", "int8", "text"]
        );
        let mut expected: Vec<Row> = client
            .query(&statement, &[])
            .unwrap()
            .into_iter()
            .map(|row| {
                let label = |column| row.get::<_, Option<String>>(column).map_or(Null, Text);
                vec![
                    label(0),
                    row.get::<_, Option<i64>>(1).map_or(Null, BigInt),
                    label(2),
                ]
            })
            .collect();
        expected.sort_unstable();
        assert_eq!(actual.types, [Type::Text, Type::BigInt, Type::Text]);
        assert_eq!(actual.rows, expected, "{filter}");
    }
}

#[test]
#[ignore = "requires a disposable PostgreSQL database"]
fn lowered_sql_matches_postgres_identifier_binding_and_null_semantics() {
    use qverse::sql_lowering::lower;
    use Value::{BigInt, Boolean, Null};

    let mut client = Client::connect(
        &std::env::var("QVERSE_DSN").expect("use disposable database"),
        NoTls,
    )
    .unwrap();
    client
        .batch_execute(
            r#"CREATE TEMP TABLE "Fixture"(id bigint, "Flag" boolean);
        INSERT INTO "Fixture" VALUES (-2, true), (-2, true), (NULL, false), (3, NULL);"#,
        )
        .unwrap();
    let rows = vec![
        vec![BigInt(-2), Boolean(true)],
        vec![BigInt(-2), Boolean(true)],
        vec![Null, Boolean(false)],
        vec![BigInt(3), Null],
    ];
    for sql in [
        r#"SELECT ID, "Flag" FROM "Fixture" WHERE ID = -2"#,
        r#"SELECT id, "Flag" FROM "Fixture" WHERE "Flag" = false"#,
        r#"SELECT id, "Flag" FROM "Fixture" WHERE id = NULL"#,
        r#"SELECT id, "Flag" FROM "Fixture" WHERE "Flag" IS NULL"#,
    ] {
        let plan = lower(
            sql,
            "Fixture",
            &[("id", Type::BigInt), ("Flag", Type::Boolean)],
        )
        .unwrap();
        let mut expected: Vec<Row> = client
            .query(sql, &[])
            .unwrap()
            .into_iter()
            .map(|row| {
                vec![
                    row.get::<_, Option<i64>>(0).map_or(Null, BigInt),
                    row.get::<_, Option<bool>>(1).map_or(Null, Boolean),
                ]
            })
            .collect();
        expected.sort_unstable();
        assert_eq!(plan.evaluate(&rows).unwrap().rows, expected, "{sql}");
    }
}
