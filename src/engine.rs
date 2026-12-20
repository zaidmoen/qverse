use crate::{model::{Domain, World}, semantics::{validate_query, Outcome}, worlds::{count_worlds, Worlds}};
use anyhow::{ensure, Context, Result};
use postgres::{Client, IsolationLevel, NoTls, SimpleQueryMessage, Transaction};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Experiment {
    pub schema: String,
    pub left: String,
    pub right: String,
    pub domain: Domain,
    pub max_rows: usize,
    pub max_cases: usize,
    pub timeout_ms: u64,
}

impl Experiment {
    pub fn validate(&self) -> Result<()> {
        self.domain.validate()?;
        validate_query(&self.left).context("left query")?;
        validate_query(&self.right).context("right query")?;
        ensure!(!self.schema.trim().is_empty(), "empty schema");
        validate_bounds(self.max_rows, self.max_cases)?;
        ensure!((1..=60_000).contains(&self.timeout_ms), "timeout_ms out of range");
        Ok(())
    }
}

fn validate_bounds(max_rows: usize, max_cases: usize) -> Result<()> {
    ensure!(max_rows <= 8, "max_rows must be at most 8");
    ensure!((1..=100_000).contains(&max_cases), "max_cases out of range");
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchPlan {
    pub candidate_rows: usize,
    pub max_rows: usize,
    pub max_cases: usize,
    pub total_worlds: u64,
    pub budget_covers_domain: bool,
}

impl SearchPlan {
    /// Plan a finite search, without connecting to PostgreSQL or predicting which worlds are valid.
    pub fn new(domain: &Domain, max_rows: usize, max_cases: usize) -> Result<Self> {
        domain.validate()?;
        Self::from_validated_domain(domain, max_rows, max_cases)
    }

    fn from_validated_domain(domain: &Domain, max_rows: usize, max_cases: usize) -> Result<Self> {
        validate_bounds(max_rows, max_cases)?;
        let candidate_rows = domain.tables.iter().map(|table| table.candidates.len()).sum();
        let total_worlds = count_worlds(candidate_rows, max_rows).context("world count overflow")?;
        Ok(Self {
            candidate_rows,
            max_rows,
            max_cases,
            total_worlds,
            budget_covers_domain: max_cases as u64 >= total_worlds,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Difference {
    pub world: World,
    pub left: Outcome,
    pub right: Outcome,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Counterexample,
    ExhaustedFiniteDomain,
    BudgetExhausted,
    NoValidWorld,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    pub status: Status,
    pub plan: SearchPlan,
    pub attempted: usize,
    pub valid: usize,
    pub rejected_constraints: usize,
    pub difference: Option<Difference>,
}

pub enum Observation {
    RejectedConstraints,
    Compared { left: Outcome, right: Outcome },
}

fn ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn configure(tx: &mut Transaction<'_>, schema: &str, timeout: u64) -> Result<()> {
    tx.batch_execute(&format!(
        "SET LOCAL search_path TO {}, pg_catalog; SET LOCAL statement_timeout TO '{}ms'; \
         SET LOCAL lock_timeout TO '{}ms'; SET LOCAL TIME ZONE 'UTC'; \
         SET LOCAL DateStyle TO 'ISO, YMD'; SET LOCAL intervalstyle TO 'postgres'; \
         SET LOCAL extra_float_digits TO 3; SET LOCAL bytea_output TO 'hex';",
        ident(schema), timeout, timeout
    ))?;
    Ok(())
}

const RESULT_ROW_LIMIT: usize = 100_000;
const RESULT_TEXT_BYTE_LIMIT: usize = 8 * 1024 * 1024;
const FETCH_BATCH_SIZE: usize = 512;

#[derive(Clone, Copy)]
pub(crate) enum TypeLabels {
    Legacy,
    Qualified,
}

fn type_label(name: &str, schema: &str, fixture_schema: &str, policy: TypeLabels) -> String {
    match policy {
        TypeLabels::Legacy => name.to_owned(),
        TypeLabels::Qualified if schema == fixture_schema => format!("@fixture.{}", ident(name)),
        TypeLabels::Qualified => format!("{}.{}", ident(schema), ident(name)),
    }
}

fn query(
    tx: &mut Transaction<'_>,
    sql: &str,
    timeout_ms: u64,
    fixture_schema: &str,
    policy: TypeLabels,
) -> Result<Outcome> {
    // Each side starts with a fresh budget; the previous side may have lowered
    // the transaction-local PostgreSQL timeout while fetching its last batch.
    tx.batch_execute(&format!("SET LOCAL statement_timeout TO '{timeout_ms}ms'"))?;
    let start = Instant::now();
    let budget = Duration::from_millis(timeout_ms);
    let stmt = tx.prepare(sql)?;
    ensure!(stmt.params().is_empty(), "parameterized SQL is not supported");
    let column_types = stmt
        .columns()
        .iter()
        .map(|column| {
            let ty = column.type_();
            type_label(ty.name(), ty.schema(), fixture_schema, policy)
        })
        .collect();

    // Prepare above checks that the original text is one statement. A newline
    // after the SQL also terminates any trailing line comment.
    tx.batch_execute(&format!("DECLARE qverse_result NO SCROLL CURSOR FOR\n{sql}\n"))?;
    let mut rows = Vec::new();
    let mut bytes_left = RESULT_TEXT_BYTE_LIMIT;
    loop {
        let remaining = budget.saturating_sub(start.elapsed());
        ensure!(!remaining.is_zero(), "result observation timed out");
        // PostgreSQL interprets 0ms as no timeout. Round sub-ms time up.
        let remaining_ms = remaining.as_millis().max(1);
        tx.batch_execute(&format!("SET LOCAL statement_timeout TO '{remaining_ms}ms'"))?;

        // Ask for one extra row only to distinguish an exact fit from overflow.
        let fetch_count = FETCH_BATCH_SIZE.min(RESULT_ROW_LIMIT + 1 - rows.len());
        let mut fetched = 0;
        for message in tx.simple_query(&format!("FETCH FORWARD {fetch_count} FROM qverse_result"))? {
            if let SimpleQueryMessage::Row(row) = message {
                ensure!(rows.len() < RESULT_ROW_LIMIT, "result row limit exceeded");
                let values = (0..row.len())
                    .map(|i| row.try_get(i))
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                // Account for the entire row before copying any of its strings.
                for value in values.iter().flatten() {
                    bytes_left = bytes_left
                        .checked_sub(value.len())
                        .context("result text byte limit exceeded (8 MiB)")?;
                }
                rows.push(
                    values
                        .into_iter()
                        .map(|value| value.map(str::to_owned))
                        .collect(),
                );
                fetched += 1;
            }
        }
        if fetched < fetch_count {
            break;
        }
    }
    ensure!(start.elapsed() < budget, "result observation timed out");
    tx.batch_execute("CLOSE qverse_result")?;
    Ok(Outcome { column_types, rows }.canonicalize())
}

fn constraint_error(e: &anyhow::Error) -> bool {
    e.downcast_ref::<postgres::Error>()
        .and_then(|e| e.as_db_error())
        .is_some_and(|e| e.code().code().starts_with("23"))
}

pub struct PostgresEngine {
    client: Client,
}

impl PostgresEngine {
    /// Only connect to a disposable, local, least-privilege database.
    /// The schema and queries are trusted inputs, not adversarial SQL.
    pub fn connect(dsn: &str) -> Result<Self> {
        Ok(Self { client: Client::connect(dsn, NoTls).context("connect to test database")? })
    }

    pub fn observe(&mut self, exp: &Experiment, world: &World) -> Result<Observation> {
        self.observe_with_type_labels(exp, world, TypeLabels::Qualified)
    }

    pub(crate) fn observe_with_type_labels(
        &mut self,
        exp: &Experiment,
        world: &World,
        policy: TypeLabels,
    ) -> Result<Observation> {
        exp.domain.validate_world(world)?;
        let schema = format!("qverse_{}", Uuid::new_v4().simple());
        let result = self.observe_inner(exp, world, &schema, policy);
        let cleanup = self.client.batch_execute(&format!("DROP SCHEMA IF EXISTS {} CASCADE", ident(&schema)));
        match (result, cleanup) {
            (Ok(value), Ok(())) => Ok(value),
            (Err(e), Ok(())) => Err(e),
            (Ok(_), Err(e)) => Err(e).context("cleanup failed; discard test database"),
            (Err(e), Err(cleanup)) => Err(e.context(format!("cleanup also failed: {cleanup}"))),
        }
    }

    fn observe_inner(
        &mut self,
        exp: &Experiment,
        world: &World,
        schema: &str,
        policy: TypeLabels,
    ) -> Result<Observation> {
        let mut tx = self.client.transaction()?;
        tx.batch_execute(&format!("CREATE SCHEMA {}", ident(schema)))?;
        configure(&mut tx, schema, exp.timeout_ms)?;
        tx.batch_execute(&exp.schema).context("create fixture schema")?;

        let inserted: Result<()> = (|| {
            for c in world {
                let table = &exp.domain.tables[c.table];
                let cols = table.columns.iter().map(|c| ident(c)).collect::<Vec<_>>().join(", ");
                let name = ident(&table.name);
                let sql = format!(
                    "INSERT INTO {name} ({cols}) SELECT {cols} FROM pg_catalog.jsonb_populate_record(NULL::{name}, $1::text::jsonb)"
                );
                let payload = serde_json::to_string(&table.candidates[c.row])?;
                tx.execute(&sql, &[&payload])?;
            }
            Ok(())
        })();
        if let Err(e) = inserted {
            tx.rollback()?;
            if constraint_error(&e) {
                return Ok(Observation::RejectedConstraints);
            }
            return Err(e.context("insert candidate world"));
        }
        if let Err(e) = tx.commit().map_err(anyhow::Error::from) {
            if constraint_error(&e) {
                return Ok(Observation::RejectedConstraints);
            }
            return Err(e.context("commit fixture"));
        }

        let mut tx = self.client.build_transaction()
            .isolation_level(IsolationLevel::RepeatableRead)
            .read_only(true)
            .start()?;
        configure(&mut tx, schema, exp.timeout_ms)?;
        let left = query(&mut tx, &exp.left, exp.timeout_ms, schema, policy).context("execute left query")?;
        let right = query(&mut tx, &exp.right, exp.timeout_ms, schema, policy).context("execute right query")?;
        tx.rollback()?;
        Ok(Observation::Compared { left, right })
    }

    pub fn verify(&mut self, exp: &Experiment) -> Result<Report> {
        exp.validate()?;
        let mut worlds = Worlds::new(exp.domain.choices(), exp.max_rows);
        let plan = SearchPlan::from_validated_domain(&exp.domain, exp.max_rows, exp.max_cases)?;
        let mut report = Report { status: Status::ExhaustedFiniteDomain, plan, attempted: 0,
            valid: 0, rejected_constraints: 0, difference: None };
        while let Some(world) = worlds.next() {
            if report.attempted == exp.max_cases {
                report.status = Status::BudgetExhausted;
                return Ok(report);
            }
            report.attempted += 1;
            match self.observe(exp, &world).with_context(|| format!("world {}", report.attempted))? {
                Observation::RejectedConstraints => report.rejected_constraints += 1,
                Observation::Compared { left, right } => {
                    report.valid += 1;
                    if left != right {
                        report.status = Status::Counterexample;
                        report.difference = Some(Difference { world, left, right });
                        return Ok(report);
                    }
                }
            }
        }
        if report.valid == 0 {
            report.status = Status::NoValidWorld;
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quotes_identifiers() {
        assert_eq!(ident("a\"b"), "\"a\"\"b\"");
    }
}
