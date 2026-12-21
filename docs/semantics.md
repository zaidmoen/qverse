# Verification contract (v0.1 prototype)

QVERSE tests two trusted, deterministic, parameter-free PostgreSQL queries using a finite user-supplied candidate domain. It does not prove general SQL equivalence.

## Candidate worlds

Each table declares an ordered list of complete candidate rows. The search enumerates multisets of these rows, with replacement, in nondecreasing total row count. The empty world is included. The bounds are total rows across all tables and attempted worlds, including rejected fixtures.

The CLI's `plan` command counts indexed candidates without reading SQL or
connecting to PostgreSQL. For `n` candidate positions and a total row bound
`r`, the world count is `C(n + r, r)`: add a slack bucket for unused rows
and apply [combinations with repetition](https://courses.csail.mit.edu/6.042/past-devel/archive/spring00/archive/lectures/L16.pdf#page=14).
The count includes duplicate candidate positions and constraint-rejected worlds;
it is not a count of distinct valid databases. `verify` includes the same
plan in its report. A covering budget means every world could be attempted,
not that the run finished or that the queries are generally equivalent.

A fresh schema is created per attempted world. PostgreSQL enforces integrity constraints; insertion/commit errors in SQLSTATE class 23 reject the world. All other errors terminate the experiment as inconclusive. Declare parent tables before children; cyclic or order-dependent constraints require suitable deferrable DDL. This is not complete coverage of arbitrary valid relational states.

A first discovered counterexample is row-count-minimal within the enumerated, successfully comparable domain under these insertion rules. This is not a global minimality proof.

## Observations

Both queries execute within one read-only repeatable-read transaction.
Comparison uses sorted multisets of positional PostgreSQL text-protocol
cells. It preserves NULL and duplicate rows but ignores column aliases and
row order. Non-NULL values use exact text equality; for instance, the
numeric outputs `1.0` and `1.00` compare differently. This is not PostgreSQL's
typed equality or a formal SQL value equivalence relation.

Each column also includes the schema and name of the type that PostgreSQL
exposes in prepared-statement metadata (see
[`pg_type`](https://www.postgresql.org/docs/16/catalog-pg-type.html)).
Names use quoted identifiers, e.g. `"pg_catalog"."text"`. A type from the
generated per-world fixture schema uses `@fixture` in place of its random
schema name, so its identity within an experiment survives replay. The
label does not encode type modifiers or reconstruct types that PostgreSQL
does not distinguish in its returned metadata. Database-local type OIDs
are not stored in the observation.

Exclude volatile or nondeterministic queries, session-mutating functions, external side effects, non-deterministic LIMIT/OFFSET, and order-dependent aggregates without deterministic ordering. A parser gate and read-only transaction are not a sandbox. Query execution errors are inconclusive, not counterexamples.

Results are read with a PostgreSQL [forward-only cursor](https://www.postgresql.org/docs/16/sql-declare.html)
in batches of at most 512 rows. Up to 100,000 rows per query are compared in
full; one extra row makes the run inconclusive, never a comparison of a
truncated prefix. Each side also has a separate 8 MiB budget for the sum of
UTF-8 text cell [payload bytes](https://www.postgresql.org/docs/16/protocol-message-formats.html), counted before copying a row into the owned
result. NULL and empty strings cost zero bytes but compare differently.
Exceeding either budget aborts without a comparison. Protocol framing,
column metadata, container allocations, and both sides' combined size are
not covered by the per-side payload cap. The driver can buffer a full batch,
including a very wide cell, before QVERSE checks it. The cap is not a hard
client or server memory limit. Each side gets its own observation budget; each fetch uses
the remaining time for PostgreSQL's statement timeout, and the elapsed budget
is checked before accepting a result. This is not a hard process deadline.

## Results

- counterexample: a concrete difference in the declared observation model
- exhausted_finite_domain: no differences in the finite enumerated domain
- budget_exhausted: incomplete search
- no_valid_world: no successfully comparable fixture
- process exit 3: inconclusive execution or input error

Only the first state is evidence of a mismatch. None of the non-counterexample states proves universal equivalence.

## Witnesses

Version 2 records the experiment, selected rows and both observed results
with qualified type labels. Replay reconstructs the world and requires the
same difference. Version 1 files remain replayable using their original bare
type names; other observation limits still apply. Database version, collation, extensions and other environment details must be controlled externally; cross-version reproducibility is not guaranteed. Witness files may contain sensitive candidate data or SQL; inspect before sharing.

## Experimental typed IR

The library's `typed_ir` module starts with one supplied bag and nullable
`bigint`, `boolean`, or `text` columns. It validates column offsets and row
types, then applies no filter, `IS NULL`, or a same-type `bigint`/`boolean`
equality filter, followed by an explicit projection. As in [PostgreSQL's
comparison rules](https://www.postgresql.org/docs/16/functions-comparison.html),
ordinary equality involving NULL is unknown and does not pass the filter.
Output preserves duplicates and projected column order; row order is ignored.

The fragment deliberately rejects text equality (collation is not modeled).
It does not lower SQL, perform casts, handle joins, or replace the verifier's
text observation policy. The disposable PostgreSQL integration test compares
six explicit filter/projection cases without converting typed cells to text.

### Experimental SQL lowering

`sql_lowering::lower` binds exactly one unqualified table and explicit,
unaliased column names to a caller-supplied schema. It accepts no filter,
`column IS NULL`, or `column = literal` for an in-range signed decimal
integer, boolean, or NULL, subject to the IR's type checks. ASCII unquoted
identifiers fold to lowercase; double-quoted names match exactly. See
[PostgreSQL's identifier rules](https://www.postgresql.org/docs/16/sql-syntax-lexical.html).
The caller supplies actual stored names and ordered column types, and is
responsible for binding the intended ordinary table, not an inheriting,
filtered, or otherwise modified relation.

Anything outside the subset is rejected rather than approximated. This
includes wildcards, aliases, joins, order, limits, grouping, casts and
compound predicates. This API does not change `verify`; it is not a
general-purpose SQL parser, security sandbox, or equivalence proof.

The seeded parity test compares PostgreSQL types and full sorted bags (not
sets) for 16 queries on each of four bags: one empty and three seeded with
duplicate rows and NULLs. The literals straddle the
[integer and bigint ranges](https://www.postgresql.org/docs/16/datatype-numeric.html),
including both bigint endpoints. An absent key checks empty output on a
nonempty input. Separate Rust regressions check rejection just outside the
bigint range and require quoted names longer than 63 bytes to be rejected
rather than silently truncated. These tests cover the declared fragment only.

A UTF-8 PostgreSQL fixture also checks the SQL lowering path for text
projection and `IS NULL`. Empty strings, spaces, trailing spaces, composed
and decomposed Unicode, and duplicate rows retain their exact values. The
quoted text column name occupies 63 bytes; repeated projection preserves
type metadata even when no rows match. See
[PostgreSQL character types](https://www.postgresql.org/docs/16/datatype-character.html).
Text equality and explicit collation remain unsupported, including
`text_column = NULL`; use `IS NULL` to test for NULL in this fragment.

`compare-fixture` evaluates two supported queries against the same supplied
bag and compares their output types and canonical row multisets. It reports
`same_on_supplied_fixture` or `different_on_supplied_fixture`, alongside both
results. The comparison covers only that one fixture; a match does not imply
equivalence over other databases. It is offline and does not alter the
PostgreSQL-backed `verify` command or its result states.

The offline paired comparison loads one validated fixture into memory and
compares typed bags before serializing them. It observes multiplicity,
column order and types, and exact projected values, but not row order or
column labels. This mirrors the fragment's duplicate-preserving
[`SELECT ALL` default](https://www.postgresql.org/docs/16/sql-select.html);
it is not a comparison of every PostgreSQL result property or an
equivalence proof.
