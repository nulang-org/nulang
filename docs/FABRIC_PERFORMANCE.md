# Nulang Fabric performance and gap review

Measured 2026-12-25 on a shared 4-vCPU cloud VM (ext4, virtio disk). Treat the
figures as one machine's order of magnitude: repeat runs varied by about 30%.

Reproduce the Fabric figures with `cargo bench --bench fabric_bench`
(`FABRIC_BENCH_DIR` selects the disk for the stream cases).

## Fabric before and after the storage and routing fixes

| Case | Before | After |
| --- | --- | --- |
| Publish + deliver, 1 subscription | 1.7M/s | 1.5M/s |
| Publish + deliver, 100 literal subscriptions | 161k/s | 1.5-1.7M/s |
| Publish + deliver, 10,000 literal subscriptions | 1.6k/s | 1.5-1.9M/s |
| Append, one fsync per record, 128 B | 8.7k/s | 9.5-13k/s (same path; noise) |
| Append, batches of 256 | not available | 0.8-1.0M records/s |
| Read 10 records at the tail of 20,000 | 5.3 ms | 4.5 us |
| Consume 20,000 in pages of 100 | 15k/s | 630-850k/s |
| Cursor commit | about 330 us | 85-110 us |
| Publish + deliver, 10,000 wildcard subscriptions | 5.9k/s | 0.7-1.7M/s |

The cursor log and the wildcard trie came after the first round of fixes, and
their "before" figures are from that intermediate build.

## Durable append against networked brokers

128-byte records, fsync before acknowledgement, all on the same machine.
**Not like for like:** Fabric is called in-process, the others over loopback TCP.

| | Fabric | Redis 7.0.15 | Valkey 7.2.14 | NATS JetStream 2.15.4 |
| --- | --- | --- | --- | --- |
| One record in flight | 9.5-13k/s | 6.7k/s | 6.2k/s | 2.9k/s |
| Batch / pipeline of 256 | 0.8-1.0M/s | 212k/s | 199k/s | 9.0k/s |
| 50 concurrent clients | no concurrent path | 72k/s | 66k/s | 8.2k/s |

Redis and Valkey ran `appendfsync always`; JetStream ran `sync_interval:
always`. These are Ubuntu's packaged Redis and Valkey, not the latest releases.
JetStream's atomic and fast batch publish modes were not measured.

Core NATS delivered 1.86M 128-byte messages/s to one subscriber over TCP; Redis
and Valkey `PUBLISH` reached 0.8-0.9M/s at pipeline 64. Fabric's in-process
publish figures carry one integer and cross no socket, so they are not
comparable with these.

## What still keeps Fabric behind NATS and Redis-family servers

In priority order:

1. **Client protocol:** partly addressed. A loopback-only NATS core gateway
   was added after this review ([FABRIC_NATS_GATEWAY.md](FABRIC_NATS_GATEWAY.md)).
   It has no authentication or TLS, does not expose streams, and does not reach
   actors. With one publisher and one subscriber at 128 bytes, `nats bench`
   moved 1.1-1.5M messages/s through it and 1.3-1.45M/s through
   `nats-server` 2.15.4 (same machine, runs vary).
2. **No group commit across callers.** The store needs `&mut`, so concurrent
   producers cannot share an fsync. A writer thread draining a queue into
   `append_batch` would provide it.
3. **Cursor commits:** fixed after this review with an append-only log and one
   `fdatasync` per commit.
4. **Replication metadata is rewritten per record.** `replication.json` (all
   pending intents) and `replica_progress.json` are read and replaced on each
   append or ACK. Replicated throughput was not measured.
5. **Missing broker features:** consumer ACK/NACK and redelivery, retention (the
   log only grows), dead-letter streams, producer deduplication.
6. **Missing Redis features:** key/value, TTL, atomic counters, data structures.
7. **Safety:** fixed after this review. Local appends are refused on a
   replicated stream, and a store root can be opened by only one writer.
8. **Wildcard routing:** fixed after this review with a token trie.
