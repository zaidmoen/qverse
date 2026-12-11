# Research roadmap

## M0: Executable baseline

Bounded candidate-world enumeration, positional bag observations, PostgreSQL adapter, concrete witness replay, and integration tests. Validate on a disposable server before claiming working support.

## M1: Semantic contract discovery

Represent a supported SQL fragment in a typed relational IR. Generate candidate constraints (uniqueness, non-nullability, foreign-key and cardinality assumptions), then verify or refute each proposed condition. Separate sufficient conditions from necessary conditions. Return unknown when proof obligations are unsupported.

## M2: Guided generation

Compare exhaustive enumeration, seeded random sampling, and constraint-guided generation. Measure time to first counterexample, valid-world ratio, counterexample row count, and reproducibility. Keep execution budgets and datasets identical. Publish negative results.

## M3: Evolution and performance

Evaluate schema changes and query rewrites separately. Introduce reproducible PostgreSQL execution-plan and timing collection only after correctness semantics are stable. Treat performance estimates as empirical, not proofs.

## Release gates

- No universal-equivalence claims from finite testing.
- Independently reproducible counterexamples.
- Versioned evidence format and controlled environment metadata.
- Baselines against relevant tools on shared supported tasks.
- No invented benchmarks or claims of research novelty before review.
