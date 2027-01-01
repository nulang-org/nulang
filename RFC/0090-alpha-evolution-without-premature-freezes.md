# RFC 0090: Alpha evolution without premature freezes

- **Status:** Draft
- **Tier:** N/A (governance and compatibility policy)
- **Author:** AI-assisted proposal following maintainer direction on #424
- **Created:** 2026-12-15
- **Resolved:** Pending steward review
- **Language-version at effect:** Policy-only; no encoded version change
- **Supersedes:** On acceptance, the permanent/pre-adoption freeze portions of RFC 0001, RFC 0002, RFC 0010 and RFC 0021; all historical version definitions remain intact.
- **Superseded by:** none

## Summary

Nulang is pre-adoption alpha software. Optimize for correctness, simplicity, security, performance and developer experience before promising permanent stability. Replace blanket pre-adoption freezes with explicitly versioned public boundaries, provisional source contracts, and unrestricted private representations. A published version's meaning is immutable; the decision to continue emitting or supporting it is not. This proposal extends rather than rewrites accepted RFC 0021. It does not authorize any particular incompatible format or semantic change.

## Motivation

Issue #424 identifies premature format guarantees. The maintainer's direction on #424 (comment 7742544080) permits reconsidering bytecode and arbitrary freezes. Existing `GOVERNANCE.md` and `src/format/constants.rs` still name frozen versions and a `1.0.0-frozen` language label even though RFC 0021 allows future encodings. #555 (portable archival capsules) and #457 (backend consolidation) need freedom to choose the smallest sound architecture. #516 preserves useful independent v1 golden fixtures; do not discard them. #1885 and #1889 are existing representation/safety lineages to reconcile, not supersede blindly.

## Design

### Contract categories

- **Private implementation:** internal IR, register allocation, opcode selection before serialization, heap layout, JIT internals, scheduler queues, internal Rust APIs. May change without a compatibility RFC if no public/persisted boundary or documented semantic behavior changes. Maintain regression and safety coverage.
- **Versioned public representation:** bytecode, wire, persisted layout, host ABI, package/bundle, manifest, journal and snapshot formats. Evolve through explicit new versions when interpretation changes; retain old version meanings and named diagnostics. An unpublished experimental version may be replaced after checking actual consumers, but never silently reuse an incompatible version identifier that escaped the build.
- **Provisional public semantics:** source syntax, typing, effects, actors and durability. Prefer compatible changes; justified pre-adoption incompatible changes require an accepted scoped RFC, migration/rebuild guidance, explicit semantic version boundary where meaning changes, conformance tests and release notes. Replace the blanket two-major-release waiting rule during alpha with an evidence-based transition plan approved by the steward for the affected surface. Security fixes need not preserve unsafe behavior; they must be explicit and fail closed.
- **Frozen:** opt-in archival or semantic commitment only after a dedicated evidence-bearing RFC. No automatic freeze due to age, implementation, naming or first release.

Correctness, isolation, authority enforcement, durable replay and acknowledged external effects are invariants, not implementation representations. No weakening of the existing #231 stabilization gate, Cloud #323, ADR-005, bytecode semantic reference, canonical WASM cloud target or the independent exact-head review requirement.

### Initial compatibility inventory

This is a source-identified starter inventory, not a completed consumer audit. Before modifying each surface, establish actual external, persisted, self-hosting and Cloud consumers and record exact source revisions and fixtures.

| Surface | Canonical starting point / known consumers | Proposed category |
|---|---|---|
| NBC v1 / encoded opcodes | `src/format/constants.rs`, `src/format/nbc.rs`, `src/format/migrate.rs`, checked-in bootstrap artifact; #516 | Versioned representation; preserve v1 meaning |
| NUL0 v1 | `src/runtime/network.rs`, distributed peers, Cloud host bridge; #516 | Versioned wire; incompatible peers refuse or explicitly negotiate |
| Value layout v1 | `src/value_layout.rs`, VM, Cranelift, persisted/wire values; #1885/#1889 | Private where internal; versioned at actual ABI/persistence boundaries |
| Built-in IO/Spawn/Send/Receive | `GOVERNANCE.md`, compiler/runtime effect contracts | Provisional public semantics; no authority widening |
| Source syntax, HM, effect rows, reference capabilities | `SPEC2.md`, parser/typechecker, conformance, bootstrap | Provisional semantics; preserve soundness |
| Artifact identity / behavior manifest | RFC 0003/0020, `src/artifact_identity.rs`, `src/behavior_manifest.rs`, Cloud admission | Versioned; compiler-owned identity and exact byte binding |
| Host effects / WASM ABI | #426, Cloud WIT and runtime boundary, pinned compiler revision | Versioned; no host reinterpretation |
| Durable state/history | RFC 0022, persistence/replay, NuDB, Cloud recovery | Versioned durable data; migration and recovery proof required |
| Package / resources / standalone app | package tooling, web IR, #555 | Experimental versioned representation; no ambient authority |

### Compatibility and retirement

Maintain a checked-in inventory of versions with Current, Readable, Migratable, or Retired-with-diagnostic status (RFC 0021). Distinguish private build outputs, reproducible compiled artifacts, public wire peers and irreplaceable durable state. Recompilation from retained source is an acceptable transition for reproducible artifacts only after verifying that source and dependencies remain available. Never substitute recompilation for durable user state or acknowledged effect history.

Proposed alpha policy: default to current plus previous *released incompatible* representation where practical, but do not impose perpetual dual writers or readers. This is a planning default, not permission to delete any existing reader. For each transition, explicitly inventory consumers, announce support horizon, retain independent golden fixtures, choose reader/migration/rebuild path, and obtain steward approval before retirement. If existing consumers require a longer period, retain it. Irreplaceable durable data requires a verified lossless migration or an explicitly approved recovery/retention plan; no data deletion or destructive migration by default. Unknown, malformed and retired formats must fail with precise diagnostics; never coerce incompatible data.

Language semantic, bytecode, wire, value ABI, manifest, host ABI, state/history and metering versions stay independently evolvable. A policy-only change does not bump encoded version constants.

### Packaging decision gate (#555)

Compare two candidates before choosing a format: an immutable envelope around current artifacts versus a versioned NBC v2/application bundle. Reuse existing identity, behavior manifest and web IR components. Compare parser complexity, deterministic digest binding, bounded decode, resource lookup, migration/bootstrap cost, artifact size, startup, RSS and throughput. A resource entry must not grant host filesystem access; state, journals and credentials remain external. Native standalone output is secondary and does not replace the WASM cloud admission contract. No direct Cosmopolitan integration is required.

### Ratification and implementation sequence

1. Steward review of this policy and coordinated review against #424, #362, #231, #457, #555, #516, #1885/#1889 and relevant Cloud owners. Resolve the RFC number if concurrent branches claim it.
2. On acceptance, update current `GOVERNANCE.md`, `SPEC2.md`, `CHANGELOG.md`, `README.md`, relevant documentation and language-status naming. Preserve accepted RFC text as historical; link the superseding decision in current governance. Audit other uses of Frozen rather than globally replacing the term (immutable actor snapshots and security allowlists are distinct concepts).
3. Decouple the public alpha release designation from historical encoded language version. Inventory CLI, Cargo metadata, telemetry, bootstrap, readers and Cloud consumers before changing `LANGUAGE_VERSION_STR`. Do not rewrite old metadata or change numeric identifiers merely for naming.
4. Prove a version transition in the existing format/migration subsystem, not a parallel decoder: historical fixtures, deterministic round trip, unsupported/corrupt input rejection, semantic parity, bootstrap and Cloud compatibility. Start with a small justified change; a new version is not required merely to prove policy.
5. Implement selected portability changes only after the existing execution gates and concurrent ownership clearance. Obtain measured baseline, RED/GREEN, full relevant conformance, exact-head review and approved migration/rebuild path. No new production deployment or guard bypass.

## Tier Classification

Governance-only draft. Existing active tier classifications remain in force until acceptance and implementation of the policy. Future freeze proposals must enumerate the exact surface, consumer evidence, real migration exercise, fault-recovery proof where relevant, and tooling friction under RFC 0021's existing adoption gate. No source syntax, ABI, bytecode, or runtime change is made by this draft.

## Backwards Compatibility

This draft changes no bytes, opcodes, language meaning, host ABI, persisted data or accepted RFC files. Existing v1 reader/writer and fixtures remain intact. On future incompatible changes, use new identifiers and the existing migration registry (`src/format/migrate.rs`) or other canonical version-specific decoder as appropriate. Pin historical fixtures independently of current encoders. Reject unsupported peers before execution. Cloud must verify exact compiler artifact and required authority against the admitted WASM bytes; no native fallback or new placement authority.

## Alternatives Considered

- Keep every existing freeze indefinitely: rejected; implementation accidents become long-term obligations.
- Remove all versioning and compatibility obligations: rejected; risks silent corruption and authority violations.
- Retain RFC 0021 without clarifying remaining classifications: insufficient; active docs and the blanket deprecation rule still invite premature constraints.
- Immediately rewrite all formats and version labels: rejected; no measured benefit or consumer audit.

## Open Questions

- Exact consumer-specific alpha compatibility horizons and exceptions.
- Public alpha version label and transition plan independent of historic encoded IDs.
- Envelope versus integrated NBC v2: decide after measured prototype and consumer audit.

## Resolution

Pending. Maintainer direction supports reconsidering arbitrary freezes; this exact proposal and implementation are not yet ratified. No source or runtime changes, tests, benchmark results, or independent review are claimed.
