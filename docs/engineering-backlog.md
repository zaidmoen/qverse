# Engineering backlog

Use [the roadmap](roadmap.md) for research milestones and this page to resume work.
Record reproducible evidence, not projected results. A green finite test is not a
proof of equivalence.

| Next | Acceptance evidence |
| --- | --- |
| Run the baseline on PostgreSQL 16 | Hosted workflow passes the unit and explicitly enabled database tests; replay the NULL counterexample on a clean fixture. |
| Stabilize the observation model | Specify a policy for type identity, text normalization and ordered vs. unordered results; cover each accepted change with PostgreSQL fixtures. |
| Stream result observations with explicit limits | Bound row and byte intake before buffering entire results; exceeding a limit is inconclusive, never a match or mismatch. |
| Define a first typed IR fragment | Start with a single-table selection/projection with bags and NULL; return unsupported for other queries; cross-check against PostgreSQL. |
| Compare generation strategies | Use a checked-in experiment manifest, identical bounds, and published seeds; report valid cases, time to first witness and negative results. |

## Evidence anchors

- PostgreSQL [subquery expressions](https://www.postgresql.org/docs/16/functions-subquery.html)
  define the NULL-sensitive behavior of `NOT IN`. The integration regression
  contrasts it with the corresponding `NOT EXISTS` rewrite on a nullable domain.
- The exact-budget regression distinguishes finishing the finite search on the
  last allowed case from stopping while unvisited cases remain.
