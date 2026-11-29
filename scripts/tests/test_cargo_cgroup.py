import sys
import tempfile
import unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cargo_jobs import cgroup_headroom

class CgroupTests(unittest.TestCase):
    def test_ancestor_limit(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            leaf = root / "parent" / "child"
            leaf.mkdir(parents=True)
            for path, limit, used in [(root, "max", 0), (leaf.parent, "8192", 4096), (leaf, "max", 0)]:
                (path / "memory.max").write_text(limit)
                (path / "memory.current").write_text(str(used))
            self.assertEqual(cgroup_headroom(root, leaf), 4096)
    def test_over_limit(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "memory.max").write_text("100")
            (root / "memory.current").write_text("200")
            self.assertEqual(cgroup_headroom(root, root), 0)
    def test_unlimited(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "memory.max").write_text("max")
            self.assertIsNone(cgroup_headroom(root, root))
    def test_missing_usage_fails_closed(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "memory.max").write_text("100")
            with self.assertRaises(OSError):
                cgroup_headroom(root, root)
