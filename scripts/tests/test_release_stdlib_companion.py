import hashlib
import pathlib
import subprocess
import tarfile
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parents[1] / "package_release_stdlib.py"

class ReleaseStdlib(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = pathlib.Path(self.temp.name)
        self.repo = self.root / "repo"
        self.repo.mkdir()
        self.git("init", "-q")
        self.git("config", "user.name", "fixture")
        self.git("config", "user.email", "fixture@example.invalid")
        self.src = self.repo / "src/stdlib"
        self.src.mkdir(parents=True)
        (self.src / "fixture.nula").write_text("original")
        self.git("add", ".")
        self.git("commit", "-qm", "fixture")
        self.commit = self.git("rev-parse", "HEAD").strip()

    def git(self, *args):
        return subprocess.check_output(["git", "-C", str(self.repo), *args], text=True)

    def package(self, out, commit=None):
        return subprocess.run(["python3", str(SCRIPT), "--repo", str(self.repo),
                               "--commit", commit or self.commit, "--output", str(out)],
                              capture_output=True, text=True)

    def test_archive_uses_commit_not_worktree(self):
        (self.src / "fixture.nula").write_text("uncommitted")
        (self.src / "secret.nula").write_text("untracked")
        out = self.root / "one"
        result = self.package(out)
        self.assertEqual(result.returncode, 0, result.stderr)
        archive = out / "nulang-stdlib.tar.gz"
        with tarfile.open(archive) as t:
            self.assertEqual(t.extractfile("src/stdlib/fixture.nula").read(), b"original")
            self.assertNotIn("src/stdlib/secret.nula", t.getnames())
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        self.assertEqual((out / "nulang-stdlib.tar.gz.sha256").read_text().split()[0], digest)
        self.assertEqual((out / "nulang-stdlib.commit").read_text().strip(), self.commit)

    def test_same_commit_is_reproducible(self):
        for name in ("one", "two"):
            result = self.package(self.root / name)
            self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.root / "one/nulang-stdlib.tar.gz").read_bytes(),
                         (self.root / "two/nulang-stdlib.tar.gz").read_bytes())

    def test_reject_symbolic_revision(self):
        result = self.package(self.root / "bad", "HEAD")
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse((self.root / "bad/nulang-stdlib.tar.gz").exists())

    def test_reject_symlink(self):
        (self.src / "link").symlink_to("/etc/passwd")
        self.git("add", ".")
        self.git("commit", "-qm", "unsafe fixture")
        result = self.package(self.root / "bad", self.git("rev-parse", "HEAD").strip())
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse((self.root / "bad/nulang-stdlib.tar.gz").exists())

if __name__ == "__main__":
    unittest.main()
