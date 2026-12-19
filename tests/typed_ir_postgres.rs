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

#[test]
#[ignore = "requires a disposable PostgreSQL database"]
fn lowered_bigint_filters_match_postgres_across_literal_boundaries() {
    use postgres::types::Type as PgType;
    use qverse::sql_lowering::lower;
    use Value::{BigInt, Boolean, Null};

    // PostgreSQL can infer int4, int8 or numeric for these literal expressions.
    const IDS: [Option<i64>; 10] = [
        None,
        Some(i64::MIN),
        Some(i64::MIN + 1),
        Some(i32::MIN as i64 - 1),
        Some(i32::MIN as i64),
        Some(-1),
        Some(0),
        Some(i32::MAX as i64),
        Some(i32::MAX as i64 + 1),
        Some(i64::MAX),
    ];
    let mut client = Client::connect(
        &std::env::var("QVERSE_DSN").expect("use disposable database"),
        NoTls,
    )
    .unwrap();
    client
        .batch_execute(r#"CREATE TEMP TABLE edge_cases(id bigint, "Flag" boolean);"#)
        .unwrap();
    let insert = client
        .prepare(r#"INSERT INTO edge_cases (id, "Flag") VALUES ($1, $2)"#)
        .unwrap();

    let filters = IDS
        .iter()
        .flatten()
        .map(|id| format!(" WHERE id = {id}"))
        .chain(
            [
                "",
                " WHERE id = 1",
                " WHERE id = NULL",
                " WHERE id IS NULL",
                r#" WHERE "Flag" = true"#,
                r#" WHERE "Flag" = false"#,
                r#" WHERE "Flag" IS NULL"#,
            ]
            .into_iter()
            .map(str::to_owned),
        )
        .collect::<Vec<_>>();

    // Deterministic generated bags, including the empty bag. In nonempty bags
    // every boundary is present and the number of copies and NULL flags varies.
    for seed in [None, Some(1_u64), Some(42), Some(20261218)] {
        client.batch_execute("TRUNCATE edge_cases").unwrap();
        let mut rows = Vec::new();
        if let Some(mut state) = seed {
            for id in IDS {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let flag = [None, Some(false), Some(true)][((state >> 32) % 3) as usize];
                for _ in 0..(1 + (state >> 48) % 4) {
                    client.execute(&insert, &[&id, &flag]).unwrap();
                    rows.push(vec![id.map_or(Null, BigInt), flag.map_or(Null, Boolean)]);
                }
            }
        }
        for filter in &filters {
            let sql = format!(r#"SELECT ID, "Flag", id FROM EDGE_CASES{filter}"#);
            let plan = lower(
                &sql,
                "edge_cases",
                &[("id", Type::BigInt), ("Flag", Type::Boolean)],
            )
            .unwrap();
            let statement = client.prepare(&sql).unwrap();
            assert_eq!(
                statement
                    .columns()
                    .iter()
                    .map(|c| c.type_())
                    .collect::<Vec<_>>(),
                [&PgType::INT8, &PgType::BOOL, &PgType::INT8]
            );
            let mut expected: Vec<Row> = client
                .query(&statement, &[])
                .unwrap()
                .into_iter()
                .map(|row| {
                    let id = |column| row.get::<_, Option<i64>>(column).map_or(Null, BigInt);
                    vec![
                        id(0),
                        row.get::<_, Option<bool>>(1).map_or(Null, Boolean),
                        id(2),
                    ]
                })
                .collect();
            expected.sort_unstable();
            let actual = plan.evaluate(&rows).unwrap();
            assert_eq!(actual.types, [Type::BigInt, Type::Boolean, Type::BigInt]);
            assert_eq!(actual.rows, expected, "seed={seed:?}: {sql}");
        }
    }
}

#[test]
#[ignore = "requires a disposable UTF-8 PostgreSQL database"]
fn lowered_text_projection_preserves_exact_values_and_null_filtering() {
    use postgres::types::Type as PgType;
    use qverse::sql_lowering::lower;
    use Value::{BigInt, Null, Text};

    let mut client = Client::connect(
        &std::env::var("QVERSE_DSN").expect("use disposable database"),
        NoTls,
    )
    .unwrap();
    let column = format!("{}x", "é".repeat(31));
    assert_eq!(column.len(), 63);
    client
        .batch_execute(&format!(
            r#"CREATE TEMP TABLE "Labels"(id bigint, "{column}" text)"#
        ))
        .unwrap();
    let insert = client
        .prepare(r#"INSERT INTO "Labels" VALUES ($1, $2)"#)
        .unwrap();
    let records: [(Option<i64>, Option<&str>); 11] = [
        (None, None),
        (Some(1), None),
        (Some(1), Some("")),
        (Some(1), Some("")),
        (None, Some(" ")),
        (Some(1), Some("نابلس")),
        (Some(1), Some("é")),
        (Some(1), Some("e\u{301}")),
        (Some(2), Some("a")),
        (Some(2), Some("a ")),
        (Some(2), Some("line 1\nline 2")),
    ];
    let rows: Vec<Row> = records
        .iter()
        .map(|(id, label)| {
            client.execute(&insert, &[id, label]).unwrap();
            vec![
                id.map_or(Null, BigInt),
                label.map_or(Null, |s| Text(s.into())),
            ]
        })
        .collect();
    let schema = [("id", Type::BigInt), (column.as_str(), Type::Text)];
    let projection = format!(r#"SELECT "{column}", ID, "{column}" FROM "Labels""#);
    let filters = [
        (String::new(), records.len()),
        (format!(r#" WHERE "{column}" IS NULL"#), 2),
        (" WHERE id IS NULL".into(), 2),
        (" WHERE id = 1".into(), 6),
        (" WHERE id = 99".into(), 0),
    ];
    for (filter, expected_count) in filters {
        let sql = format!("{projection}{filter}");
        let plan = lower(&sql, "Labels", &schema).unwrap();
        let actual = plan.evaluate(&rows).unwrap();
        let statement = client.prepare(&sql).unwrap();
        assert_eq!(
            statement
                .columns()
                .iter()
                .map(|c| c.type_())
                .collect::<Vec<_>>(),
            [&PgType::TEXT, &PgType::INT8, &PgType::TEXT]
        );
        let mut expected: Vec<Row> = client
            .query(&statement, &[])
            .unwrap()
            .into_iter()
            .map(|row| {
                let text = |index| row.get::<_, Option<String>>(index).map_or(Null, Text);
                vec![
                    text(0),
                    row.get::<_, Option<i64>>(1).map_or(Null, BigInt),
                    text(2),
                ]
            })
            .collect();
        expected.sort_unstable();
        assert_eq!(expected.len(), expected_count, "{sql}");
        assert_eq!(actual.types, [Type::Text, Type::BigInt, Type::Text]);
        assert_eq!(actual.rows, expected, "{sql}");
    }

    // PostgreSQL accepts these expressions; QVERSE intentionally does not
    // lower text equality or explicit collation.
    for filter in [
        format!(r#" WHERE "{column}" = ''"#),
        format!(r#" WHERE "{column}" = NULL"#),
        format!(r#" WHERE "{column}" COLLATE "C" IS NULL"#),
    ] {
        let sql = format!("{projection}{filter}");
        assert!(client.prepare(&sql).is_ok(), "{sql}");
        assert!(lower(&sql, "Labels", &schema).is_err(), "{sql}");
    }
}
