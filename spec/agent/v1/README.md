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
