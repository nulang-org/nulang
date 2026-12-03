"""Actual SQLite process-death qualification; preserve isolated evidence."""
import json
import os
from pathlib import Path
import re
import signal
import sqlite3
import subprocess
import sys
import tempfile

SOURCE = Path(__file__).resolve().parents[2] / "crates/nulang-ai-local/src/store.rs"

def main():
    source = SOURCE.read_text()
    ddl = re.search(r'CREATE TABLE IF NOT EXISTS workspace_leases \(.*?\);', source, re.S).group()
    sql = re.search(r'r#"INSERT INTO workspace_leases .*?"#', source, re.S).group()[3:-2]
    root = Path(os.environ["NLAP_RECOVERY_EVIDENCE_DIR"]).resolve(strict=True)
    directory = Path(tempfile.mkdtemp(prefix="lease-recovery-", dir=root))
    db_path = directory / "lease.db"
    active = {"id":"lease", "project_id":"p", "workspace_id":"w",
              "holder_attempt_id":"a", "lease_epoch":7, "base_revision":"rev",
              "status":"active", "acquired_at":"2026-12-03T00:00:00Z",
              "expires_at":None, "released_at":None}
    ended = dict(active, status="revoked", released_at="2026-12-03T00:30:00Z")
    def params(row):
        return {"1":row["id"],"2":row["project_id"],"3":row["workspace_id"],
                "4":row["holder_attempt_id"],"5":row["lease_epoch"],
                "6":json.dumps(row),"7":row["acquired_at"]}
    with sqlite3.connect(db_path) as db:
        db.execute(ddl)
        assert db.execute(sql,params(active)).rowcount == 1
    db.close()
    child = r"""
import json, os, signal, sqlite3, sys
payload = json.load(sys.stdin)
db = sqlite3.connect(payload["path"])
db.execute("PRAGMA synchronous=FULL")
assert db.execute(payload["sql"],payload["params"]).rowcount == 1
db.commit()
os.kill(os.getpid(), signal.SIGKILL)
"""
    result = subprocess.run([sys.executable,"-B","-c",child],
        input=json.dumps({"path":str(db_path),"sql":sql,"params":params(ended)}),
        text=True,capture_output=True,timeout=5)
    (directory/"child.log").write_text(result.stdout+result.stderr)
    assert result.returncode == -signal.SIGKILL, result.returncode
    with sqlite3.connect(db_path) as reopened:
        assert reopened.execute("PRAGMA integrity_check").fetchone() == ("ok",)
        read = lambda: json.loads(reopened.execute("SELECT payload FROM workspace_leases WHERE id='lease'").fetchone()[0])
        assert read() == ended
        assert reopened.execute(sql,params(active)).rowcount == 0
        assert reopened.execute(sql,params(dict(ended,holder_attempt_id="other"))).rowcount == 0
        assert read() == ended
        assert reopened.execute(sql,params(ended)).rowcount == 1
    reopened.close()
    print(json.dumps({"sqlite_version":sqlite3.sqlite_version,
                      "child_exit":result.returncode,"integrity_check":"ok",
                      "stale_active_rejected":True,"rebound_holder_rejected":True,
                      "exact_terminal_retry_accepted":True,"evidence":str(directory)}))

if __name__ == "__main__":
    main()
