import contextlib
import io
import sys
import subprocess
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import verify_implementation as verify


class WarningGateTest(unittest.TestCase):
    def run_check(self, stderr, returncode=0):
        result = subprocess.CompletedProcess([], returncode, stdout="", stderr=stderr)
        with patch.object(verify.subprocess, "run", return_value=result), contextlib.redirect_stdout(io.StringIO()):
            return verify.check_warnings_for([], "test")

    def test_plain_and_colored_warnings_fail(self):
        for warning in (
            "src/lib.rs:1:1: warning: unused variable\n",
            "src/lib.rs:1:1: \x1b[33mwarning\x1b[0m: unused variable\n",
            "src/lib.rs:1:1: \x1b[1;33mwarning:\x1b[0m unused variable\n",
        ):
            with self.subTest(warning=warning):
                self.assertFalse(self.run_check(warning))

    def test_clean_and_summary_only_pass(self):
        self.assertTrue(self.run_check(""))
        self.assertTrue(self.run_check("warning: `foo` generated 1 warning\n"))

    def test_failed_cargo_is_rejected(self):
        self.assertFalse(self.run_check("error: compilation failed\n", 1))


if __name__ == "__main__":
    unittest.main()
