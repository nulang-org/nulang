# Fabric cache durability profiles (candidate contract)

This document describes the existing standalone cache modes; it is not
a managed-service availability or cross-host durability claim.
See [RESP cache architecture](RESP_CACHE_ARCHITECTURE.md) for the
underlying WAL and clock-floor contracts and [eviction](FABRIC_EVICTION.md)
for resource policies.

| Mode | Successful mutation boundary | Failure contract |
| --- | --- | --- |
| memory | Local mutation | No restart guarantee; bounded eviction only where configured and supported |
| buffered | WAL bytes accepted by OS | Process-crash recovery may succeed; power/OS/host loss may lose acknowledged data; no fixed RPO |
| sync | WAL data synchronization before reply (including qualified grouped commits) | Local persisted-record recovery subject to filesystem/device guarantees; not host-loss protection |

An absent reply is ambiguous: a complete record may replay even if
the client did not receive success. A durable operation is not
automatically idempotent. TTL recovery must preserve the persisted
clock floor; fail closed on clock rollback. Checkpoint publication
must preserve the old valid image or publish the complete replacement.
Never silently downgrade a selected durability mode.

Replicated cache and quorum-durable cache are future contracts, not
aliases for standalone sync mode or Fabric stream quorum. They require
explicit committed-prefix recovery, membership changes, epoch fencing,
stale-writer rejection and tenant-scoped authorization. Do not expose
them as selectable managed cache modes until independently qualified.

Cloud owns hosted placement, tenant quotas, usage admission and
metering; Nulang owns portable operation semantics. Arena and entry
limits are not process RSS guarantees. Tenant isolation, fair admission,
hard resource bounds, and restart-safe metering require separate hosted
tests. Existing Cloud destructive-runtime launch gates remain unchanged.
