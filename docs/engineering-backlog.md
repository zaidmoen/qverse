# Engineering backlog

Use [the roadmap](roadmap.md) for research milestones and this page to resume work.
Record reproducible evidence, not projected results. A green finite test is not a
proof of equivalence.

| Next | Acceptance evidence |
| --- | --- |
| Confirm hosted PostgreSQL workflow | Local baseline passed on PostgreSQL 16.2; check for a green GitHub Actions run separately. |
| Evaluate typed normalization separately | The qualified-type text policy is the baseline. Measure the differences between exact text and PostgreSQL typed equality before adopting normalization. |
| Evaluate driver-level intake for very wide cells | The observer caps accepted payload bytes per side. A FETCH can still buffer a wide row before accounting; measure it without claiming a process or server memory cap. |
| Expand parity on the lowered SQL subset | Seeded bigint/bool cases plus UTF-8 text projection and NULL filtering now have PostgreSQL parity coverage. The bounded eval-fixture command exposes one local typed bag without changing verify. The paired command shares one input bag and compares typed outputs before rendering. Next, add a concise first-difference diagnostic without changing the match scope. |
| Compare generation strategies | Use a checked-in experiment manifest, identical bounds, and published seeds; report valid cases, time to first witness and negative results. |

## Evidence anchors

- PostgreSQL [subquery expressions](https://www.postgresql.org/docs/16/functions-subquery.html)
  define the NULL-sensitive behavior of `NOT IN`. The integration regression
  contrasts it with the corresponding `NOT EXISTS` rewrite on a nullable domain.
- The exact-budget regression distinguishes finishing the finite search on the
  last allowed case from stopping while unvisited cases remain.

## Verified baseline

2026-12-11: Rust 1.100.1, disposable PostgreSQL 16.2; seven Rust unit tests and six PostgreSQL integration tests passed. The CLI regression exercises witness creation, exact replay, and refusal to overwrite existing evidence. This is bounded test evidence, not a universal equivalence result.

## Finite search preflight

Report indexed search-space size and whether the configured budget covers it before opening PostgreSQL. This makes bounds visible without changing enumeration order, witnesses, or the meaning of verification outcomes.
