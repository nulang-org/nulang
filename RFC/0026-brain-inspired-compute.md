# RFC 0026: Optional brain-inspired computing

- **Status:** Draft
- **Tier:** Experimental
- **Author:** Nulang contributors
- **Created:** 2026-11-29

## Summary

Add optional numerical and adaptive computing packages without altering Core, actor semantics, or published formats. Reconcile accelerator PR #694 and numerical baseline PR #1968 before selecting shared interfaces.

## Motivation

At audited revision 2f72f2c31e823a6785bb52fceeadfd6ff43e2cc3, the AI crate already has episodic, semantic and procedural memory. Semantic search embeds each document on each query; its custom embedding function is skipped during serialization. The JIT already has SIMD analysis and lowering. The live scheduler owns one cooperative thread per shard. Neural kernels must not monopolize that thread or represent every neuron as an actor.

## Design

1. Qualify #1968 on current main using its documented interpreter/JIT parity tests and benchmarks. Review #694's tensor specs, device registry, sessions, graph and CPU reference executor; separate any language/format changes from the reusable Rust substrate. Do not create competing tensor/device APIs. Coordinate with #2642 for GPU bindings.
2. Define experimental checked shape, dtype, layout and byte-size contracts; sparse CSR validates monotonic row offsets, terminal nnz, column bounds and canonical ordering. Reject overflow and allocations above explicit caller budgets before allocating. CPU reference execution is explicit; unavailable accelerators return errors, not silent fallback.
3. HDC: packed binary vectors with explicit dimension, seeded generation, XOR binding, Hamming distance, permutation and majority bundling with documented tie policy. Mask padding bits; scalar oracle and runtime-detected SIMD must agree exactly. No unsafe instructions without feature detection.
4. SNN: bounded integer simulation ticks, stable event ordering by tick and sequence, finite validated parameters, explicit reset and delay semantics, deterministic seeded randomness, event and work limits. Begin with a documented leaky integrate-and-fire reference subset. NIR import/export uses versioned fixtures from upstream; reject unsupported nodes, shapes, cycles or dynamics rather than approximating silently. Compare traces against upstream reference with declared tolerances.
5. Integrate at the existing actor/effect boundary using owned immutable inputs and bounded worker queues, cancellation and typed saturation outcomes. No scheduler blocking; no ambient authority; follow #456 and #144. Device handles are scoped to sessions and cannot cross actor or tenant boundaries unchecked.
6. Extend existing AI memory rather than replace it. Cache embeddings by document content and explicit model identity/version/dimension; invalidate on deletion, model changes and restore. Reject nonfinite or wrong-sized embeddings. Consolidation preserves provenance, scopes, retention and original evidence; no cross-tenant retrieval. Existing serialized state remains readable; never silently substitute a different embedding model on restore.
7. Learning uses immutable versioned checkpoints including model/config/seed and schema identity; validate candidate quality before atomic promotion, retain prior version and verify rollback/restart. Reuse durable transition contracts and #299 recovery tests. Reservoir computing starts with seeded fixed recurrent weights, bounded state and trained readout; anomaly evaluation uses chronological splits without leakage.
8. GPU/FPGA adapters remain optional, explicit and capability checked; do not promise hardware support until real-device conformance. No hardware procurement required.
9. Each focused PR adds regression tests before behavior changes, runnable examples and experimental docs. Benchmark fixed seeds, fixture hashes, exact revisions, hardware/compiler flags, warmup and repetitions; report accuracy, throughput, latency, peak RSS and binary size. Report joules only with calibrated measurement and stated idle baseline; unsupported energy counters are unavailable, not zero.

### Promotion gates

- Existing default/minimal/WASM tests and published-format conformance unchanged.
- Compare stripped minimal binaries on exact parent/head using identical toolchain and flags; disabled features must not introduce dependencies or measurable overhead.
- Scalar/SIMD parity for odd dimensions, tails, empty/invalid input and overflow; NIR fixture parity; deterministic replay and budget exhaustion tests.
- Actor cancellation, saturation, isolation, crash recovery and checkpoint rollback tests.
- No production readiness or energy-efficiency claim until measured. Keep experimental dependencies outside default/full/release profiles.

## Tier Classification

Experimental packages and host adapters only. No Core syntax, bytecode, value layout or NUL0 changes.

## Backwards Compatibility

Existing programs and persisted formats remain unchanged. New checkpoint formats are independently versioned. Existing memory serialization must remain readable; model identity mismatches require explicit reconfiguration.

## Alternatives Considered

Neuron-per-actor execution is rejected for scheduling overhead. A second accelerator stack is rejected pending #694 reconciliation. Mandatory ML dependencies and custom silicon are rejected for scope and portability. Python interop remains useful for reference comparisons but is not a mandatory runtime dependency.

## Open Questions

Which existing accelerator PR components can be extracted without semantic changes? Which upstream NIR version and fixture subset should be pinned? Which SIMD backend wins on measured workloads? Which energy counters are available on the benchmark host?

## Resolution

Pending steward review. This draft does not authorize a change to stable language semantics.
