import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
from fabric_provider_matrix import validate_specs, order_for_round, render_command

class ProviderMatrixTests(unittest.TestCase):
    def test_all_required_engines_must_be_supplied(self):
        with self.assertRaises(ValueError):
            validate_specs({"fabric": ["fabric", "{port}", "{dir}"]})

    def test_rejects_missing_port_and_workspace_placeholders(self):
        for cmd in (["redis-server", "{port}"], ["redis-server", "{dir}"]):
            with self.assertRaises(ValueError):
                render_command(cmd, 12345, pathlib.Path("/tmp/private"))

    def test_argument_rendering_does_not_split_workspace(self):
        self.assertEqual(render_command(["server", "--port={port}", "{dir}"], 12345, pathlib.Path("/tmp/a b")),
                         ["server", "--port=12345", "/tmp/a b"])

    def test_preserves_empty_option_value_for_redis_save_disable(self):
        self.assertEqual(render_command(["redis-server", "--port", "{port}", "--dir", "{dir}", "--save", ""], 12345, pathlib.Path("/tmp/private"))[-1], "")

    def test_rotation_balances_positions_over_full_cycle(self):
        engines = ["fabric", "redis", "valkey", "dragonfly", "garnet"]
        orders = [order_for_round(engines, i) for i in range(len(engines))]
        for position in range(len(engines)):
            self.assertEqual(set(o[position] for o in orders), set(engines))

if __name__ == "__main__":
    unittest.main()
