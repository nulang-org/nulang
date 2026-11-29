import sys
import unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cargo_jobs import choose_jobs

class CargoJobsTests(unittest.TestCase):
    def test_cpu_and_cap(self):
        self.assertEqual(choose_jobs(32, 32768, 8192, 2048, 6), 6)
    def test_memory_pressure(self):
        self.assertEqual(choose_jobs(16, 8192, 4096, 2048, 4), 2)
    def test_low_memory_refuses_build(self):
        self.assertEqual(choose_jobs(16, 4096, 4096, 2048, 4), 0)
    def test_unknown_memory_refuses_build(self):
        self.assertEqual(choose_jobs(16, None, 4096, 2048, 4), 0)
    def test_cpu_limit(self):
        self.assertEqual(choose_jobs(2, 32768, 4096, 2048, 6), 2)
    def test_invalid_policy(self):
        with self.assertRaises(ValueError):
            choose_jobs(2, 32768, 4096, 0, 6)

if __name__ == "__main__":
    unittest.main()
