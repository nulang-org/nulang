import sys
import tempfile
import unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cargo_admission import build_lock, target_path, check_space

class AdmissionTests(unittest.TestCase):
    def test_lock_contention_and_release(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "lock"
            with build_lock(path):
                with self.assertRaises(BlockingIOError):
                    with build_lock(path):
                        pass
            with build_lock(path):
                pass

    def test_worktree_isolation(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self.assertNotEqual(target_path(root / "a", root), target_path(root / "b", root))
            self.assertEqual(target_path(root / "a", root), target_path(root / "a", root))

    def test_disk_pressure(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(OSError):
                check_space(Path(tmp), 10**15)
            check_space(Path(tmp), 0)
