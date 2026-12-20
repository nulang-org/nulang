---
title: Hardware validation and sponsorship
description: Support reproducible Nulang compatibility, correctness and performance testing across CPU, storage, networking and accelerator platforms.
---

Nulang is an Apache-2.0 programming language for concurrent, durable and distributed systems. The project is alpha software. We welcome hardware loans, donations and dedicated remote evaluation access to expand independent testing. Hardware support does not imply product certification, endorsement or favorable results.

## Hardware we can use

These are proposed evaluation configurations, not minimum system requirements or claims of existing support.

| Priority | Configuration | Intended evaluation |
| --- | --- | --- |
| P0 | Dedicated Linux x86-64 workstation or mini PC, 32–64 GiB RAM, NVMe | Compiler and runtime builds, actor scaling, experimental RESP cache, sustained load |
| P0 | Linux AArch64 machine or shared CI allocation, 16–32 GiB RAM where available | Native build, compiler and runtime correctness; performance only on controlled dedicated hardware |
| P0 | Linux-capable RISC-V developer board | Exploratory compilation and functional compatibility; explicitly report unsupported backends |
| P1 | ECC server, ideally 128 GiB RAM or more, multiple NUMA nodes if available | NUMA placement, memory footprint, concurrent actors and controlled cache workloads |
| P1 | DDR5 memory and NVMe storage on compatible hardware | Memory scaling, sustained write/checkpoint and recovery tests on disposable storage |
| P1 | Isolated dedicated multi-node systems and network access | Fabric messaging, backpressure, stream recovery and failover |
| P2 | Linux GPU evaluation access | Exploratory graphics/compute interoperability; no existing GPU performance or backend parity claim |

Prior-generation equipment is welcome. Remote access is suitable when the host can be dedicated for controlled tests; shared runners are useful for functional CI, not comparative capacity claims.

## Evaluation roadmap

Each stage requires evidence before moving to the next. A blocked or failed stage is a result, not a pass.

1. **Compatibility:** pin the revision, compiler toolchain, target architecture, feature flags and dependencies. Build and run the applicable locked test suites; record skips, unsupported capabilities and failures. Bytecode is the semantic reference; native AOT and WASM coverage must be reported separately, not assumed equivalent. The existing release matrix covers Linux x86-64/AArch64, macOS AArch64 and Windows x86-64; RISC-V is a proposed exploration, not release-supported.
2. **Runtime:** run the existing actor A/B and Savina-style fixtures, and the shard-scaling suite. Distinguish enqueue-only, scheduler-drain, end-to-end, same-shard and cross-shard measures. Use same-host, matched runs for causal performance comparisons.
3. **RESP cache:** compare the experimental cache interface with Redis, Valkey, Dragonfly and Garnet only for common validated operations and equivalent configuration. Begin with memory-only GET/SET and TTL variants; expand to payload sizes, pipelining, client concurrency, key distributions, memory pressure and sustained duration after harness qualification.
4. **Fabric messaging and durability:** test topic routing, consumer groups and stream semantics separately from the cache. Compare only equivalent delivery, acknowledgment, persistence, replication and failure guarantees. Validate expected state after bounded fault injection; process restart is not evidence of physical power-loss durability.
5. **Storage, networking and accelerators:** run separate scoped studies after supported interfaces, tooling and test isolation are established. Measure energy only with a documented meter or validated counters; distinguish whole-system from chip-only power. Never infer unsupported capabilities from another architecture.

## Evidence and reproducibility

Use the existing [benchmark methodology](https://github.com/nulang-org/nulang/blob/main/benchmarks/README.md), [current measured runtime results](/benchmarks/) and [cross-runtime fixtures](https://github.com/nulang-org/nulang/tree/main/benchmarks/cross_runtime). Do not start a parallel benchmark framework.

The [five-engine candidate report](https://github.com/nulang-org/nulang/blob/9254ca60e0374355ed66aeeac12d7e54da00ac61/benchmarks/FABRIC_PROVIDER_MATRIX.md) documents a narrow shared-host, memory-only RESP hot-key run. It is evidence from an unmerged candidate, not a release, a production benchmark, proof of durability equivalence or a general ranking. The [candidate payload/pipeline work](https://github.com/nulang-org/nulang/pull/2950) remains draft at the time of writing; it does not supply a new five-engine performance run.

For each proposed published comparison:

- Predeclare the workload, semantic equivalence, metrics, exclusions, resource budget and completion criteria. Validate replies and resulting state; report incomplete or unsupported cases separately.
- Record source and binary/image hashes, build flags, versions, host CPU topology, RAM, NUMA placement, storage, OS/kernel, CPU affinity, engine/thread budgets, limits, client placement and relevant power/thermal settings. Verify limits during measurement. Do not publish host identifiers, secrets or private network information.
- Use isolated, disposable test data and bounded foreground processes. Reserve resources exclusively with renewable fenced reservations and applicable resource guards; stop on lease loss or resource guard failure. No production services or sensitive datasets. Do not provision paid resources, install software or run destructive tests without explicit authorization.
- Warm up consistently, rotate order across engines, use at least five balanced measured rounds for the five-engine comparison, retain all valid samples and explain invalid or missing trials. Measure client saturation; report throughput, supported operation latency percentiles (batch latency if that is what the harness measures), errors, peak RSS and resource utilization. Only report metrics actually captured, and uncertainty or dispersion alongside summaries.
- Keep different durability modes, replication factors, workload shapes and hardware budgets separate. Shared-runner regression history is diagnostic; publish comparative rankings only for controlled, semantically matched workloads. Label exploratory results accordingly.
- Preserve redacted recipes, raw artifacts, commands, dates and hashes, and obtain independent exact-revision review before promoting results to public performance claims. Negative findings remain publishable.

A completed evaluation should produce a reproducible run manifest, raw results, a concise interpretation with limitations, compatibility findings, and relevant upstream issues or fixes. The sponsor's equipment is disclosed in each associated report.

## Sponsors and independence

No hardware sponsor is listed on this page yet. Acknowledgments are added only after support is actually received and the organization consents to public listing. We disclose the nature of support (loan, donation or access), the configuration and any agreed conditions relevant to the results. No logo, claimed endorsement, guaranteed ranking or exclusive favorable coverage is offered. Sponsors may identify factual errors but cannot suppress or dictate technical conclusions.

Before accepting support, maintainers agree on the hardware/access scope, ownership or return terms, shipping and import responsibilities, access duration, security and permitted publications. Costs and agreements require explicit maintainer approval.

## Get involved

For non-confidential inquiries, start a conversation in [Nulang's GitHub Discussions](https://github.com/nulang-org/nulang/discussions). Include the hardware or access offered, location or remote-access arrangement, available duration and any usage restrictions; do not post credentials, addresses or sensitive details. Maintainers can arrange private logistics separately.

See also the [project repository](https://github.com/nulang-org/nulang), [Fabric architecture](https://github.com/nulang-org/nulang/blob/main/docs/FABRIC.md) and [RESP cache architecture](https://github.com/nulang-org/nulang/blob/main/docs/RESP_CACHE_ARCHITECTURE.md).
