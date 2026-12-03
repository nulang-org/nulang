"""Exercise exact storage SQL against isolated SQLite (no Rust build)."""
import json
import re
import sqlite3
import unittest
from pathlib import Path
SOURCE = Path(__file__).resolve().parents[2] / "crates/nulang-ai-local/src/store.rs"

class CustodySQL(unittest.TestCase):
    def setUp(self):
        source = SOURCE.read_text()
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.sql = {}
        for table in ("artifacts", "evidence"):
            self.db.execute(re.search(r"CREATE TABLE IF NOT EXISTS " + table + r" \(.*?\);", source, re.S).group())
            self.sql[table] = re.search(r'r#"INSERT INTO ' + table + r' .*?"#', source, re.S).group()[3:-2]
        self.artifact = {"id":"artifact", "attempt_id":"attempt", "kind":"test_report",
                         "uri":"artifact://report", "media_type":"application/json",
                         "digest":"sha256:original", "label":None, "created_at":"now"}
        self.evidence = {"id":"evidence", "attempt_id":"attempt", "kind":"test",
                         "status":"pending", "summary":"pending", "artifact_id":"artifact",
                         "criterion":"tests", "created_at":"now"}
        self.assertEqual(self.save("artifacts",self.artifact),1)
        self.assertEqual(self.save("evidence",self.evidence),1)

    def save(self, table, row):
        return self.db.execute(self.sql[table], {"1":row["id"], "2":row["attempt_id"],
                               "3":json.dumps(row), "4":row["created_at"]}).rowcount

    def read(self, table, row):
        return json.loads(self.db.execute("SELECT payload FROM "+table+" WHERE id=?", (row["id"],)).fetchone()[0])

    def test_artifact_cannot_be_rebound_or_rewritten(self):
        for field,value in (("attempt_id","other"),("digest","sha256:changed"),("uri","artifact://other")):
            with self.subTest(field=field):
                self.assertEqual(self.save("artifacts",dict(self.artifact,**{field:value})),0)
                self.assertEqual(self.read("artifacts",self.artifact),self.artifact)
        self.assertEqual(self.save("artifacts",self.artifact),1)

    def test_evidence_cannot_be_rebound(self):
        for field,value in (("attempt_id","other"),("kind","review"),("criterion","other")):
            with self.subTest(field=field):
                self.assertEqual(self.save("evidence",dict(self.evidence,**{field:value})),0)
                self.assertEqual(self.read("evidence",self.evidence),self.evidence)

    def test_terminal_evidence_cannot_be_overwritten(self):
        result = dict(self.evidence,status="passed",summary="pass")
        self.assertEqual(self.save("evidence",result),1)
        for replacement in (self.evidence,dict(result,status="failed"),dict(result,summary="changed")):
            self.assertEqual(self.save("evidence",replacement),0)
            self.assertEqual(self.read("evidence",result),result)
        self.assertEqual(self.save("evidence",result),1)

    def test_cross_attempt_and_missing_artifact_rejected(self):
        for attempt,artifact in (("other","artifact"),("attempt","missing")):
            with self.subTest(attempt=attempt,artifact=artifact):
                row = dict(self.evidence,id="new",attempt_id=attempt,artifact_id=artifact)
                self.assertEqual(self.save("evidence",row),0)
                self.assertIsNone(self.db.execute("SELECT id FROM evidence WHERE id='new'").fetchone())
        self.assertEqual(self.save("evidence",dict(self.evidence,id="unlinked",artifact_id=None)),1)

if __name__ == "__main__":
    unittest.main()
