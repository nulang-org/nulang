"""Execute the candidate's exact SQLite DDL/upsert in memory; no Rust build."""
import json
import re
import sqlite3
import unittest
from pathlib import Path

SOURCE = Path(__file__).resolve().parents[2] / "crates/nulang-ai-local/src/store.rs"

class AttemptStoreSQL(unittest.TestCase):
    def setUp(self):
        source = SOURCE.read_text()
        ddl = re.search(r'CREATE TABLE IF NOT EXISTS task_attempts \(.*?\);', source, re.S).group()
        self.sql = re.search(r'r#"INSERT INTO task_attempts .*?"#', source, re.S).group()[3:-2]
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.db.execute(ddl)
        self.base = {"id":"a", "task_id":"task", "worker_id":"worker-a",
                     "lease_epoch":18446744073709551614,
                     "status":"assigned", "execution":{"attempt_number":1}}
        self.assertEqual(self.save(self.base), 1)

    def save(self, row):
        return self.db.execute(self.sql, {
            "1": row["id"], "2": row["task_id"],
            "3": row["execution"]["attempt_number"],
            "4": json.dumps(row), "5": "now",
        }).rowcount

    def read(self):
        return json.loads(self.db.execute("SELECT payload FROM task_attempts WHERE id='a'").fetchone()[0])

    def test_exact_identity_can_update_metadata(self):
        updated = dict(self.base, status="running")
        self.assertEqual(self.save(updated),1)
        self.assertEqual(self.read(),updated)

    def test_attempt_id_cannot_change_task_or_owner(self):
        for field,value in (("task_id","other"),("worker_id","other"),
                            ("lease_epoch",18446744073709551615)):
            with self.subTest(field=field):
                self.assertEqual(self.save(dict(self.base, **{field:value})),0)
                self.assertEqual(self.read(), self.base)

    def test_ordinal_is_not_an_epoch_and_cannot_be_reassigned(self):
        updated = dict(self.base, execution={"attempt_number":2})
        self.assertEqual(self.save(updated),0)
        self.assertEqual(self.read(),self.base)

    def test_legacy_unfenced_row_is_not_silently_upgraded(self):
        legacy = dict(self.base)
        legacy.pop("lease_epoch")
        self.db.execute("UPDATE task_attempts SET payload=? WHERE id='a'",(json.dumps(legacy),))
        self.assertEqual(self.save(self.base),0)
        self.assertEqual(self.read(),legacy)

if __name__ == "__main__":
    unittest.main()
