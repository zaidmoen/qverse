use anyhow::{ensure, Context, Result};
use qverse::{
    sql_lowering::lower,
    typed_ir::{Row, Type, Value},
};
use serde::Deserialize;
use serde_json::{json, Value as Json};
use std::{fs::File, io::Read, path::Path};

const FIXTURE_BYTES: usize = 64 * 1024;
const SQL_BYTES: usize = 4 * 1024;
const MAX_COLUMNS: usize = 32;
const MAX_ROWS: usize = 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fixture {
    table: String,
    columns: Vec<Column>,
    rows: Vec<Vec<Json>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Column {
    name: String,
    #[serde(rename = "type")]
    ty: Kind,
}

#[derive(Clone, Copy, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    BigInt,
    Boolean,
    Text,
}

impl From<Kind> for Type {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::BigInt => Self::BigInt,
            Kind::Boolean => Self::Boolean,
            Kind::Text => Self::Text,
        }
    }
}

impl From<Type> for Kind {
    fn from(ty: Type) -> Self {
        match ty {
            Type::BigInt => Self::BigInt,
            Type::Boolean => Self::Boolean,
            Type::Text => Self::Text,
        }
    }
}

fn read_file(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let metadata = std::fs::metadata(path).with_context(|| format!("stat {}", path.display()))?;
    ensure!(
        metadata.is_file(),
        "{} is not a regular file",
        path.display()
    );
    let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut bytes = Vec::new();
    file.take((limit + 1) as u64).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= limit,
        "{} exceeds {limit} bytes",
        path.display()
    );
    Ok(bytes)
}

fn identifier(name: &str) -> bool {
    !name.is_empty() && name.len() <= 63 && !name.contains('\0')
}

fn scalar(raw: Json, kind: Kind) -> Option<Value> {
    match (raw, kind) {
        (Json::Null, _) => Some(Value::Null),
        (Json::Number(n), Kind::BigInt) => n.as_i64().map(Value::BigInt),
        (Json::Bool(b), Kind::Boolean) => Some(Value::Boolean(b)),
        (Json::String(s), Kind::Text) if !s.contains('\0') => Some(Value::Text(s)),
        _ => None,
    }
}

pub(crate) fn evaluate(sql_path: &Path, fixture_path: &Path) -> Result<Json> {
    let sql = String::from_utf8(read_file(sql_path, SQL_BYTES)?).context("SQL is not UTF-8")?;
    let fixture: Fixture = serde_json::from_slice(&read_file(fixture_path, FIXTURE_BYTES)?)
        .context("invalid typed fixture JSON")?;
    ensure!(identifier(&fixture.table), "invalid table name");
    ensure!(
        (1..=MAX_COLUMNS).contains(&fixture.columns.len()),
        "fixture must contain 1..={MAX_COLUMNS} columns"
    );
    ensure!(
        fixture.rows.len() <= MAX_ROWS,
        "fixture exceeds {MAX_ROWS} rows"
    );
    let schema = fixture
        .columns
        .iter()
        .map(|column| {
            ensure!(identifier(&column.name), "invalid column name");
            Ok((column.name.as_str(), column.ty.into()))
        })
        .collect::<Result<Vec<_>>>()?;
    let plan = lower(&sql, &fixture.table, &schema)?;
    ensure!(
        plan.output_types().len() <= MAX_COLUMNS,
        "projection exceeds {MAX_COLUMNS} columns"
    );
    let rows = fixture
        .rows
        .into_iter()
        .enumerate()
        .map(|(i, row)| {
            ensure!(row.len() == schema.len(), "fixture row {i}: wrong width");
            row.into_iter()
                .zip(&fixture.columns)
                .enumerate()
                .map(|(j, (value, column))| {
                    scalar(value, column.ty)
                        .with_context(|| format!("fixture row {i}, column {j}: invalid value"))
                })
                .collect::<Result<Row>>()
        })
        .collect::<Result<Vec<_>>>()?;
    let bag = plan.evaluate(&rows)?;
    let types = bag.types.into_iter().map(Kind::from).collect::<Vec<_>>();
    let rows: Vec<Vec<Json>> = bag
        .rows
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|value| match value {
                    Value::Null => Json::Null,
                    Value::BigInt(n) => json!(n),
                    Value::Boolean(b) => json!(b),
                    Value::Text(s) => Json::String(s),
                })
                .collect()
        })
        .collect();
    Ok(json!({"scope": "single_supplied_fixture", "types": types, "rows": rows}))
}

pub(crate) fn compare(left_path: &Path, right_path: &Path, fixture_path: &Path) -> Result<Json> {
    let left = evaluate(left_path, fixture_path)?;
    let right = evaluate(right_path, fixture_path)?;
    let same = left["types"] == right["types"] && left["rows"] == right["rows"];
    Ok(json!({
        "scope": "single_supplied_fixture_pair",
        "comparison": if same { "same_on_supplied_fixture" } else { "different_on_supplied_fixture" },
        "left": left,
        "right": right
    }))
}
