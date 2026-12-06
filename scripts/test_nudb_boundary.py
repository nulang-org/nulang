"""Enforce the independent NuDB package boundary without compiling the compiler."""
import json
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class NuDbBoundaryTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        metadata = json.loads(subprocess.check_output(
            ["cargo", "metadata", "--locked", "--no-deps", "--format-version=1"],
            cwd=ROOT,
        ))
        cls.packages = {p["name"]: p for p in metadata["packages"]}

    def test_storage_has_no_reverse_workspace_dependencies(self):
        package = self.packages["nudb"]
        self.assertEqual({d["name"] for d in package["dependencies"]},
                         {"blake3", "libc", "serde", "serde_json"})
        self.assertTrue(all(d.get("path") is None for d in package["dependencies"]))
        self.assertEqual(package["features"]["default"], [])
        self.assertEqual(package["publish"], [])

    def test_consumer_pins_engine_without_production_fault_injection(self):
        deps = [d for d in self.packages["nulang"]["dependencies"] if d["name"] == "nudb"]
        normal, = [d for d in deps if d["kind"] is None]
        dev, = [d for d in deps if d["kind"] == "dev"]
        self.assertEqual(normal["req"], "=0.1.0")
        self.assertFalse(normal["uses_default_features"])
        self.assertNotIn("fault-injection", normal["features"])
        self.assertIn("fault-injection", dev["features"])
        self.assertEqual(Path(normal["path"]), ROOT / "crates/nudb")

    def test_compatibility_targets_still_exist(self):
        engine_tests = {t["name"] for t in self.packages["nudb"]["targets"] if "test" in t["kind"]}
        root_tests = {t["name"] for t in self.packages["nulang"]["targets"] if "test" in t["kind"]}
        self.assertTrue(engine_tests)
        self.assertLessEqual(engine_tests, root_tests)
        self.assertIn("nudb_managed_transition_journal", root_tests)


if __name__ == "__main__":
    unittest.main()
