#!/usr/bin/env python3
"""Opt-in loopback integration test for real sccache Redis artifacts."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import shutil
import socket
import socketserver
import threading
import urllib.request
from concurrent.futures import ThreadPoolExecutor
import subprocess
import tempfile
import time

def port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def validate_cache_stats(output, hits, misses, write_errors=0):
    expected = [
        ("Cache hits", hits),
        ("Cache misses", misses),
        ("Cache read errors", 0),
        ("Cache write errors", write_errors),
    ]
    for name, count in expected:
        if not re.search(r"^" + name + r"\s+" + str(count) + r"\s*$", output, re.M):
            raise AssertionError(f"unexpected {name}: {output}")


# A refused socket only tests connect failure; this accepts Redis requests and stalls replies.
class BlackholeRequestHandler(socketserver.BaseRequestHandler):
    """Keep a Redis operation pending until the client deadline expires."""

    def handle(self):
        self.request.settimeout(.1)
        while not self.server.stop_event.is_set():
            try:
                data = self.request.recv(65536)
            except socket.timeout:
                continue
            except OSError:
                return
            if not data:
                return
            with self.server.received_lock:
                self.server.received_bytes += len(data)


class BlackholeRedisServer(socketserver.ThreadingTCPServer):
    """Threaded local Redis endpoint that records requests without responding."""

    allow_reuse_address = True
    daemon_threads = True

    def __init__(self, address):
        self.stop_event = threading.Event()
        self.received_lock = threading.Lock()
        self.received_bytes = 0
        super().__init__(address, BlackholeRequestHandler)

    def total_received_bytes(self):
        with self.received_lock:
            return self.received_bytes

    def stop(self):
        self.stop_event.set()
        self.shutdown()
        self.server_close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fabric", required=True, type=Path)
    parser.add_argument("--sccache", required=True, type=Path)
    parser.add_argument(
        "--qualify-outage",
        action="store_true",
        help="Exercise fallback against a stalled backend; requires --redis-timeout-ms",
    )
    parser.add_argument("--redis-timeout-ms", type=int)
    args = parser.parse_args()
    if args.redis_timeout_ms is not None and not 1 <= args.redis_timeout_ms <= 60000:
        parser.error("Redis timeout must be between 1 and 60000 ms")
    if args.qualify_outage and args.redis_timeout_ms is None:
        parser.error("--qualify-outage requires --redis-timeout-ms")
    fabric, client = args.fabric.resolve(), args.sccache.resolve()
    with tempfile.TemporaryDirectory(prefix="fabric-sccache-") as directory:
        root = Path(directory)
        p, q = port(), port()
        while p == q:
            q = port()
        m = port()
        while m in (p, q):
            m = port()
        env = {k: v for k, v in os.environ.items() if not k.startswith("SCCACHE_")}
        env.update(SCCACHE_SERVER_PORT=str(q), SCCACHE_REDIS=f"redis://127.0.0.1:{p}",
                   SCCACHE_CONF=str(root / "empty.toml"), SCCACHE_DIR=str(root / "local"))
        if args.redis_timeout_ms is not None:
            env["SCCACHE_REDIS_TIMEOUT_MS"] = str(args.redis_timeout_ms)
        (root / "empty.toml").touch()
        (root / "probe.c").write_text("int answer(void) { return 42; }\n")
        def run(*argv, timeout=60):
            return subprocess.run([str(client), *argv], cwd=root, env=env,
                                  check=True, capture_output=True, text=True, timeout=timeout).stdout
        def compile_object(timeout=60):
            obj = root / "probe.o"
            obj.unlink(missing_ok=True)
            run("cc", "-c", "probe.c", "-o", "probe.o", timeout=timeout)
            return hashlib.sha256(obj.read_bytes()).hexdigest()
        def stats(hits, misses, write_errors=0):
            output = run("--show-stats")
            print(output, flush=True)
            validate_cache_stats(output, hits, misses, write_errors)
            if f"redis://127.0.0.1:{p}" not in output:
                raise AssertionError("not using isolated Redis backend")
        with (root / "fabric.log").open("w+") as log:
            server_args = [str(fabric), "--bind", f"127.0.0.1:{p}",
                "--mode", "memory", "--eviction", "s3fifo", "--metrics-bind", f"127.0.0.1:{m}", "--max-entries", "64", "--max-arena-bytes", "16777216"]
            server = subprocess.Popen(server_args, stdout=log, stderr=log)
            blackhole = None
            blackhole_thread = None
            try:
                for _ in range(100):
                    if server.poll() is not None:
                        raise RuntimeError("Fabric exited during startup")
                    try:
                        with socket.create_connection(("127.0.0.1", p), .1):
                            break
                    except OSError:
                        time.sleep(.05)
                else:
                    raise RuntimeError("Fabric startup timed out")
                cold = compile_object()
                if compile_object() != cold:
                    raise AssertionError("warm artifact differs")
                stats(1, 1)
                run("--stop-server")
                if compile_object() != cold:
                    raise AssertionError("restart artifact differs")
                stats(1, 0)
                print("PASS: cold, warm, daemon restart, SHA256", cold)
                rustc = shutil.which("rustc")
                if not rustc:
                    raise RuntimeError("rustc required for Rust qualification")
                (root / "probe.rs").write_text("pub fn answer() -> u32 { 42 }\n")
                def rust_object():
                    artifact = root / "libprobe.rlib"
                    artifact.unlink(missing_ok=True)
                    run(rustc, "--crate-name", "probe", "--crate-type", "rlib",
                        "--emit=link", "probe.rs", "--out-dir", ".")
                    return hashlib.sha256(artifact.read_bytes()).hexdigest()
                run("--zero-stats")
                rust_cold = rust_object()
                if rust_object() != rust_cold:
                    raise AssertionError("Rust artifact differs")
                stats(1, 1)
                print("PASS: Rust cold and warm, SHA256", rust_cold)
                for workers in (1, 4, 8, 16):
                    run("--zero-stats")
                    def batch(index):
                        source = root / f"batch_{workers}_{index}.c"
                        obj = source.with_suffix(".o")
                        source.write_text(f"int f{index}(void) {{ return {workers * 100 + index}; }}\n")
                        obj.unlink(missing_ok=True)
                        run("cc", "-c", source.name, "-o", obj.name)
                        return hashlib.sha256(obj.read_bytes()).hexdigest()
                    with ThreadPoolExecutor(max_workers=workers) as pool:
                        start = time.monotonic()
                        cold_batch = list(pool.map(batch, range(workers)))
                        cold_seconds = time.monotonic() - start
                        start = time.monotonic()
                        warm_batch = list(pool.map(batch, range(workers)))
                        warm_seconds = time.monotonic() - start
                    if cold_batch != warm_batch:
                        raise AssertionError("concurrent artifact differs")
                    stats(workers, workers)
                    print(f"PASS: workers={workers} cold={cold_seconds:.6f}s warm={warm_seconds:.6f}s", flush=True)
                def metric(name):
                    with urllib.request.urlopen(f"http://127.0.0.1:{m}/metrics", timeout=5) as response:
                        body = response.read().decode()
                    match = re.search(r"^fabric_" + name + r" (\d+)$", body, re.M)
                    if not match:
                        raise AssertionError(f"missing metric {name}")
                    return int(match.group(1))
                before = metric("cache_evictions_total")
                for index in range(256):
                    source = root / "pressure.c"
                    source.write_text(f"int pressure(void) {{ return {index}; }}\n")
                    run("cc", "-c", source.name, "-o", "pressure.o")
                evictions = metric("cache_evictions_total") - before
                entries = metric("cache_entries")
                if evictions <= 0 or entries > 64:
                    raise AssertionError(f"invalid saturation: {evictions=} {entries=}")
                print(f"PASS: saturation {evictions=} {entries=}", flush=True)
                run("--zero-stats")
                if compile_object() != cold:
                    raise AssertionError("artifact differs after pressure")
                if args.qualify_outage:
                    run("--zero-stats")
                    server.terminate()
                    server.wait(timeout=15)
                    server = None
                    blackhole = BlackholeRedisServer(("127.0.0.1", p))
                    blackhole_thread = threading.Thread(target=blackhole.serve_forever, daemon=True)
                    blackhole_thread.start()
                    for _ in range(100):
                        try:
                            with socket.create_connection(("127.0.0.1", p), .1):
                                break
                        except OSError:
                            time.sleep(.05)
                    else:
                        raise RuntimeError("stalled Redis endpoint did not start")
                    before_bytes = blackhole.total_received_bytes()
                    (root / "probe.c").write_text("int answer(void) { return 43; }\n")
                    fallback_budget = max(5.0, args.redis_timeout_ms / 1000 * 5 + 1)
                    start = time.monotonic()
                    offline = compile_object(timeout=fallback_budget)
                    elapsed = time.monotonic() - start
                    received_bytes = blackhole.total_received_bytes() - before_bytes
                    if received_bytes <= 0:
                        raise AssertionError("Redis operation did not reach the stalled backend")
                    if elapsed > fallback_budget:
                        raise AssertionError(f"fallback exceeded its {fallback_budget:.3f}s bound: {elapsed:.3f}s")
                    subprocess.run(["cc", "-c", "probe.c", "-o", "direct.o"], cwd=root, check=True, timeout=30)
                    if offline != hashlib.sha256((root / "direct.o").read_bytes()).hexdigest():
                        raise AssertionError("offline artifact differs")
                    outage_stats = run("--show-stats")
                    print(outage_stats, flush=True)
                    errors = 0
                    for name in ("Cache timeouts", "Cache read errors", "Cache write errors"):
                        match = re.search(r"^" + name + r"\s+(\d+)\s*$", outage_stats, re.M)
                        if match:
                            errors += int(match.group(1))
                    if errors == 0:
                        raise AssertionError("stalled backend produced no timeout or cache error")
                    print(f"PASS: stalled backend fallback {elapsed:.3f}s, request_bytes={received_bytes}, errors={errors}", flush=True)
                    blackhole.stop()
                    blackhole_thread.join(timeout=5)
                    blackhole = None
                    blackhole_thread = None
                    server = subprocess.Popen(server_args, stdout=log, stderr=log)
                    for _ in range(100):
                        if server.poll() is not None:
                            raise RuntimeError("Fabric restart failed")
                        try:
                            with socket.create_connection(("127.0.0.1", p), .1):
                                break
                        except OSError:
                            time.sleep(.05)
                    else:
                        raise RuntimeError("Fabric restart timed out")
                    run("--zero-stats")
                    # The in-flight request after listener recovery can encounter
                    # one stale pooled connection and miss its cache write. The
                    # next request must reconnect and populate the fresh cache;
                    # a third identical request must then be a cache hit. Do not
                    # restart the sccache daemon: that would hide reconnect bugs.
                    if compile_object() != offline or compile_object() != offline:
                        raise AssertionError("recovery artifact differs")
                    stats(0, 2, write_errors=1)
                    if compile_object() != offline:
                        raise AssertionError("artifact differs after backend reconnect")
                    stats(1, 2, write_errors=1)
                    print("PASS: automatic backend reconnection after one transient write error", flush=True)
            finally:
                if blackhole is not None:
                    blackhole.stop()
                    blackhole_thread.join(timeout=5)
                subprocess.run([str(client), "--stop-server"], env=env, cwd=root,
                               capture_output=True, timeout=15)
                if server is not None:
                    server.terminate()
                    server.wait(timeout=15)

if __name__ == "__main__":
    main()
