"""Concurrent benchmark accounting and failure propagation."""
import sys
from pathlib import Path
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import fabric_resp_concurrent_bench as bench


class FakeSocket:
    def __init__(self, bad=False):
        self.bad = bad
        self.reply = b""

    def __enter__(self):
        return self

    def __exit__(self, *args):
        pass

    def setsockopt(self, *args):
        pass

    def sendall(self, wire):
        count = wire.count(b"*")
        self.reply = (b"-ERR\r" if self.bad else b"+OK\r\n") * count

    def recv(self, length):
        data = self.reply[:length]
        self.reply = self.reply[length:]
        return data


class ConcurrentContract(unittest.TestCase):
    def test_custom_value_size_seeds_and_validates_exact_bulk_reply(self):
        size = 4096
        value = b"x" * size
        hit = b"$4096\r\n" + value + b"\r\n"
        with patch.object(bench.socket, "create_connection", return_value=FakeSocket()), \
                patch.object(bench, "exchange") as exchange:
            result = bench.measure_concurrent(("127.0.0.1", 1), "ttl-get", 2, 4, 1,
                                              value_bytes=size)
        seed, *reads = exchange.call_args_list
        self.assertIn(value, seed.args[1])
        self.assertIn(b"3600000", seed.args[1])
        self.assertTrue(all(call.args[2] == hit * 2 for call in reads))
        self.assertEqual(result["commands"], 4)
        self.assertEqual(result["batches"], 2)

    def test_rejects_oversized_payload_or_pipeline_before_connect(self):
        with patch.object(bench.socket, "create_connection") as connect:
            for size, depth in [(0, 1), (1048577, 1), (65536, 32)]:
                with self.assertRaises(ValueError):
                    bench.measure_concurrent(("127.0.0.1", 1), "get", depth, depth, 1,
                                             value_bytes=size)
            connect.assert_not_called()

    def test_custom_bulk_reply_is_validated_over_the_socket(self):
        class GetSocket(FakeSocket):
            def __init__(self, payload):
                super().__init__()
                self.payload = payload

            def sendall(self, wire):
                if wire.startswith(b"*2\r\n$3\r\nGET\r\n"):
                    self.reply = self.payload * wire.count(b"*")
                else:
                    super().sendall(wire)

        good = b"$4096\r\n" + b"x" * 4096 + b"\r\n"
        with patch.object(bench.socket, "create_connection", return_value=GetSocket(good)):
            result = bench.measure_concurrent(("127.0.0.1", 1), "get", 2, 4, 1,
                                              value_bytes=4096)
            self.assertEqual(result["batches"], 2)
        for bad, message in [(good[:-3] + b"y\r\n", "unexpected response"),
                             (good[:-1], "disconnected")]:
            with patch.object(bench.socket, "create_connection", return_value=GetSocket(bad)):
                with self.assertRaisesRegex(RuntimeError, message):
                    bench.measure_concurrent(("127.0.0.1", 1), "get", 2, 4, 1,
                                             value_bytes=4096)

    def test_counts_all_workers_and_uses_pooled_batch_latencies(self):
        with patch.object(bench.socket, "create_connection", side_effect=lambda *a, **k: FakeSocket()):
            result = bench.measure_concurrent(("127.0.0.1", 1), "set", 4, 8, 3)
        self.assertEqual(result["commands"], 24)
        self.assertEqual(result["batches"], 6)
        self.assertEqual(result["clients"], 3)
        self.assertEqual(len(result["client_completion_ms"]), 3)
        self.assertGreater(result["ops_per_second"], 0)
        self.assertGreaterEqual(result["batch_p99_us"], result["batch_p50_us"])

    def test_bad_response_aborts_instead_of_reporting_partial_sample(self):
        with patch.object(bench.socket, "create_connection", side_effect=lambda *a, **k: FakeSocket(bad=True)):
            with self.assertRaisesRegex(RuntimeError, "unexpected response"):
                bench.measure_concurrent(("127.0.0.1", 1), "set", 4, 8, 3)

    def test_rejects_invalid_counts(self):
        for depth, commands, clients in [(0, 8, 3), (4, 7, 3), (4, 8, 0), (4, 8, 64)]:
            with self.assertRaises(ValueError):
                bench.measure_concurrent(("127.0.0.1", 1), "set", depth, commands, clients)


if __name__ == "__main__":
    unittest.main()
