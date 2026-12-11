use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use sqlparser::{ast::Statement, dialect::PostgreSqlDialect, parser::Parser};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub column_types: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
}

impl Outcome {
    pub fn canonicalize(mut self) -> Self {
        self.rows.sort_unstable();
        self
    }
}

/// Parser gate, not a security sandbox. PostgreSQL also prepares the statement
/// and executes it in a read-only transaction.
pub fn validate_query(sql: &str) -> Result<()> {
    let statements = Parser::parse_sql(&PostgreSqlDialect {}, sql)?;
    ensure!(matches!(statements.as_slice(), [Statement::Query(_)]),
        "expected exactly one SQL query");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn result(rows: Vec<Vec<Option<String>>>) -> Outcome {
        Outcome { column_types: vec!["text".into()], rows }.canonicalize()
    }
    #[test]
    fn ignores_order_but_preserves_multiplicity_and_null() {
        let a = vec![Some("a".to_owned())];
        let null = vec![None];
        assert_eq!(result(vec![a.clone(),null.clone()]), result(vec![null.clone(),a.clone()]));
        assert_ne!(result(vec![a.clone()]), result(vec![a.clone(),a]));
        assert_ne!(result(vec![null]),result(vec![vec![Some("NULL".into())]]));
    }
    #[test]
    fn rejects_multiple_statements_and_writes() {
        assert!(validate_query("SELECT 1").is_ok());
        assert!(validate_query("SELECT 1; SELECT 2").is_err());
        assert!(validate_query("DELETE FROM t").is_err());
    }
}
