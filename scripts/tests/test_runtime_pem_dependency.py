"""Guard the maintained rustls PEM decoding path and locked dependency graph."""
from pathlib import Path
import tomllib
import unittest

ROOT = Path(__file__).resolve().parents[2]

class PemDependencyTests(unittest.TestCase):
    def test_root_manifest_does_not_depend_on_unmaintained_pemfile(self):
        manifest = tomllib.loads((ROOT / "Cargo.toml").read_text())
        self.assertNotIn("rustls-pemfile", manifest["dependencies"])

    def test_lockfile_has_no_unmaintained_pemfile(self):
        lock = tomllib.loads((ROOT / "Cargo.lock").read_text())
        self.assertNotIn("rustls-pemfile", {p["name"] for p in lock["package"]})

if __name__ == "__main__":
    unittest.main()
