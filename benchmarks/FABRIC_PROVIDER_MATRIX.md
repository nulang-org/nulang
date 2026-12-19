# Fabric / Redis / Valkey / Dragonfly / Garnet matrix

This is a memory-only, closed-loop RESP benchmark, not a production
capacity, durability-equivalence, or latency SLA claim. It reuses the
existing concurrent reply validator. Each engine gets a fresh server
for each workload/round; all timed replies are checked. Each client
owns an independent hot key (64-byte value by default). GET, SET, TTL GET
and TTL SET are exercised at pipeline depths 1 and 32 by default.
Rotate engines across rounds to reduce order bias.

Use a dedicated disposable Linux development machine or isolated network
namespace. The launcher accepts **trusted operator-provided local command
arrays**, not a hosted API or untrusted input. Each command must run in
the foreground, bind only to 127.0.0.1, and use a fresh workspace or an
ephemeral container. Do not use production endpoints or secrets in
recipes: the report records the entire recipe. Keep the loopback port
allocation race in mind; never run on a host with sensitive listeners
in the ephemeral port range. Do not use wrappers that daemonize or
leave children behind. No image is automatically pulled.

Example native launch recipe (adapt executable paths to pinned builds;
verify configuration with each exact binary's help):

```json
{
  "fabric": ["/opt/bench/fabric-memory", "{dir}", "--bind", "127.0.0.1:{port}", "--mode", "memory"],
  "redis": ["/opt/bench/redis-server", "--bind", "127.0.0.1", "--port", "{port}", "--dir", "{dir}", "--save", "", "--appendonly", "no", "--protected-mode", "yes"],
  "valkey": ["/opt/bench/valkey-server", "--bind", "127.0.0.1", "--port", "{port}", "--dir", "{dir}", "--save", "", "--appendonly", "no", "--protected-mode", "yes"],
  "dragonfly": ["/opt/bench/dragonfly", "--bind=127.0.0.1", "--port={port}", "--dir={dir}", "--snapshot_cron=", "--primary_port_http_enabled=false"],
  "garnet": ["/opt/bench/GarnetServer", "--bind", "127.0.0.1", "--port", "{port}", "--checkpointdir", "{dir}", "--checkpoint-freq", "0"]
}
```

Fabric does not need a data directory in memory mode. Use a foreground
wrapper that accepts the private working directory and executes the
binary from there (see below), to satisfy the required directory placeholder. Do not pass
journal-only flags to a memory-mode Fabric server.

```sh
# /opt/bench/fabric-memory (make executable)
#!/bin/sh
cd "$1" || exit 1
shift
exec /opt/bench/nulang-fabric "$@"
```

For wrappers, record the actual engine binary hashes separately; the
driver hashes the launch executable, not the executable behind it.
For containers, pin an immutable image ID/digest in the recipe, use
foreground --rm and --pull=never, and avoid bind mounts that change
host directory ownership. Record image/platform provenance separately.

```sh
python3 scripts/fabric_provider_matrix.py --recipes recipes.json \
  --work-dir /path/to/private/bench --output /tmp/provider-matrix-new.json \
  --clients 8 --commands 8192 --rounds 5
```

A default full report requires all five engines, all eight cases and complete
cycles of engine ordering. Use --smoke only for adapter checks. Reports
are never overwritten. A process/reply error aborts without publishing
a complete report. Record pinned versions, actual binaries, OS, CPU
affinity, engine thread counts, memory limits, and container/native
placement before interpreting cross-provider results. The Python load
generator may be the bottleneck. Latency is per batch, not per command.
Longer runs, mixed and shared-key distributions, RSS/CPU/energy,
TLS, eviction, persistent modes, and failure injection require separate
qualification. Never compare memory-mode throughput to durable writes.

## Payload and pipeline qualification

The default remains 64-byte values and depths 1 and 32. To compare a
larger payload and intermediate depths in a separate report:

```sh
python3 scripts/fabric_provider_matrix.py --recipes recipes.json \
  --work-dir /path/to/private/bench --output /tmp/provider-matrix-4k.json \
  --clients 8 --commands 8192 --rounds 5 --value-bytes 4096 \
  --pipeline 1 --pipeline 8 --pipeline 16 --pipeline 32
```

Choose each pipeline depth once (1..32), and a positive command count
divisible by every chosen depth. The tool refuses more than 1 MiB of
value bytes per batch before launching any server. That bound excludes
protocol framing and does not measure or cap total client or server RSS.
Engine-specific input, output, request and cache limits still apply:
configure them explicitly and equally where possible; any rejected or
incorrect reply fails the case rather than becoming a throughput sample.
Reports identify the value size, selected depths and expected case count
(four workloads per depth). Compare only like-sized, like-depth cases.
These remain independent hot-key tests, not dataset capacity or
mixed-workload tests.

Provider configuration references:
- https://github.com/dragonflydb/dragonfly/blob/main/README.md
- https://microsoft.github.io/garnet/docs/getting-started/configuration

## Initial adapter evidence (2026-12-01)

A real local Valkey 8.1.11 Alpine container, image ID
650ff8153447d257696648bc63a77522cf6e760145be45ce65a408a918229915,
completed all eight cases (one round, two clients, 128 commands/client,
2,048 measured replies). This was a smoke check on shared Gertrude,
not a comparison against Fabric or a performance conclusion.
Other engines have not yet been exercised through this matrix.

## Resource-matched container follow-up (2026-12-01)

All five engines ran in rootless Podman with observed affinity CPUs 0,1, memory.max 2147483648 and memory.swap.max 0 during a separate preflight of each exact recipe. The Python client was pinned to CPUs 2,3. cpuset controller was unavailable, so taskset inheritance was used and the actual process affinity was verified. Resource limits were not independently sampled on every trial. Internal engine threading and cache limits differ; this remains a short shared-host, two-client, memory-only comparison.

Five balanced rounds, 1024 commands per client, 409,600 timed validated replies. Median operations per second:

| Workload | Pipeline | Fabric | Redis | Valkey | Dragonfly | Garnet |
|---|---:|---:|---:|---:|---:|---:|
| get | 1 | 93,512 | 89,609 | 84,829 | 53,625 | 77,723 |
| get | 32 | 1,728,239 | 1,660,517 | 1,449,507 | 549,676 | 1,052,499 |
| set | 1 | 87,230 | 89,184 | 92,553 | 54,177 | 72,629 |
| set | 32 | 2,084,343 | 1,577,726 | 1,577,811 | 999,069 | 1,140,709 |
| ttl-get | 1 | 101,059 | 119,283 | 104,669 | 56,998 | 93,547 |
| ttl-get | 32 | 2,175,070 | 1,803,103 | 1,886,346 | 1,062,720 | 1,066,140 |
| ttl-set | 1 | 104,086 | 115,566 | 123,040 | 58,808 | 93,911 |
| ttl-set | 32 | 1,674,281 | 1,297,951 | 1,217,400 | 804,361 | 879,576 |

Fabric container: scratch image built locally with the exact previously qualified release executable (SHA-256 638290149e217769d17d7c636703f5e0e489d0feb52539e0314f41c95e91dd76) and Gertrude loader/libc/libm/libgcc_s. Image ID 0269948a89d9cb7fd932a2ed7bdadc0eff3e37a2d61e66bf79608addb99dff44. Competitor images unchanged from the preceding five-engine run; full pinned recipes are included in the raw report.

The 90-second sync soak separately validated 437,248 commands, 68 checkpoints, 109,312 expirations and SIGKILL recovery; zero active connections and connection-buffer charge before crash. Two additional process regressions exercise 512 rejected writes with preservation of admitted state and 1024 S3-FIFO replacements, each using reconnects. All 18 standalone process tests passed against the same release executable; separate test driver compiled with cached Rust 1.99.1 dependencies, not the canonical Cargo suite.

The default locked Cargo test attempt timed out while compiling after 150 seconds. Fresh RustSec audit found RUSTSEC-2026-0620 (issue #2894); no advisory waiver. This is candidate evidence, not authorization to merge or deploy.
