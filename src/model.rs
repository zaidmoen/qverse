use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;

pub type Row = Map<String, Value>;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Domain {
    pub tables: Vec<Table>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub name: String,
    pub columns: Vec<String>,
    pub candidates: Vec<Row>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub table: usize,
    pub row: usize,
}

pub type World = Vec<Choice>;

fn valid_identifier(s: &str) -> bool {
    !s.is_empty() && s.len() <= 63 && !s.contains('\0')
}

impl Domain {
    pub fn validate(&self) -> Result<()> {
        ensure!(!self.tables.is_empty(), "domain requires at least one table");
        let mut tables = HashSet::new();
        let mut count = 0usize;
        for t in &self.tables {
            ensure!(valid_identifier(&t.name), "invalid table identifier");
            ensure!(tables.insert(&t.name), "duplicate table: {}", t.name);
            ensure!(!t.columns.is_empty(), "empty column list: {}", t.name);
            let mut columns = HashSet::new();
            for c in &t.columns {
                ensure!(valid_identifier(c), "invalid column identifier");
                ensure!(columns.insert(c), "duplicate column: {c}");
            }
            for row in &t.candidates {
                ensure!(row.len() == t.columns.len() && t.columns.iter().all(|c| row.contains_key(c)),
                    "candidate must contain exactly the declared columns in {}", t.name);
            }
            count = count.checked_add(t.candidates.len()).ok_or_else(|| anyhow::anyhow!("candidate overflow"))?;
        }
        ensure!(count <= 256, "at most 256 candidate rows are supported");
        Ok(())
    }

    pub fn choices(&self) -> Vec<Choice> {
        self.tables.iter().enumerate().flat_map(|(table,t)|
            (0..t.candidates.len()).map(move |row| Choice { table, row })).collect()
    }

    pub fn validate_world(&self, world: &[Choice]) -> Result<()> {
        ensure!(world.len() <= 8, "world exceeds the supported row bound");
        for c in world {
            ensure!(self.tables.get(c.table).and_then(|t| t.candidates.get(c.row)).is_some(),
                "invalid world choice");
        }
        ensure!(world.windows(2).all(|w| w[0].table <= w[1].table),
            "world must follow declared table order");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_missing_column() {
        let d: Domain = serde_json::from_str(r#"{"tables":[{"name":"t","columns":["x"],"candidates":[{}]}]}"#).unwrap();
        assert!(d.validate().is_err());
    }
    #[test]
    fn accepts_null_candidate() {
        let d: Domain = serde_json::from_str(r#"{"tables":[{"name":"t","columns":["x"],"candidates":[{"x":null}]}]}"#).unwrap();
        assert!(d.validate().is_ok());
    }
}
