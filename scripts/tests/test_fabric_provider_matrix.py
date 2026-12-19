import pathlib
import contextlib
import json
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
from fabric_provider_matrix import validate_specs, order_for_round, render_command, matrix_cases
import fabric_provider_matrix as matrix

class ProviderMatrixTests(unittest.TestCase):
    def test_default_matrix_preserves_eight_cases(self):
        cases = matrix_cases(8192, 64, [1, 32])
        self.assertEqual(len(cases), 8)
        self.assertEqual(cases[0], ("get", 1))
        self.assertEqual(cases[-1], ("ttl-set", 32))

    def test_variable_pipeline_and_payload_constraints(self):
        self.assertEqual(len(matrix_cases(32, 4096, [1, 8, 16])), 12)
        for commands, size, pipelines in [(32, 0, [1]), (32, 64, [0]),
                (32, 64, [1, 1]), (32, 64, [3]), (32, 65536, [32]),
                (32, 64, []), (0, 64, [1])]:
            with self.assertRaises(ValueError):
                matrix_cases(commands, size, pipelines)

    def test_custom_matrix_report_and_no_partial_publication(self):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            recipes = root / "recipes.json"
            recipes.write_text(json.dumps({"fabric": [sys.executable, "{port}", "{dir}"]}))
            output = root / "report.json"
            argv = ["matrix", "--recipes", str(recipes), "--work-dir", directory,
                    "--output", str(output), "--smoke", "--rounds", "1",
                    "--clients", "2", "--commands", "32", "--value-bytes", "4096",
                    "--pipeline", "1", "--pipeline", "8", "--pipeline", "16"]
            with patch.object(sys, "argv", argv), \
                    patch.object(matrix, "launch", side_effect=lambda *a: contextlib.nullcontext(("127.0.0.1", 1))), \
                    patch.object(matrix, "measure_concurrent",
                                 side_effect=[{"ops_per_second": 1}, RuntimeError("bad reply")]):
                with self.assertRaisesRegex(RuntimeError, "bad reply"):
                    matrix.main()
                self.assertFalse(output.exists())
            with patch.object(sys, "argv", argv), \
                    patch.object(matrix, "launch", side_effect=lambda *a: contextlib.nullcontext(("127.0.0.1", 1))), \
                    patch.object(matrix, "measure_concurrent", return_value={"ops_per_second": 1}) as measure:
                matrix.main()
            report = json.loads(output.read_text())
            self.assertEqual(report["value_bytes"], 4096)
            self.assertEqual(report["pipelines"], [1, 8, 16])
            self.assertEqual(report["expected_cases"], 12)
            self.assertEqual([(c["workload"], c["pipeline"]) for c in report["cases"]],
                             matrix_cases(32, 4096, [1, 8, 16]))
            self.assertEqual(measure.call_count, 12)
            self.assertEqual([call.args[2] for call in measure.call_args_list], [1, 8, 16] * 4)
            self.assertTrue(all(call.kwargs["value_bytes"] == 4096 for call in measure.call_args_list))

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
