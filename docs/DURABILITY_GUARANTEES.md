# Durable Execution Guarantees

This document defines the claim boundary for Nulang durable external effects.
It is intentionally narrower than "exactly once".

The executable contract spans:

- `src/semantic_identity.rs` — compiler-owned static effect-site identity;
- `src/durable_effect.rs` — effect state machine and delivery semantics;
- `src/durable_effect_runtime.rs` — storage-neutral prepare/recover/complete coordinator;
- `src/runtime/persistence.rs` — atomic transitions, activation fencing, and recovery lookup;
- `src/durable_effect_persistence.rs` — versioned persisted effect records.

The end-to-end deterministic release gate is
`tests/durable_effect_failure_matrix.rs`.

## What Nulang can guarantee locally

For one logical durable external effect, the runtime contract is:

1. derive the static call site from compiler-owned semantic identity;
2. combine it with replay-stable execution identity to derive one `DurableEffectId`;
3. persist a `Prepared` record atomically before provider execution;
4. bind the record to the exact request digest and full effect specification;
5. reuse the same operation ID on every recovery attempt;
6. persist the first terminal result as `Completed`;
7. replay a completed result without redispatching the provider;
8. reject request or specification drift before dispatch;
9. reject stale activation epochs at the persistence boundary;
10. model compensation as another explicit durable effect rather than pretending
    the original external mutation can be rolled back.

A Nulang-local journal or transaction cannot prove that an arbitrary remote
system executed an operation exactly once. A process can always fail after the
remote side commits and before Nulang records the receipt.

## Crash-window matrix

| Crash point | Durable state after restart | Required recovery | External observation |
|---|---|---|---|
| Before intent commit | No effect record | Start a logical attempt only if the owning durable turn was not committed | No provider call should have occurred |
| After intent, before provider | `Prepared` | Retry the same semantic operation ID | One call if the first process never reached the provider |
| After provider commit, before receipt | `Prepared` | Retry with the same operation ID | May duplicate under at-least-once; effectively-once requires provider/backend deduplication |
| After receipt, before actor/workflow resume | `Completed` | Return the recorded result | Provider must not be called again |
| Replay request/spec differs | `Prepared` or `Completed` | Fail closed | Provider must not be called |
| Backend owns semantics | Backend-defined | Delegate to the backend contract | Nulang must not strengthen the guarantee |

## Delivery semantics

### `AtLeastOnce`

Recovery may execute the dependency again. Duplicate external mutation is
permitted by the contract. Callers must use an idempotent operation, explicit
deduplication, or accept duplicates.

### `EffectivelyOnceWithDeduplication`

Nulang retries with the exact same stable operation ID. The external dependency
must actually honor that key (or provide an equivalent query/dedup mechanism).
Nulang can then observe one logical outcome across retries, but this is not a
blanket exactly-once guarantee for an uncooperative provider.

### `BackendDefined`

The configured backend owns retry, deduplication, and commit semantics. Nulang
delegates rather than inferring a stronger guarantee.

## Compiled async-effect identity bridge (experimental)

`DurableEffectSpec::from_compiled_async_site` accepts a `CodeModule`, exact
`PerformAsync` program counter, stable actor/turn identity, and dynamic site
occurrence. It rejects missing site metadata, a non-`PerformAsync` opcode, a
constant-pool operation mismatch, and a missing execution key. It derives the
same logical `DurableEffectId` as compiler-owned semantic-site identity rather
than inventing another effect identifier in every provider integration. Callers
must first admit a verified/pinned compiled artifact: checking an opcode and
constant does not establish semantic-ID provenance from untrusted metadata.

`tests/effect_site_artifact_metadata.rs` now checks this bridge against a
compiled `.nula` actor behavior, an NBC encode/decode round trip, formatting
changes, a simulated provider commit before local receipt, repeat dispatch with
the same idempotency key, and replay/mismatch behavior in `MemoryStore`.

**This is not a .nula end-to-end durability guarantee.** The test invokes the
coordinator directly from Rust; the production bytecode effect callback is
not yet forced through this coordinator. `from_compiled_async_site` only
constructs a validated specification: it does not persist a `Prepared` intent,
dispatch the provider, or enforce provider cooperation. Full acceptance still
requires a VM/host dispatch adapter that journals *before* the external call,
tracks replay-stable turn keys and invocation occurrence across process restarts,
integrates terminal receipts atomically with the owning turn, and injects real
restart/failover faults. This work must preserve source-level effect authority
checks and never reinterpret `DeliverySemantics` as a stronger guarantee than
the external provider supplies.

## Compiled external-effect dispatch helper (experimental)

`DurableEffectCoordinator::execute_compiled_async_with_deduplication`
takes the live owning `Actor`, an exact typed `AuthorityGrant`, a verified
compiled module, exact effect-site PC, replay-stable execution key and occurrence,
request bytes, and a provider callback. It rejects a mismatched actor ID, terminated actor, or
activation epoch, requires the complete current actor grant manifest to parse,
and verifies that an unparameterized `Other(Namespace::Operation)` grant
matches the compiler's `Namespace.operation` effect site. All of these checks
happen before journal reads, `Prepared` writes, or provider dispatch.

**Fail-closed restriction:** This generic bridge does not authorize
resource-parameterized or built-in grants (`Net::TcpOut`, `Fs::Read`,
`Secret::Read`, etc.). Those require specialized host adapters that bind the
exact evaluated destination/resource to authority. The host must supply a
trusted live actor and correctly matched provider; caller-controlled actor
objects, forged artifacts, or a provider closure that invokes a different
operation are outside this proof.

Once authorized, the coordinator obtains one canonical effect ID and commits
`Prepared` **before** calling the provider,
supplies the stable idempotency key, persists a terminal receipt, and replays
a completed result without redispatch. Provider errors leave `Prepared`
intact because the external operation may already have committed.

When a prior effect is still `Prepared`, the coordinator reads its committed
activation tail and refuses redispatch unless the caller's epoch matches the
durably claimed epoch. A new owner must claim its epoch before retrying.
A completed receipt remains available read-only across epoch changes.
This is a **read fence**, not a lease or a proof that an owner cannot change
between the epoch check and external dispatch. The external provider must
actually deduplicate the idempotency key.

`tests/authorized_compiled_durable_dispatch.rs` also covers missing
or malformed grants, wrong or terminated actor, wrong activation epoch, unrelated/parameterized
authority, revocation before retry or read-only receipt replay, and valid
grant/receipt reuse. These cases assert no journal mutation on denial.

`tests/compiled_durable_dispatch.rs` exercises source-compiled effect
metadata through the coordinator, timeout recovery, stable provider
deduplication and replay, drift rejection, and stale-epoch rejection using
`MemoryStore`. This is a Rust integration path; it is **not** proof that
the VM's ordinary `.nula` `PerformAsync` host callback uses the helper
or that process restarts, multi-owner race conditions, all resource-scoped
external authority, and transactional actor-turn completion have been validated.

`tests/durable_compiled_store_restart.rs` extends the trusted Rust adapter
checks to file-backed SQLite: it compiles and round-trips an NBC artifact,
commits and reopens a terminal receipt, checks request drift and revoked
authority after reopen, and verifies that a `Prepared` timeout preserves a
stable provider idempotency key across a fresh store instance. The gate
explicitly runs this regression with the `sqlite` feature. It does **not**
execute the VM's live `PerformAsync` callback, kill a process, verify provider
side-effect deduplication, or prove atomic actor-turn completion. Those require
separate integration and crash tests.

## Interpreted mailbox dispatch with a durable inference provider (experimental)

An embedder can install `Runtime::set_durable_inference_provider` and opt a
persistent bytecode actor in with the `Inference::durable_ask` grant alongside
`Inference::ask`. The adapter covers `perform Inference.ask(prompt)` in
non-suspending mailbox behaviors of non-workflow actors. Use an atomic
persistence backend, install the same deduplicating provider on recovery, and
register the verified actor artifact. Deduplication is the responsibility of
the installed provider.

The runtime journals the command before executing bytecode. The interpreter
passes the actual `PerformAsync` site to the host, which combines it with the
persisted command sequence and the site's occurrence within the turn. The
coordinator persists intent before dispatch, and the runtime checkpoints actor
state after the behavior succeeds. Failed turns are discarded from live
execution and can be recovered from the last committed snapshot and command
journal.

`tests/durable_actor_process_restart.rs` runs this path against file-backed
SQLite. The subprocess pauses inside the provider after an independent
mutation has committed. The parent kills it with SIGKILL, checks that the
Nulang record is still `Prepared`, and starts a second process to recover the actor.
The provider sees two attempts with the same operation ID and commits one
mutation. This verifies the contract with a provider that honors deduplication.

## What is not yet a production-wide guarantee

Passing this gate does **not** prove that every `perform`, workflow activity,
LLM call, HTTP request, or actor turn is wired through the durable coordinator.
Each adapter is production-ready only after its dispatch path consumes the
compiler-produced effect-site metadata and uses the same persisted operation ID.

A production external-effect adapter should have all of the following:

- compiler/runtime-stable semantic effect-site identity;
- validated bytecode/NBC effect-site metadata;
- intent persistence before dispatch;
- request and specification validation on recovery;
- a stable provider idempotency/deduplication key where required;
- a terminal receipt that replays without redispatch;
- activation fencing so stale owners cannot publish late results;
- atomic integration with the owning actor/workflow turn where its result
  affects durable state or inbox deduplication;
- trace metadata containing effect boundary, delivery semantics, and stable
  operation identity;
- deterministic crash-window tests;
- provider-specific timeout, throttling, response-loss, and failover tests.

## Release gate

Run:

```bash
bash scripts/test-durability-guarantees.sh
```

The gate uses local fixtures and covers semantic-site artifact
propagation, storage recovery, crash-window behavior, and the lower-level
durable-effect contracts. The Unix process test uses a provider commit barrier
and a bounded wait solely to detect a stalled child.

The CI **Release Build** job also runs the named SIGKILL test under the public
`release-cli` profile. Its job summary records the checked-out revision, runner,
runtime, store, and outcome for that test.

## Competitive benchmark contract

Correctness comes before throughput. Once the same production adapter path uses
this contract, benchmark Nulang against durable-workflow systems with an
equivalent workload:

1. start a durable job;
2. perform a provider mutation with an idempotency key;
3. kill the process after provider commit but before local receipt commit;
4. restart on a fresh process;
5. complete the job;
6. assert external mutation count, recovered result, time to recovery, and
   steady-state overhead.

Report semantics separately from speed. A system that completes faster by
allowing duplicate mutation is not equivalent to one that closes the crash
window through deduplication.
