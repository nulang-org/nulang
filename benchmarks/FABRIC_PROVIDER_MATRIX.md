# Fabric / Redis / Valkey / Dragonfly / Garnet matrix

This is a memory-only, closed-loop RESP benchmark, not a production
capacity, durability-equivalence, or latency SLA claim. It reuses the
existing concurrent reply validator. Each engine gets a fresh server
for each workload/round; all timed replies are checked. Each client
owns a 64-byte hot key. GET, SET, TTL GET and TTL SET are exercised at
pipeline depths 1 and 32. Rotate engines across rounds to reduce order bias.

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

A full report requires all five engines, all eight cases and complete
cycles of engine ordering. Use --smoke only for adapter checks. Reports
are never overwritten. A process/reply error aborts without publishing
a complete report. Record pinned versions, actual binaries, OS, CPU
affinity, engine thread counts, memory limits, and container/native
placement before interpreting cross-provider results. The Python load
generator may be the bottleneck. Latency is per batch, not per command.
Longer runs, mixed and shared-key distributions, RSS/CPU/energy,
TLS, eviction, persistent modes, and failure injection require separate
qualification. Never compare memory-mode throughput to durable writes.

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
