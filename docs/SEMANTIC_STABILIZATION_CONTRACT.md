# Semantic Stabilization Contract

Status: active stabilization policy for the pre-production language/runtime.

This document narrows Nulang development around one goal: make the semantics already claimed by the language deterministic, fail-closed, backend-consistent, and recoverable before expanding the public language surface.

It complements the stability tiers in `GOVERNANCE.md`, the consolidated architecture roadmap in issue #331, and the P0 stabilization gate in issue #231.

## Production thesis

Nulang's differentiating value is not feature count. It is the ability to preserve one program meaning across local execution, distribution, durability, migration, replay, and portable artifacts.

The target semantic chain is:

```text
source
  -> typed program
  -> inferred effects + authority requirements
  -> canonical semantic identity
  -> actor/protocol/state-schema identity
  -> artifact identity
  -> durable execution history
  -> runtime enforcement
```

A semantic claim is not production-ready until that chain preserves it end to end.

## Active P0 order

While this contract is active, correctness work takes precedence over new language/UI/AI surface area.

The dependency order is:

1. restore trustworthy exact-head executable CI;
2. close authority/ownership stabilization;
3. make actor behavior dispatch nominal and fail-closed;
4. preserve actor/protocol/schema identity through runtime activation and durable recovery;
5. enforce conservative match coverage diagnostics consistently across CLI/LSP/backends;
6. enforce migration purity and deterministic migration planning;
7. fence stale durable activations at the storage commit boundary;
8. make durable external effects receipt-backed and replay-safe;
9. bind durable history to canonical semantic/artifact identity and retain historical artifacts;
10. complete equivalent authority enforcement across bytecode/native/WASM host boundaries.

Issues #231 and #331 remain the authoritative dependency trackers when details differ.

## Merge rule during stabilization

The following work may merge when it directly advances or proves the P0 chain:

- correctness and security fixes;
- conformance and differential tests;
- exact-head CI and reproducible build work;
- deterministic semantic identity/provenance;
- durability, migration, replay, and authority hardening;
- compiler-visible contracts required by the already-existing universal-app vertical slice;
- observability needed to prove those invariants.

The following work should remain draft or experimental unless it directly unblocks a P0 invariant:

- new Frozen/Stable syntax;
- new ownership/capability models parallel to the current system;
- additional actor identity/protocol hierarchies;
- additional durable-effect models;
- new backends added primarily for feature parity;
- broad AI-specific core syntax;
- new UI primitives beyond the existing experimental web/mobile vertical slice;
- generic remote/distributed effects that duplicate actor semantics.

## One semantic source of truth

Nulang must have one compiler-owned interpretation of language semantics.

Compiler-derived facts such as these must flow forward rather than be reconstructed independently by consumers:

- canonical types;
- inferred effect rows;
- capability/authority requirements;
- actor behavior/protocol identity;
- state-schema and migration identity;
- semantic IDs and artifact IDs;
- web/request contract metadata;
- deployment-relevant behavior metadata.

Backends and Nulang Cloud may lower, transport, enforce, schedule, or persist these facts. They must not invent a second source-language interpretation.

## Backend contract

Until the stabilization gate closes:

- the bytecode VM is the semantic reference implementation;
- WASM is the canonical portable/cloud execution target;
- JIT is an optimization layer;
- native AOT remains secondary where full semantic parity is not yet demonstrated.

A backend optimization is acceptable only when differential/conformance evidence shows it preserves the checked semantics.

## Durable execution contract

A durable activation must never silently reinterpret history under unrelated code.

The target persisted identity set is conceptually:

```text
semantic_id
artifact_id
state_schema_id
state_schema_version
protocol_id (when applicable)
runtime_semantics_version
activation_epoch
```

Recovery must follow exactly one path:

1. prove direct compatibility and resume;
2. execute a complete deterministic migration chain and atomically commit the upgraded identity/state;
3. fail closed without mutating the last valid state.

Missing historical code, ambiguous identity, corrupt history, stale activation epochs, incompatible schemas, and unknown protocol behavior are errors, never implicit coercions.

### Read-only inspection

`nulang nula artifact inspect app.nbc` reads the sibling `app.behavior.json`
and checks that its digest matches the bytecode. For historical lookup, keep
the pair as `<artifact-id>.nbc` and `<artifact-id>.behavior.json` under a
local archive directory and run `nulang nula artifact inspect --store DIR ID`.
The lookup checks the requested artifact ID and verifies the sidecar's digest
against the bytecode. Pass `--digest blake3:…` to require a specific historical
byte representation when you have an independently recorded digest.

`nulang nula artifact inspect new.nbc --previous old.nbc` reports structural
compatibility and the declared migration steps, or the reason preflight is
blocked. Migration identity in the current manifest covers topology only.

`nulang nula durable inspect snapshot.json --candidate app.nbc` reports
snapshot metadata and the candidate's matching durable schema when available.
Current snapshots lack an artifact pin, so the report marks exact replay as
blocked even when the candidate declares an actor with the same schema name.
These commands never start an activation or run a migration.

## External-effect contract

Durability does not imply exactly-once execution against arbitrary external systems.

For durable external effects, Nulang should provide:

- stable logical invocation identity;
- persisted intent before execution;
- provider idempotency keys where supported;
- persisted terminal receipts/results;
- replay that returns a committed receipt rather than re-executing;
- explicit handling of indeterminate crash windows;
- activation fencing so stale writers cannot commit receipts.

Claims stronger than effectively-once observation require participation from the external provider or a stronger transaction protocol.

The receipt epoch check can be run with
`cargo test --locked --no-default-features --lib runtime::cluster_dst_trace_tests::receipt_model -- --nocapture`.
It explores ordered completion attempts for one prepared effect, at most two
activation epochs, and one attempt per epoch against `MemoryStore`. The
report includes the search depth and whether the model was exhausted. If an
invariant fails, it emits the shortest failing trace within those bounds.

## Web/mobile scope during stabilization

The existing hybrid rendering decision remains in force:

- Web lowers to the DOM.
- Mobile lowers to native platform controls.
- Desktop uses the system WebView.
- Behavioral parity is the cross-platform goal; pixel identity is not.

The Web Contract IR is the preferred pattern for framework evolution: compiler-visible contracts should feed runtime dispatch, deployment metadata, OpenAPI/client generation, tests, and Cloud without introducing a second source parser.

Fine-grained reactivity, resource/action abstractions, streaming SSR, islands, server functions, and richer cross-platform component semantics remain good post-gate experiments. They should not outrank semantic correctness.

## Verification gate

A candidate production baseline requires exact-head executable evidence, not merely source review or workflow badges.

At minimum:

```text
cargo fmt --all -- --check
cargo check --all-targets
cargo check --all-targets --no-default-features
warning/Clippy gates
default + minimal tests
relevant conformance tests
relevant differential tests
git diff --check
```

Hardware-specific/KVM lanes may remain separate. Ordinary Rust correctness must not depend on mutable hardware runners.

A workflow run with zero created jobs is not validation evidence.

## Exit test

The stabilization contract can be relaxed only after a representative durable program can repeatedly survive fault injection while preserving semantic identity and authority.

The minimum end-to-end proof is:

```text
compile
  -> emit canonical artifact + semantic metadata
  -> execute durable actor
  -> perform a replay-safe external effect
  -> commit durable state
  -> kill runtime/process at controlled boundaries
  -> recover under the same or explicitly migrated semantic identity
  -> prove no stale writer committed
  -> prove no completed logical effect was duplicated
  -> prove state/protocol/authority remained correct
```

Run this through deterministic simulation and destructive process-kill tests across supported persistence/runtime paths.

## External validation gate

Internal conformance is necessary but not sufficient to stabilize a language surface. Before Nulang expands the Stable/Frozen surface or resumes broad feature expansion, the project should obtain evidence from independently authored applications.

The initial validation cohort should exercise the runtime rather than merely the syntax. Target at least five non-maintainer applications, with coverage across several of these workloads:

- HTTP/service application;
- durable workflow or scheduled job;
- stateful actor/entity application;
- queue/stream consumer or distributed worker;
- AI/tool-calling agent using ordinary actor/effect semantics;
- CLI or embedded-runtime application.

The purpose is not an adoption vanity metric. The cohort exists to expose semantic ambiguity, diagnostics failures, package/tooling friction, runtime surprises, and missing operational primitives that maintainer-authored examples are unlikely to reveal.

For each application, record at minimum:

- the first point where the author required maintainer assistance;
- compiler/runtime behavior that surprised the author;
- workarounds added outside Nulang for retries, durability, messaging, or state;
- missing diagnostics or observability needed to debug failures;
- source-language changes the author would have preferred;
- whether the application survived the relevant fault/replay tests.

A language surface should not become permanently Frozen merely because it has existed for a certain period. External use, migration experience, and evidence that the semantics are understood in practice should inform any future freezing RFC.

## Frozen-core review

RFC 0021 (accepted 2026-09-21) resolves the previous tension between alpha
status and the historical `1.0.0-frozen` label.

- Nulang Core remains the portability/self-hosting kernel but is Stable, not
  permanently Frozen, until the external-adoption gate is met.
- Published v1 artifact/wire/ABI encodings remain archival obligations and are
  never silently reinterpreted.
- Semantic corrections still require an RFC, explicit version transition,
  diagnostics, and migration guidance.
- Permanent freezing requires independently authored applications, durability
  and migration evidence, tooling evidence, a compatibility inventory, and a
  dedicated freeze RFC.

The goal remains preserving user trust without allowing premature
representation or semantic freezes to force silent defects.
