//! A deliberately small, independently testable relational IR.
//! It does not parse SQL or participate in the verification CLI yet.

use anyhow::{ensure, Context, Result};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Type {
    BigInt,
    Boolean,
    Text,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Value {
    Null,
    BigInt(i64),
    Boolean(bool),
    Text(String),
}

impl Value {
    fn conforms_to(&self, ty: Type) -> bool {
        matches!(
            (self, ty),
            (Self::Null, _)
                | (Self::BigInt(_), Type::BigInt)
                | (Self::Boolean(_), Type::Boolean)
                | (Self::Text(_), Type::Text)
        )
    }
}

pub type Row = Vec<Value>;

/// Columns are zero-based offsets into the input schema. All allow NULL.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Predicate {
    IsNull { column: usize },
    Equals { column: usize, value: Value },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Bag {
    pub types: Vec<Type>,
    pub rows: Vec<Row>,
}

/// A validated selection followed by an explicit projection from one input bag.
#[derive(Clone, Debug)]
pub struct Select {
    input: Vec<Type>,
    columns: Vec<usize>,
    output: Vec<Type>,
    predicate: Option<Predicate>,
}

impl Select {
    pub fn new(
        input: Vec<Type>,
        columns: Vec<usize>,
        predicate: Option<Predicate>,
    ) -> Result<Self> {
        let column_type = |column| input.get(column).copied().context("unknown input column");
        ensure!(!columns.is_empty(), "projection must contain a column");
        let output = columns
            .iter()
            .map(|&column| column_type(column))
            .collect::<Result<Vec<_>>>()?;
        match &predicate {
            Some(Predicate::IsNull { column }) => {
                column_type(*column)?;
            }
            Some(Predicate::Equals { column, value }) => {
                let ty = column_type(*column)?;
                ensure!(
                    ty != Type::Text,
                    "text equality is unsupported: collation is not modeled"
                );
                ensure!(value.conforms_to(ty), "equality literal has the wrong type");
            }
            None => {}
        }
        Ok(Self {
            input,
            columns,
            output,
            predicate,
        })
    }

    /// Types of projected columns, in projection order.
    pub fn output_types(&self) -> &[Type] {
        &self.output
    }

    /// Returns a canonical bag, not a claim about SQL output order.
    pub fn evaluate(&self, input: &[Row]) -> Result<Bag> {
        let mut rows = Vec::new();
        for (index, row) in input.iter().enumerate() {
            ensure!(row.len() == self.input.len(), "row {index}: wrong width");
            for (column, (value, &ty)) in row.iter().zip(&self.input).enumerate() {
                ensure!(
                    value.conforms_to(ty),
                    "row {index}, column {column}: wrong type"
                );
            }
            let keep = match &self.predicate {
                None => true,
                Some(Predicate::IsNull { column }) => row[*column] == Value::Null,
                // SQL equality against NULL is UNKNOWN, which WHERE discards.
                Some(Predicate::Equals { column, value }) => {
                    row[*column] != Value::Null && *value != Value::Null && row[*column] == *value
                }
            };
            if keep {
                rows.push(
                    self.columns
                        .iter()
                        .map(|&column| row[column].clone())
                        .collect(),
                );
            }
        }
        rows.sort_unstable();
        Ok(Bag {
            types: self.output.clone(),
            rows,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_projection_predicate_and_input_even_if_filtered_out() {
        assert!(Select::new(vec![Type::BigInt], vec![], None).is_err());
        assert!(Select::new(vec![Type::BigInt], vec![1], None).is_err());
        assert!(Select::new(
            vec![Type::BigInt],
            vec![0],
            Some(Predicate::IsNull { column: 1 })
        )
        .is_err());
        for (ty, value) in [
            (Type::BigInt, Value::Boolean(true)),
            (Type::Text, Value::Text("a".into())),
        ] {
            assert!(Select::new(
                vec![ty],
                vec![0],
                Some(Predicate::Equals { column: 0, value })
            )
            .is_err());
        }
        let query = Select::new(
            vec![Type::BigInt, Type::Boolean],
            vec![0],
            Some(Predicate::IsNull { column: 0 }),
        )
        .unwrap();
        assert!(query.evaluate(&[vec![Value::BigInt(3)]]).is_err());
        assert!(query
            .evaluate(&[vec![Value::BigInt(3), Value::BigInt(4)]])
            .is_err());
    }

    #[test]
    fn keeps_duplicate_rows_projection_order_and_typed_emptiness() {
        let query = Select::new(vec![Type::Boolean, Type::BigInt], vec![1, 0, 1], None).unwrap();
        let row = vec![Value::Null, Value::BigInt(2)];
        let selected = vec![Value::BigInt(2), Value::Null, Value::BigInt(2)];
        let types = vec![Type::BigInt, Type::Boolean, Type::BigInt];
        assert_eq!(
            query.evaluate(&[row.clone(), row]).unwrap(),
            Bag {
                types: types.clone(),
                rows: vec![selected.clone(), selected]
            }
        );
        assert_eq!(
            query.evaluate(&[]).unwrap(),
            Bag {
                types,
                rows: vec![]
            }
        );
    }
}
