# QVERSE

**Prove correctness. Discover failures. Verify repairs.**

QVERSE is an experimental SQL reliability engine for evidence-driven query verification. The current milestone is bounded differential testing against PostgreSQL, not a formal equivalence prover.

## Prototype capabilities

- Enumerate finite candidate database states in nondecreasing row-count order.
- Preserve SQL NULLs, result multiplicity and positional columns in comparisons.
- Let PostgreSQL enforce fixture integrity constraints.
- Emit versioned counterexample files and replay the exact observations.
- Distinguish an exhausted finite domain from an exhausted search budget.

The baseline has been exercised locally against disposable PostgreSQL 16.2. See the tests and backlog for coverage and remaining limits.

## Quick start

Preview the search size before starting a database:
```sh
cargo run --locked -- plan --domain examples/distinct/domain.json --max-rows 2 --max-cases 5
```

This domain has six candidate worlds; a five-case budget cannot cover all six.
The count includes the empty world and worlds that PostgreSQL might reject.

Requires a Rust toolchain and Docker Compose. Use only trusted SQL on a disposable local instance.

```sh
docker compose up -d --wait
export QVERSE_DSN='postgresql://qverse:qverse_local@127.0.0.1:55432/qverse_test'
cargo run -- --disposable-db verify examples/distinct/left.sql examples/distinct/right.sql --schema examples/distinct/schema.sql --domain examples/distinct/domain.json --max-rows 2 --witness distinct.qwitness
```

PowerShell users set the variable with:

```powershell
$env:QVERSE_DSN = 'postgresql://qverse:qverse_local@127.0.0.1:55432/qverse_test'
```

The fixture compares SELECT DISTINCT customer_id with SELECT customer_id. The CLI integration test verifies the counterexample: the original returns one row for the duplicated customer ID, while the rewrite returns two. It also checks that replay reproduces the result and that an existing witness is not overwritten.

```sh
cargo run -- --disposable-db replay distinct.qwitness
docker compose down -v
```

Witness output must not already exist. Choose a fresh path for another run.

## Exit codes

| Code | Verify | Replay |
| --- | --- | --- |
| 0 | Finite domain exhausted without difference | Exact witness reproduced |
| 1 | Concrete counterexample | — |
| 2 | Budget exhausted or no valid world | Witness not reproduced |
| 3 | Input or execution failure | Input or execution failure |

CLI argument parser errors also use exit code 2. Read the structured result or diagnostic.

## Architecture

```text
SQL + trusted DDL + finite candidate domain
                  |
           validation gate
                  |
         lazy multiset search
                  |
     disposable PostgreSQL fixtures
                  |
       typed positional bag comparison
                  |
      report + replayable .qwitness
```

## Tests

```sh
cargo test
cargo test --test postgres -- --ignored
```

The second command requires a running disposable database and QVERSE_DSN.

## Design and safety

- [Verification contract](docs/semantics.md)
- [Security boundary](SECURITY.md)
- [Research roadmap](docs/roadmap.md)
- [Engineering backlog](docs/engineering-backlog.md)

Finite testing does not establish general equivalence. Inputs must be deterministic and trusted; this is not an SQL sandbox. Constraint discovery, symbolic verification, automated repair and performance envelopes are research milestones, not shipped features.


## Evaluate one local typed fixture (experimental)

```sh
cargo run --locked -- eval-fixture examples/typed-fixture/query.sql --fixture examples/typed-fixture/fixture.json
```

This command does not connect to PostgreSQL. It evaluates one supported
SELECT on caller-supplied rows and returns JSON with ordered projection
types and a canonical bag of rows, preserving duplicates and NULLs. It
does not compare two queries, prove equivalence, or change `verify`.

The UTF-8 fixture uses exact stored table and column names, with nullable
`bigint` (signed 64-bit JSON integer), `boolean`, and `text` cells. Use a
64-bit-capable JSON reader for bigint results. The command accepts up to
64 KiB of fixture JSON, 4 KiB of SQL, 1,024 input rows, and 32 input
or projected columns. Unsupported syntax, invalid cells and exceeded
limits exit with code 3 and no result. The supported fragment is described
in [the semantics guide](docs/semantics.md#experimental-sql-lowering).

Compare two supported queries on the same fixture with:

```sh
cargo run --locked -- compare-fixture examples/typed-fixture/query.sql examples/typed-fixture/query.sql --fixture examples/typed-fixture/fixture.json
```

The fixture is read and validated once. Both queries run on the same in-memory
rows; the result compares projection types and exact row multiplicity and
includes both outputs. Even two empty row bags can differ in column types. A match is fixture-specific evidence, not an
equivalence claim; `verify` remains the separate bounded PostgreSQL search.
