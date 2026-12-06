import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
from fabric_sccache_interop import validate_cache_stats


class SccacheInteropTests(unittest.TestCase):
    def test_recovery_requires_a_cache_hit_after_one_transient_write_error(self):
        output = """Cache hits                            0
Cache misses                          2
Cache read errors                     0
Cache write errors                    1
Cache location                  redis, name: redis://127.0.0.1:6380, prefix: /
"""
        validate_cache_stats(output, hits=0, misses=2, write_errors=1)

    def test_recovery_rejects_a_second_failed_write(self):
        output = """Cache hits                            0
Cache misses                          2
Cache read errors                     0
Cache write errors                    2
"""
        with self.assertRaises(AssertionError):
            validate_cache_stats(output, hits=0, misses=2, write_errors=1)

    def test_recovery_requires_the_subsequent_hit(self):
        output = """Cache hits                            0
Cache misses                          2
Cache read errors                     0
Cache write errors                    1
"""
        with self.assertRaises(AssertionError):
            validate_cache_stats(output, hits=1, misses=2, write_errors=1)


if __name__ == "__main__":
    unittest.main()
