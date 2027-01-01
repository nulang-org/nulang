# NLAP v1 — NuLang Agent Protocol

Version: 1.0.0

Shared between NuLang Agent Runtime (OSS) and NuLang AI Cloud (managed).

- `domain.schema.json` — Goal, Task, Conversation
- `events.schema.json` — NLAP event envelope

## Fenced execution attempt (integration candidate)

The task attempt carries the mandatory worker and epoch fence from #1137.
Optional execution details from #1138 are nested under `execution`. They are
not an alternative identity, lease, status, or authorization grant. Logical
agent identity and physical worker identity remain distinct. Attempt numbers
are display/history ordinals, never fencing epochs. Unfenced draft #1138
payloads require explicit migration; the decoder must not infer worker or
epoch from agent/session/ordinal data. Current authoritative lease checks and
host capability/effect checks are still required. Workspace leases constrain
workspace access, not task ownership. No runtime scheduling or persistence
changes are included in this contract slice.

The execution schema references the single canonical task-attempt definition in the domain schema.

## Local source qualification (manual, no inference)

The local SQLite attempt record is history, not the authoritative active
lease. Reusing an existing attempt ID with a different task, worker, epoch,
or ordinal is rejected atomically. The raw JSON epoch comparison retains
precision across the full unsigned 64-bit range. The current runtime must
still enforce the authoritative task lease and effect boundary. Workspace
lease and session recovery require separate native tests.

From repository root, with Python 3 and SQLite >= 3.38, and an already
available jsonschema 4.10.3 validator (qualification-only dependency):

```sh
python3 -B -m unittest scripts/qualification/nlap_attempt_schema.py scripts/qualification/nlap_attempt_store_sql.py
cargo test --locked -p nulang-ai-core -p nulang-ai-protocol -p nulang-ai-local -p nulang-ai
```

The Python checks validate the schema and execute the exact extracted DDL
and upsert SQL against an isolated in-memory SQLite database. They are not
a substitute for the native Rust suite, actual bundled SQLite integration,
actor density, crash recovery, or independent review. No production
activation is implied.

Workspace lease history also rejects identity rebinding and terminal-state
resurrection. In this integration candidate, renewal requires a new lease
identity; the historical record does not grant workspace access. The local
workspace-lease INTEGER index supports epochs through i64::MAX, and rejects
larger values rather than silently wrapping them. Task-attempt fencing still
uses the full u64 range.

Additional bounded SQLite qualification:
```sh
python3 -B -m unittest scripts/qualification/nlap_workspace_lease_sql.py
# Use a private existing evidence directory; the script retains its fixture.
NLAP_RECOVERY_EVIDENCE_DIR=/path/to/private/evidence python3 -B scripts/qualification/nlap_workspace_lease_recovery.py
```
The recovery script commits a terminal record, kills only its own child
process, then reopens the database and verifies stale/rebound writes fail.
This does not qualify the Rust executor or distributed lease authority.

Artifact records are immutable by ID; exact retries are allowed. Evidence
records can transition from pending to passed/failed/inconclusive without
changing ownership, criterion or kind. Existing artifact references cannot
be replaced; a pending record with no artifact may attach an artifact owned
by the same attempt at completion. Terminal records allow exact retries
only. Re-evaluation uses a new evidence ID. This local custody constraint
does not authorize verification completion or grant external effect access.

```sh
python3 -B -m unittest scripts/qualification/nlap_evidence_custody_sql.py
```
