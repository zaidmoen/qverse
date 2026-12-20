mod typed_fixture;

use anyhow::{ensure, Context, Result};
use clap::{Parser, Subcommand};
use qverse::{
    engine::{Experiment, PostgresEngine, SearchPlan, Status},
    model::Domain,
    witness::Witness,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Parser)]
#[command(version, about = "Bounded SQL differential verification")]
struct Cli {
    #[arg(long, env = "QVERSE_DSN", hide_env_values = true, global = true)]
    dsn: Option<String>,
    /// Confirm the database is disposable and the input SQL is trusted.
    #[arg(long, global = true)]
    disposable_db: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Count indexed candidate worlds without connecting to a database.
    Plan {
        #[arg(long)]
        domain: PathBuf,
        #[arg(long, default_value_t = 4)]
        max_rows: usize,
        #[arg(long, default_value_t = 1000)]
        max_cases: usize,
    },
    /// Evaluate a supported SELECT on one typed JSON fixture without a database.
    EvalFixture {
        sql: PathBuf,
        #[arg(long)]
        fixture: PathBuf,
    },
    /// Compare two supported SELECTs on the same supplied typed fixture.
    CompareFixture {
        left: PathBuf,
        right: PathBuf,
        #[arg(long)]
        fixture: PathBuf,
    },
    Verify {
        left: PathBuf,
        right: PathBuf,
        #[arg(long)]
        schema: PathBuf,
        #[arg(long)]
        domain: PathBuf,
        #[arg(long, default_value_t = 4)]
        max_rows: usize,
        #[arg(long, default_value_t = 1000)]
        max_cases: usize,
        #[arg(long, default_value_t = 2000)]
        timeout_ms: u64,
        #[arg(long, default_value = "failure.qwitness")]
        witness: PathBuf,
    },
    Replay {
        witness: PathBuf,
    },
}

fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path).with_context(|| format!("read {}", path.display()))
}

fn run(cli: Cli) -> Result<u8> {
    if let Command::Plan {
        domain,
        max_rows,
        max_cases,
    } = &cli.command
    {
        let domain = serde_json::from_str::<Domain>(&read(domain)?)?;
        let plan = SearchPlan::new(&domain, *max_rows, *max_cases)?;
        println!("{}", serde_json::to_string_pretty(&plan)?);
        return Ok(0);
    }
    if let Command::EvalFixture { sql, fixture } = &cli.command {
        println!("{}", typed_fixture::evaluate(sql, fixture)?);
        return Ok(0);
    }
    if let Command::CompareFixture {
        left,
        right,
        fixture,
    } = &cli.command
    {
        println!("{}", typed_fixture::compare(left, right, fixture)?);
        return Ok(0);
    }
    ensure!(
        cli.disposable_db,
        "refusing to run without --disposable-db; never connect to production"
    );
    let dsn = cli
        .dsn
        .as_deref()
        .context("set QVERSE_DSN or provide --dsn")?;
    match cli.command {
        Command::Plan { .. } | Command::EvalFixture { .. } | Command::CompareFixture { .. } => {
            unreachable!("offline command already handled")
        }
        Command::Verify {
            left,
            right,
            schema,
            domain,
            max_rows,
            max_cases,
            timeout_ms,
            witness,
        } => {
            let exp = Experiment {
                schema: read(&schema)?,
                left: read(&left)?,
                right: read(&right)?,
                domain: serde_json::from_str::<Domain>(&read(&domain)?)?,
                max_rows,
                max_cases,
                timeout_ms,
            };
            exp.validate()?;
            let mut engine = PostgresEngine::connect(dsn)?;
            let report = engine.verify(&exp)?;
            if let Some(diff) = report.difference.clone() {
                // Never overwrite existing evidence without a deliberate user action.
                let file = fs::OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(&witness)
                    .with_context(|| format!("create {}", witness.display()))?;
                serde_json::to_writer_pretty(file, &Witness::new(exp, diff))?;
                eprintln!("Witness written to {}", witness.display());
            }
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(match report.status {
                Status::Counterexample => 1,
                Status::ExhaustedFiniteDomain => 0,
                Status::BudgetExhausted | Status::NoValidWorld => 2,
            })
        }
        Command::Replay { witness } => {
            let witness: Witness = serde_json::from_str(&read(&witness)?)?;
            let mut engine = PostgresEngine::connect(dsn)?;
            let reproduced = witness.replay(&mut engine)?;
            println!("{}", serde_json::json!({"reproduced": reproduced}));
            Ok(if reproduced { 0 } else { 2 })
        }
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("QVERSE inconclusive: {e:#}");
            ExitCode::from(3)
        }
    }
}
