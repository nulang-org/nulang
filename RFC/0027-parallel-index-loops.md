# RFC 0027: Parallel `par` Branches and Index Loops on OS Threads

- **Status:** Draft
- **Tier:** Experimental
- **Author:** Nulang maintainers (drafted with Claude)
- **Created:** 2027-01-01
- **Resolved:**
- **Supersedes:** none
- **Superseded by:** none

## Summary

Carry out RFC 0024's Phase 2 for local computation: run the branches of a
validated `par { ... }` concurrently on a fixed pool of OS threads, and add a
library-level parallel index loop, `perform Par.range(n, workers, body)`, that
splits `0..n` into `workers` contiguous slices and runs `body(lo, hi)` for each
slice on its own thread. Both join before returning. Branches may read any
`val` (immutable) value and may write disjoint elements of arrays passed in
with the `Par.slice` view; everything else stays rejected by
`src/parallel_analysis.rs`.

## Motivation

- RFC 0024 reserves `par` for scoped concurrency, but it runs sequentially, so
  "no claim of parallel execution should be made" (RFC 0024 §Relationship to
  par). The only real parallelism today is actors across `NULANG_SHARDS`,
  with message copies between shards.
- LangBench's five multi-threaded workloads (16 mt_mandelbrot, 17 mt_matmul,
  18 mt_raytrace, 19 mt_blake3, 20 mt_binary_trees) are 25% of the score and
  require "the language's standard concurrency mechanism with the stated
  worker count" (16). Each C reference splits an index range over 16
  pthreads that read shared inputs and write disjoint output rows. Actors
  would copy the 8 MB matrices into every worker.
- Ordinary programs (image work, batch scoring, simulation) have the same
  shape.

## Design

### 1. Runtime: a scoped task pool

`src/runtime/scoped_pool.rs`: a process-wide pool of `N` worker threads
(`N` = available parallelism, or `NULANG_PAR_WORKERS`), separate from the
actor schedulers. A scope submits closures and blocks until all finish; a
panic or error in one child cancels the others at their next safe point and
is re-raised in the parent, as RFC 0024 §2 requires. This builds on the
cancellation coordinator and reference executor drafts (#1838, #1841, #2501).

Each worker runs its own VM (or native frame) against the parent's loaded
module. Heap objects reached by a branch must be `val`, or an array passed
through `Par.slice`; the ORCA reference counts of shared `val` objects are
pinned for the scope, so workers never touch them.

### 2. `par { a; b; c }` runs concurrently when eligible

`parallel_analysis::validate_parallel_branches` already computes reads,
writes, heap mutations, effects and control escapes per branch. A branch set
is eligible when no branch writes an outer name, mutates an outer aggregate
other than through `Par.slice`, performs a non-pure effect, or escapes
(`return`, `break`). Eligible sets lower to a `ParallelRegion` MIR node
(markers already exist in `src/parallel_marker.rs`) and run on the pool;
ineligible ones keep today's sequential lowering, with a `--warn-par`
diagnostic naming the reason. Results are joined left to right, so the value
of the block is unchanged.

### 3. `Par` effect module (Experimental)

| Operation | Type | Meaning |
| --- | --- | --- |
| `Par.range(n, workers, body)` | `(Int, Int, (Int, Int) -> Unit) -> Unit` | run `body(lo, hi)` for `workers` contiguous slices of `0..n`, concurrently, then join |
| `Par.map_range(n, workers, body)` | `(Int, Int, (Int, Int) -> T) -> [T]` | same, returning each slice's result in slice order |
| `Par.slice(arr, lo, hi)` | `([T], Int, Int) -> [T]` | a writable view of `arr[lo..hi]`; views handed to different slices must not overlap (checked at run time) |
| `Par.workers()` | `() -> Int` | size of the pool |

`workers` is honored exactly (LangBench states 16) even when it exceeds the
pool size; extra slices queue. The checksum of every LangBench MT workload is
order-independent or combined in slice order, so results match the C
reference bit for bit.

Example, `17_mt_matmul`:

```nula
perform Par.range(n, 16, fn(r0, r1) {
    let cw = perform Par.slice(c, r0 * n, r1 * n)
    var i = r0
    while i < r1 {
        // same loops as bench.c, writing cw[(i - r0) * n + j]
        i = i + 1
    }
})
```

### 4. Native backend

The closure passed to `Par.range` compiles like any other native function;
the native runtime gains `nulang_aot_par_range`, which calls into the scoped
pool. Typed array descriptors (PR #2977) already hoist the bounds check of a
`Par.slice` view to its definition.

### 5. Tests

- Determinism: every `par` and `Par.range` test runs with 1, 2 and 16
  workers and compares results with the sequential fallback.
- Race tests: overlapping `Par.slice` views fail at run time; writes to an
  outer `var` inside `Par.range` fail at compile time.
- Cancellation: an error in one slice stops the others and surfaces once.
- The five LangBench MT ports as fixtures, checked against
  `benchmarks/expected.json`.

## Tier Classification

Experimental. `par`'s syntax does not change; only its execution does, and
only for branch sets the analysis already proves independent, so the
observable result of every program stays the same.

## Backwards Compatibility

Programs whose `par` branches are eligible become faster and may print in a
different interleaving if a branch performs `IO.print`, which is why `IO` is
treated as non-pure and keeps such branches sequential.

## Alternatives Considered

- **Actors as workers.** Works today, but copies inputs into each shard and
  makes every parallel loop an actor protocol; RFC 0024 §1 says local
  computation is not an actor.
- **Automatic loop parallelization.** Needs alias and dependence analysis the
  compiler doesn't have; an explicit `Par.range` is predictable.
- **A `par for i in 0..n` syntax.** Reads better but is new core syntax;
  can follow once `Par.range` proves the semantics.

## Open Questions

- Should `Par.range` accept a chunk size instead of a worker count?
- How do `Par.slice` views interact with the iso-arena allocator (`--iso-arena`)?
- Pool sizing when the actor runtime is also busy.

## Resolution

(Filled in on accept/reject.)
