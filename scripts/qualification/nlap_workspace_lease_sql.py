"""Bounded qualification of the actual workspace lease storage SQL."""
import json
import re
import sqlite3
import unittest
from pathlib import Path

SOURCE = Path(__file__).resolve().parents[2] / "crates/nulang-ai-local/src/store.rs"

class WorkspaceLeaseSQL(unittest.TestCase):
    def setUp(self):
        source = SOURCE.read_text()
        ddl = re.search(r'CREATE TABLE IF NOT EXISTS workspace_leases \(.*?\);', source, re.S).group()
        self.sql = re.search(r'r#"INSERT INTO workspace_leases .*?"#', source, re.S).group()[3:-2]
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.db.execute(ddl)
        self.base = {"id":"lease", "project_id":"p", "workspace_id":"w",
                     "holder_attempt_id":"a", "lease_epoch":7,
                     "base_revision":"rev", "status":"active",
                     "acquired_at":"2026-12-03T00:00:00Z",
                     "expires_at":"2026-12-03T01:00:00Z", "released_at":None}
        self.assertEqual(self.save(self.base), 1)

    def save(self, row):
        return self.db.execute(self.sql, {
            "1":row["id"], "2":row["project_id"], "3":row["workspace_id"],
            "4":row["holder_attempt_id"], "5":row["lease_epoch"],
            "6":json.dumps(row), "7":row["acquired_at"],
        }).rowcount

    def read(self):
        return json.loads(self.db.execute("SELECT payload FROM workspace_leases WHERE id='lease'").fetchone()[0])

    def test_lease_identity_cannot_be_rebound(self):
        for field, value in (("project_id","other"), ("workspace_id","other"),
                             ("holder_attempt_id","other"), ("lease_epoch",8),
                             ("base_revision","other"), ("acquired_at","other")):
            with self.subTest(field=field):
                self.assertEqual(self.save(dict(self.base, **{field:value})), 0)
                self.assertEqual(self.read(), self.base)

    def test_terminal_lease_cannot_be_resurrected(self):
        for status in ("released", "expired", "revoked"):
            with self.subTest(status=status):
                self.db.execute("UPDATE workspace_leases SET payload=? WHERE id='lease'", (json.dumps(self.base),))
                ended = dict(self.base, status=status, released_at="2026-12-03T00:30:00Z")
                self.assertEqual(self.save(ended), 1)
                self.assertEqual(self.save(self.base), 0)
                self.assertEqual(self.read(), ended)
                self.assertEqual(self.save(ended), 1)

    def test_terminal_state_cannot_be_rewritten(self):
        ended = dict(self.base, status="revoked", released_at="2026-12-03T00:30:00Z")
        self.assertEqual(self.save(ended), 1)
        self.assertEqual(self.save(dict(ended, status="released")), 0)
        self.assertEqual(self.read(), ended)

    def test_expiry_change_requires_new_lease_identity(self):
        self.assertEqual(self.save(dict(self.base, expires_at="2026-12-03T02:00:00Z")), 0)
        self.assertEqual(self.read(), self.base)

if __name__ == "__main__":
    unittest.main()
