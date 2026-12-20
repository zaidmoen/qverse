//! Fail-closed lowering from a small PostgreSQL SELECT subset into the typed IR.
//! Names are bound to a caller-declared single input, not a database catalog.

use crate::typed_ir::{Predicate, Select, Type, Value};
use anyhow::{bail, ensure, Context, Result};
use sqlparser::{
    ast::{
        BinaryOperator, Expr, GroupByExpr, Ident, ObjectName, Query, Select as SqlSelect,
        SelectItem, SetExpr, Statement, TableFactor, TableWithJoins, UnaryOperator,
        Value as SqlValue,
    },
    dialect::PostgreSqlDialect,
    parser::Parser,
};
use std::collections::BTreeMap;

fn name(ident: &Ident) -> Result<String> {
    ensure!(
        !ident.value.is_empty() && ident.value.len() <= 63,
        "unsupported identifier length"
    );
    match ident.quote_style {
        Some('"') => Ok(ident.value.clone()),
        None if ident.value.is_ascii() => Ok(ident.value.to_ascii_lowercase()),
        _ => bail!("unsupported identifier quoting or non-ASCII unquoted name"),
    }
}

fn column(expr: &Expr, names: &BTreeMap<&str, usize>) -> Result<usize> {
    let Expr::Identifier(ident) = expr else {
        bail!("expected an unqualified column");
    };
    names
        .get(name(ident)?.as_str())
        .copied()
        .context("unknown input column")
}

fn literal(expr: &Expr) -> Result<Value> {
    let number = |raw: &str, negative: bool| -> Result<Value> {
        ensure!(
            !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()),
            "expected a decimal integer literal"
        );
        let signed = if negative {
            format!("-{raw}")
        } else {
            raw.to_owned()
        };
        Ok(Value::BigInt(
            signed
                .parse()
                .context("integer literal out of bigint range")?,
        ))
    };
    match expr {
        Expr::Value(SqlValue::Null) => Ok(Value::Null),
        Expr::Value(SqlValue::Boolean(value)) => Ok(Value::Boolean(*value)),
        Expr::Value(SqlValue::Number(value, false)) => number(value, false),
        Expr::UnaryOp {
            op: UnaryOperator::Minus,
            expr,
        } => match expr.as_ref() {
            Expr::Value(SqlValue::Number(value, false)) => number(value, true),
            _ => bail!("unsupported right-hand equality literal"),
        },
        _ => bail!("unsupported right-hand equality literal"),
    }
}

fn predicate(expr: &Expr, names: &BTreeMap<&str, usize>) -> Result<Predicate> {
    match expr {
        Expr::IsNull(expr) => Ok(Predicate::IsNull {
            column: column(expr, names)?,
        }),
        Expr::BinaryOp {
            left,
            op: BinaryOperator::Eq,
            right,
        } => Ok(Predicate::Equals {
            column: column(left, names)?,
            value: literal(right)?,
        }),
        _ => bail!("unsupported WHERE expression"),
    }
}

/// Catalog names are the exact stored names, with no SQL quotes.
/// Input rows must follow the same order as `columns`.
pub fn lower(sql: &str, table: &str, columns: &[(&str, Type)]) -> Result<Select> {
    let mut names = BTreeMap::new();
    for (index, &(column, _)) in columns.iter().enumerate() {
        ensure!(
            names.insert(column, index).is_none(),
            "duplicate declared column"
        );
    }

    let statements = Parser::parse_sql(&PostgreSqlDialect {}, sql)?;
    let [Statement::Query(query)] = statements.as_slice() else {
        bail!("expected exactly one SELECT");
    };
    // Exhaustive field patterns: upgrading sqlparser must reconsider new clauses.
    let Query {
        with: None,
        body,
        order_by: None,
        limit: None,
        limit_by,
        offset: None,
        fetch: None,
        locks,
        for_clause: None,
        settings: None,
        format_clause: None,
    } = query.as_ref()
    else {
        bail!("unsupported query clause")
    };
    ensure!(
        limit_by.is_empty() && locks.is_empty(),
        "unsupported query clause"
    );
    let SetExpr::Select(select) = body.as_ref() else {
        bail!("expected a simple SELECT")
    };
    let SqlSelect {
        select_token: _,
        distinct: None,
        top: None,
        top_before_distinct: _,
        projection,
        into: None,
        from,
        lateral_views,
        prewhere: None,
        selection,
        group_by: GroupByExpr::Expressions(group, modifiers),
        cluster_by,
        distribute_by,
        sort_by,
        having: None,
        named_window,
        qualify: None,
        window_before_qualify: _,
        value_table_mode: None,
        connect_by: None,
    } = select.as_ref()
    else {
        bail!("unsupported SELECT clause")
    };
    ensure!(
        [group, cluster_by, distribute_by, sort_by]
            .iter()
            .all(|x| x.is_empty())
            && modifiers.is_empty()
            && named_window.is_empty()
            && lateral_views.is_empty(),
        "unsupported SELECT clause"
    );

    let [TableWithJoins {
        relation:
            TableFactor::Table {
                name: ObjectName(parts),
                alias: None,
                args: None,
                with_hints,
                version: None,
                with_ordinality: false,
                partitions,
                json_path: None,
            },
        joins,
    }] = from.as_slice()
    else {
        bail!("expected one plain table without an alias")
    };
    let [table_ident] = parts.as_slice() else {
        bail!("expected an unqualified table name")
    };
    ensure!(
        joins.is_empty() && with_hints.is_empty() && partitions.is_empty(),
        "unsupported table clause"
    );
    ensure!(name(table_ident)? == table, "unknown input table");

    let offsets = projection
        .iter()
        .map(|item| match item {
            SelectItem::UnnamedExpr(expr) => column(expr, &names),
            _ => bail!("expected explicit unaliased columns"),
        })
        .collect::<Result<Vec<_>>>()?;
    let filter = selection
        .as_ref()
        .map(|expr| predicate(expr, &names))
        .transpose()?;
    Select::new(columns.iter().map(|&(_, ty)| ty).collect(), offsets, filter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binds_postgres_case_rules_and_repeated_projection() {
        let plan = lower(
            r#"SELECT ID, "Flag", id FROM "Fixture" WHERE ID = -2"#,
            "Fixture",
            &[("id", Type::BigInt), ("Flag", Type::Boolean)],
        )
        .unwrap();
        let row = vec![Value::BigInt(-2), Value::Null];
        assert_eq!(
            plan.evaluate(&[row.clone(), row]).unwrap().rows,
            vec![vec![Value::BigInt(-2), Value::Null, Value::BigInt(-2)]; 2]
        );
        assert!(lower(
            "SELECT flag FROM fixture",
            "fixture",
            &[("Flag", Type::Boolean)]
        )
        .is_err());
    }

    #[test]
    fn quoted_name_limits_are_measured_in_bytes_without_truncation() {
        let accepted = format!("{}x", "é".repeat(31));
        let oversized = format!("{accepted}y");
        let query = |column: &str| format!(r#"SELECT "{column}" FROM t"#);
        assert!(lower(&query(&accepted), "t", &[(&accepted, Type::Text)]).is_ok());
        assert!(lower(&query(&oversized), "t", &[(&accepted, Type::Text)]).is_err());
        assert!(lower(&query(&oversized), "t", &[(&oversized, Type::Text)]).is_err());
    }

    #[test]
    fn outside_fragment_is_never_silently_accepted() {
        for sql in [
            "SELECT DISTINCT id FROM t",
            "SELECT id FROM t ORDER BY id",
            "SELECT id FROM t LIMIT 1",
            "SELECT id FROM t FOR UPDATE",
            "SELECT id FROM t GROUP BY id",
            "SELECT id FROM t UNION ALL SELECT id FROM t",
            "WITH a AS (SELECT id FROM t) SELECT id FROM a",
            "SELECT id FROM t JOIN u ON true",
            "SELECT id FROM s.t",
            "SELECT id FROM t AS a",
            "SELECT id FROM ONLY t",
            "SELECT * FROM t",
            "SELECT id AS x FROM t",
            "SELECT id FROM t()",
            "SELECT t.id FROM t",
            "SELECT id FROM u",
            "SELECT missing FROM t",
            "SELECT id FROM t WHERE id = 2.0",
            "SELECT id FROM t WHERE id = true",
            "SELECT id FROM t WHERE id = 9223372036854775808",
            "SELECT id FROM t WHERE id = -9223372036854775809",
            "SELECT id FROM t WHERE id = +0",
            "SELECT id FROM t WHERE id = 1 OR id IS NULL",
            "SELECT id FROM t; SELECT id FROM t",
        ] {
            assert!(lower(sql, "t", &[("id", Type::BigInt)]).is_err(), "{sql}");
        }
    }
}
