"""Offline checks of the additive NLAP fenced-attempt wire contract."""
import copy
import json
from pathlib import Path
import unittest
from jsonschema import Draft202012Validator

ROOT = Path(__file__).resolve().parents[2]
ID = "12345678-1234-4234-8234-123456789abc"
NOW = "2026-12-03T00:00:00Z"

def schema(name):
    return json.loads((ROOT / "spec/agent/v1" / name).read_text())

def attempt():
    return {"id": ID, "task_id": ID, "worker_id": "worker-a",
            "lease_epoch": 7, "status": "assigned", "created_at": NOW,
            "updated_at": NOW}

def execution():
    return {"attempt_number": 2, "session_id": ID, "agent_id": "logical-agent",
            "workspace_id": "work", "base_revision": "rev",
            "evidence_ids": []}

class FencedAttemptSchema(unittest.TestCase):
    def setUp(self):
        self.domain = schema("domain.schema.json")
        self.events = schema("events.schema.json")
        Draft202012Validator.check_schema(self.domain)
        Draft202012Validator.check_schema(self.events)
        self.assertIn("task_attempt", self.domain["properties"])
        self.assertIn("task_lease", self.domain["properties"])
        self.validator = Draft202012Validator(self.domain)

    def valid(self, value):
        return self.validator.is_valid({"task_attempt": value})

    def test_fencing_only_attempt_remains_valid(self):
        self.assertTrue(self.valid(attempt()))

    def test_execution_metadata_is_additive(self):
        row = attempt()
        row["execution"] = execution()
        row["status"] = "verifying"
        self.assertTrue(self.valid(row))

    def test_missing_fence_is_rejected_even_with_session_metadata(self):
        for field in ("worker_id", "lease_epoch"):
            row = attempt()
            del row[field]
            row["execution"] = execution()
            self.assertFalse(self.valid(row), field)

    def test_metadata_cannot_shadow_identity_or_fence(self):
        for field in ("id", "task_id", "worker_id", "lease_epoch", "status"):
            row = attempt()
            row["execution"] = execution()
            row["execution"][field] = "shadow"
            self.assertFalse(self.valid(row), field)

    def test_metadata_requires_positive_attempt_number(self):
        row = attempt()
        row["execution"] = execution()
        row["execution"]["attempt_number"] = 0
        self.assertFalse(self.valid(row))

    def test_legacy_unfenced_execution_draft_is_rejected(self):
        row = attempt()
        del row["worker_id"]
        del row["lease_epoch"]
        row.update(execution())
        self.assertFalse(self.valid(row))

    def test_execution_schema_references_single_canonical_attempt(self):
        from jsonschema import RefResolver
        e = schema("execution.schema.json")
        Draft202012Validator.check_schema(e)
        self.assertNotIn("task_attempt", e["$defs"])
        self.assertEqual(e["properties"]["task_attempt"]["$ref"],
                         "domain.schema.json#/$defs/task_attempt")
        def refuse_network(uri):
            raise AssertionError("unexpected external schema resolution: " + uri)
        resolver = RefResolver.from_schema(
            e, store={self.domain["$id"]: self.domain},
            handlers={"https": refuse_network, "http": refuse_network})
        v = Draft202012Validator(e, resolver=resolver)
        row = attempt()
        row["execution"] = execution()
        self.assertTrue(v.is_valid({"task_attempt": row}))
        del row["worker_id"]
        self.assertFalse(v.is_valid({"task_attempt": row}))

    def test_attempt_event_carries_fence(self):
        event = {"type": "task_attempt_finished", "task_id": ID,
                 "attempt_id": ID, "worker_id": "worker-a",
                 "lease_epoch": 7, "status": "succeeded"}
        envelope = {"version": "1.0.0", "ts": NOW, "event": event}
        v = Draft202012Validator(self.events)
        self.assertTrue(v.is_valid(envelope))
        for field in ("worker_id", "lease_epoch"):
            bad = copy.deepcopy(envelope)
            del bad["event"][field]
            self.assertFalse(v.is_valid(bad), field)

if __name__ == "__main__":
    unittest.main()
