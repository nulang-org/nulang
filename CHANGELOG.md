# Nulang Changelog
### Fabric VM qualification fail-closed evidence — 2026-12-02
- Reject contradictory guest failure and success markers in a single polling interval; add real subprocess regression coverage. No runtime or dependency changes.

### Fabric resident-adaptive probation — 2026-11-28
- **Scale the S3-FIFO probationary target to resident occupancy at victim-plan start**, recovering tight-arena hot-set retention without changing scan or admission bounds.

### Fabric arena-aware eviction — 2026-11-28
- **Plan memory-cache S3-FIFO victims against entry count and reusable arena size classes**, with atomic failure, protected targets, fragmentation regressions and seeded mixed-size comparison. No dependency or durable-mode changes.

### Fabric coalescing qualification — 2026-11-27
- **Honor the embedded caller readiness-wait budget across both group collection polls**, including nonblocking callers; qualify wake/shutdown ordering, mutual TLS, acknowledged-state recovery and real file-write failure with coalescing enabled. No dependency or default-setting changes.

### Fabric bounded cross-client coalescing — 2026-11-27
- **Add opt-in 0–2000 us cross-client collection window** with bounded readiness collection, existing durability barrier and resource limits, metrics and same-binary comparison. Zero-wait default unchanged; no new dependencies.

### Fabric WAL storage comparison — 2026-11-27
- **Add same-binary disk/tmpfs and synchronous group-commit comparison**, verified recovery per sample, and an asynchronous WAL writer design decision record. No runtime changes or durability downgrade.

### Fabric latency metrics — 2026-11-27
- **Add opt-in bounded internal latency histograms** for command dispatch, WAL synchronization, clock publication and checkpoints, with cumulative local Prometheus metrics and soak-profile support. No new dependencies.

### Fabric sustained workload qualification — 2026-11-27
- **Add bounded concurrent TTL/checkpoint soak and recovery harness**, exact reply validation, sampled resource budgets and RSS, fixed-memory latency histogram, idle reclamation and acknowledged-state recovery. No production runtime or dependency changes.

### Fabric deterministic storage fault matrix — 2026-11-27
- **Add 510 deterministic persisted-image cases** covering torn sectors, reordered records, atomic mutation recovery, required checkpoint prefixes and clock publication; explicitly characterize valid rollback under false-success storage flushes. No production behavior or dependency changes.

### Fabric guest-kernel durability qualification — 2026-11-27
- **Add disposable QEMU/ext4 guest power-cut and block-device error qualification**, checking acknowledged data, expiration, checkpoint recovery, fail-stop on device I/O failure, and successful post-recovery mutation. No host device access, production runtime changes or new dependencies.

### Fabric filesystem crash qualification — 2026-11-27
- **Qualify real process crashes at WAL, checkpoint and clock publication boundaries**, plus kernel file-size exhaustion in all synchronous modes. Release owning advisory locks explicitly to prevent inherited descriptors from retaining stale locks while preserving stable-lock ownership across rotation. No new dependencies.

### Fabric storage qualification and hardening — 2026-11-27
- **Refuse to silently recreate an initialized missing WAL**, create owner-only journal/lock/checkpoint files, reject final-component link aliases and special files, and qualify checkpoint disk-full failure without losing the committed journal. No dependency changes.

### Fabric cross-client group commit — 2026-11-27
- **Add opt-in bounded cross-client WAL durability groups** across already-ready connection turns, withhold all plaintext and encrypted output until the group sync succeeds, fail-stop on ambiguous errors, and qualify bounds, TLS, process recovery, and paired performance. No new dependencies.

### Fabric bounded synchronous group commit — 2026-11-27
- **Add opt-in synchronous WAL group commit within each bounded connection turn**, holding responses until the WAL is synced, preserving ordered mutation visibility and fail-stop on uncertain writes. Expose group counters and benchmark evidence; no new dependencies.

### Fabric durable clock reservation — 2026-11-27
- **Add opt-in 0–1000 ms durable clock reservations**, preserving persisted observation coverage and fail-closed rollback behavior while avoiding repeated sidecar synchronization within the window. Exact mode remains default; reserved mode may delay restart. Add comparative TTL benchmark evidence without changing dependencies or mutation acknowledgement semantics.

### Fabric operational observability — 2026-11-27
- **Expose shard-local operational snapshots and an opt-in loopback metrics/health listener**, with bounded request handling, stale-snapshot failure, connection/admission counters, cache and journal gauges and automatic checkpoint progress. No new dependencies.

### Fabric peer and descriptor admission — 2026-11-27
- **Bound concurrent source-IP admission across shared-budget shards**, normalize mapped IPv4 identities, reclaim peer leases on all connection-close paths, and retry resource-exhausted accepts after a bounded listener backoff. Qualify real Linux descriptor saturation while preserving established client service.

### Fabric shared TLS admission budget — 2026-11-27
- **Charge a fixed 512 KiB modeled reservation per TLS session against the shared connection budget before session creation**, retain it through idle buffer reclamation and release it on every close. Expose per-shard reservation and shared budget limit; reject insufficient TLS configuration. Qualify cross-shard and concurrent admission without adding dependencies.

### Fabric cooperative reactor fairness — 2026-11-27
- **Bound per-turn listener, connection and inbox work** with explicit deduplicated readiness continuations for edge-triggered I/O, retain preflighted pipeline ordering across command yields, and qualify competing clients, accept bursts and large/ encrypted replies. No dependency changes.

### Fabric adversarial transport admission — 2026-11-27
- **Enforce buffered pipeline depth before command execution**, cap reactor polling by the earliest TLS handshake deadline, and fail closed on unexpected response-buffer growth. Add deterministic connection admission/deadline regressions and authenticated oversized request and amplified-response qualification.

### Fabric mutual TLS authentication — 2026-11-27
- **Add explicit mutual TLS using existing Rustls and private CA material** with mandatory client certificates, no early data or session resumption, bounded connection count and handshake deadline, nonblocking encrypted reactor I/O, and encrypted output draining. Standalone remote binds require complete TLS configuration; plaintext remains loopback-only. Qualify against the audited dependency baseline before remote deployment.

### Durable TTL clock regression guard — 2026-11-27
- **Fail closed on recovery behind a persisted clock observation**, using a checksummed independently synchronized clock sidecar and stable-lock initialization marker; guard TTL observations and expiry sweeps without consuming journal capacity. Propagate fallible RESP reads and stop the shard on clock publication failure. Check the graceful drain deadline between socket writes.

### Fabric graceful shutdown — 2026-11-27
- **Handle SIGTERM and SIGINT in the standalone Unix server with synchronous signal waiting**, close listener admission, drain encoded replies to a configurable deadline, discard unexecuted input, release connection reservations, and synchronize durable journals before a successful exit. Sync errors poison the journal. Add real process and reactor regressions.

### Automatic Fabric checkpoint maintenance — 2026-11-27
- **Schedule durable journal compaction at configurable utilization thresholds**, with live-snapshot size preflight, ineffective/error retry cooldown, reactor maintenance counters, and default-on standalone durable operation. Verify 100 pipelined writes through a 1 KiB journal and process restart.

### Standalone Fabric server — 2026-11-27
- **Add a feature-gated Unix-only single-shard RESP executable** with loopback-only binding, explicit memory/buffered/synchronized journal modes, validated memory/journal limits and process-level restart regressions.
### Fabric and audited runtime integration — 2026-11-27
- **Qualify the combined Fabric durability and security integration branches** without weakening dependency auditing, preserving both changelog histories and patched local SQLite and HTTPS-only remote libSQL support.

### Fabric durability integration qualification — 2026-11-27
- **Exercise memory and durable RESP parity across 768 deterministic operations and 21 checkpoint/reopen cycles**, and explicitly run the feature-gated RESP suite in CI. The complete durability stack targets main without dependency changes.

### Atomic durable cache checkpoints — 2026-11-27
- **Compact durable cache history using an atomically published, checksummed checkpoint journal** with a mandatory snapshot prefix, monotonic sequence continuation, stable writer lock, preserved TTLs, and fail-stop on ambiguous publication. Explicit native and reactor maintenance APIs reclaim journal capacity without cloning live values.

### Optional durable RESP reactor — 2026-11-27
- **Integrate memory, buffered journal and synchronized journal backends** with shared RESP validation, restart recovery, bounded response allocation, and shard-wide fail-stop after ambiguous journal failure. Durable mode is Unix-only and opt-in; direct store access is memory-only.

### Native durable RESP cache mutation coordinator — 2026-11-27
- **Journal native cache mutations before live publication**, including typed after-images, atomic batches, absolute TTL recovery, admission preflight and fail-stop reads/writes following ambiguous persistence failure. Live RESP reactor integration remains pending.

### RESP cache journal substrate — 2026-11-27
- **Add a bounded, single-writer, checksummed WAL primitive** with streaming recovery, torn-tail repair, corruption rejection, buffered/synced acknowledgement and fail-stop append poisoning. Reuse BLAKE3; live RESP persistence integration remains pending.

### Idle RESP connection buffer reclamation — 2026-11-27
- **Release drained input/output vector allocations and their shared budget charges without disconnecting clients.** Preserve partial frames and unsent replies; verify live-data saturation, disconnect recovery, repeated reclamation and multiple idle TCP connections.

### RESP cache reference-server parity — 2026-11-27
- **Match canonical integer validation, overflow responses and nearest-second TTL rounding** for the supported RESP subset. Always-on regressions and an explicit reference-server example avoid ignored tests.

### Shared RESP reactor buffer admission — 2026-11-27
- **Reserve retained connection vector capacity before growth**, with a shared optional cross-reactor byte budget and RAII release. Preflight conservative reply size before execution and avoid a synchronous response scratch copy. Close on budget exhaustion; this is not a full-process RSS cap.

### RESP cache admission limits — 2026-11-27
- **Bound physical entries and initialized arena extent per shard**, with fallible cache writes and RESP OOM errors. Preflight whole MSET batches before mutation; expose estimated retained allocation capacity separately. Default limits are one million entries and 256 MiB of arena extent; these are not process RSS caps.

### Cancellable RESP expiration records — 2026-11-27
- **Unlink prior TTL records in constant time** on refresh, persistent overwrite, deletion and lazy expiry using slot-indexed FIFO handles. Preserve bounded sweeps and safe slot reuse. Metadata capacity remains tied to the slot high-water mark; this is not a total memory cap.

### Bounded RESP cache expiration sweeps — 2026-11-27
- **Bound inspected expiration candidates per sweep**, including stale and future records. Preserve partially drained buckets across clock advances and rotate between eligible buckets; zero budget does no work. This does not yet cap total TTL metadata or wall-clock latency.

### Fail-closed SQLite history recovery and trusted streaming — 2026-11-26
- **Keep untrusted `DB.query` results bounded** while visiting fixed internal actor snapshot, journal, workflow/domain event and durable-effect rows incrementally. Recovery no longer mistakes histories beyond the general 100,000-row/64 MiB adapter buffer budget for absent data.
- Introduce checked persistence-history reads for actor/virtual-actor activation. SQLite query, decode or corruption failures now refuse recovery before publishing a partially restored actor; legacy reader APIs retain compatibility, with warnings for their fallback paths.
- Regression tests cover over-budget streamed rows/bytes, 100,001 committed events and journal entries, invalid snapshots/events/workflow rows, and preserved user-query limits. Full profile, live Turso and release qualification remain separate.

### Fail-closed legacy snapshots schema validation (draft) — 2026-11-22
- **Reject pre-existing SQLite `snapshots` tables missing mandatory `actor_id`, `sequence`, or `state` columns before adding optional columns.** Previously, `CREATE TABLE IF NOT EXISTS` accepted an incomplete table and startup could succeed despite an unusable durable-state schema.
- **Match SQLite column names case-insensitively during optional migrations**, preserving compatible older schemas with uppercased optional column identifiers. The change applies only to the audited SQLite integration candidate, remains draft, and requires exact-head regression and migration/recovery qualification before release.

### Bounded local SQLite result materialization (draft) — 2026-11-20
- **Fail closed when an eager local SQLite query would buffer more than 100,000 rows or an estimated 64 MiB of row/value storage.** Reject the query with a pagination hint rather than returning a truncated result or retaining an unbounded in-memory buffer. Text/blob byte lengths are checked before cloning each cell.
- The limit affects only local SQLite in the security integration adapter; remote Turso/Hrana and downstream JSON serialization have separate memory behavior. Existing large-result callers must paginate. Exact-head testing and review are required before release.

### Single patched SQLite engine with preserved remote HTTPS (draft) — 2026-11-19
- **The local actor store and AI-local runtime now use the same bundled rusqlite 0.41.1 / libsqlite3-sys 0.39.1 SQLite provider**, while the existing libSQL Hrana client runs remote-only without linking libsql-ffi's separate SQLite 3.47 engine.
- **A compatibility adapter preserves the existing LibsqlStore persistence API, including immediate transactions and remote HTTPS/Turso operations.** Cross-provider durability, full linked feature matrix, and authenticated disposable remote smoke tests are required before release.
- **Removed historical RustSec audit ignore entries**, exposing the previously suppressed RUSTSEC-2026-0258 on the legacy Hyper 0.14/h2 0.3 remote-libSQL path; patched the independent h2 0.4 chain to 0.4.16. The legacy h2 dependency still needs secure remediation without disabling remote HTTPS. This draft is not approved for merge until the audit is clean, exact-head validation and independent security review are complete.

### Follow-up Wasmtime security maintenance (draft) — 2026-11-19
- **Raise the Wasmtime 48.x minimum to 48.0.9, resolving to 48.0.10**, with matching internal Wasmtime/Cranelift/Pulley crates. This addresses RUSTSEC-2026-0566 through RUSTSEC-2026-0573 without changing SQLite providers or remote libSQL transport.
- **Current RustSec audit remains red:** the updated exact-head lockfile has one finding, RUSTSEC-2026-0459 (`libsqlite3-sys 0.30.1`). The previous November 12 zero-vulnerability audit result below is historical and is not the current release status. Never bypass or ignore the remaining advisory.
- **SQLite remediation is a separate stop-ship:** an isolated bundled-`rusqlite` upgrade introduces duplicate native `sqlite3_*` symbols with `libsql-ffi`. Retain both authenticated HTTPS remote-libSQL functionality and local persistence while designing an independently tested single patched SQLite provider. This update alone is not merge clearance.
### Patched WASM/TLS dependencies and HTTPS-only remote libSQL — 2026-11-12
- **Patched the Wasmtime 48.x/Cranelift toolchain and affected cryptography, certificate-root, and compression dependencies**, removing the November RustSec advisories without disabling the audit gate.
- **Remote libSQL uses a platform-native HTTPS connector rather than the affected legacy Rustls dependency chain.** HTTPS and libsql:// endpoints are supported; plaintext HTTP endpoints now fail closed. Native CA trust stores must be maintained by deployments.
- **The security branch passed cargo audit, focused SQLite/transport regressions, full-feature checks, and four-platform release builds.** Live authenticated Turso connectivity remains an operational smoke-test requirement before promoting remote-libSQL workloads.

### Five-node split-brain post-heal readiness regression — 2026-11-09
- **The five-node TCP cluster chaos test now waits for healthy peer statuses as well as active-view convergence after a healed network partition.** The address resolver refuses one-shot sends when peers still have `Suspect` or `Failed` status; merely appearing in the active view is not sufficient to establish post-heal send readiness.
- **Tighten diagnostics before cross-boundary delivery.** The test asserts A/E agree they are healthy, then preserves the original one-shot send and delivery assertion; no runtime transport/retry semantics are changed.
- **Evidence:** the original test failed on one of two repeated local runs with the same remote-delivery assertion seen on PR #2540; the stricter test passed 12 consecutive local runs. Further high-contention CI confirmation remains necessary.
### Per-priority scheduler runnable backlog diagnostics — 2026-11-20
- **Expose approximate queued High, Normal, and Low runnable task counts** in the existing scheduler metrics snapshot, including global injector and worker-local queues, without adding counters to scheduling hot paths.
- **Regression tests cover mixed priority queues, dequeues, and metrics-counter reset.** Queue depths are sampled non-atomically for diagnostics only; they are not admission, fairness, or backpressure guarantees.


### NUL0 TCP partial-frame recovery across read timeouts — 2026-11-10
- **Preserve bytes already consumed from NUL0 frame prefixes and payloads when socket reads return `WouldBlock`, `TimedOut`, or `Interrupted`.** Retry from the unconsumed offset rather than restarting `read_exact` with a fresh buffer, preventing frame misalignment and lost actor packets.
- **Cover fragmented reads, shutdown and premature EOF with deterministic regressions.** Existing maximum-frame-size limits and transport failure semantics are retained. The intermittent five-node post-heal delivery problem still requires separate qualification; this change does not establish that it is fully resolved.
- **2026-11-20 bounded-frame follow-up:** Once the first prefix byte arrives, enforce a 30-second no-progress timeout and a 60-second base total assembly budget plus payload-size allowance at 64 KiB/s, shared across prefix and payload. A healthy idle connection before the first byte is not expired by the frame deadline. New regressions exercise stalls, trickle traffic, and cross-segment deadline continuity; the five-node recovery issue remains separately gated.

### Optional Syntyr styling preset for Web scaffolds — 2026-11-15
- **The existing `nula new --template web` now supports opt-in `--style syntyr`.** Generated apps include pinned, self-hosted Syntyr 0.3.0-alpha.4 core and semantic styles, MIT attribution, scoped Studio styling, a responsive Todo UI, and no mandatory npm/CDN/JavaScript dependency. The default web template remains unstyled.
- **Generated Todo forms support standard no-JavaScript POST submissions.** Hidden action fields distinguish add, toggle and delete operations; web starter type annotations incompatible with route-contract parsing have been removed. The original preset branch verified both styled and unstyled builds locally.
- **Pin the stylesheet hashes and carry the license into static builds.** Add executable CLI scaffold/build coverage for both variants without a Cargo executable on PATH. The standalone CLI locates itself before attempting Cargo metadata, avoiding an unnecessary Rust toolchain dependency.

### Native float division/modulo nil parity — 2026-10-19
- **Native JIT/AOT `FDiv` and `FMod` helpers now implement bytecode VM coercion for tagged inputs.** Tagged numerator values become `0.0`; tagged divisor values become `1.0`; true floating-point zero divisors still produce `nil`.
- **Two focused regressions pin chained division, modulo, nil operands and signed zero.** This does not fix unrelated loop JIT parity, effects error categorization or direct-call error formatting; exact-head differential tests and CI remain required before promotion.

### Fabric on-demand mailbox scoring — 2026-10-18
- **Fabric publish admission now reads mailbox pressure only for matching local subscribers**, instead of allocating and populating an all-actor mailbox snapshot on every publish.
- **Ported the regression and exact-base matched-fixture A/B harness** from #1708 onto current main. Historical unmatched-publish microbenchmarks were favorable; new-head CI and measurements remain the promotion gate.

### Bounded Nulang Web development-server connections — 2026-10-16
- **The experimental Web development listener caps active connections at 64**, including SSE, and returns `503` with `Retry-After: 1` when full.
- **Worker capacity is returned by a scoped RAII lease** after normal completion, panic, or thread-spawn failure. One shared `Arc` route table replaces per-connection clones of compiled route modules.
- **Existing deterministic capacity and concurrent-admission regressions are preserved** from draft #1774; current-main static containment and bounded HTTP framing remain intact. Exact-head CI and real TCP saturation validation are required before promotion.

### Web static-root containment — 2026-10-15
- **Experimental Web static file serving refuses parent traversal and symlinks escaping configured roots.** Canonical candidate paths must remain inside their canonicalized static or output root, and normal in-root files remain serveable.
- **A filesystem regression verifies parent and symlink escape rejection.** This is a clean current-main successor to draft #1676; it does not change SSE or claim protection from malicious concurrent mutation of a trusted static root.

### Experimental Web HTML host hardening — 2026-10-15
- **`Web.html` now validates dynamic element and attribute names and URL-bearing attributes before rendering.** Unsafe markup and scriptable URL schemes fail closed; quoted attribute delimiters are escaped while already escaped `Html` text is preserved.
- **Six focused regression tests cover normal markup, attribute breakouts, event attributes, high-risk elements, obfuscated URLs, and safe relative/HTTP links.** `Web.raw` remains a trusted-only escape hatch; dynamic script/style/SVG and inline style/event attributes are intentionally rejected pending a future typed context-aware API.

### Rustls and Wasmtime security updates — 2026-10-15
- **Pinned supported TLS and WASM runtime dependencies to patched versions.** Updated rustls 0.23.45 to 0.23.46 and Wasmtime 48.0.5 to 48.0.6 (including compatible Cranelift and runtime lockfile packages) to address October 2026 RustSec advisories.
- **Documented the remaining legacy rustls 0.22 advisories in the Cargo audit policy.** The affected version is transitive through libsql's hyper-rustls 0.25 path; explicit advisory exceptions are restricted to the documented IDs until the upstream dependency chain is upgraded.

### WASM dynamic string-add parity — 2026-09-25
- **WASM `Binary(Add)` now preserves the VM's runtime string fallback.** When either operand is a tagged string, `host_add` delegates to the existing string-concatenation helper instead of coercing both operands through integer arithmetic.
- **A differential-fuzz regression is pinned.** Array-loaded strings such as `let a = ["x", "y"]; a[0] + 2` now produce `"x2"` on WASM just as they do on the bytecode reference.
### Public CLI release portability — 2026-10-11
- **Public release archives use the `release-cli` feature profile without a Python shared-library ABI dependency.** The ordinary full/default source build retains opt-in Python interoperability; release packaging checks the resulting Linux and macOS binary for Python dependencies.
- **Release PRs rehearse the full non-publishing four-platform build matrix before tags are created.** The Linux ARM64 cross build explicitly installs target libc development headers and preflights a target-compiler C header probe, avoiding an observed `ring` compile failure when `--no-install-recommends` omits the ARM64 sysroot. Actual cross-build and clean-host portability remain release gates.
### Runtime soundness and checked negation — native/AOT backend parity — 2026-10-10
- **AOT no longer claims raw-Int/Float registers for values that can be nil
  at runtime.** Nightly differential fuzz caught interpreter/AOT divergences
  on `-(1 % 0)`, `-3 ** -2`, and `-fn(x, y) { x + y }`: statically-Int
  locals produced by div/mod/pow-by-zero, nil-returning calls, closures, and
  function references were marked `KnownType::Int`, so the AOT emitted raw
  `sext48/ineg/tag` instead of the checking `nulang_ineg` helper — nil's zero
  payload came back as int 0. MIR type metadata is now conservative for such
  locals (mirroring the JIT's `infer_reg_types`), with `Load` copies
  propagated, so AOT routes them through the interpreter-parity helpers.
- **Unary negation is unconditionally checked across every native backend.**
  CoreVM, AOT, JIT, and SIMD no longer emit raw signed negation: boxed neg
  always routes through the checked runtime helper (raising interpreter-parity
  nil/type errors), integer `INeg` is held out of JIT/SIMD compilation, and
  negating `INT48_MIN` returns an overflow error rather than silently
  wrapping. Focused CoreVM, AOT, and JIT regression tests added; no change to
  source type inference or WASM source semantics.

### Actor scheduler LIFO handoff and lifecycle pooling — 2026-10-10
- **Performance:** Optimized actor scheduler LIFO handoff with strict
  priority gating, and added actor lifecycle pooling.

### Seeded cluster simulation peer ordering — 2026-10-07
- **Cluster simulations with an injected deterministic RNG now canonicalize peer order for gossip targets, bounded gossip payloads, active-view repair, and heartbeat action emission.** This removes four sources of randomized Rust `HashMap` ordering while preserving the existing unseeded production path. Regression tests compare independently constructed cluster states under identical RNG seeds.

### Receiver-acknowledged CRDT delta synchronization — 2026-10-07
- **Per-peer CRDT frontiers now advance only after a matching NUL0 acknowledgement arrives from the intended receiver.** Dropped or unacknowledged batches remain retransmittable from that peer's last proven frontier instead of disappearing behind sender-side optimistic state.
- **Peer recovery invalidates stale receiver knowledge.** A `Failed → Healthy` transition through heartbeat or authoritative gossip forgets prior CRDT frontier/correlation state so a restarted process receives fresh state.
- **Tracked sends distinguish unsupported transports from explicit rejection.** Compatibility transports retain the legacy untracked fallback, while tracked-capable rejection cannot be reinterpreted as success and wrong-peer ACKs cannot advance another peer's frontier.

### Poll-rate-independent cluster gossip — 2026-10-06
- **Cluster gossip now runs on an explicit 100 ms cadence instead of every `Runtime::process_network()` poll.** This prevents hot remote-actor polling loops from amplifying membership traffic into bounded transport queue backpressure while preserving the deterministic cluster-maintenance cadence.
- **A virtual-clock regression and stacked remote RTT probe pin the boundary.** Immediate repeated ticks suppress gossip, emission resumes at 100 ms, and the Healthy-membership loopback probe completes 2,000 roundtrips without the prior transport stall.

### Standalone SQLite feature dependency closure — 2026-10-02
- **The standalone `sqlite` feature now enables Tokio directly because `LibsqlStore` owns a Tokio runtime.** Minimal `--no-default-features --features sqlite` builds no longer rely on unrelated default-profile features to supply that direct dependency.

### Controlled runtime-shard scaling harness on current main — 2026-10-01
- **A diagnostic runner measures fixed total same-shard message work across 1/2/4/8 runtime shards.** Actor/message setup and worker-thread creation are excluded from the timed region; the harness reports throughput, ns/message, speedup, parallel efficiency, and host parallelism.
- **This establishes a best-case multicore runtime ceiling, not a cross-shard or distributed benchmark.** Publishable scaling claims still require controlled hardware and recorded CPU topology.

### Faster tier-2 promotion for native loop regions — 2026-09-30
- **JIT-compiled regions with an internal back-edge now promote from the low-latency Cranelift tier on their first compiled re-entry.** A single native loop entry can perform arbitrarily many back-edge iterations, so the previous 10,000-entry tier-2 counter could leave genuinely hot loops on first-tier code indefinitely.
- **Straight-line and already-optimized regions retain the existing tier-2 threshold.** The policy change is limited to first-tier internal loops so cold or call-heavy code does not pay unnecessary optimized-compilation latency.

### Durable actor activation epochs — 2026-09-30
- **Durable fencing identity now survives checkpoint, recovery, migration, and node-loss takeover.** Live actors own a canonical `activation_epoch`; snapshots persist it, legacy snapshots default explicitly to initial epoch 1, and every restore path hydrates the exact persisted value.
- **Node-loss recovery no longer duplicates epoch ownership in `respawn_opted`.** The opt-in registry is membership-only; shadow replication and directory announcements derive epochs from the live actor, failover persists the bumped epoch before announcing ownership, and graceful goodbye captures a deterministic actor/epoch manifest before reaping.
- **Migration closes its immediate-crash durability window.** A receiving node persists the validated incoming snapshot locally before publishing or enqueueing the migrated actor, so recovered state and fencing identity are not lost if the target dies immediately after takeover.

### Actor-aware durable journal payload serialization — 2026-09-30
- **Legacy persistent message and synchronous native-ask journaling now preserve runtime strings before they reach storage.** String-pool ids resolve against the originating actor module first and the durable target as a fallback; heap-backed strings resolve only after exact live-allocation provenance.
- **Pointer serialization fails closed by runtime type.** Only live allocations tagged `TypeTag::String` are decoded as UTF-8; raw/FFI/non-string pointers remain `PersistedValue::Nil` instead of being interpreted as C strings.
- **One canonical `persist_journal_payload` path now feeds the scheduler, AI-memory interceptors, bytecode/native dispatch, and synchronous native-ask journal writers.** The RFC 0022 durable-inbox stack should reuse this serializer when #1002 is replayed.

### Durable journal string replay — 2026-09-30
- **Persistent actor and virtual-actor journal replay now materialize persisted string payloads on the recovering actor heap.** Previously `PersistedValue::String` passed through the context-free `to_value()` conversion and became `nil`, so post-snapshot commands could replay with different arguments than were durably recorded.
- **Recovered heap strings remain durable across later checkpoints and a second restart.** Snapshot serialization recognizes exact live actor-heap allocations tagged `TypeTag::String`, while arbitrary pointers still fail closed instead of being interpreted as strings.
- **Runtime-created persistence models survive ordinary recovery without weakening canonical schema ownership.** The selected compiler-owned `ActorMeta` remains authoritative; only fields already present in a snapshot may infer missing Durable/CRDT classifications from snapshot metadata, and event-journal fields may infer missing EventSourced classification.
- **Regressions pin the complete boundary.** Tests cover journal encode, replay, post-replay checkpointing, second recovery, sender-owned heap strings, module string ids, and non-string pointer rejection.

### Stable workflow activation identity — 2026-09-29
- **Accepted workflow commands now receive a stable activation identity derived from `actor_id + command journal sequence`.** The identity is created only after durable command admission succeeds and is attached to terminal `StepCompleted` / `StepFailed` events.
- **Suspended workflow execution retains the original activation identity across signal, timer, timed-receive, JIT-yield, and LLM re-suspension paths.** Later resume events therefore close the accepted command rather than inventing identity from a later event sequence.
- **Legacy terminal workflow events remain digest-compatible.** Their activation field is optional on deserialization and omitted when absent on serialization.
- **Atomic durable transitions reject foreign or mismatched terminal activation identities.** Activation actor and accepted command sequence must match the transition before commit.

### Workflow durability fail-closed boundary — 2026-09-29
- **Durable workflow timers no longer become live after a failed persistence write.** `schedule_workflow_timer` now returns the storage error and arms the timer wheel only after `TimerSet` plus the current checkpoint succeed; VM timer effects stop rather than continuing after that failure.
- **Workflow signals no longer resume or enter in-memory signal state after a failed durable append/checkpoint.** `signal_workflow` now returns `io::Result` and mutates/resumes only after persistence succeeds.
- **Timer expiry is fail-closed.** If `TimerFired` cannot be durably recorded, the runtime suppresses the corresponding actor message instead of executing an event that recovery cannot prove happened.
- This deliberately preserves the current two-write event/checkpoint path until activation replay identity can move the workflow path onto RFC 0022 atomic transitions.

### Durable actor schema identity — 2026-09-29
- **Durable snapshots now preserve the canonical actor schema that owns their state and behavior history.** Recovery, migration, restart preflight, and virtual-actor hydration resolve exactly that `ActorMeta.name` instead of flattening metadata across a multi-actor module.
- **Legacy compatibility is explicit and fail-closed.** Snapshots without schema identity remain readable only when the loaded module exposes one unambiguous actor schema; unknown, mismatched, or ambiguous identities are rejected before actor publication.
- **Durable behavior ownership survives replay boundaries.** Journal behavior IDs are validated against the recovered schema, workflow-local behavior layouts remain actor-local after migration/recovery, and relational/libSQL snapshot paths carry the same schema field.

### Runtime behavior ownership enforcement — 2026-09-29
- **Bytecode behavior names and numeric IDs are now scoped to the target actor schema.** Foreign-schema IDs cannot execute another actor type's bytecode; workflow-local IDs translate through their own `ActorMeta.behavior_indices`, and virtual actor instances resolve only their declared grain schema.
- **Anonymous low-level runtime actors keep their compatibility path.** Raw numeric mailbox transport may carry inert IDs, while executable bytecode dispatch remains schema-gated.

### Runtime actor schema identity — 2026-09-29
- **Actors spawned from compiler-produced module metadata now retain their canonical `ActorMeta.name`.** Module actors no longer discard their owning schema in favor of only `actor_<id>`; manually spawned/native actors keep their synthetic runtime instance names. This is the prerequisite for target-schema behavior ownership and durable recovery checks.

### Nominal actor behavior identity — 2026-09-29
- **Statically-known actor receivers now preserve their nominal schema through HIR/MIR behavior resolution.** Colliding short behavior names such as `First.hit` and `Second.hit` no longer select another actor schema by global suffix order; qualified identities win, while ambiguous dynamic short-name fallback fails closed.

### Paired Criterion regression confirmation — 2026-09-29
- **Historical benchmark alerts now emit a machine-readable regression manifest and trigger an exact-parent Criterion A/B confirmation instead of re-running only the candidate.** Base and candidate builds use isolated Cargo targets, measured runs alternate order on one host, and the benchmark process is pinned to one logical CPU by default.
- **A historical alert blocks only when the paired median latency regression exceeds that benchmark's own historical threshold and its bootstrap 95% ratio interval remains above 1.0.** Shared-runner drift can still be recorded and investigated without being misattributed to the latest commit.
- **Focused Python tests pin the manifest schema, reject malformed/non-finite thresholds, enforce balanced four-round ordering, preserve report shape for empty manifests, distinguish harness failures from confirmed regressions, and cover regex-safe Criterion filtering plus confirmation statistics.**

### Criterion teardown isolation for runtime benchmarks — 2026-09-29
- **Actor, interpreter, bytecode VM, and JIT Criterion fixtures now use `iter_batched_ref` so destruction of prepared runtimes, VMs, mailboxes, and queued messages occurs outside the measured routine.** This removes teardown cost from operation latency signals while keeping setup outside timing.
- **A benchmark-timing contract test prevents owned `iter_batched` from returning to these fixture families,** and the main benchmark job runs that contract before collecting longitudinal results.

### Wasmtime security update — 2026-09-29
- **Upgrade the optional Wasmtime runtime from 46.x to 48.0.3 to clear RUSTSEC-2026-0316,** which affects dynamic record lifting under hostcall fuel limits. The WASM backend remains feature-gated and retains the same configured runtime feature set.

### Capability-scoped forge gateway for AI agents — 2026-09-28
- **AI agents now use a provider-neutral forge contract with exact repository and operation grants instead of ambient forge credentials.** The initial MCP surface covers repository reads, branch creation, file commits, change creation/review/merge, and check reads while keeping merge authority distinct from coding authority.
- **Forge authority is host-managed and fails closed.** MCP callers cannot inject sessions, grants, operations, expiry, or subject fields; hosted execution can delegate policy, approvals, credentials, and audit to Dev Plane while standalone hosts retain the provider-neutral backend boundary.

### Backend-neutral JIT compile telemetry — 2026-09-28
- **JIT backends now expose aggregate Fast and Optimized compilation counts and compiler-only wall time through `JitCompileStats`.** The counters exclude interpreter warm-up and generated-code execution so tiering decisions can separate compile cost from runtime payoff.
- **`VM::jit_compile_stats` exposes the telemetry without leaking Cranelift-specific APIs**, and the tier-promotion regression requires one Fast plus one Optimized compile across the tested promotion.
- **A dedicated `nulang-jit-bench` runner reports timed interpreter, first-run JIT, warmed JIT, and compiler-only deltas** across dense numeric crossover points (1k–100k loop trips) plus call-heavy and branch-heavy controls, in human or JSONL form.
- **Threshold changes remain separate from measurement.** This PR adds the evidence needed to evaluate tiering policy without changing `HOT_THRESHOLD` or `TIER2_THRESHOLD` in the same patch.

### NulangDB checkpoint and WAL reclamation — 2026-09-28
- **Single-node tablets can now publish checksummed atomic MVCC checkpoints before reclaiming durable WAL history.** Recovery accepts both safe crash states: a checkpoint plus the original full WAL, or a checkpoint plus a compacted WAL whose header persists the checkpoint base sequence.
- **Compacted WALs retain sequence, tablet, and ownership fencing metadata.** Reclamation is tail-only in this first slice, so a checkpoint at sequence N rewrites the WAL to an empty log based at N and the next durable write must prove predecessor N before sequence N+1 is accepted.

### NuDB single-node tablet and WAL foundation — 2026-09-27
- **NuDB now has an experimental single-node range-tablet kernel with ownership-epoch and predecessor-sequence fencing, MVCC snapshot reads, tombstones, deterministic split plans, and WAL-before-visibility commits.** Database hot loops remain ordinary local computation; actors are reserved for future tablet ownership, placement, migration, and distributed coordination.
- **The prototype WAL fails closed on corrupt framing and payloads and requires recovery after ambiguous append failures.** `NUDBWAL2` protects record metadata and payload bytes independently, truncates only genuinely incomplete crash tails, poisons a live WAL handle after post-emission I/O failure, and fsyncs new WAL directory entries on Unix.

### Node-shared immutable object store — 2026-09-27
- **Immutable object-store payloads are now shared across runtime shards without copying their bytes.** `TAG_OBJECT` handles keep a single node-local allocation while actor-lifetime holds protect queued and delivered messages; duplicate deliveries no longer over-increment object references.
- **Cross-node object transport remains explicit and compatible.** Remote sends still serialize object bytes and intern a fresh local object on the receiving node, while actor heaps and ORCA ownership remain shard-confined.

### Warm JIT transition A/B controls — 2026-09-25
- **The same-host A/B harness now includes warmed 100k-iteration JIT execution probes for a non-reentrant arithmetic loop and a call-heavy re-entrant control.** Both compile once before timing, assert interpreter-equivalent results, and require a real JIT region so register-transition optimizations can be measured on their actual hot path instead of inferred from unrelated actor enqueue benchmarks.
- **The benchmark helper now shares frontend-to-bytecode compilation across JIT A/B probes,** keeping the crossover and warmed-execution fixtures on one compilation path without changing timed work.

### Round-paired performance A/B statistics — 2026-09-25
- **Same-host A/B reports now compare base and candidate samples from the same measurement round before taking the median**, rather than relying only on a ratio of two independent medians. The existing alternating execution order is preserved, so pairing better cancels monotonic host-load and thermal drift.
- **Performance reports now include a deterministic bootstrap 95% interval for median paired speedup** alongside paired throughput and latency deltas. The historical ratio-of-medians output remains for compatibility, while JSON report schema 2 records the paired result explicitly.
- **Focused Python regressions pin sample alignment and operation-count invariants**, preventing a benchmark from silently producing a paired comparison across mismatched runs.


### Universal UI protocol integration for Web actions — 2026-09-26
- **Web reactivity now lowers into the renderer-neutral `nulang-ui/1` document/patch protocol.** Action placement uses the shared protocol type, unresolved placement fails closed to the server, static output avoids framework JavaScript, and signal updates use indexed bindings rather than repeated DOM scans.
- **Server actions now carry validated `nulang-ui-msg/1` envelopes alongside the temporary legacy form field.** Malformed envelopes, client-placement requests, and envelope/legacy action identity mismatches fail closed before route dispatch.
- **Direct runtime dispatch is compiler-gated.** Top-level zero-argument server actions can be resolved and invoked by compiler bytecode metadata; parameterized handlers explicitly require a future compiler-owned action binding plan instead of inferring argument types from form data.


### Same-host A/B Cargo target isolation — 2026-09-25
- **Base and candidate benchmark builds now use separate Cargo target directories.** The repository config points every checkout at one absolute target path; sharing it across the detached base worktree and candidate could reuse the base library artifact while compiling candidate integration tests, producing false build failures or invalid A/B binaries.
- **The isolation applies to both prebuild and measured Cargo invocations.** Persistent per-variant target directories retain ordinary Cargo caching while preventing cross-variant artifact contamination.
### Actor A/B benchmark build diagnostics — 2026-09-25
- **Failed base/candidate Cargo builds now preserve their captured compiler output in CI logs.** The same-host A/B harness re-emits combined stdout/stderr before raising, so build-stage failures no longer collapse into an opaque Python `CalledProcessError`; a focused Python regression test pins the behavior.

### Runtime hot-path benchmark decomposition — 2026-09-25
- **The same-host A/B harness now reports a mailbox-only one-value admission lower bound alongside the full runtime enqueue sweep.** This exposes the cost above message construction/mailbox admission before actor-routing or scheduler changes are justified.
- **The actor A/B harness now measures AOT against warmed bytecode/JIT on the exact same 50k-message actor drain.** Bytecode is warmed past tier-up, enqueue time is excluded for both paths, and the harness prints the direct AOT speedup while retaining the existing AOT history record.
- **PR A/B runs now sample the first-run JIT profitability crossover at 3k, 4k, 5k, and 7.5k loop trips against interpreter-only execution.** Fresh VMs are prepared outside timing, so the result isolates execution plus JIT compile/native cost and can drive the tier threshold without relying on shared-runner cross-commit history.
- **GC benchmarks now include real cross-actor ORCA pointer-send bookkeeping.** The new `gc/orca_foreign_ref_send/256` fixture uses live actor-heap pointers and measures message admission, foreign-count bumps, coordinator submission, cycle-detector edge registration, and ready-state publication with semantic assertions.
- **The benchmark contract now distinguishes primitive actor/GC cadence from foreign-reference ORCA work.** Existing history keeps its name while new measurements state exactly which runtime layers are timed.

### Benchmark signal and scheduler dispatch accounting — 2026-09-25
- **The ORCA benchmark now measures admitted actor traffic instead of rejected sends.** Benchmark actors register the measured `handle` behavior and assert that all 380 intended messages reached mailboxes before scheduler/GC processing begins.
- **JIT tiering profitability now samples the 2k–10k crossover densely.** New 3k, 4k, 5k, and 7.5k trip points make future threshold changes evidence-based, and the call-heavy benchmark documentation now reflects the shipped direct-call helper path.
- **Debug/source line metadata no longer creates JIT hotness probe sites.** Function/behavior entries, branch targets/fallthroughs, and post-boundary PCs remain candidates, while debugger line mappings stay independent; a regression test pins the separation so breakpoint fidelity does not tax cold straight-line execution.
- **Scheduler total-task telemetry is derived from local/global/stolen source counters at snapshot time.** The public metric is unchanged while successful dispatch avoids one redundant atomic read-modify-write; a regression test pins the source-sum invariant.
- **Benchmark guidance now treats shared-runner history as a regression signal, not optimization evidence.** Same-runner base/candidate A/B remains the primary before/after measurement for performance PRs.

### Hosted control-plane ownership boundary — 2026-09-25
- **Hosted placement and reconciliation policy is no longer owned by the Nulang language/runtime workspace.** `crates/nulang-cloud-control` is frozen as a migration surface and excluded from ordinary workspace builds; Nulang Cloud's `nlc-placement` remains the authoritative hosted control plane.
- **The boundary is explicit:** Nulang owns portable computation semantics and cloud-neutral contracts, while provider, region/cell, tenancy, billing, and deployment policy belong to Nulang Cloud.

### WASM type-directed float arithmetic parity — 2026-09-25
- **WASM now preserves the bytecode backend's F* arithmetic choice.** Statically-float MIR arithmetic normalizes tagged runtime fallback values to the same defaults used by `FAdd/FSub/FMul/FDiv/FMod/FPow` before invoking the existing host arithmetic ABI.
- **No Cloud host ABI change is required.** Float normalization is emitted into guest WASM, preserving the existing import set and function indices.
- **The nightly zero-division regression is pinned.** `-(0.1 + 1.0 / 0.0)` remains `-0.1`: `FDiv` yields nil, `FAdd` treats nil as `0.0`, then `FNeg` negates the float.

### Fail-closed WASM workflow admission — 2026-09-25
- **The canonical WASM backend now rejects workflow declarations until durable workflow semantics are implemented there.** Previously simple workflows could compile to WASM even though the backend did not provide the bytecode runtime's durable step journal, signal suspension/resume, crash recovery, or saga compensation; only individual unsupported operations such as `Signal.wait` failed loudly.
- **This is an integrity gate, not a workflow deprecation.** Bytecode/native workflows remain available while WASM parity is implemented, and Cloud admission can no longer mistake partial actor emulation for durable workflow execution.

### Native JIT codegen backend boundary — 2026-09-24
- **`JitSession` no longer owns Cranelift modules or reusable Cranelift contexts.** `src/jit/native_codegen.rs` introduces `NativeCodegenBackend`, `NativeCompileRequest`, and specialization requests for scalar, typed, and SIMD lowering.
- **`CraneliftCodegen` now exclusively owns both compiler tiers.** Fast code still uses `opt_level=none` + single-pass register allocation, optimized code still uses `opt_level=speed` + backtracking, but tier/cache orchestration only sees native entry pointers and compile success/failure.
- **Existing typed/SIMD white-box compiler tests now reach Cranelift state through the codegen component.** A backend-boundary regression compiles equivalent scalar requests through both fast and optimized policies.



> This changelog is organized by **stability tier** (see `GOVERNANCE.md` §2),
> not by release. The tier determines what may change and how. The crate
> version in `Cargo.toml` is the implementation version; the
> **language version** (`[package.metadata] language-version`, and
> `LANGUAGE_VERSION` in `src/format/constants.rs`) is what this changelog
> tracks — it moves only on RFC-ratified change.

**Published v1 artifact language metadata:** `1.0.0-frozen` (since
2026-07-19; RFCs 0001, 0002). This historical identifier remains readable and
is not rewritten.

**Current compatibility policy:** RFC 0021 (accepted 2026-09-21) reclassifies
pre-adoption Nulang Core source semantics as Stable until an evidence-bearing
external-adoption freeze RFC is accepted. Published format/protocol/ABI
versions remain archival compatibility obligations; future representations may
evolve only behind explicit version boundaries and readers/migrations.

---

## Frozen tier

*Will never break. A change here is a new language and requires a new major
version + migration.*

### Language version 1.0.0-frozen — 2026-07-19

- **RFC 0001 — Format Stability.** Established versioned, frozen binary
  formats for durable artifacts and the wire protocol.
  - `.nbc` bytecode artifact format version 1 (magic `NLBC`, header with
    `format_version`, `language_version`, BLAKE3 `source_hash`). Codec:
    `CodeModule::to_nbc` / `from_nbc` in `src/format/nbc.rs`.
  - NUL0 wire protocol handshake version 1 (16-byte
    `{magic "NUL0", version u32, node_id u64}`). Unknown versions are refused,
    never reinterpreted. `src/runtime/network.rs`.
  - Value layout version 1 (`src/value_layout.rs`, i64-tagged).
  - Migration registry `src/format/migrate.rs` as the sole legal home for
    format upgrades. v1→v1 identity.
  - `FormatError` enum: `Truncated`, `BadMagic`, `UnsupportedVersion`,
    `IncompatibleLanguage`, `LengthMismatch`, `UnknownOpcode`, `BodyDecode`,
    `BadConstant`.
- **RFC 0002 — historical Frozen Core definition.** Defined the original Core
  subset. RFC 0021 (accepted 2026-09-21) supersedes the *permanent
  source-semantic freeze* portion of RFC 0002: Core remains the portability
  kernel but is Stable until the external-adoption freeze gate is met.
  Historical artifacts emitted under the old metadata remain compatibility
  obligations.
- Stability contract published as `SPEC2.md` §"Format Stability" and
  `GOVERNANCE.md`.

## Stable tier

### Preserve observable MIR panic through DCE — 2026-09-24
- **MIR dead-store elimination now treats `RValue::Panic` as observable/divergent** (`src/mir_codegen.rs`), so an unused panic result cannot cause a reachable contract/precondition failure to be optimized away. A focused optimizer regression pins the behavior.
### Zero-copy non-reentrant JIT register entry — 2026-09-24
- **Cranelift regions that cannot re-enter the VM now execute directly against the active frame's 256-register array**, eliminating the previous 2 KiB snapshot before native entry and 2 KiB copy-back afterward. `Value` is explicitly `repr(transparent)` over `u64` so the native register ABI has a documented layout guarantee.
- **Compiled-region metadata now records whether native execution may grow or replace the VM frame stack.** Regions containing helper-backed direct calls retain the detached register snapshot because re-entrant interpreter calls may reallocate `VM::frames`; typed, SIMD, and scalar non-call regions use the direct-frame path.
- **The direct-frame path does not install the raw `JIT_VM` pointer.** String-aware helpers receive a separate immutable pointer to the active `CodeModule`, preserving interned-string comparison/concatenation without aliasing the mutably exposed frame registers. Alternate JIT backends default to the conservative re-entry classification, and regression coverage pins both the direct-call fallback and hot string semantics.

### Backend-neutral JIT region planning — 2026-09-24
- **Native compilation eligibility is now separated from Cranelift code generation.** `src/jit/region_planner.rs` owns region boundaries, non-suspending direct-call folding, recursion safety, cached per-module analyses, and type metadata production.
- **`JitSession` now consumes a `RegionPlan` for initial compilation and Tier-2 replacement instead of recomputing language/runtime safety rules itself.** This creates a reusable planning boundary for MIR, a custom baseline emitter, or another future native backend without duplicating call/effect/recursion semantics.
- **Planner regressions cover typed arithmetic regions and short straight-line rejection.** Existing direct-call, recursion, suspension, typed-JIT, and SIMD tests continue to exercise the extracted analysis helpers.


### JIT tier replacement and compile-time observability — 2026-09-24
- **Tier-2 promotion now replaces the installed machine-code entry instead of returning the already-cached lower-tier function.** Compiled regions carry an explicit `Baseline` / `Typed` / `Simd` tier plus a `Fast` / `Optimized` codegen policy, and promotion uses fresh Cranelift symbols while preserving the same cache slot.
- **First-tier native code now uses a low-latency Cranelift module with `opt_level=none` and `regalloc_algorithm=single_pass`; hot replacement uses a separate `opt_level=speed` + backtracking-register-allocation module.** Baseline code can retain folded direct calls while being recompiled at the optimized level; typed code preserves type-directed guard stripping across promotion and can subsequently promote to SIMD when the loop analyzer accepts it.
- **Each installed compiled region records compiler wall time in nanoseconds.** Regression coverage pins pointer replacement, optimization-level transition, SIMD promotion, per-session counters, and stable compiled-region cardinality across replacement.


### CI playground dependency and formatting repair — 2026-09-24
- **Browser-playground compilation now includes the shared content-identity module and its pure-Rust `hex` dependency** (`crates/nulang-playground`), matching `semantic_identity.rs`'s current dependency graph. Runtime worker-pool files were also normalized to the repository's rustfmt output so the format gate reflects semantics rather than stale layout.


### Complete Python marshal extraction typing — 2026-09-24
- **Owned Python→Nulang foreign-value conversion now uses explicit PyO3 extraction targets for Int, Float, and String** (`src/python/marshal.rs`), completing the Bool fix from #930. This prevents Rust/CodeQL builds from failing generic `extract` inference one branch at a time without changing conversion semantics.

### Python bool marshal type inference — 2026-09-24
- **Default-feature builds now make PyO3 boolean extraction explicit with `extract::<bool>()`**, avoiding a compiler inference failure in the Python marshal path without changing conversion semantics.

### Consuming local-send ownership proof — 2026-09-24
- **MIR now identifies fresh, single-definition heap-owning values whose sole use is a same-node actor send**, establishing a conservative proof surface for a later ORCA ownership handoff.
- The analysis is intentionally metadata-only in this slice: it changes no bytecode, mailbox representation, reference count, or runtime behavior. Parameters, captures, handler bindings, multi-use values, and remote sends remain ineligible.

### Durable external-effect crash-window release gate — 2026-09-23
- **The deterministic crash-window matrix now exercises the real `DurableEffectCoordinator` over `MemoryStore` using compiler-owned semantic effect-site IDs**, covering intent-only recovery, provider-commit/receipt-loss deduplication, completed-receipt replay, request/specification drift, stale-owner completion fencing, explicit at-least-once duplication, and backend-defined delegation.
- **The public durability guarantee boundary is documented explicitly** (`docs/DURABILITY_GUARANTEES.md`): Nulang does not claim arbitrary exactly-once external execution; effectively-once behavior requires a real provider/backend deduplication contract and the same stable operation identity across recovery.
- **`scripts/test-durability-guarantees.sh` is now a focused minimal-feature release gate** spanning semantic-site artifact propagation, persistence recovery, the crash matrix, and lower-level durable-effect unit contracts.

### Durable external-effect recovery coordinator — 2026-09-23
- **Atomic durable-effect records are now recoverable through the storage-neutral `PersistenceStore` contract.** Memory and libSQL backends can load the newest record for a stable `DurableEffectId`; backends without recovery support fail with `Unsupported` instead of pretending the effect never ran.
- **`DurableEffectCoordinator` connects the existing semantic effect state machine to atomic `DurableTransition` commits.** A new effect persists `Prepared` before external dispatch, recovery validates both request digest and full effect specification, terminal results persist as `Completed`, and completed results replay without redispatch.
- **Activation fencing and sequence CAS remain authoritative at the persistence boundary.** The coordinator supplies the current activation epoch but does not invent replay identity; callers must provide a semantic, replay-stable `DurableEffectSpec`.
- Focused store/coordinator tests pin request drift, specification drift, monotonic completion, stale-activation rejection, newest-record lookup, and fail-closed unsupported-backend behavior.

### Semantic effect-site artifact metadata — 2026-09-23
- **Bytecode artifacts now carry an additive `effect_sites` metadata sidecar** mapping the exact `Perform` / `PerformDirect` / `PerformAsync` instruction PC to the compiler-owned semantic effect-site digest and qualified operation. Opcode bytes and NBC format version remain unchanged.
- **MIR codegen captures semantic sites before optimization and consumes them while emitting effects.** If optimization ever removes or reorders observable effect operations, codegen fails instead of silently attaching an incorrect durable identity.
- Effect metadata is attached after argument staging, so the recorded PC points at the effect opcode itself rather than preceding spill/move instructions.
- NBC round-trip tests pin metadata preservation, legacy artifacts without the field default to an empty sidecar, and formatting-only source changes preserve the semantic site digest.
- NBC encode/decode now rejects unsorted, duplicate, out-of-range, or non-effect effect-site PCs so binary-search lookup cannot silently accept malformed durability metadata.

### Type-preserving async effect completions — 2026-09-23
- **`PerformAsyncResult` now has an additive `ReadyValue(Value)` completion path** so asynchronous host effects can resume with integers, floats, booleans, actor-safe opaque handles, or other already-materialized VM values without coercing them through strings.
- **The interpreter stores `ReadyValue` directly and the native JIT/AOT helper returns its raw value bits**, while the existing `Ready(Option<String>)` and `Pending` contracts remain unchanged. A VM regression pins non-string result preservation.

### Stateful blocking foreign executor — 2026-09-23
- **Foreign backends can now be owned behind a dedicated bounded worker and invoked with fully-owned request envelopes** (`src/runtime/foreign_executor.rs`), keeping blocking backend execution off cooperative actor scheduler threads while preserving mutable interpreter/module state across calls.
- **The scheduler-facing path remains non-blocking and never acquires the backend mutex**; one worker per backend instance serializes access deliberately. This slice still does not change VM suspension/resumption or route source-level Python/FFI effects through the executor.

### Owned Python foreign execution — 2026-09-23
- **The Python foreign backend now opts into the worker-safe `ForeignInterop::call_owned` contract**, consuming only owned semantic values and opaque registry handles while preserving the existing synchronous VM-`Value` compatibility path.
- **Owned Python arguments/results convert through the registry without VM, actor-heap, or module string-pool access**; unsupported custom backends continue to fail closed unless they explicitly implement the owned-call contract.

### Owned foreign-call worker boundary — 2026-09-23
- **Foreign calls can now be marshalled into worker-safe owned envelopes before leaving the actor scheduler thread** (`src/runtime/foreign_call.rs`). Primitive values cross by semantic value, strings cross by resolved UTF-8 content, and supported backend objects cross only as opaque backend-tagged ids.
- **Actor references, heap pointers, closures, unresolved string ids, and other runtime-local VM representations fail closed** instead of crossing worker threads. The request/result types are statically asserted `Send + 'static`; this slice does not yet execute a backend or suspend/resume actors.

### Standalone Savina actor benchmark runner — 2026-09-23
- **Savina-style actor workloads now have a dedicated minimal benchmark path** (`src/bin/nulang_savina.rs`, `benchmarks/SAVINA.md`). Counting, ping-pong, thread-ring, fork-join, and Skynet can run with `--no-default-features` under the non-LTO `savina` profile and emit stable JSONL records for repeated measurements. CI smoke-tests the runner and archives five-repetition output on main benchmark runs. The existing Criterion profile and historical regression baselines are unchanged.

### Compiler-owned semantic effect-site identity — 2026-09-23
- **MIR can now derive backend-independent `EffectSiteId` values for every `Perform` / `PerformAsync` site.** Identity is domain-separated by module, owner kind, fully qualified function/behavior name, effect operation, and same-operation ordinal; source spans, compiler-generated local/block IDs, and bytecode PCs are deliberately excluded.
- **Durable invocation identity can compose semantic site identity with durable execution identity.** `DurableEffectId::derive_from_site` combines actor identity, a replay-stable execution key, the compiler-owned site ID, and a dynamic occurrence index so repeated execution of one site inside a loop remains distinguishable while retries remain stable.
- Regression tests pin formatting/source-line stability, unrelated-definition stability, actor-qualified behavior identity, same-operation site ordinals, dynamic occurrence separation, and hex round-tripping.
- This changes no source syntax or bytecode format. Preserving the site ID through backend artifacts is the next integration step before receipt-backing `Provider.ask` / `Inference.ask`.

### Indexed selective receive — 2026-09-23
- **Selective receive now lazily indexes staged mailbox lanes by behavior id**, avoiding repeated O(mailbox depth × arm count) scans while preserving system → local → normal precedence, FIFO candidate choice, first-arm semantics, and transactional guard retry/reset behavior.
- Criterion coverage now measures mailbox depth, arm count, and repeated guard rejection; focused regressions pin index rebuilds after commit, new arrivals, duplicate arms, and cursor rewind on receive reset.

### Bounded blocking host executor — 2026-09-23
- **The actor runtime now exposes a fixed-size bounded executor for host work that must not run on cooperative scheduler threads** (`src/runtime/blocking_executor.rs`), with non-blocking admission, explicit queue-full/closed results, stable job ids, and bounded completion delivery.
- **Worker jobs must own `Send + 'static` data and panics are isolated into typed completions**; shutdown drops the completion receiver before joining workers so blocked completion delivery cannot deadlock runtime teardown. The executor is generic infrastructure only in this slice and does not yet reroute Python/FFI/filesystem effects.

### Runtime test feature-gating cleanup — 2026-09-23
- **The runtime test-only `Arc` import is gated behind the `tcp` feature that uses it**, keeping default builds warning-clean after the actor benchmark repair landed separately in #889.

### Same-host actor optimization A/B gate — 2026-09-23
- **Performance pull requests can now compare the candidate to their exact base SHA on the same runner and logical CPU** (`scripts/nulang_ab_bench.py`, `.github/workflows/nulang-ab-bench.yml`). Build work is excluded from timing, execution order alternates by round, and the JSON artifact records raw samples, medians, throughput/latency deltas, toolchains, and CPU affinity.
- **Stacked performance work is measured incrementally by construction**, and Nulang-only probes cover the small-message payload boundary plus AOT actor dispatch without contaminating the cross-language baseline.

### Reproducible cross-runtime actor baselines — 2026-09-23
- **Matched Savina-style counting, ping-pong, thread-ring, and fork-join fixtures now cover Nulang, Rust standard-library channels, Go channels/goroutines, and Erlang/BEAM processes** (`benchmarks/cross_runtime/`, `scripts/cross_runtime_bench.py`). The runner records exact timing samples, medians, toolchain/git/CPU metadata, and emits one JSON artifact.
- **Comparative runs default to one enforced logical CPU across every runtime process and child scheduler/thread**, matching the current single-shard Nulang harness's compute budget. Unconstrained host mode is explicitly diagnostic until a separate sharded Nulang fixture exists, so multicore fork-join results are not misrepresented as equivalent comparisons.
- **Benchmark-related pull requests run the cross-runtime harness automatically**, while manual workflow dispatch remains available for longer controlled runs.

### Inline small actor message payloads — 2026-09-23
- **Actor messages with 0–4 values now store their NaN-boxed payload directly in the message envelope** (`src/runtime/mailbox.rs`) instead of allocating a `Vec` plus `Arc`; larger payloads retain shared `Arc<Vec<Value>>` storage.
- **Local runtime sends, AOT sends, supervision/system messages, cross-shard delivery, and decoded network delivery all use the small-message representation.**
- **Selective receive keeps its transactional `Arc<Vec<Value>>` callback ABI** by materializing an inline candidate only when selected and retaining the same Arc through commit.
- **The existing `actor/message_enqueue/by_id_100` benchmark keeps its name for rolling-history continuity**, while a new 5-argument shared-payload benchmark provides the allocation-backed comparison.

### Deduplicated actor ready queue and adaptive turns — 2026-09-23
- **Actor scheduling now has explicit shard-owned `Idle → Queued → Running` ownership** (`src/runtime/actor.rs`, `src/runtime/mod.rs`), so bursts of sends append mailbox work without injecting duplicate ready tokens. Production, cross-shard delivery, timer wakeups, supervisor restarts, and internal manual pumps use the same claim/finish transition helpers.
- **Mailbox turns adapt to runnable-peer pressure**: contended actors keep the existing 16-message quantum, while an effectively solo actor may drain up to 256 messages before returning to the scheduler; peer pressure is rechecked every 16 messages and the actor reduction budget remains the hard preemption ceiling.
- **GC/CRDT/dehydration cadence is charged by messages actually processed rather than actor-turn count**, preventing larger solo batches from stretching maintenance intervals.
- **Actor benchmarks retain the existing named-send history and add a numeric behavior-id enqueue signal**, making scheduler/mailbox changes visible without conflating them with behavior-name resolution.

### Actor density and mailbox hot-path allocation — 2026-09-23
- **Idle actors no longer materialize their 16 KiB ORCA bump block at spawn** (`src/runtime/heap.rs`). The configured first-block capacity is preserved, but allocation is deferred until the first small-object heap allocation; LOS-only actors also remain bump-block-free.
- **Mailbox logical-count atomics use relaxed ordering** (`src/runtime/mailbox.rs`) because Crossbeam `SegQueue` owns message publication/synchronization; the atomic counter remains capacity/accounting state and its modification order still prevents bounded producers from over-reserving.
- **Criterion now tracks `actor/spawn_idle/1000`** so actor-density allocation changes have a direct throughput regression signal.

### Actor runtime hot-path overhead reduction — 2026-09-23
- **Per-actor flight recording is now opt-in for runtime-created actors** (`src/runtime/actor.rs`, `src/runtime/mod.rs`). `NULANG_FLIGHT_RECORDER=1` enables the existing recorder; disabled actors reserve no recorder ring storage and skip payload-summary formatting. Explicit `FlightRecorder::new(...)` callers retain enabled behavior, and accepted messages are recorded only after mailbox admission succeeds.
- **Bytecode actor turns now reuse the cached VM module index without deep-cloning `CodeModule` on every dispatch** (`src/runtime/mod.rs`). The clone/load cost is paid only when an actor first installs its module into the runtime VM; subsequent turns execute directly against `bytecode_module_idx`. Bytecode format and execution semantics are unchanged.

### RFC 0008 migration compatibility substrate — 2026-09-23
- **Entity migration graphs are now validated before lowering** (`src/typechecker.rs`). Schema versions must be positive; migration steps must advance exactly one version, cannot duplicate an origin or target beyond the current schema, and must form a complete 1→current chain. Invalid skipped-version and downgrade conformance cases now fail compilation instead of silently running.
- **Migration compatibility metadata now survives HIR→MIR lowering** (`src/mir_lower.rs`, `src/bytecode.rs`) instead of being replaced with an empty `ActorMeta.migrations` payload.
- **Typed actor semantic identity now includes entity schema version and canonical migration topology/event surface** (`src/semantic_schema.rs`), so schema-evolution declarations participate in compatibility identity. Runtime execution of migration bodies and persisted snapshot/history schema-version fencing remain follow-up work; this entry does not claim RFC 0008 replay migration is complete.

### Direct runtime AOT actor dispatch — 2026-09-23
- **Runtime-owned AOT behaviors now call the stable native actor-entry ABI directly** (`src/runtime/mod.rs`, `src/aot/mod.rs`) instead of arming `AOT_DISPATCH`, invoking the generic behavior-table adapter, then reading the target back from thread-local state.
- **Common native actor payloads no longer allocate a temporary raw-word Vec**: 0–4 boxed values are packed into fixed stack storage before entering the ABI; larger arities retain the allocation-backed fallback.
- **Synchronous ask, mailbox-flush, scheduler, and recovery native-handler entry points share one dispatch boundary**, preventing runtime-owned AOT calls from depending on a separately armed TLS target.
- **Criterion now tracks one-argument and five-argument direct actor-entry dispatch separately** so the stack-packed common path and allocation-backed fallback remain measurable.

### Stable native actor entry ABI — 2026-09-23
- **AOT actor dispatch now crosses one versioned C-ABI boundary** (`src/native_abi.rs`, `src/aot/codegen.rs`, `src/aot/mod.rs`). Generated Cranelift wrappers validate ABI version and payload arity, load boxed arguments, and call the behavior's optimized internal native function. The runtime no longer selects an arity-specific Rust function type from message length.
- **Native actor entry status reserves explicit scheduler outcomes** (`Completed`, `Waiting`, `Yielded`, `Suspended`, `Faulted`) so continuation-aware preemption can be added without changing the runtime-facing calling convention. Mid-function AOT yielding is intentionally not enabled until continuation state can be preserved.

### Re-entrant JIT ownership boundary — 2026-09-23
- **JIT preparation and native execution are now distinct backend phases** (`src/backends/mod.rs`, `src/jit/mod.rs`), so compilation and Tier-2 promotion finish before native code may call back into the interpreter.
- **`VM::try_jit_execute` detaches the mutable JIT backend and raw-bit constant cache before native entry** (`src/vm.rs`). Re-entrant direct calls therefore see no VM-owned JIT backend to alias and execute nested frames in the interpreter.
- **JIT helpers no longer keep a borrowed constant-pool slice in thread-local state**; interned strings resolve through the active VM pointer plus an explicit module index (`src/jit/runtime.rs`).
- **Debug assertions pin the re-entry invariant**: direct calls require both the backend to be detached and the active module's JIT constant cache slot to be empty.

### Backend differential oracle hardening — 2026-09-22
- **WASM differential execution now fails closed after artifact emission** (`src/fuzz.rs`, `src/difffuzz.rs`). Restricted-profile rejection remains an expected compile-time skip, but malformed/invalid emitted WASM, instantiation failures, or a missing required `nulang_init` export are backend correctness failures. Differential campaigns now record WASM agreement coverage, and the `wasm-backend` test lane requires positive WASM participation so a silently-disabled backend cannot leave CI green.

### RFC 0008 migration purity enforcement — 2026-09-22
- **Entity migration bodies now fail compilation when they contain nondeterministic or externally visible operations** (`src/migration_purity.rs`, `src/effect_checker.rs`). The public effect-checking pipeline rejects direct or transitively hidden `perform`, spawn/send/ask/receive, actor migration, grain lookup, continuation resume, defer/errdefer, and extern/FFI calls; locally handling an effect does not launder it. Pure helpers and replay-stream `emit` remain allowed, and the existing conformance proof-of-gap now expects compilation failure.

### Last-use MIR ownership transfer — 2026-09-22
- **Single-definition heap-owning locals can now transfer ownership through their sole `Load` use** (`src/mir_codegen.rs`). The compiler proves the source has exactly one MIR definition and exactly one use, copies the value to the destination, then clears the dead source to `nil` without decrementing ORCA. Ownership proofs propagate through chains of such moves, allowing the final owner to be reclaimed at its true last use while ordinary multi-use copies retain the previous conservative behavior.

### Temporary concatenated-string reclamation — 2026-09-22
- **Non-folded string concatenations now participate in MIR ownership-based reclamation** (`src/mir_codegen.rs`). Because `SConcat` creates a fresh actor-heap string, the liveness planner can release its sole local ORCA reference immediately after the last safe use instead of retaining the temporary until actor teardown. Runtime semantics and the existing ORCA/store-barrier protocol are unchanged.

### Typed JIT native SSA across arithmetic, loops, and simple CFGs — 2026-09-22
- **The typed Cranelift JIT now keeps proven Int/Float values in native SSA form across arithmetic chains, simple loop backedges, and conservative forward-branch joins** (`src/jit/typed_compiler.rs`). It preserves Nulang's 48-bit integer wrap, nullable division/modulo behavior, NaN canonicalization, and runtime-helper fallbacks while avoiding repeated tag/unbox/register-file round trips. Per-block forward must-type analysis makes type facts CFG-derived rather than bytecode-emission-order-dependent. The implementation is the current-main replay of the independently tested #738→#768→#770→#771→#773→#774 stack.

### Candidate-only JIT hotness probing — 2026-09-22
- **Cold interpreted execution now probes JIT hotness only at candidate compiled-region entries** (`src/vm.rs`). The VM precomputes per-module candidates for execution/function/behavior entries, source-statement starts, branch targets/fallthroughs, and successors of compilation boundaries, avoiding JIT backend dispatch and hot-counter mutation at ordinary straight-line bytecode PCs without changing language semantics.

### Canonical compiler semantic identity — 2026-09-21
- **Compiler-owned `SemanticId` now derives from canonical backend-independent MIR plus typed actor-state schemas** (Experimental, `src/semantic_identity.rs`, `src/semantic_schema.rs`, `src/compiler_identity.rs`). The encoding alpha-normalizes compiler-generated IDs, excludes presentation/debug metadata and backend selection, includes executable/effect/authority/durable semantics, and folds dependency semantic identities deterministically. `ArtifactIdentityManifest` assembly now has a typed-program entry point that keeps exact `SourceId`, semantic identity, and backend-specific `ArtifactId` distinct without changing frozen NBC v1.

### Production host-authority boundary — 2026-09-20
- **Test effect handlers no longer exist in production runtime builds** (`src/runtime/mod.rs`, `src/runtime/callbacks.rs`). Mock effect interception is now `#[cfg(test)]` and crate-private, so actor-backed host effects in production cannot take the test-handler path before external-authority enforcement.
- **Actor-backed `Process.run` remains non-dispatched until a real process sandbox exists** (`src/runtime/callbacks.rs`, `src/stdlib.rs`). A regression test proves that even an actor holding an exact `Process::Run(...)` grant cannot turn that grant into host shell execution; docs now mark the existing `/bin/sh -c` implementation as trusted/standalone-only.

### Typed process host authority — 2026-09-20
- **`Process.run` uses a first-class typed host authority grant** (`src/authority.rs`, `src/authority_host.rs`, `src/runtime/callbacks.rs`). Actor-backed process execution now resolves to `AuthorityGrant::ProcessRun { command }` rather than the generic extension-authority fallback. The canonical `Process::Run(command)` token remains byte-for-byte compatible, grants remain exact-command only, and missing or empty command authority fails closed.


*Breaking changes require an accepted RFC and a deprecation cycle of at least
two major versions.*

### Actor-capable `.nbc` execution — 2026-09-22
- **Precompiled actor/workflow artifacts execute through the real Runtime**
  instead of standalone VM actor callbacks. Serialized modules carrying actor
  metadata now use the same spawn/send/state/scheduler path as source
  execution, while pure modules retain the lower-overhead standalone VM path.
  Regression coverage verifies message delivery after NBC round-trip and
  durable-store selection for persistent actors.

### Actor protocol rolling-upgrade compatibility — 2026-09-20
- **Directional structural compatibility** (Experimental, `src/protocol.rs`).
  A receiver may serve an older required protocol when it preserves every
  required compiler-owned behavior contract exactly; additive receiver
  behaviors are allowed. Parameter, return, effect, or capability changes are
  incompatible. V1 deliberately avoids implicit variance/default-field rules.

### Actor protocol schema registry — 2026-09-20
- **Trusted canonical schema registry** (Experimental, `src/protocol.rs`).
  `ProtocolRegistry` maps `ProtocolId` values to compiler-derived schemas so
  different digests can be compared using directional rolling-upgrade rules.
  Exact digest equality needs no lookup; different/unknown digests fail closed.
  Structurally identical source renames register idempotently because display
  names are intentionally excluded from protocol identity.

### Actor protocol pre-mailbox admission — 2026-09-20
- **Fail-closed protocol admission policy** (Experimental, `src/protocol.rs`).
  `admit_protocol` is a side-effect-free decision point intended to run before
  mailbox publication. `StrictCompatible` is the default: exact ids pass
  directly, proven additive receiver upgrades pass through the trusted schema
  registry, and incompatible/unknown/missing typed identities are rejected.
  `LegacyCompatible` is explicit migration mode and relaxes only a missing
  incoming required protocol identity; typed mismatches remain fail-closed.

### NUL0 required actor-protocol identity tail — 2026-09-20
- **Additive typed delivery metadata** (Experimental, `src/runtime/network.rs`,
  `src/runtime/distributed.rs`). Actor messages may carry the sender/client's
  required `ProtocolId` in a self-identifying `PRT0` trailing extension.
  Existing untyped send paths emit the historical NUL0-v1 payload unchanged;
  current readers accept messages without the tail and ignore unrelated future
  trailing extensions. The receiver's installed protocol remains local runtime
  metadata and is deliberately not trusted from the wire.

### JIT compiled-region dense slots — 2026-09-20
- **Dense compiled-region lookup** (Experimental, `src/jit/mod.rs`).
  JIT-compiled region pointers are now stored in per-module dense PC-indexed
  slots instead of an `FxHashMap<(module_idx, pc), ...>`. The interpreter's
  per-step compiled-region probe therefore uses bounds checks plus an
  `Option` load rather than hashing every still-interpreted instruction after
  the first region tiers up. Compiled-region count, module/PC isolation, and
  replacement semantics are covered by regression tests; tier thresholds and
  JIT ABI are unchanged.

### Typed actor protocol checking — 2026-09-20
- **Static protocol validation for known actor references** (Experimental,
  `src/actor_protocol.rs`, RFC 0023). Actor `send`/`ask` calls whose receiver
  resolves statically to an actor declaration now reject unknown behaviors and
  wrong arity, constrain behavior arguments through the existing HM checker,
  and propagate conservatively known `ask` return types. Dynamic/opaque actor
  references retain the previous compatibility behavior. The implementation is
  a compiler pre-pass integrated directly into `TypeChecker::check_module`; it
  does not alter runtime dispatch, persistence, or wire formats.
- **Structural `ActorRef[P]` protocols** (Experimental). Public/generic actor
  APIs can require a behavior record such as
  `ActorRef[{ get: () -> Int, add: Int -> Unit }]`. Concrete actors advertise
  declared behavior signatures through the existing `Type::Actor.behavior`
  slot; concrete-to-`ActorRef` unification permits extra concrete behaviors
  while requiring every requested behavior/signature. Calls through
  `ActorRef[P]` are checked directly from `P`. The type is compile-time-only
  and does not change runtime actor representation or stable formats.
- **Directional ActorRef attenuation** (Experimental). Already-abstract
  `ActorRef<P>` values may flow to narrower `ActorRef<Q>` requirements when
  every required behavior/signature is present. Widening to claim missing
  behaviors is rejected. The check is applied at value-to-expected-type
  boundaries without making general HM unification asymmetric.
- **Compiler-owned protocol fingerprints** (Experimental, `src/protocol.rs`).
  `ProtocolSchema::from_actor_type` derives structural protocol identity from
  the typechecker's canonical actor behavior record. Full behavior signatures
  include parameter packs, return types, effects, and capabilities; unresolved
  or open contracts fail closed. Protocol type hashes now use the canonical
  content encoding rather than information-erasing NTIR.

### Compiler-owned host effect ABI — 2026-09-20
- **Built-in host effects now lower through a versioned compiler-owned contract**
  (Experimental, `src/host_effect_abi.rs`, `spec/host-effects/v0alpha1.json`,
  `src/mir_wasm.rs`). The compiler defines canonical operation identity,
  deterministic request shape, response projection, minimum checked authority,
  and replay classification for platform-provided effects. WASM lowering emits
  canonical versioned host-operation identifiers for known operations instead
  of requiring the host to reconstruct Nulang semantics from dotted source
  spellings such as `Storage.write`. Unknown/custom effects retain the legacy
  compatibility path while the experimental ABI rolls out.

### Actor dispatch soundness — 2026-09-20
- **Fail-closed behavior-name resolution** (Stable runtime correction). Actors
  with a declared native or bytecode behavior surface reject unknown names
  across local, cross-shard, and remote delivery; an unknown name can never
  alias a real behavior id 0 handler. Metadata-free low-level actors created
  directly through `Runtime::spawn_actor` retain raw mailbox admission through
  inert id 0 for Rust-embedder/runtime compatibility; by definition those
  actors have no handler at id 0, so this compatibility path cannot execute
  user code. Name resolution remains on the owning runtime/shard, fetched or
  hot-reloaded code must still declare the requested behavior, invalid
  synchronous numeric asks fail explicitly, and a genuinely declared behavior
  id 0 remains valid.

### RESP-compatible cache kernel — 2026-09-19
- **Packed shard-local cache substrate and borrowed RESP parser** (Experimental,
  `src/runtime/cache.rs`, `src/runtime/resp.rs`). Cache entries bypass actor
  mailboxes, the VM heap, and ORCA: small values inline, larger keys/values use
  reusable size-class arena blocks, the index is contiguous open addressing,
  TTL references are generation-fenced, and routing preserves Redis Cluster's
  16,384 logical slots and hash tags. RESP2 command frames are parsed into
  borrowed slices without allocating an argument vector. Criterion coverage
  tracks local GET/SET churn, arena reuse, and slot hashing.
- **Initial RESP command execution layer** (Experimental,
  `src/runtime/resp_cache.rs`). PING/GET/SET/DEL/EXISTS/INCR/EXPIRE/TTL/MGET/MSET
  execute directly against the shard-local cache. SET supports EX/PX, INCR
  preserves TTL while promoting numeric byte strings to the packed integer
  representation, and multi-key operations reject CROSSSLOT before mutation.
- **Epoch-fenced Redis-slot placement table** (Experimental,
  `src/runtime/cache_routing.rs`). All 16,384 logical slots resolve by direct
  indexed lookup to a physical node/shard owner. Placement changes validate the
  complete range batch before mutation and reject stale epochs or overlapping
  assignments, keeping topology coordination off the GET/SET hot path.
- **Cache-specific local/remote dispatch boundary** (Experimental,
  `src/runtime/cache_dispatch.rs`). Same-shard commands execute directly on
  the owning `CacheStore`; other local shards use bounded request/reply queues
  with explicit backpressure, while remote ownership produces a transport
  handoff tagged with slot and placement epoch. RESP frames are copied only
  when crossing a shard or node boundary.
- **Ordered RESP connection pipeline** (Experimental,
  `src/runtime/cache_pipeline.rs`). Cross-shard and remote completions may
  arrive out of order, but responses are buffered behind a bounded
  per-connection sequencer and emitted only as the longest contiguous completed
  prefix. Direct responses stay immediate when no earlier async request is
  pending; pipeline saturation is explicit backpressure.
- **RESP pipeline retained-byte high-water mark** (Experimental,
  `src/runtime/cache_pipeline.rs`). Deferred direct and completed local/remote
  responses now contribute to a per-connection byte budget in addition to the
  pending-entry limit. Crossing the byte high-water mark backpressures further
  submissions/completions until ordered draining releases retained bytes.
- **Redis Cluster MOVED redirect mode** (Experimental,
  `src/runtime/cache_cluster.rs`, `src/runtime/cache_dispatch.rs`). Physical
  cache owners can advertise preformatted RESP endpoints. Redirect mode sends
  `MOVED` immediately for keyed commands received by a non-owning shard or
  node, while transparent mode retains internal queue/transport routing.
  Missing endpoint metadata fails closed rather than silently proxying.
- **Redis Cluster topology discovery and compact default placement**
  (Experimental, `src/runtime/cache_cluster.rs`,
  `src/runtime/cache_routing.rs`). `CLUSTER KEYSLOT`, `CLUSTER SHARDS`,
  and legacy `CLUSTER SLOTS` are served from the routing snapshot without
  entering CacheStore. Default local ownership now uses balanced contiguous
  slot ranges instead of modulo striping, keeping discovery payloads compact
  while CRC16 preserves expected key balance.
- **Dedicated per-shard RESP reactor** (Experimental, optional
  `cache-server` feature, `src/runtime/cache_server.rs`). Mio readiness
  polling keeps each physical shard's listener, connections, CacheStore,
  expiration work, and RESP pipelines on one thread, independent of the actor
  scheduler. Redirect mode is required so normal client traffic reaches the
  owning shard directly. Cross-shard inbox activity and shutdown wake blocked
  reactors through Mio Waker, while bounded connection/input/output/pipeline
  limits provide explicit resource backpressure.

### Progressive capability diagnostics — 2026-09-19
- **Actor-send capability errors now explain the isolation rule and the safe repair** (`src/effect_checker.rs`, `src/types.rs`). Local `ref`/`trn`/`box` send failures state why actor-local aliasing or borrowing cannot cross an actor boundary; remote-send failures explain the serialization boundary and point users toward `val`, `tag`, or serializable `linear` data. `iso` use-after-move guidance now correctly tells callers to stop using the moved binding or create an immutable snapshot before transfer instead of suggesting a misleading pre-move `consume`.

### C embedding handle and function dispatch correctness — 2026-09-18
- **Public module handles now resolve through the runtime handle table before
  accessing deduplicated compiled modules** (`src/ffi/c_api.rs`). Repeated
  compilation of identical source can therefore use fresh public handles
  consistently for execution, named calls, module string interning, and
  returned-string stabilization.
- **Named C API function calls now execute from the function's actual bytecode
  offset instead of its function-table slot** (`src/bytecode.rs`,
  `src/ffi/c_api.rs`). Non-first top-level functions no longer risk starting
  execution at an unrelated bytecode PC.
### Fabric confirmed-removal automatic failover — 2026-09-18
- **Automatic ownership transition after confirmed leader removal**
  (Experimental, `src/runtime/fabric_stream_epoch.rs`,
  `src/runtime/distribution.rs`). Confirmed removed nodes are queued until
  Runtime regains cluster/transport ownership, then durable stream policies are
  scanned. A stream transitions automatically only when surviving old replicas
  still satisfy the old majority, reduced placement contains exactly those old
  survivors, and the local node is the deterministic candidate. Insufficient
  quorum or placement requiring a new replica fails closed. Candidate prepare
  traffic retries on the logical clock at 500ms/1s/2s/... up to 30s so
  staggered removal confirmation cannot strand an otherwise safe transition.
  Deterministic tests cover positive-goodbye automatic RF3->RF2 failover and
  delayed peer removal followed by retry.

### Fabric stable installed placement — 2026-09-18
- **Durable policy is authoritative after stream bootstrap** (Experimental,
  `src/runtime/fabric_stream_cluster.rs`). Established stream append, retry,
  crash recovery, application ACK validation, committed catch-up, replica
  application and commit propagation now derive leader/replica/fingerprint
  state from the installed `replication_policy.json` rather than recomputing
  rendezvous over the entire current cluster. Unrelated node joins and rejoins
  therefore cannot implicitly rebalance a live stream or invalidate current
  quorum traffic; membership still controls reachability and explicit epoch
  transitions remain the only ownership-change path. Epoch-1 follower bootstrap
  continues to use current rendezvous when no local policy exists, leaving a
  documented first-contact race for a future explicit policy-bootstrap message.

### Fabric automatic failover reconciliation — 2026-09-18
- **Bounded push/pull repair during confirmed-removal failover** (Experimental,
  `src/runtime/fabric_stream_epoch.rs`). The automatic failover logical-clock
  scheduler now inspects durable transition votes before retrying prepare: it
  pushes a proposal-scoped suffix to lagging proposed replicas, pulls from an
  ahead survivor when the deterministic candidate is behind, and starts a
  strictly higher term after a pull changes the proposal-bound candidate tail.
  Each retry performs at most one 256-record reconciliation action and retains
  the existing 500ms -> 1s -> 2s exponential backoff capped at 30s.
  Deterministic coverage verifies both candidate-ahead and candidate-behind
  failover complete without manual repair API calls.

### Fabric epoch candidate reconciliation — 2026-09-18
- **Proposal-scoped pull from an ahead surviving replica** (Experimental,
  `src/runtime/fabric_stream_epoch.rs`, `src/runtime/distributed.rs`).
  A prospective leader that is behind another proposed survivor can now request
  a bounded exact durable suffix under the active proposal. The source validates
  old policy, proposed placement, requester identity and promise fencing; the
  candidate validates the recorded rejected-vote tail and exact next sequence
  before appending. Because pulling changes the proposal-bound candidate tail,
  the old proposal is never finalized: the caller starts a strictly higher
  election term whose hash binds the reconciled tail. Deterministic coverage
  exercises installed epoch 1 -> rejected term 2 -> pull sequence 2 -> successful
  term 3 RF=2 transition.

### Fabric epoch voter repair — 2026-09-18
- **Proposal-scoped repair for lagging transition voters** (Experimental,
  `src/runtime/fabric_stream_epoch.rs`, `src/runtime/distributed.rs`).
  A prospective leader can now send a bounded exact suffix to a rejected
  new-policy voter whose durable tail is behind the proposal tail, without
  reopening normal traffic from the fenced old epoch. Repair batches validate
  the active proposal and old durable policy, are idempotent across duplicate
  delivery, append only the missing exact-sequence suffix, and immediately
  re-evaluate/send the voter's proposal vote. Multi-round repair advances via
  updated rejected-tail votes. Replicas ahead of the candidate are reported but
  left untouched pending a separate pull/reconciliation protocol.

### Fabric quorum-backed epoch transition — 2026-09-18
- **Durable prepare/vote/commit ownership transition** (Experimental,
  `src/runtime/fabric_stream_epoch.rs`, `src/runtime/fabric_stream.rs`,
  `src/runtime/distributed.rs`). Existing replicas can now move a stream from
  epoch N to N+1 after an old-policy majority fsyncs a single-proposal promise.
  A higher promise immediately fences normal traffic from the old epoch.
  Affirmative voters must hold the candidate's exact durable tail, every new
  replica must be an affirmative old-policy voter, and finalization promotes
  that majority-shared tail to the new committed boundary. Finalized transition
  state is restart-resumable, old pending tickets are retired, and prepare,
  vote, and commit messages reuse reserved NUL0-v1 ActorMessage behaviors.
  Higher election terms may supersede an abandoned lower proposal without
  requiring the old durable policy to advance first, preventing a stale vote
  from permanently wedging the stream. The first version supports
  shrink/leadership transition within the old replica set (for example RF3 ->
  RF2 after confirmed loss); adding a replacement replica and automatic
  failover remain follow-up work.

### Fabric stream epoch fencing — 2026-09-18
- **Durable replication policy + epoch-1 fencing** (Experimental,
  `src/runtime/fabric_stream.rs`, `src/runtime/fabric_stream_cluster.rs`,
  `src/runtime/distributed.rs`). Replicated streams now atomically persist
  leader, ordered replica set, replication factor, membership fingerprint and a
  non-zero epoch before the first replicated append. Pending intents, replica
  appends, application ACK/NACKs, quorum tickets and commit updates carry the
  epoch and must match both current deterministic placement and durable policy.
  Existing durable history without policy fails closed instead of inferring
  ownership from current membership. Additive wire fields default to epoch 1
  for compatibility with the preceding experimental stack; epoch 0 is rejected.
  No epoch transition or automatic failover is enabled yet.

### Fabric automatic quorum retry — 2026-09-18
- **Logical-clock pending replication retry** (Experimental,
  `src/runtime/fabric_stream_cluster.rs`, `src/runtime/distribution.rs`).
  Pending uncommitted stream sequences now retry from the runtime network loop
  after 500 ms, then with exponential 1s/2s/4s backoff capped at 30 seconds.
  Scheduling uses `Runtime::now()`, preserving virtual-clock determinism in
  DST. Retries reuse exact-sequence idempotent replica application and never
  count transport dispatch as quorum durability. Commit removes the associated
  retry schedule immediately; recovered durable intents install an immediate
  schedule after ticket reconstruction. Majority-committed lagging-replica
  repair remains separately bounded by the catch-up API.

### Fabric committed-replica catch-up — 2026-09-18
- **Durable follower progress + committed-prefix repair** (Experimental,
  `src/runtime/fabric_stream.rs`, `src/runtime/fabric_stream_cluster.rs`,
  `src/runtime/distributed.rs`). Leaders now persist each follower's highest
  application-ACKed sequence, can replay a bounded set of missing
  quorum-committed records to a lagging replica, and propagate committed
  visibility through a reserved NUL0-v1-compatible system ActorMessage.
  Commit updates are sent only when durable ACK progress proves the follower
  already stores the committed prefix; followers validate current placement
  and local tail before advancing their own durable commit boundary. This
  repairs replicas after partitions without introducing automatic leader
  failover.

### Fabric stream crash recovery — 2026-09-18
- **Durable replication intent + explicit retry** (Experimental,
  `src/runtime/fabric_stream.rs`, `src/runtime/fabric_stream_cluster.rs`).
  Leaders now fsync a versioned replication intent before appending an
  uncommitted replicated sequence. Restart recovery reconciles intent with the
  committed boundary and exact local log, removes stale committed intents and
  orphan pre-append reservations, reconstructs pending quorum tickets with the
  leader self-ACK only, and fails closed if current placement differs from the
  persisted leader/fingerprint/replica set. Explicit retry redispatches exact
  pending sequences idempotently; an ACK arriving immediately after restart can
  trigger ticket reconstruction automatically. Commit cleanup persists the
  committed boundary before deleting intent, so crash ordering cannot promote
  local durability to quorum durability.

### Fabric stream quorum commit — 2026-09-17
- **Application-level replica ACK/NACK and quorum visibility** (Experimental,
  `src/runtime/fabric_stream_cluster.rs`, `src/runtime/distributed.rs`,
  `src/runtime/fabric_stream.rs`). Replicated appends now create leader-local
  pending tickets, count the leader's fsynced append as the first ACK, and
  require a majority of the configured replica set before advancing a durable
  contiguous commit index. Followers send a reserved application ACK/NACK only
  after exact-sequence durable application; transport ACKs are never counted as
  quorum durability. The committed boundary is persisted atomically and powers
  committed-only reads, while raw local reads may expose uncommitted tails.
  Duplicate ACKs are idempotent and pending ACKs are fenced to the current
  membership fingerprint. Pending tickets remain volatile across restart;
  uncommitted durable tails stay uncommitted until future retry/catch-up work.

### Fabric stream replica transport — 2026-09-17
- **NUL0-v1-compatible Fabric stream replication transport** (Experimental,
  `src/runtime/fabric_stream_cluster.rs`, `src/runtime/distributed.rs`).
  Leader-produced replica envelopes can now be dispatched through the existing
  `Packet::ActorMessage` shape using reserved system actor 0 plus an internal
  behavior name; no packet discriminant or wire-version change is required.
  Receivers verify transport sender identity, envelope leader, placement, and
  exact-sequence durable application before accepting data. Duplicate network
  retry remains idempotent. Dispatch reporting distinguishes reachable sends
  from unavailable replicas. Transport ACKs are explicitly not treated as
  replica fsync/quorum ACKs; application-level quorum commit remains follow-up.

### Fabric stream replica placement — 2026-09-17
- **Deterministic Fabric stream ownership** (Experimental,
  `src/runtime/fabric_stream_cluster.rs`, `src/runtime/fabric_stream.rs`).
  Adds rendezvous-hash replica placement over the stable known-membership set,
  exact-sequence idempotent replica application, leader-produced replica
  envelopes, and stale-membership/leader/configuration rejection. Failed and
  suspicious nodes remain in placement until confirmed removed so transient
  partitions cannot silently elect a second writer. The current physical store
  remains partition 0 only; remote transport, quorum ACKs, automatic failover,
  and physical multi-partition logs remain follow-up work.

### Fabric durable stream storage — 2026-09-17
- **File-backed Fabric stream log** (Experimental, `src/runtime/fabric_stream.rs`).
  Adds a dedicated append-only segmented log for Fabric Streams rather than
  overloading actor journals. Records receive monotonic sequence numbers and a
  BLAKE3 integrity checksum; successful appends flush and `sync_data` before
  acknowledgement. Stream recovery verifies segment continuity/checksums and
  truncates only an incomplete final frame after a torn write. Persisted
  consumer cursors are monotonic, atomically replaced, and support replay from
  the first uncommitted sequence. New Runtime APIs open/create streams,
  append/read records, inspect stream metadata, and commit/read consumer
  cursors. Distributed replication, retention, ACK/NACK redelivery, DLQs, and
  deduplication remain follow-up work.

### Runtime backend parity — 2026-09-17
- **WASM guest-heap negation error parity** (`src/wasm_runtime.rs`,
  `src/mir_wasm.rs`): unary negation of a guest heap value now reports the
  same Nulang arithmetic type error as the interpreter instead of surfacing a
  generic Wasmtime trap. The fix preserves pointer-provenance hardening: a
  guest `TAG_PTR` remains a linear-memory offset and is never reconstructed as
  a process-local host pointer. A focused WASM regression test covers tuple
  negation, and the deterministic differential fuzzer exercises the same path.

### Added since 1.0.0-frozen — 2026-09-14 (web contract + capacity broker hardening)
- **Web request decoding fixes** (Experimental, `src/web/request_bindings.rs`,
  `src/web/bindings.rs`, `src/web/contracts.rs`, `src/web/dispatch.rs`).
  `percent_decode` no longer maps UTF-8 bytes to Latin-1 code points, so
  non-ASCII query/form/cookie values survive intact. Route handlers with
  `using` or typeclass-dictionary parameters, and handler parameters with
  neither a request binding nor a matching route parameter, are now rejected
  at contract compile time (serve refuses to start) instead of silently
  staging the closure value into a parameter register. An attached but
  incomplete binding plan for a handler that declares parameters now returns
  a 500-series error instead of falling back to the legacy zero-argument
  call; zero-parameter ambient-`Web.param` handlers keep the legacy path.
- **Capacity broker fetch deadline + concurrency** (Experimental,
  `crates/nulang-capacity/src/broker.rs`). `CapacityBroker::collect_snapshots`
  awaited each provider's `fetch_offers` sequentially with no deadline, so a
  hung endpoint stalled `rank`/`rank_at` forever and N provider latencies
  added instead of overlapping. Provider fetches now fan out concurrently
  (`futures::join_all`) and each is raced against
  `BrokerPolicy::fetch_timeout` (default 10s, runtime-agnostic via
  `futures-timer`); a timed-out provider is recorded as a retryable
  `ProviderErrorKind::Unavailable` and isolated, preserving the existing
  failure-isolation guarantee.
- **Path capture decoding + finite Float params** (Experimental,
  `src/web/runtime_bindings.rs`, `src/web/request_bindings.rs`). Request
  path segments are now percent-decoded at match time (split on raw `/`
  first, so an encoded `%2F` stays inside its segment; `+` stays literal
  per RFC 3986) and route literals are decoded at pattern-compile time,
  aligning captures with query/form/cookie decoding. Float-typed params
  now reject `NaN`/`inf` instead of passing non-finite values to
  handlers.

### Added since 1.0.0-frozen — 2026-09-13 (mobile runtime boundary)
- **Interpreter-only mobile runtime profile** (`Cargo.toml`, `src/runtime/`, `src/backends/`, `src/vm.rs`): native Cranelift/AOT code generation is now owned by the optional `native-codegen` feature while remaining enabled in default builds. The `mobile-runtime` profile excludes executable-code-generation and dynamic-loader dependencies, gates native backend wiring and benchmarks, and keeps Wasm support independently selectable. `scripts/check_mobile_runtime_profile.sh` provides the release gate for dependency-graph isolation and interpreter-only correctness.

### Runtime soundness — 2026-09-12
- **NaN-box pointer width safety** (`src/vm.rs`): `Value::ptr` now rejects host
  addresses that do not fit the 48-bit payload instead of silently masking high
  address bits and manufacturing a different pointer. Valid in-range pointers
  keep the existing representation and behavior.

### Added since 1.0.0-frozen — 2026-09-11 (backend parity + durable determinism)
- **Canonical behavior content hashing** (`src/types.rs`,
  `src/mir_codegen.rs`): the BLAKE3 content hash that gates
  remote-behavior verification (and hot-reload fetch) now covers the
  *full canonical signature* — every parameter type plus the return
  type — instead of a parameter count and a `format!("{:?}")` Debug
  string. The Debug string was non-canonical (record field order
  changed the hash even though record unification is
  order-insensitive) and the count-only hashing collided behaviors
  that differ only in parameter types. The new
  `types::write_canonical_type` encoding is explicit-tagged,
  length-prefixed, record-field-sorted, and effect-row-sorted; it
  deliberately preserves information NTIR erases (type variables,
  effect rows, Nil/Never distinction) because a content hash has no
  `mgu` backstop. Hash domain is separated (`NLBH\x02`) from NTIR and
  wire-frame BLAKE3 uses.
- **Continuation capture soundness** (`src/effect_checker.rs`): handler
  arms in `handle ... with` are now capability-analyzed — previously
  `CapabilityAnalyzer` walked only the handle body, so a linear value used
  in an arm *and* in the resumed body passed checking (a use-after-move
  across the dynamic `resume` boundary: the arm consumes before the body
  continues). Each arm is analyzed as an alternative path from the incoming
  consumption set (arm params shadow outer bindings as `Ref`), and every
  arm's consumptions are unioned into the body's continuation set. Arm-only
  uses now satisfy the exactly-once obligation; multi-arm handlers do not
  double-count across arms.
- **Durable-effect determinism gate** (`src/effect_checker.rs`): `workflow`
  step bodies (including saga compensations), the behavior bodies of
  `persistent` and `entity` actors, and entity `apply` handlers now reject
  ambient effects that
  are unsafe under crash re-drive at compile time: `Time.now*`, `Rand.*`,
  `Net.*`, `FS.*`, and stdio (`IO.print`/`IO.println`/`IO.read`). Recovery
  re-runs a suspended step from its start, so these would execute again with
  different results or duplicate side effects; persistent actors and entity
  apply handlers replay on recovery under the same rule. `Timer.sleep`
  (journaled and
  re-armed), performs intercepted by a user `handle`, and `LLM.ask`
  (re-run by design) remain allowed. Module-function calls from steps are
  followed transitively.
- **Backend parity fixes** (`src/aot/mod.rs`, `src/main.rs`,
  `src/wasm_runtime.rs`): the AOT perform helpers record `Unhandled effect`
  on the pending-error channel instead of silently yielding nil; `--backend
  wasm-run` prints the program result (previously discarded) and runs
  `IO.print` (the host ignored the guest's null-terminated-string
  contract); string results no longer print as raw `#Value(...)` after
  backend memory teardown; `--eval` no longer falls through to piped-stdin
  script execution after evaluating.

### Added since 1.0.0-frozen — 2026-08-22 (vscode extension)
- **AOT backend error parity** (`src/aot/mod.rs`): the native AOT run path
  now surfaces interpreter-parity runtime errors (48-bit overflow, type
  errors from `pow`/`neg` helpers) instead of silently returning a value.

- **VS Code extension 0.2.0 — language server client** (`editors/vscode/`).
  The extension now activates `nulang --lsp` over stdio and exposes the full
  server surface: diagnostics, hover, go-to-definition, references, document
  symbols, rename, signature help, formatting, semantic tokens, code actions,
  inlay hints, completion, code lens, and document links. New commands:
  **Nulang: Compile** (`--emit-nbc`), **Run**, **Type Check** (`--check`),
  **Restart Language Server**. New `nulang.path` setting (explicit setting >
  `NULANG_PATH` > `PATH`). Integration test suite drives a real VS Code
  instance against the real server (language registration, diagnostics on
  open, hover).
- **TextMate grammar extracted to `nulang-org/nulang-syntax`** — the grammar
  (`source.nulang`) now lives in its own repo (tagged `v0.1.0`) and is
  consumed by the extension as an npm dependency; single source of truth for
  GitHub linguist submission and other TextMate-compatible editors.
- **Publishing pipeline** — `.github/workflows/vscode-extension.yml` builds
  and packages the `.vsix` on PR/main, runs the integration tests, and
  publishes to the VS Code Marketplace and Open VSX on `ext-v*` tags
  (secrets: `VSCE_PAT`, `OVSX_TOKEN`).
- **LSP server stdout purity** (`src/main.rs`, `src/observability.rs`) —
  tracing now writes to stderr, never stdout. `nulang --lsp` previously
  interleaved tower-lsp's error logs into the JSON-RPC stdout stream,
  corrupting framing for every LSP client (any unimplemented request
  produced a non-framed `ERROR ...` line on stdout).
- **LSP: removed false `diagnosticProvider` advertisement**
  (`src/lsp/mod.rs`) — pull diagnostics (`textDocument/diagnostic`) are not
  implemented; advertising them made clients (VS Code's
  vscode-languageclient) send requests that failed with MethodNotFound and
  triggered the stdout corruption above. Diagnostics remain push-only via
  `publishDiagnostics`.

### Added since 1.0.0-frozen — 2026-08-22

- **RFC 0015 phase 1 — structured deprecation warnings**
  (`src/diagnostic.rs`, `src/types.rs`, `src/main.rs`). `catch`/`fail` emit
  W01xx warnings (ariadne-rendered, plain-text fallback) instead of being
  silently accepted; warnings never fail compilation unless `--deny-warnings`
  is passed. `docs/MIGRATION_RFC_0015.md` and `docs/ERROR_CODES.md` document
  the codes and migration path.

- **`--json` structured diagnostics** (experimental; `src/json_diagnostics.rs`,
  schema v1). `nulang --check --json`, `nula build --json`, and
  `nula test --json` emit machine-readable diagnostics (errors, warnings,
  spans with line/column) on stdout while progress stays on stderr; without
  the flag, human output is byte-identical. `tests/cli_json.rs` covers the
  schema.
- **Registry worker version ordering** (tooling): the registry worker now
  sorts package versions with proper semver comparison instead of
  lexicographic string sort, so `1.0.10` lists after `1.0.2`
  (`registry-worker/src/index.ts`).
- **Registry worker semver + quota hardening** (tooling): semver
  comparison moved to a dedicated `semver.ts` (numeric prerelease
  identifiers, ASCII alphanumeric, numeric < alphanumeric, fewer fields <
  more — fixes `0.10.0-alpha.10` < `alpha.9`); chunked PUTs are rejected
  with `411` when `QUOTA_HOOK_URL` is configured so `size_bytes` is always
  the real byte count; the Rust registry server sorts versions
  semver-aware via `package::resolver::parse_semver` (invalid keys last,
  deterministic). 15 new vitest unit/integration tests.
- **Registry seed packages** (experimental; `src/registry`, `src/package`,
  `packages/`). The `nula` package manager ships a set of seed packages
  (`packages/*`) that can be published to a registry and used as
  dependencies:
  - `nula registry seed` installs/registers the seed packages with the
    configured registry (`src/registry/seed.rs`).
  - Bare module imports (`import lib`) resolve against the package's own
    `src/` directory when not found next to the importing file
    (`src/resolver.rs`), so `tests/*.nula` can import the package's modules
    under `nula test`.
  - `--with` capability grants are honored in the `--emit-nbc` path
    (`src/main.rs`), matching `--check`/`--eval`.
  - Seed packages declare no capabilities and run under default-deny.

### Added since 1.0.0-frozen — 2026-08-21

- **Full-stack web framework** (experimental; `src/web`, `src/runtime`,
  `src/package`, `src/stdlib/web`). Adds language support, compiler pipeline,
  and runtime for web applications:
  - `signal name: Type = init` declarations for reactive state
    (`src/parser.rs`, `src/ast.rs`, `src/web/reactivity.rs`).
  - JSX/HTML expression parsing (`<tag attr={expr}>...</tag>`), desugared to
    `el("tag", attrs, children)` with `text("...")` nodes; reserved keywords
    may be used as tag/attribute names.
  - `@nulang/*` package namespace and module graph resolution
    (`src/web/modules.rs`, `src/web/ir.rs`, `src/package/manifest.rs`).
  - `nula build --web` IR generation with capability, middleware, route
    placement, and cloud-config extraction (`src/package/commands.rs`).
  - Server runtime with SSR, HTML host routing, redirects, and reactive signal
    hydration (`src/runtime/http_server.rs`, `src/runtime/callbacks.rs`).
  - Adaptive VM optimizer: cached frame/constant references and inlined hot
    frame opcodes (`Call`, `TailCall`, `Ret`, `RetVal`, `ClosureCall`) in
    `src/vm.rs`.
  - Web standard library modules (`src/stdlib/web/{host,html,realtime,types}.nula`),
    example apps (`examples/{docs-web,hello-web,chat-web}`), shared packages
    (`packages/nulang-auth`), and 18 conformance tests
    (`conformance/behavior/web_*`).
- **Windows x86_64 release binary** (tooling): the release workflow now
  builds `nulang-windows-x86_64.tar.gz` on `windows-latest`
  (`x86_64-pc-windows-msvc`). `build.rs` gates its libpython symlink
  workaround to `cfg(unix)` (the API does not exist on Windows; pyo3
  links the Python import lib directly there). No OpenSSL needed on
  Windows — `native-tls` uses SChannel. `src/main.rs` gates the
  `--bench` stdout/stderr fd redirection (`dup`/`dup2`/`/dev/null`) to
  `cfg(unix)` with a no-op fallback on Windows.
- **VM call-path performance work** (interpreter + JIT tiering):
  - Per-function register counts (`CodeModule.function_local_counts`,
    `src/bytecode.rs`, `src/mir_codegen.rs`): parallel to `function_table`,
    populated with `LOCAL_BASE + locals.len()`; `#[serde(default)]` keeps old
    `.nbc` artifacts deserializing unchanged.
  - `ClosureCall` now copies only the callee's register range instead of all
    256 caller registers (`src/vm.rs`); `Call` already copied only `argc`.
  - Step-limit check batched to every 64 steps instead of every step
    (`src/vm.rs`) — safety limit semantics unchanged (overshoot ≤63 steps).
  - JIT probe cache (`last_compiled_probe`, `src/jit/mod.rs`): skips the
    compiled-region HashMap lookup for sequential execution in hot loops.
  - Measured (release, x86_64): fib(30) 16.81s → 0.56s, call-chain
    (100k × 10-deep) 2.21s → 0.27s.

### Added since 1.0.0-frozen — 2026-08-19
- **Iso arena allocation** (experimental; `src/iso_arena.rs`): arena-backed
  allocation for iso data with qualifying-site analysis over the bytecode
  (may-pointer register sets), plus `alloc_arena`/`reset_arena`/
  `is_arena_ptr` hooks on `ActorVmCallbacks`. Arena objects are reclaimed
  wholesale at activation end.

- **RFC 0016 — Virtual Actor Auto-Hydration and Immutable Shared Object Store**
  (Experimental). Orleans-style virtual actors plus a Ray-style immutable
  object store for large `val` payloads:
  - `virtual entity Name(key: Type) { ... }` declares a grain type; messages
    to `Grain("Name", key)` hydrate the actor on demand
    (`src/parser.rs`, `src/ast.rs`, `src/typechecker.rs`,
    `src/runtime/grain.rs`, `src/runtime/mod.rs`).
  - `Runtime::resolve_or_hydrate_grain` loads snapshots, replays journals, and
    enqueues the grain; `Runtime::dehydrate_idle_grains` persists and
    hibernates idle grains; `Runtime::evict_hibernated_grains` reclaims
    memory while keeping grains addressable.
  - Built-in `Grain.ref`, `Grain.prewarm`, `Grain.pin`, `Grain.unpin` effects
    (`src/runtime/mod.rs`, `src/runtime/callbacks.rs`).
  - Cross-shard grain routing (`stable_id % shard_count`) with identity carried
    in `CrossShardMsg::DeliverMessage` so owner shards hydrate on first
    delivery (`src/runtime/mod.rs`, `src/runtime/distributed.rs`).
  - Per-shard immutable object store (`src/runtime/object_store.rs`) with
    `TAG_OBJECT` value representation and wire-protocol support for `ObjectRef`
    handles (`src/value_layout.rs`, `src/runtime/network.rs`).

### Added since 1.0.0-frozen — 2026-08-17 (perf/optimizations branch)

- **`StrBuilder` builtin effect** — mutable growable string buffer
  (`StrBuilder.new/push/to_string/len/reset`). Appends are amortized O(1) with
  capacity doubling, converting O(n²) text assembly (the `+` concat path) to
  O(n). Wrapped in `stdlib::string` (`builder`/`builder_push`/…). Measured
  ~6× faster than `+` at 30 KB, widening super-linearly. (Experimental)
- **`Map` builtin effect** — mutable open-addressed hash map
  (`Map.new/insert/get/remove/contains/size`). String keys compare by content;
  capacity doubles at 0.5 load; keys/values participate in ORCA reclamation.
  Replaces the O(n) linear-scan `std.map` for keyed workloads. (Experimental)
- **Per-send allocation removal** — `behavior_id_for` and distributed content-
  hash lookup no longer build a `format!(".{name}")` string per send.
- **Actor heap density** — default per-actor bump block 64 KiB → 16 KiB
  (~4× actor density, ≈64k actors/GB). Growth chaining unchanged.
- **Int `**` overflow consistency** — interpreter, JIT, and AOT now all wrap
  on 48-bit int-pow overflow (previously the interpreter wrapped while the
  JIT/AOT compiled helper `nulang_pow` returned `nil` + recorded an arithmetic
  error). The compiled helper now mirrors the interpreter's `step_ipow`.
  Also fixed the AOT unboxed-compilation hazard: `Pow` was missing from
  `is_all_int`'s nil-producing exclusion, so an all-`Int` function compiled
  unboxed, fell through the unboxed binop match to the tagged helper with raw
  operands, and returned `0` for any non-overflow pow (`3 ** 3` → 0). Pow is
  now excluded from unboxed mode; `3 ** 3` → 27 and `3 ** -1` → nil on all
  backends.
- **JIT-compiled direct calls** — hot regions now fold direct calls to
  provably-non-suspending, non-recursive callees and run them via a
  re-entrant helper on the interpreter frame stack, keeping the caller's
  compiled region resident (no per-call region re-entry). Acyclic call-heavy
  loops measured ~46% faster (debug). Recursive and effect-performing callees
  stay on the interpreter by static analysis (`may_suspend` +
  recursion-cycle gates). Foundation: `find_compilable_region_with_calls`,
  `compute_may_suspend`, `compute_recursive` in `src/jit/`.


### Added since 1.0.0-frozen — 2026-08-15
- **E0208 FFI boundary diagnostic** (`src/types.rs`, `src/diagnostic.rs`):
  capability-qualified types at the FFI boundary now report the new
  `E013`/`E0208` error code (`FfiBoundaryViolation`) with `--explain`
  support, replacing the generic error path (`docs/ERROR_CODES.md`).

- **Aether borrow-semantics features (P0–P5).** Six borrows from the
  Aether→Nulang comparison, landed together:
  - **Savina-style benchmark harness** (`src/benchmarks.rs`): counting,
    ping-pong, thread-ring, fork-join, and skynet patterns run on the real
    bytecode VM + actor `Runtime`, asserting correctness while reporting
    throughput and per-message latency.
  - **Resource-capability gate** (`--with=fs,net,os`, `src/effect_checker.rs`,
    `src/main.rs`): grants resource categories checked against the inferred
    effect row (`FS`→fs, `Net`→net, `Env`/`Process`/`System`/`FFI`/`DB`/
    `Python`→os); ungranted resource effects are rejected at compile time.
  - **`hide` / `seal except` scope directives** (`src/lexer.rs`,
    `src/parser.rs`, `src/types.rs`): `hide a, b { body }` and
    `seal except a, b { body }` deny name resolution inside `body`.
  - **`requires` / `ensures` contracts** (`src/parser.rs`,
    `src/typechecker.rs`, `hir`/`mir`): pre/postconditions desugar to a
    runtime `OpCode::Panic` on violation (new `Expr::Panic` /
    `hir::RValue::Panic` / `mir::RValue::Panic`), with `result` bound to the
    return value in `ensures`.
  - **`@derive(eq)` structural equality** (`src/parser.rs`): desugars to a
    `name_eq(a, b) -> Bool` field-comparison function (bare `==` on records
    remains pointer equality).
  - **spawn-near co-location** (`src/runtime/mod.rs`, `src/runtime/spawn.rs`):
    `Runtime::spawn_actor_near(near_id, init)` places a child on the same
    shard as `near_id`, preserving the `actor_id % shard_count` invariant.


### Added since 1.0.0-frozen — 2026-08-14 (docs-truth sweep)

- **RFC 0011 — split-brain resolver (`static-quorum`)** (Experimental,
  `src/runtime/cluster.rs`). `SplitBrainResolver` trait +
  `StaticQuorumResolver` down a node that falls below configured quorum;
  `Failed`-peer probing self-heals a clean partition without external
  rejoin. Down-self + probe re-join covered by DST/chaos scenarios.
  Commits `5a0b641`, `1498cc7` (2026-08-13).
- **RFC 0012 — cross-node link/monitor supervision** (Stable,
  `src/runtime/supervision.rs`). `RemoteLinkRegistry`/
  `RemoteMonitorRegistry` track cross-node watchers; `Packet::Link`/
  `Monitor`/`Down` wire types propagate link/`DOWN` across nodes.
  Commit `0ab2c42` (2026-08-04).
- **Tombstone GC for `ORSet`/`AWORSet`/`RGA`** (Stable,
  `src/runtime/crdt_manager.rs`). Causal-stability watermark
  (`gc_stable_tombstones`) reclaims `removed` sets and RGA tombstones once
  every healthy replica has observed them. Commit `492cd72` (2026-08-08).
- **OpenTelemetry observability + `--metrics-port`** (Experimental,
  `src/observability.rs`, `src/main.rs`). `otel` cargo feature +
  `init_tracing`; `--metrics-port` Prometheus-format server exports
  `GcStats`/`SchedulerStats`/`ResolverStats`/mailbox depths. Commits
  `5d15857` (2026-08-08), `7592b72` (2026-08-13).
- **Runtime observability dashboard demo** (Experimental,
  `deploy/observability/`). Off-the-shelf Grafana pointed at the
  `--metrics-port` Prometheus exporter — `docker-compose.yml` (Prometheus
  + Grafana), a scrape config, provisioned datasource + dashboard
  provider, and a default 9-panel `nulang-runtime.json` dashboard
  (live-actor/DLQ/mailbox gauges + scheduler/GC/resolver counters). No
  bespoke backend, per PLAN.md D18 (2026-08-15).
- **Op-based CRDT replication** (Stable, `src/runtime/crdt_manager.rs`,
  `network.rs`). `Packet::CrdtOp` ships individual `CrdtOp`s alongside
  `CrdtDeltaSync` (lowest-bandwidth sync path); `CrdtManager::apply_op`
  merges inbound ops. Commit `f97b28d` (2026-08-04).
- **`Crdt.*` effect module + per-type operation-set enforcement** (Stable,
  `src/runtime/crdt_manager.rs`, `src/runtime/mod.rs`, `src/stdlib.rs`).
  `perform Crdt.increment/decrement/add/remove/set/read` is the `.nula`-level
  mutation path for `state crdt` fields, validated per type by
  `CrdtManager::apply_field_op` (e.g. `decrement` on a `gcounter` is a
  nil no-op); a raw `self.field = expr` assignment to a crdt field is
  ignored so it cannot orphan `state_data` from the replicated entry.
  The standalone runtime initializes `crdt_manager` eagerly, so `state
  crdt` fields register without distribution. Conformance cases in
  `conformance/behavior/crdt_*.nula` (2026-08-15).
- **Durable-store hardening** (Stable, `src/runtime/persistence.rs`).
  `LibsqlStore` applies `PRAGMA journal_mode=WAL` + operator-configurable
  `PRAGMA synchronous`; `crdt_snapshot` column round-trips save/load;
  `JsonFileStore` fsyncs journal/workflow appends. Commit `42d879d`
  (2026-08-03).
- **Supervisor restart fixes** (Stable, `src/runtime/supervisor.rs`).
  `rebuild_child` recreates the `Supervisor` struct so a nested supervisor
  keeps supervising after restart; `restart_all`/`restart_from` check each
  sibling's `should_restart` (per-sibling rate limit). Commit `22a56c7`
  (2026-08-03).

### Added since 1.0.0-frozen — 2026-08-14

- **`let rec f(x) = ... in ...` works at module level.** Recursive local
  bindings already parsed in expression position; module-level entry
  failed because `parse_module_let` hit the parameter list ("Expected =")
  with the parser already past the `let` token, blocking the expression
  fallback. `parse_module_let` now rewinds to `let` when the name is
  followed by `(`. Pinned by parser + integration tests (PLAN doc-pass
  gap 3 closed).
- **`type X = <full type>` accepts any alias body.** `type Buffer =
  [Int]`, `type T = Int`, `type F = (Int) -> Int`, `type R = &ref Int`
  now parse as aliases (previously "Expected variant name, found [");
  variants (`Some(T) | None`) and records are unchanged. Primitive type
  names lex as `UpperIdent`, so they are routed to the alias path too
  (PLAN doc-pass gap 5 closed). SPEC2 §4.5.1's stale bare-row shorthand
  prose removed — effect rows require braces; `! Type` is the typed-error
  surface (PLAN doc-pass gap 4 closed, doc side).

- **Parameter-level LinearIso must-use verified end-to-end.** 5 new
  conformance cases (cap_30–34) prove exactly-once enforcement for
  `lineariso` function and behavior parameters through the compiled
  binary: single use ok, double use rejected, never used rejected,
  explicit `consume x` discharge ok, behavior-param consume ok.
  Conformance suite: 305/305.

- **Parser fix: `Nil`-led sum types.** The gap-5 type-declaration
  routing sent `Nil` (a primitive type name) to the alias path,
  breaking `type Stream[T] = Nil | Cons(...)` — `Nil` is the canonical
  empty variant of a sum type, not a degenerate alias body. New
  `type_decl_body_is_alias` exempts it; pinned by a parser unit test
  and the generics_07/typeclass_08 conformance cases.

- **Conformance contract updates:** generics_08's stderr assertion no
  longer depends on internal fresh-type-var numbering; workflow_09/11
  expect the deliberate post-2d56e33 contract (failing saga steps
  surface a diagnostic and exit nonzero, compensation trace unchanged).

- **LSP protocol-level integration tests.** 6 tests drive the full
  JSON-RPC dispatch path (`tower_lsp::LspService` with real `Request`
  objects — the same service the stdio server runs), closing the
  "no protocol-level integration tests" gap: initialize capability
  round-trip, publishDiagnostics pushed on didOpen/didChange (empty for
  well-formed docs, parse-error diagnostics for broken ones), hover
  signature, completion keywords, documentSymbol outline, and the
  shutdown/exit lifecycle (requests after exit fail with ExitedError).
  New direct deps `futures`/`tower-service` (both already in the
  lockfile) behind the `lsp` feature.

- **Message-reorder DST scenario.** `NetworkTransport` gains
  `set_reorder`/`flush_held` (default no-ops); the deterministic
  transport delivers consecutive packets to a peer swapped (bounded
  adjacent reorder — nothing lost or duplicated). New 25-seed sweep:
  three nodes form the cluster under reordered heartbeats/gossip/acks,
  a 30-message remote burst delivers exactly 30 (AtMostOnce), and
  GCounter replicas converge under reordered delta sync.

- **GC-during-send DST scenario.** The deterministic scheduler now
  pumps GC on the production cadence (deferred frees mid-run,
  foreign-ref decrements + deferred retry at quiescence) — the DST path
  previously never applied `process_gc_ops`, so heap-churn scenarios
  could not run. New 60-seed sweep: nested heap-array trees sent across
  actors with in-flight foreign bumps, receiver holds, deferred frees,
  and seed-permuted GC interleavings; every seed delivers intact
  contents with exactly the held set of live objects (no premature
  free, no leak).

- **Node-crash DST scenario.** `DeterministicCluster::crash_node`/
  `restart_node` model a hard crash + fresh-node restart (skipped from
  the pump, links cut, Runtime replaced with the same node id). New
  20-seed sweep: survivors mark the crashed node `Failed` through the
  real virtual-clock failure detector, the restarted node rejoins
  through a survivor, the cluster reconverges, and a remote message
  delivers to an actor on the restarted node — the seed-sweepable,
  sleep-free counterpart of the real-TCP crash/rejoin test.

- **CRDT-sync-race DST scenario.** `DeterministicCluster` now drives
  `rt.sync_crdts()` per round (the harness models a Rust embedder — CRDT
  replication stays an embedder API per SPEC2 §12.5, deliberately not
  auto-driven by the production loop). New 40-seed sweep: a GCounter
  minted on node A must appear on node B via the round-1 full-state
  sync, both nodes increment local replicas under seed-permuted
  interleavings, and both replicas converge to the summed total on
  every seed (no lost update).

- **DST seed sweeps are env-scalable; nightly 10⁴-seed job wired.**
  `src/dst.rs::dst_seed_count` reads `NULANG_DST_SEEDS` (defaults:
  2000 single-node, 50 cluster, 30 cross-shard in-suite).
  `.github/workflows/dst-nightly.yml` runs the sweeps at 10⁴ seeds on a
  nightly schedule + manual dispatch, failing loudly on any invariant
  violation (quiescence, AtMostOnce delivery, cluster convergence) —
  the PLAN.md Phase 1 bullet 2 "10⁴-seeds-per-commit" deliverable.

- **Cluster/network determinism (DST).** The deterministic harness now
  drives multi-node clusters of real `Runtime`s with no wall-clock reads
  affecting state: `Runtime::enable_distribution_with_transport` accepts
  any transport (the in-memory `DeterministicNetworkTransport` for tests);
  `ClusterState::set_rng` seeds gossip/repair picks; the deterministic
  scheduler drains cross-shard channels and takes a caller-owned RNG
  (`run_scheduler_deterministic_with_rng`); heartbeat wire timestamps
  come from the virtual clock when one is installed. `DeterministicCluster`
  (test-gated `src/runtime/cluster_dst.rs`) pumps N nodes with lockstep
  virtual clocks and one seed-permuted node order. New tests: same-seed
  bit-reproducible evolution, 50-seed remote AtMostOnce delivery sweep,
  3-node partition→Failed→heal→deliver through the real failure detector,
  30-seed cross-shard delivery sweep. PLAN.md Phase 1 bullet 2 (DST)
  cluster/network determinism closed.

- **Value-level capability constructors for every reference capability.**
  `&cap expr` now constructs a reference with the requested capability for
  all eight capabilities (`&iso`, `&trn`, `&val`, `&box`, `&tag`,
  `&ref`, `&lineariso`, `&linear`); bare `&expr` remains `&ref`
  (backward compatible). Previously `&expr` always produced a `ref`
  reference while `&iso T`/`&val T`/`&trn T`/`&box T` were accepted in
  annotations only — the capability system's biggest missing surface
  (SPEC2 §3.9, PLAN.md "Gaps found by the doc pass" item 1). Semantics:
  the unique constructors (`&lineariso`, `&linear`, `&iso`, `&trn`) move a
  bare-variable operand exactly like `consume x` — a second `&iso x` on the
  same binding is a capability error — while the shared constructors
  (`&ref`, `&val`, `&box`, `&tag`) alias without consuming. Capabilities
  are compile-time only, so every constructor erases to a plain value move
  at runtime (`OpCode::Move`). The formatter now prints `&cap` (previously
  every `&`-expression formatted as `ref`, breaking round-trips). Pinned by
  parser/analyzer/integration tests and differential-corpus entries.

### Added since 1.0.0-frozen — 2026-08-13

- **`lineariso`/`linear` capability annotations now parse.** The lexer emits
  dedicated `LinearIso`/`Linear` tokens, but `parse_capability` (the `:cap`
  annotation path, `src/parser.rs`) only matched them as identifiers, so
  `:cap lineariso` and `:cap linear` always failed to parse. Fixed by
  matching the dedicated tokens directly; pinned by a Rust regression test
  and 8 conformance cases. (The parameter-capability path had the correct
  match all along.)
- **Conformance suite reached 300 behavior cases** (Phase 1 acceptance
  criterion). `conformance/run.py` is green 300/300, including two new
  cases pinning the capability downgrade lattice (`cap_22` iso→trn→ref,
  `cap_23` trn→val).
- **WASM effect-dispatch ABI: `nulang_dispatch` returns the effect-result
  length.** The host import is now `(i32,i32,i32,i32) -> i64` (bytes of the
  effect result written to the ring buffer; 0 = no result), mirroring
  `io_read`'s length-return contract so a guest lowering can read the
  result back from linear memory. Mirrors the pool host side in
  `wasmtime-actor-pool` and the parallel `wasmfx` backend. No compiler
  lowering emits the call yet — effects other than IO.print/println/read
  and `Array.length` are still rejected at compile time.

- **Single-argument `perform Timer.sleep(ms)` in a workflow step no longer
  hangs.** The step used to suspend forever (only the two-argument durable
  form `Timer.sleep(name, ms)` worked). The timer-wheel wake now resumes
  the suspended `PerformAsync` with a full VM resume, and the completion
  bookkeeping (step_index advance, `StepCompleted` event, checkpoint)
  runs exactly like the signal-wait/LLM resume paths. The resume
  distinguishes completion from re-suspension by the VM result, not
  `take_suspended_state` — that accessor returns the completed frame
  state after a normal finish, so a blind re-capture re-stalled the
  actor (the residual hang this fix closes). Pinned by
  `test_workflow_timer_sleep_single_arg_resumes`.
- **Constrained generic functions with typeclass bounds work on
  type-variable receivers.** `fn eq_check[T: Eq](a: T, b: T) -> Bool { a.eq(b) }`
  used to type-check and then crash at runtime ("Not a function: nil") —
  the dictionary transform only resolved literal receivers. The HIR now
  resolves the dictionary for `DictKind::Param` receivers and the call
  site passes the concrete dictionary argument. Pinned by
  `conformance/behavior/typeclass_06_constrained_generic_runtime_crash.nula`.
- **Recursive generic ADTs construct correctly, and generic type
  parameters are skolemized in the function body.** §7.8's
  `type Tree[T] = Leaf | Node((Tree[T], T, Tree[T]))` (and a second
  recursive shape) type-check their own constructor calls, and a body
  that pins its declared type parameter to a concrete type
  (`fn fresh[T]() -> T { 0 - 1 }`) is now rejected at the definition
  instead of failing later at a mismatched call site. Pinned by
  `conformance/behavior/generics_03/07/08_*.nula`.
- **`event_sourced` fields with non-trivial `apply` handlers survive
  crash + recovery.** `emit_event` persists the field's post-apply
  value (apply runs inline before the snapshot) and `recover_actor`
  restores it — recovery no longer reconstructs a bare event count that
  silently drops `apply`'s contributions. Pinned by
  `test_event_sourced_apply_handler_recovery`.
- **Prelude types are now usable in type annotations.** `Ok(42)` and
  `Some(x)` type-checked in every module, but `fn f(x: Option[Int])`
  failed to parse with "Unknown type name" — the prelude's type
  declarations are prepended to the AST only after the user module
  parses, so the parser never saw them. Every `Parser` now seeds the
  prelude's resolved `Option[T]`/`Result[Ok, Err]` into its
  imported-type cache (the same path `import stdlib::*` uses); local
  `type Option[T]` declarations still shadow. Pinned by
  `test_prelude_types_resolve_in_annotations` and
  `test_local_type_shadows_prelude_in_annotation`.
- **Doc-example verification is fully green and covers `///` doc
  comments.** The default `verify_doc_examples.sh` CI invocation was
  red: 16 docs-site blocks taught invalid syntax (pre-`then` `if`
  blocks; `Err(e)` on a prelude whose constructor is `Error(e)`;
  recursive ADT payloads written as bare `List[T]` variant args where
  the parser requires a tuple payload `Cons((T, List[T]))`; an
  unclosed fence in `index.mdx`; and `send x get(self)`, which is
  untypeable because a `ref` capability is not sendable — rewritten as
  `send self` from inside a behavior). All rewritten against the
  current compiler. The script now also verifies every ```` ```nulang
  ```` block inside `///` doc comments of `.nula` sources, pinned with
  a runnable round-trip example in `src/stdlib/json.nula`'s `parse`
  docs. Default run: 54 passed / 0 failed / 0 skipped.
- **A failing workflow step is no longer silent.** Previously a step
  error (e.g. a non-exhaustive match) produced no diagnostic at all —
  no stderr, exit 0 — only a difference in which compensations ran
  revealed it. The runtime now records a durable
  `WorkflowEvent::StepFailed` (with the step name and error message)
  alongside saga compensation, and the CLI prints
  `workflow step '<name>' failed: <error>` to stderr and exits nonzero.
  Pinned by `test_workflow_step_failure_is_recorded_and_surfaced`.
- **Saga compensation and workflow step dispatch no longer shift when a
  plain `actor` is declared before a `workflow` in the same module.**
  Compensation pairs now carry the step's absolute (whole-module)
  behavior index, and a workflow actor's `bytecode_offsets` are
  compressed to its own steps (local ids 0..step_count-1, matching
  `layout_workflow_behavior_table`) instead of the module's full list —
  previously the first step ran the preceding actor's first behavior and
  its compensation was patched onto the wrong behavior, silently. Pinned
  by `test_saga_compensation_ignores_non_workflow_actors`.
- **`spawn@node` references route cross-node by bare actor-ref value.**
  Actor-ref Values carry only a 48-bit id (no node), so a remote-spawn
  handle used to fall into the local mailbox path — messages were
  silently misdelivered/dropped and `ask remote` hardcoded the local
  node. The runtime now keeps a bare id → node reverse index
  (populated at remote spawn, on SpawnResponse, on wire sends, and on
  inbound messages for reply-by-ref), and `send`/`ask` on any known
  remote ref routes over the wire. Messages sent to a spawn@node
  placeholder before its SpawnResponse arrives are queued in wire form
  and flushed to the real actor id; the placeholder value keeps routing
  even after `take_spawn_response` consumes the response. Local actors
  win on id collision (`fresh_actor_id` starts at 1 on every node), and
  `RAsk` now accepts actor-ref targets and stages behavior args like the
  local `Ask` opcode (both were broken). Pinned by three cross-node TCP
  tests plus a strengthened RAsk unit test.
- **`send remote`/`ask remote` now fall back to local delivery
  single-node instead of silently dropping messages, and `ask remote`
  returns the callback's value.** The distribution wrapper resolves a
  remote address to local delivery when the node is local or the
  transport is unwired, and `RAsk` uses the same result-register
  convention as the local `Ask` opcode (previously a register-write
  mismatch returned the wrong value). Pinned by
  `test_distributed_remote_address_local_fallback` and the strengthened
  `test_distributed_callbacks_invoked` (which now asserts the RAsk
  result value). Cross-node routing of `spawn@node` references is the
  companion change above (2026-08-13); the node id is not carried in
  actor-ref values, so routing goes through the runtime's reverse
  index.

### Unchanged at 1.0.0-frozen

The following are classified Stable as of 1.0.0-frozen. They have not changed
in this version; they are recorded here to establish their tier.

- The full HM type system and inference rules (`src/typechecker.rs`).
- The effect-row system: closed/open rows, regions (`src/effect_checker.rs`).
- The capability lattice (`iso`/`trn`/`ref`/`val`/`box`/`tag`/`lineariso`)
  and subtyping (`src/effect_checker.rs`).
- The actor surface: `spawn`, `send`, `receive`, supervision
  (`src/runtime/`, `src/vm.rs`).
- ~~CRDT operations and merge semantics~~ — **correction (2026-08-02):**
  this was misclassified. `src/runtime/crdt.rs`/`crdt_reg.rs` implement a
  real, Rust-level-tested delta-sync CRDT protocol (`CrdtManager`, 8
  types), but it has no `.nula`-observable surface: no type-selector
  syntax, no `Crdt.*` effect module, and the `state crdt` field tag
  (`SPEC2.md` §9.10/§12.5) does not route through it — see those sections'
  implementation-status notes. Nothing Stable-tier is broken by this
  correction because there was never a language-level contract to keep;
  the Rust API itself remains internally stable, it just isn't a
  GOVERNANCE.md-tiered *language* surface until an RFC wires it up.

### Added since 1.0.0-frozen — 2026-07-29

- **RFC 0005/0007 — `entity` keyword and event sourcing.** `entity` desugars
  to `persistent actor` with `event_sourced` default state model. `events`
  and `apply` blocks for typed event declarations and automatic state
  mutation. `emit EventName(args)` type-checked against entity event
  declarations. `after ms => expr` standalone sugar. Entity events validated
  at compile time; unknown events produce type errors.
- **RFC 0008 — Migration contracts.** `version: N` and
  `migration from N to M { ... }` blocks parsed inside entity declarations.
  AST/HIR/bytecode metadata wired through pipeline. Migration state bodies
  and event-migration handlers are now type-checked.
- **RFC 0009 — Organization primitives.** `organization` keyword
  parsed and desugared to `entity` with durable defaults. `is_organization`
  flag tracked through AST → HIR → bytecode.
- **RFC 0003 Item 6 — Backend trait boundary.** `JitBackend`, `WasmBackend`,
  `CryptoProvider`, `ForeignInterop`, `HttpProvider` traits defined in
  `src/backends/mod.rs`. JIT and WASM wired behind traits.
- **MIR register spilling.** Functions with more locals than fit in the
  register file (238 usable registers) now spill excess locals into a
  frame-local `Vec<Value>` via `SpillLoad`/`SpillStore` opcodes (0xF5/0xF6).
  Fix (2026-07-24): replaced post-processing spill rewrite with inline
  SpillLoad/SpillStore emission during codegen, removing the 17-slot
  capacity limit entirely.  Round-robin temp register allocation (r12/r13/r14)
  prevents clobbering in multi-operand spilled reads.  Net -112 lines.
  Unblocks the self-hosting bootstrap compiler (RFC 0003 Item 3).
- **Self-hosting bootstrap: Stage 5 (closures with env capture).** The
  `bootstrap/compiler_core.nula` Pratt evaluator now supports `fn(x) => body`
  lambdas, function application `f(arg)`, and environment capture
  (`let a = 3 in (fn(x) => a + x)(5)` → 8).  Closure encoding: 30-bit flag
  with packed param-hash, body-start, and captured binding.  Out-of-band
  sentinel `1 << 40` distinguishes "no left operand" from value 0.
- ~~Formal semantics: all three Core theorems proved.~~ **correction
  (2026-08-02):** false as of today. This was true at this commit, but the
  very next commit (`ac9ef5d`, 2026-07-26 — Lean 4.16.0 compatibility fix)
  honestly disclosed in its own message that it reverted 9 theorem bodies
  to `sorry` (a custom recursor `weakening` depended on broke under the
  newer toolchain); no doc was ever updated to match. Current state: only
  `canonical_forms` is proved in `types.lean` — `progress`, `preservation`,
  and `type_soundness` (the three headline claims) are all `sorry`. The
  capability lattice proofs (`capabilities.lean`) genuinely are proved (5
  theorems); only `linear_at_most_once` there is `sorry`. `effects.lean`'s
  two theorems are vacuous `True` stubs, not proofs. See
  `spec/formal/README.md` for the corrected, per-theorem scope table.
- **Formal semantics: Core soundness chain re-proved (2026-08-14).**
  `types.lean`'s `progress`/`preservation`/`type_soundness` are machine-checked
  again (the 8 Core `sorry`s regressed by `ac9ef5d` were replaced with real
  proofs). The capability lattice laws, `cap_sendable`, and
  `discharge_sendable` are proved. Two items remain open:
  `linear_at_most_once` (`capabilities.lean`), which requires the split-context
  (input/output) refinement of `HasTypeCap` — the single-context statement is
  false (counterexample documented in-file) — and `effects.lean`'s two
  `effect_safety` theorems, which remain vacuous `True` stubs, not proofs.
  CI sorry-ratchet baseline lowered 9 → 1. See `spec/formal/README.md`.

- **RFC 0013 — Authenticated, encrypted transport (2026-08-05).**
  `TlsConfig` enum (`MutualTls`/`SelfSigned`/`PlaintextInsecure`) replaces
  the opt-in `Option<TlsConfig>`. MutualTLS nodes present certificates
  signed by a cluster CA, verify peer certificates, and derive node
  identity from the certificate's BLAKE3 fingerprint instead of the
  spoofable socket-address hash. `server_name` field for configurable
  TLS SNI. Short read timeout (50ms) with `WouldBlock` retry enables
  concurrent read/write over TLS connections, so heartbeats and gossip
  flow. Integration tests cover connection, cert mismatch rejection,
  plaintext-mTLS interop rejection, and two-node cluster convergence.
  NUL0 wire protocol unchanged (version 1). `src/runtime/network.rs`,
  `src/runtime/cluster.rs`, `src/runtime/tests.rs`.

- **Error handling syntax.** `catch expr => body`, `fail expr`
  (structured short-circuit return), and `T ! E` return-type syntax
  (`fn div(a: Int, b: Int) -> Int ! String`). Errors propagate through
  `?` operator — `expr?` is sugar for `catch expr => |e| fail e`.
  Desugaring, type inference, and codegen wired in `src/parser.rs`,
  `src/typechecker.rs`, `src/hir_lower.rs`, `src/mir_lower.rs`, and
  `src/mir_codegen.rs`.
- **Transport resilience.** `send remote` and `ask remote` keywords
  enforce network-sendable (`val`/`tag`) capability constraints at the
  call site. `ask remote actor behavior(args) timeout N` accepts an
  optional `timeout` clause for request-response with deadline semantics.
  Capability enforcement lives in `src/effect_checker.rs`; transport
  modifiers parsed in `src/parser.rs`.
- **RFC 0010 — 100-Year Language Architecture.** Documented design rationale
  for multi-century relevance. Deliverables implemented:
  - **LLM→Inference effect alias:** `perform LLM.ask(p)` and
    `perform Inference.ask(p)` are synonyms; both resolve to
    `Effect::Inference`. The `LLM.ask` surface is a deprecated alias
    (`src/effect_checker.rs`, `src/mir_lower.rs`, `src/runtime/mod.rs`,
    `src/stdlib.rs`).
  - **Keyword lifecycle governance:** `GOVERNANCE.md` §2a defines keyword
    introduction, reservation, deprecation, and removal rules.
  - **Keyword namespace cleanup:** Five formerly-reserved keywords
    (`where`, `priv`, `loop`, `node`, `subworkflow`) removed from the
    lexer and now lex as plain identifiers. `await` re-reserved (July
    2026) for future async/await support (`src/lexer.rs`).
  - **Keyword inventory documented** in `SPEC2.md` §Implementation Status
    and verified against the implementation.

- **AI façade removal (2026-08-02).** Deleted the `src/ai/` façade module
  (`mod.rs` re-exports + `runtime_impls.rs`) so the crate boundary is
  visible at every callsite. Core now imports directly through
  `use nulang_ai::…;`, never through `crate::ai::`. `AiRuntimeRegistry`
  (pipelines + debates) and `SupervisorTeamRegistry` moved from
  `src/runtime/{ai_registry,supervisor_registry}.rs` to
  `crates/nulang-ai/src/registry.rs`; `SupervisorTeamRegistry::run` gains
  a trait-generic signature (`R: SupervisorRuntime`) matching
  `AiRuntimeRegistry::run_pipeline`. Trait impls for `Runtime` move to
  `src/runtime/ai_impls.rs` where the orphan rule requires them. `LlmState`
  stays in `src/runtime/llm.rs` because it is executor infrastructure
  (persistent worker thread + channels polled by the scheduler), not a
  library type. Net effect: `src/ai/` no longer exists; core imports
  `nulang_ai::` directly; the two-crate split is explicit at every
  callsite. No behavior change.

- `ai-runtime` feature: the AI runtime — **pure types live in the `nulang-ai`
  workspace crate** (`crates/nulang-ai/`) with zero dependencies on the core
  language crate. Core imports them directly via `use nulang_ai::…;` behind
  `#[cfg(feature = "ai-runtime")]` — there is no façade module. All AI
  effects dispatch through the generic `PerformAsync` opcode (`0xC6`) with
  `effect_op` strings (`"Inference.ask"`, `"Pipeline.run"`, etc.). The
  monolithic AI opcode range (0x9D–0xC5: `LlmAsk`, `PipelineNew`…`DebateRun`)
  has been removed. Runtime integration lives in `src/runtime/ai_impls.rs`
  (trait impls for `Runtime`), `src/runtime/agent.rs` (agent LLM completion
  pipeline), and `src/runtime/llm.rs` (`LlmState` worker thread). Behind
  `--features ai-runtime` (enabled by default). `LLM.ask` is a deprecated
  alias for `Inference.ask` and emits a compiler warning (RFC 0010).
- `python` feature: PyO3 interop (`src/python/`). Behind `--features python`.
- `sqlite` feature: libsql/Turso persistence. Behind `--features sqlite`.
- `lsp` feature: the tower-lsp language server (`src/lsp/`). Behind
  `--features lsp`.
- `ai-runtime` feature: the AI runtime (`crates/nulang-ai/` workspace crate,
  imported directly through `use nulang_ai::…;` — no façade module) — LLM
  providers (OpenAI, Ollama), pipelines, debates, supervisor teams, memory
  subsystems, and usage tracking. Behind `--features ai-runtime` (enabled by
  default). **Changed in 1.0.0-frozen:** all AI effects now dispatch through
  the generic `PerformAsync` opcode (`0xC6`) with `effect_op` strings
  (`"Inference.ask"`, `"Pipeline.run"`, etc.). The dedicated `LlmAsk` opcode
  and the `PipelineNew`…`DebateRun` opcode range (0x9D–0xC5) have been
  removed. AI types live in the `nulang-ai` crate with zero core
  dependencies; the core `ActorVmCallbacks` trait no longer carries
  AI-specific methods. The `LLM` effect redirects to `Provider.ask` under
  the hood.
- AOT native backend (`src/aot/`), JIT tiering (`src/jit/`).

- **Stdlib modules.** Standard library modules provide reusable generic
  data structures and operations: `stdlib::core` (base utilities),
  `stdlib::list` (map/filter/fold/reverse), `stdlib::string`
  (split/join/trim/replace), `stdlib::set` (add/remove/contains/union/
  intersect), `stdlib::map` (insert/get/remove/keys/values), and
  `stdlib::http` (get/post request builders). Modules live under
  `src/stdlib/` and are resolved via `NULANG_STDLIB`, the executable-
  relative path, or the dev-fallback `src/stdlib/`.
- **Typeclass declarations (Phase 4).** `class` and `impl`
  keyword support: `class Eq[T] { fn eq(self: T, other: T) -> Bool }`
  declares a typeclass with optional superclasses (`class Ord[T]: Eq`).
  `impl Eq Int { fn eq(self: Int, other: Int) = self == other }` registers
  a concrete instance. Class/instance tables in `TypeChecker`
  (`src/typechecker.rs`). Typechecker integration (dictionary-passing
  transform): method calls on concrete types (`1.eq(2)`) resolve through
  the instance table and type-check against the impl dictionary; missing
  instances (`"hi".eq("there")` with no `impl Eq String`) produce
  compile-time errors. HIR lowering for runtime dictionary construction
  is implemented: `Decl::Impl` lowers to `hir::Decl::Constant`, producing
  a module-level function that evaluates to a record of method closures.
  Field access routing through the dictionary at call sites is
  implemented: method calls on concrete types (`1.eq(1)`) lower to
  dict-constant calls, field accesses, and method invocations at the
  HIR level, producing correct runtime results. Full end-to-end
  verified with integration tests.
- **RFC 0003 — Content identity and addressed code (revised).** The original
  single content-hash proposal is replaced by separate `SourceId`,
  `SemanticId`, `ArtifactId`, and exact executable `ArtifactDigest` roles,
  aligned with RFC 0019 semantic closure and RFC 0020 Behavior Manifests.
  `SourceId`/`SemanticId`/`ArtifactId` and canonical MIR semantic identity are
  implemented; general addressed-code registry/fetch remains Experimental.
- **`::` import resolution.** Module imports now support `::`-delimited
  paths: `import stdlib::set`, `import mypkg::utils::math`. The resolver
  (`src/resolver.rs`) maps `stdlib::*` prefixes to the standard library
  directory and general `::` paths to filesystem-relative module files.

### Added since 1.0.0-frozen — 2026-07-30
- **Triple-quoted strings and `\u{...}` escapes.** Triple-quoted multi-line strings (`\"\"\"...\"\"\"`) and `\u{...}` unicode escape sequences implemented. Triple-quoted strings support standard escapes; interpolation is unsupported. Surrogate and out-of-range code points are rejected with a `LexError`. Implementation: `src/lexer.rs`. (Stable)

- **`**` exponentiation operator.** Right-associative, precedence above `*`
  (Pratt level 13), tokenized as `Star2`. Wired through the full pipeline:
  lexer (`src/lexer.rs`), parser (Pratt `PREC_EXP`), typechecker, HIR
  lowering, and bytecode. `a ** b ** c` parses as `a ** (b ** c)`.
- **Structured error messages.** `NuError` enum in `src/types.rs` with
  per-variant `expected`/`found` fields, `ErrorCode` classification,
  automatic fix suggestions (`suggestion()`), and `format_rich()` for
  colorized multi-line diagnostics with source excerpts and carets.
  Constructor helpers (`type_mismatch`, `missing_effect`, etc.) produce
  rich errors with minimal boilerplate at each call site.
- **Language correctness fixes** (all Stable, `src/`):
  - *Let-chain stack overflow:* long chains of consecutive `let` bindings are
    now flattened iteratively in the parser (sequential `let`-statement
    peeling) and HIR lowering (`lower_let_chain`), eliminating deep-recursion
    overflow on blocks with 40+ lets (`src/parser.rs`, `src/hir_lower.rs`).
  - *Spawn field-initializer overrides:* `spawn A { f = v }` now correctly
    overrides the actor's declared default for field `f`. Overrides are
    encoded in bytecode (`spawn_init_overrides` in `CodeModule`) and applied
    at VM spawn time, replacing any matching default (`src/vm.rs`,
    `src/mir_codegen.rs`, `src/bytecode.rs`). Backward-compatible: older
    `.nbc` artifacts missing the field deserialize with an empty vec via
    `serde(default)` (`src/format/nbc.rs`).
  - *Clearer immutable-binding error:* the type error for reassigning a
    `let` binding (`"cannot assign to immutable binding 'x'; mutable locals
    (var) are not yet supported. Use 'let x = <new value> in ...' to shadow
    the binding."`) now explains the constraint and suggests the shadowing
    workaround (`src/typechecker.rs`).
  - *Prefix `catch` syntax:* `catch expr fallback` is now accepted in
    addition to the postfix form `expr catch fallback`; desugars identically
    (`src/parser.rs`).
- **Package manager subcommands** (Experimental, `src/package/commands.rs`):
  `nula init` (scaffold a package with `Nulang.toml`, `src/main.nula`,
  `.gitignore`), `nula list` (print locked dependencies), `nula clean`
  (remove `.nbc` build artifacts), `nula add <name> [--path|--git|--version]`
  (add/update a dependency and re-resolve the lockfile), `nula remove <name>`
  (remove a dependency and update the lockfile), `nula run --watch` /
  `nula watch` (build, run, and re-run on source changes via mtime polling),
  and `nula doc [--open]` (generate Markdown API docs from doc comments and
  declarations).
- **REPL enhancements** (Experimental, `src/repl.rs`): `:help <topic>`
  (topics: syntax, types, actors, effects, commands), `:load <file>` (load
  and evaluate a `.nula` file), `:type <expr>` (show the inferred type
  without evaluating), tab completion (identifiers, keywords, REPL
  commands, stdlib modules), and automatic multi-line input when
  braces/parens/brackets are unclosed (prompt changes to `.... `).
- **New stdlib modules** (Experimental, `src/stdlib/`):
  - `result`: Result combinators (`unwrap`, `map`, `flat_map`). The `Result`
    type (`Ok(T) | Error(E)`) is defined in `stdlib::core` (auto-loaded).
  - `option`: Option combinators. The `Option` type (`Some(T) | None`) is
    defined in `stdlib::core`.
  - `datetime`: `DateTime` record type with calendar fields.
  - `math`: trigonometry (`sin`, `cos`, `tan`, `asin`, `acos`, `atan`,
    `atan2`), logarithms (`ln`, `log2`, `log10`), power/root (`pow`, `sqrt`),
    rounding (`ceil`, `floor`, `round`, `trunc`), constants (`PI`, `E`).
  - `fs`: wrapper functions around the `FS` built-in effect (see below).
  - `test`: assertion helpers powered by the `Test` built-in effect (see below).
- **`FS` filesystem effect** (Experimental). Built-in effect wired into the
  standalone VM: `perform FS.read(path) -> String`, `perform FS.write(path,
  content) -> Unit`, `perform FS.append(path, content) -> Unit`,
  `perform FS.exists(path) -> Bool`. Effect-aware type signatures (`!
  {FS}`) are enforced. Declared in `src/stdlib.rs`; wrapper functions in
  `src/stdlib/fs.nula`.
- **`Test` assertion effect + `nula test` runner** (Experimental).
  `perform Test.assert(cond, msg)`, `perform Test.assert_eq(a, b)`,
  `perform Test.assert_true(cond)`, and `fail_with(message)`. The test runner
  (`nula test [--filter <substr>]`) discovers `.nula` test files under the
  package's `tests/` directory, executes each, and reports pass/fail counts
  with optional name filtering (`src/stdlib/test.nula`,
  `src/package/commands.rs`).
- **LSP enhancements** (Experimental, `src/lsp/mod.rs`): `.` and `::`
  completion trigger characters for automatic invocation, field-access
  completion (on `self.` fields, record fields, and actor state),
  `textDocument/didSave` handler that re-checks the file on save, and
  completion items sorted by category (locals > functions > types > variants
  > keywords > effects) via `sort_text` prefixes.
- **Example programs.** 15 verified, runnable example programs under
  `examples/` with `examples/README.md`: from basic IO and arithmetic
  through functions, pattern matching, records, higher-order functions,
  algebraic effects, actors, loops, the pipe operator, arrays, JSON
  parsing, HTTP requests, Option/Result combinators, and range expressions.

- **`var` bindings** (Experimental). Mutable local variables via `var x = 0`
  (declaration) and `x = x + 1` (reassignment). `var` bindings are tracked
  separately from `let` in the typechecker and codegen, producing `Store`
  and `Load` bytecode ops for mutation — `src/parser.rs`,
  `src/typechecker.rs`, `src/mir_codegen.rs`.
- **Record-update syntax** (Experimental). `{ base .. field = value }`
  creates a new record with overridden fields. The `..` is parsed with
  `PREC_RANGE` precedence; the parser disambiguates record-update from
  range-in-block by checking for `=` after the right operand —
  `src/parser.rs`.
- **Tuple field access** (Stable). Numeric indices on tuples: `t.0`, `t.1`.
  Chained access (`t.0.1`) works directly on nested tuples without
  parenthesization — `src/parser.rs`, `src/hir_lower.rs`.
- **Range expressions** (Experimental). `a .. b` produces an inclusive-
  exclusive range at `PREC_RANGE` precedence (level 3, between pipe and
  logical-or). Ranges work in `for` loops (`for i in 0 .. 5 { … }`) and
  can appear bare in blocks (`{ a .. b }`) — `src/parser.rs`.
- **Language correctness fixes** (all Stable, `src/`):
  - *`else`-on-newline:* an `else` keyword following a newline after `}` is
    now accepted in `if`/`else` chains — `src/parser.rs`.
  - *`String.+` fix for variables:* `a + b` where both operands are
    `let`-bound string variables now correctly concatenates instead of
    returning `0` — `src/vm.rs`.
  - *`let..in` scoping fix:* block-level `let x = V in BODY` now correctly
    scopes `x` to `BODY` only, not to the remainder of the enclosing block
    — `src/hir_lower.rs`.
- **`String.from_char`** (Stable). `perform String.from_char(code)` creates
  a single-character string from a Unicode code point; returns `nil` for
  invalid code points (surrogates, out of range) — `src/stdlib.rs`,
  `src/vm.rs`.

- **`Http` builtin effect** (Experimental). `perform Http.get(url)` and
  `perform Http.post(url, body)` wired into the standalone VM via `ureq`.
  Returns the response body as a `String` on success, `nil` on error —
  `src/stdlib.rs`, `src/vm.rs`.
- **`Array` builtin effect** (Experimental). `perform Array.length(arr)`,
  `perform Array.push(arr, elem)`, `perform Array.new(n, init)`,
  `perform Array.set(arr, idx, val)`, and `perform Array.slice(arr, start, end)`
  wired into the standalone VM with value semantics (all return new arrays) —
  `src/stdlib.rs`, `src/vm.rs`.
- **Numeric conversion primitives** (Experimental). `Int.to_float`,
  `Float.to_int` (truncates toward zero), `Float.to_string`, `String.to_int`
  (returns 0 for invalid input), and `String.to_float` (returns 0.0 for
  invalid input) — `src/stdlib.rs`, `src/vm.rs`.

- **JSON parser** (Experimental). Pure-Nulang recursive-descent JSON parser
  in `stdlib::json`: `parse(json: String) -> JsonValue` handles all JSON
  value types with proper escape processing, and `stringify(value: JsonValue)
  -> String` produces valid JSON output. Uses `String.to_float`,
  `Float.to_string`, `String.from_char`, and `Array.*` primitives —
  `src/stdlib/json.nula`.
- **All 13 stdlib modules functional** (Experimental). `core`, `list`,
  `string`, `set`, `map`, `test`, `fs`, `option`, `result`, `datetime`,
  `math`, `json`, and `http` all parse, import, and resolve correctly with
  all VM primitives available — `src/stdlib/`.

- **LSP: code lenses, document links, enriched hover** (Experimental,
  `src/lsp/mod.rs`): `textDocument/codeLens` shows reference counts above
  function/actor declarations; `textDocument/documentLink` creates
  clickable links from `import` statements to resolved module files;
  `textDocument/hover` now includes doc comments (extracted from preceding
  `///` lines), effects, and formatted type signatures.
- **LSP: completion documentation** (Experimental, `src/lsp/mod.rs`):
  keyword and built-in effect completion items now carry markdown
  documentation strings with code examples in their `documentation` field.
- **Bootstrap: curried closure capture** (Experimental, `bootstrap/compile_hex.nula`):
  The bootstrap bytecode compiler now correctly compiles curried functions with
  closure capture — `(fn(a) => fn(b) => a + b)(1)(2)` → 3. Fixed swapped
  CapStore/CapLoad opcodes at body start and fn_end, added missing Move for
  captured parameter at definition time, and corrected the environment register
  mapping from the raw capture register to r11.

### Added since 1.0.0-frozen — 2026-08-09

- **`Http.serve` works in the standalone (actor-free) VM** (Stable, `Http`
  effect): previously only the runtime-backed callbacks handled `serve`,
  so an actor-free program (`nulang file.nula` with no actor decl) got
  "Unhandled effect". `StandaloneVmCallbacks` now dispatches `Http.serve`
  with the handler's module + function-table index, binding
  `HttpServerState` directly; the server is leaked so it keeps serving for
  the process lifetime. Regression test `test_http_serve_standalone`
  proves an actor-free program binds a port and serves a request
  end-to-end. Note: a pure standalone `Http.serve` program still exits
  when `main` returns (the process dies), so run it from a runtime-backed
  or blocking program.

- **`nula new --template` library grows to 7 templates** (Experimental,
  package manager): adds `distributed` (spawn + message-passing worker
  actors), `ai-agent` (actor backed by `perform Inference.ask`), and
  `web` (HTTP client via `Http.get`/`Http.post` with JSON). Each
  validated end-to-end via `nula new` → `nula run`. The planned
  `Http.serve`-based server template is deferred pending a CLI dispatch
  fix (see PLAN.md Phase 4 D6).

- **RFC 0014 — durable-actor re-spawn on node failure (Stable)**:
  implemented 2026-08-15. The confirmed-gone gate (`Removed` membership
  state promoted from `Failed` past `removal_confirmation_timeout` under
  quorum, or immediately on a positive `Packet::NodeGoodbye`), a
  gossip-replicated durable-actor location directory
  (`DurableDirectoryEntry`, highest-epoch-wins) with epoch-based
  self-demote (no two live copies), shadow-node snapshot replication at
  `checkpoint_actor` (new `Packet::ShadowReplicate`, re-spawned through the
  existing `receive_migrated_actor`), the `RestartPolicy::RespawnOnNodeLoss`
  supervisor policy (`.nula` `Otp.supervise_child` policy `3`), and the
  goodbye path (checkpoint + terminate before declaring dead). Re-spawn is
  opt-in per supervision edge; default supervision is unchanged. Deliberately
  not included: Raft/consensus (standing deferral) and silent automatic
  re-spawn without an explicit policy.

- **Node-death recovery (Stable, distributed runtime)**: when the failure
  detector declares a peer node `Failed`, the local runtime now invalidates
  that node's `RemoteActorCache` entries (sends fail fast instead of
  stale-resolving) and delivers `DOWN`-with-`noconnection` system messages
  to every local actor that had linked or monitored an actor on the dead
  node. New `ExitReason::NoConnection` (wire tag `noconnection`, DOWN
  payload code 6) distinguishes node loss from a crash. Inbound
  `Packet::Link`/`Monitor` now register remote watchers and inbound
  `Packet::Down` delivers DOWN to local watchers (previously dropped).
  Supervisor-policy re-spawn of durable actors on another node remains
  intentionally unimplemented pending the old-node-confirmed-gone gate.

- **Formatter completeness** (Experimental, `src/fmt.rs`): `nulang fmt` now
  formats every `Decl`/`Expr` construct instead of refusing files containing
  `workflow`, `agent`, `class`, `impl`, `let`-binding, `given`, `effect`,
  `module`, `import`, `extern`, `database`, `crdt`, `state_machine`, named
  handler, or `record` declarations, or `spawn`/`handle`/`receive`/`emit`/
  `migrate`/`cap-annotate`/`type-annotate` expressions. Output is canonical
  and idempotent (reformatting is a no-op). Class/impl method params and
  returns use the parser's `Unit`/bare-`Type::Var` omitted-annotation
  sentinel and are skipped rather than emitted as spurious `: Unit`.
  Added `CrdtType::keyword()` (inverse of `from_keyword`). 9 new unit tests;
  all 33 `examples/*.nula` format without errors and re-parse.

- **RFC 0003 Item 14 — transport hygiene complete.** `quinn` removed
  entirely (no `quinn` dep, `quic_transport.rs` deleted). `reqwest` and
  `rustls` are confined to their composition-root trait impls:
  `ReqwestHttpProvider` (the `HttpProvider` impl) in `src/backends/mod.rs`
  and `rustls` inside `src/runtime/network.rs` (the `NetworkTransport`
  impl). `Runtime` holds `http: Box<dyn HttpProvider>` (default
  `ReqwestHttpProvider`) delegating through `http_post_json`/`http_get`;
  `Transport` blanket-impls over `NetworkTransport` (already
  `Box<dyn NetworkTransport>`). No core-language file imports
  quinn/rustls/reqwest directly — a 2125 runtime can swap the transport
  and HTTP client without touching the language.

- **Bootstrap Stage 2: multi-fn programs + recursion through the
  self-hosting pipeline** (Experimental, `bootstrap/`): `verify.sh` check 6
  proves whole-program compilation — `desugar_fns.py` lowers top-level `fn`
  definitions into a let-binding chain, `compile_hex.nula` compiles it to
  hex, and the VM runs the resulting `.nbc` (multi-fn `add(double(3))` → 7).
  Recursion also works through the pipeline (`let fib = fn(n) => ... in
  fib(10)` → 55). 11/11 checks pass. Documented remaining blocker: the
  3-argument `nperform` path (`String.charAt`, 2 args) corrupts its
  effect-name constant due to the host compiler's MIR register-spill bug
  (`compile_hex.nula`'s `comp` has 178 locals; `src/mir_codegen.rs`).
  `String.length` (1-arg) and `IO.print` work.

- **Bootstrap self-hosting pipeline verified end-to-end** (Experimental,
  `bootstrap/`): `compile_hex.nula` (a Nulang Core program) compiles Core
  source → hex bytecode; `fixup_hex.py` patches jump/constant/closure
  offsets; `hex2nbc.py` emits a runnable `.nbc`; the VM executes it — a
  Nulang program compiling Nulang Core with no Rust compiler in the loop
  (RFC 0003 Item 3, Stage 1→2 bridge). `bootstrap/verify.sh` gained a
  pipeline check (5 expressions: arithmetic, `let`, `if`, `not`, closure
  application) and now supports `NULANG_BIN=` to skip the `cargo run`
  rebuild. Fixed the `false` keyword hash bug in `compiler_core.nula` and
  `compile_hex.nula` (`read_ident` returns the low-16 hash; `false` = 13715,
  not 79251, so the literal was never recognized — bare `false` → nil,
  `not false` → false). Verified: 20-expression oracle comparison against
  the Rust compiler, all matching; `verify.sh` 9/9 checks pass.

- **Debug Adapter Protocol server** (Experimental, `src/dap/`, `--dap`).
  `nulang --dap` speaks DAP over stdio (the same `Content-Length` framing as
  the LSP) so editors such as VS Code can debug `.nula` programs: source
  breakpoints, continue/step-in/step-over/step-out, pause, stack traces
  (frames + source lines), scopes, local-variable inspection, and
  `evaluate` (local lookup + literals). Architecture: a reader thread
  parses framed requests; a server loop dispatches them; a dedicated
  debuggee thread owns the VM with a `DebugHook` invoked before every
  interpreted instruction (JIT disabled while attached) that returns the
  `DebugPause` sentinel to stop. The v1 debuggee runs on the **standalone
  VM** — top-level code, functions, closures, and effect handlers
  (`IO.print`/`IO.read`) are fully debuggable; actor `spawn`/`send`/
  `receive` are no-ops, matching the standalone VM's outside-an-actor
  contract. Program stdout is captured and forwarded as DAP `output`
  events so it never corrupts the DAP stream. In-process test harness:
  `run_dap_server_io` over arbitrary buffers.
- **Debugger line table & per-function debug info** (Experimental). The MIR
  pipeline now records a source-line map (`CodeModule.line_table`: bytecode
  pc → 1-indexed line, one entry per source statement) and per-function
  metadata (`CodeModule.debug_functions`: name, code range, named locals
  with their registers). `mir_lower` threads each `hir::Stmt` span into the
  `FunctionBuilder`; `mir_codegen` translates statement indices to bytecode
  PCs. Both fields are additive `serde(default)`, so pre-existing `.nbc`
  artifacts deserialize unchanged.
- **`par { ... }` independence annotation** (Experimental). `par { e1; e2;
  ... }` declares that the sub-expressions have no data dependencies on
  each other. Semantics are identical to a sequential `Block` (evaluated in
  order, last expression wins); the distinct `Expr::Par` node is preserved
  through the frontend so later passes can exploit the independence (e.g.
  parallel lowering/codegen), mirroring nanolang's `par` block. Wired
  through lexer, parser, typechecker, effect checker, capability analyzer,
  HIR lowering, formatter, and LSP.

### Added since 1.0.0-frozen — 2026-08-09 (infra session)

- **`.nbc` export table** (Stable, `src/bytecode.rs`). `ExportTableEntry`
  struct (name/kind/index/type_sig) added to `CodeModule` with
  `#[serde(default)]` for backward compatibility. `add_export()` convenience
  method. Consumers can link against library exports with full type
  signatures. (RFC 0003 Item 17)
- **`CodeModule::from_bootstrap_json()`** (Stable, `src/bytecode.rs`).
  Parses the bootstrap emitter's JSON format into a runnable `CodeModule`.
  Accepts hex instruction strings, typed constants (Int/Float/Bool/String),
  and export table entries. (RFC 0003 Item 3)
- **Bootstrap self-hosting pipeline** (Experimental, `bootstrap/`).
  Stage 1 emitter (`emitter.nula`) outputs structured JSON for 3 Core
  programs (literal, add, conditional). Host converter roundtrips through
  `.nbc`. End-to-end integration test verifies the full pipeline.
  (RFC 0003 Item 3)
- **WASM Component Model WIT generator** (Experimental, `src/witgen.rs`).
  Maps 5 built-in Nulang effects (IO, Timer, Random, Signal, Provider) to
  WASI 0.2+ WIT interfaces. `extract_effects_from_source()` scans for
  `perform Effect.op(...)` patterns. `--backend wasm-component` CLI flag
  writes `.wit` alongside `.wasm`. (RFC 0003 Item 16)
- **Formal semantics in Lean 4** (Experimental, `spec/formal/`).
  6 modules formalize the Nulang Core type system: `Types.lean` (type
  language, substitution, mgu), `Capabilities.lean` (capability lattice,
  subtyping, join, sendability), `Effects.lean` (effect rows, subsumption,
  union), `Syntax.lean` (Core expression AST, free vars, capture-avoiding
  substitution), `Typing.lean` (typing context, judgment Γ ⊢ e : τ).
  Soundness theorems (Substitution Lemma, Preservation, Progress, Type
  Soundness) are machine-checked in the top-level `types.lean` (2026-08-14).
  `lake build` passes.
  (RFC 0003 Item 2)
- **`.nbc` dependency type in `nula` package manager** (Experimental,
  `src/package/`). `nbc` field in `Nulang.toml` `[dependencies]`.
  `PackageSource::Nbc` variant with full resolver pipeline (lockfile,
  content hash, dedup). (RFC 0003 Item 17)
- **Distributed trace context propagation** (Stable, `src/runtime/`).
  `trace_id: Option<String>` on `Message` struct, propagated from wire
  (`Packet::ActorMessage`) through cross-shard delivery to local send.
  (RFC 0003 Item 15)
- **Backend trait wiring** (Stable, `src/backends/`). 8 backend traits
  (JitBackend, WasmBackend, ForeignInterop, StorageBackend, Transport,
  CryptoProvider, HttpProvider, TlsProvider) fully trait-erased from the
  core language. `create_default_jit()` factory in `src/backends/mod.rs`.
---

## Pre-1.0 (crate version 0.13.0-alpha.1 and earlier)

No stability promise. The 0.x series is the alpha development track. Language
version 1.0.0-frozen is the first version with a published stability contract;
everything before it is implicitly Experimental.

## Experimental tier

### ORCA deferred reclamation scan reduction — 2026-09-21
- **Deferred ORCA reclamation avoids redundant linear scans.** Foreign-ref reclamation no longer searches the deferred list twice, and `process_deferred` skips the self-removal lookup after it already `swap_remove`s the current header. Recursive child cleanup keeps the defensive removal path.
### Cloud control-plane placement foundation — 2026-09-24
- **Nulang Cloud now has an isolated deterministic control-plane planner** (`crates/nulang-cloud-control`) that turns deployment intent plus node/allocation snapshots into a pure `PlacementPlan` without mutating runtimes or provisioning infrastructure.
- **Placement separates hard feasibility from soft ranking.** Node state, architecture, region/zone, trust tier, required labels/capabilities, resource availability, and per-node replica limits reject candidates before region-locality, failure-domain spread, node spread, and headroom scoring.
- **Per-replica allocation epochs provide a fencing contract for later durable commit/execution.** Matching allocations are retained, lower-epoch duplicates are superseded, stale revisions and invalid placements are replaced with `max(epoch)+1`, and scale-down work is explicit.
- **Blocked placement is explainable rather than opaque.** Partial plans identify unscheduled replicas, per-node rejection details, and aggregate rejection counts suitable for a future `nula cloud explain` surface. The existing `nulang-capacity` crate remains the separate provider-capacity/lease layer.
- **Cloud placement plans now have a storage-neutral atomic commit boundary and durable execution outbox.** `ControlStore::commit_plan` validates current allocation epochs before making replacements visible, exact retries are idempotent, stale concurrent plans fail closed, and Start/Stop commands are committed with allocation ownership rather than reconstructed after a crash.
- **The control plane now includes an idempotent reconciliation turn and concrete recovery backends.** `MemoryControlStore` supports deterministic tests; `JsonFileControlStore` persists whole-state transitions with temp-file + fsync + rename discipline for single-process controllers and recovery tests. `reconcile_once` persists evaluation intent before planning and returns an already-committed durable plan on retry instead of replanning against changed cluster state.
- **Placement failover now requires a real fencing event rather than liveness suspicion.** Existing allocations on `Suspect`, `Unreachable`, or temporarily absent nodes are retained fail-closed; replacement epochs are created only after explicit `Removed` membership (or intentional `Draining`). This aligns Cloud placement with the runtime's confirmed-removal rule and prevents partition-induced dual ownership.
- **The Cloud control store now has an optional PostgreSQL multi-controller backend.** `PostgresControlStore` uses one versioned state row per scheduling scope and `SELECT ... FOR UPDATE` inside a database transaction, so competing controller processes serialize epoch validation and atomically commit plans, allocation ownership, and execution-outbox changes. The first implementation intentionally favors a low-migration single-document schema; normalization is deferred until measured contention justifies it.

### RFC 0020 Behavior Manifest durability admission subset — 2026-09-23
- **Package builds now emit `<package>.behavior.json` beside `.nbc` artifacts** (`src/behavior_manifest.rs`, `src/main.rs`, `src/package/commands.rs`). The experimental `nulang.behavior/v0alpha1` sidecar binds package/language metadata to compiler artifact identity and exposes durable actor persistence class, schema version, canonical state-schema semantic identity, and migration topology.
- **Manifest parsing fails closed** on unknown schema versions/artifact kinds, malformed content identities or digests, duplicate actors, invalid/incomplete migration chains, and artifact identity tampering. The sidecar includes a BLAKE3 digest of the exact emitted `.nbc` bytes and can verify the executable/manifest pairing; canonical ordering gives deterministic JSON and a separate domain-separated manifest digest.
- **Deployment upgrade preflight rejects structural durable-state hazards**: removing a durable owner, dropping or changing its persistence model, schema downgrades, same-version schema drift, rewriting previously declared migration topology, package identity mismatch, or a missing version-by-version migration path. Migration body identity is explicitly `topology-only` in v0alpha1; successful preflight is not represented as proof that runtime migration execution is complete.
- **`nula deploy` bundles the behavior sidecar automatically**, giving Nulang Cloud a machine-readable compatibility contract without depending on compiler HIR/MIR internals.

### Temporal compatibility boundary — 2026-09-23
- **Temporal compatibility now has an explicit adapter boundary** (Experimental, RFC 0025, `src/compat/temporal.rs`). Concrete Temporal workflow/run identity and workflow-task identity derive replay-stable Nulang `DurableEffectId` values for activities without introducing Temporal types into the runtime, persistence backends, compiler, or language syntax.
- **Temporal activity preparation reuses Nulang's durable-effect contract.** Activities default to at-least-once recovery; deduplicated delivery is explicit, and the durable request digest binds activity id/type, task queue, and payload so divergent replay fails closed. Timer and signal translation reuse the existing atomic durable-transition workflow-event path.
- **The compatibility adapter now includes a transport-neutral workflow-task core.** A supported Temporal history subset is projected with strict event-order/reference validation, then ordered Temporal commands are planned against the same Nulang durable primitives. This core is shared by future standalone worker transports and Nulang Cloud rather than reimplemented in each integration.
- **Managed adapters negotiate Temporal compatibility contract version 1.** The adapter version is independent from Temporal's API version and Nulang artifact versions so runtime/gateway semantic skew can fail before processing durable work.

### Production readiness hardening — 2026-09-23
- **Benchmark validation no longer writes generated history to protected `main`.** CI restores rolling benchmark JSON from `automation/benchmark-history`, uploads only the current result artifact, and persists generated history to that dedicated branch.
- **Primary Rust build/test/check/bench commands and tagged release builds now resolve the checked-in dependency graph with `--locked`.** Tagged releases also fail preflight when the Git tag, `Cargo.toml` version, and CLI `VERSION` disagree.
- **Release supply-chain permissions are narrower.** Matrix build jobs use read-only repository access; only the publishing job retains `contents: write`. Checksum generation works with GNU `sha256sum` or macOS `shasum -a 256`.
- **Security disclosure policy is explicit.** `SECURITY.md` documents private reporting, high-risk compiler/runtime surfaces, and that `.cargo/audit.toml` suppressions are accepted risks rather than an advisory-free claim.
- **Release/readiness documentation now matches the implementation.** The release matrix is Linux x86_64/aarch64, macOS aarch64, and Windows x86_64; stale CRDT-recovery, historical test-count, and launch-status claims were corrected.

### Atomic durable-transition storage contract — 2026-09-22
- **Persistence backends now have a fail-closed atomic transition API** (Experimental, RFC 0022, `src/runtime/persistence.rs`). `DurableTransition` binds actor identity, activation epoch, sequence predecessor, command, snapshot, workflow/domain events, durable-effect records, and outbox messages to one canonical BLAKE3 digest. Unsupported backends return `Unsupported` rather than emulating atomicity with sequential writes. `MemoryStore` implements sequence/epoch fencing, idempotent exact retries, conflicting-retry rejection, and migration from existing legacy history.
- **libSQL/SQLite commits durable transitions in one database transaction.** Additive transition/tail/event/effect/outbox tables preserve legacy readability while allowing multiple workflow/domain records at one logical sequence. The committed tail is compare-and-set under an IMMEDIATE transaction, so stale activations and sequence gaps fail before becoming visible. Rollback, stale-epoch, exact-retry, and legacy-history migration tests pin the no-sequential-fallback contract.

### Allocation-free protocol actor-ref decoding — 2026-09-21
- **ProtocolId wire decode no longer hex-allocates.** The fixed 32-byte protocol digest is reconstructed directly with `ProtocolId::from_bytes` instead of expanding to a 64-character hex `String` and reparsing it. Wire bytes and compatibility semantics are unchanged.

### Single-pass LSP diagnostics parsing — 2026-09-21
- **LSP diagnostics reuse their parsed AST.** Document open and debounced changes now populate `DocumentState.ast` from the frontend pass that already produced diagnostics, removing a guaranteed second lex+parse of the same source while preserving diagnostics and editor semantics.

### Canonical stdlib module manifest — 2026-09-21
- **Stdlib module metadata is now generated from one manifest.** `spec/stdlib/v0alpha1.json` owns module names, imports, source paths, stability tiers, descriptions, and declared official package mirrors. `scripts/generate_stdlib.py` materializes Rust descriptors and the docs module index from that file.
- **Official package mirrors fail closed on drift.** The `json` seed package is generated from `src/stdlib/json.nula` with only its package-specific import preamble substituted; `scripts/verify_implementation.py` runs the generator in `--check` mode so stale package copies or generated metadata fail CI.
- **Built-in effects remain executable registry data.** `src/stdlib.rs` still owns the compiler/runtime built-in operation registry used by effect docs; module metadata is no longer duplicated in its comments. This intentionally separates executable effect semantics from higher-level Nulang-authored module metadata while exposing both through `nulang::stdlib`.


## Experimental tier

### Standard-library Option lookup contracts — 2026-09-21
- **Collection absence is explicit.** Experimental `stdlib::map.get`, `stdlib::list.index_of`, and `stdlib::list.find` now return `Option` instead of sentinel `-1` values. `max_of`, `min_of`, `min_by`, and `max_by` now return `None` for empty inputs. Conformance fixtures and stdlib tests pin the new contracts. This is source-breaking for Experimental stdlib callers that compared missing results with integer sentinels.

