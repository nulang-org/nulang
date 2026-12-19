#!/usr/bin/env python3
"""Local, reply-validated, memory-only RESP comparison using explicit launch recipes."""
from __future__ import annotations

import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import platform
import shutil
import socket
import subprocess
import tempfile
import time

from fabric_resp_ab_bench import VALUE, binary_hash, exchange, free_port, resp, summarize
from fabric_resp_concurrent_bench import measure_concurrent, validate_batch_shape

ENGINES = ("fabric", "redis", "valkey", "dragonfly", "garnet")


def render_command(command, port, directory):
    if (not isinstance(command, list) or not command
            or not isinstance(command[0], str) or not command[0]
            or any(not isinstance(a, str) for a in command)):
        raise ValueError("launch recipe must be a nonempty array of strings with a nonempty executable")
    if not all(any(token in a for a in command) for token in ("{port}", "{dir}")):
        raise ValueError("launch recipe requires {port} and {dir}")
    return [a.replace("{port}", str(port)).replace("{dir}", str(directory)) for a in command]


def validate_specs(specs, smoke=False):
    if not isinstance(specs, dict) or not specs or set(specs) - set(ENGINES):
        raise ValueError("unknown or missing engine")
    if not smoke and set(specs) != set(ENGINES):
        raise ValueError("full matrix requires all five engines; use --smoke for a subset")
    for name, command in specs.items():
        render_command(command, 12345, Path("/tmp/private"))
        if not shutil.which(command[0]):
            raise ValueError(f"{name}: launcher not found")
    return [name for name in ENGINES if name in specs]


def order_for_round(engines, index):
    offset = index % len(engines)
    return engines[offset:] + engines[:offset]


def matrix_cases(commands, value_bytes, pipelines):
    if not pipelines or len(set(pipelines)) != len(pipelines) or any(not 1 <= p <= 32 for p in pipelines):
        raise ValueError("pipeline depths must be distinct integers in 1..32")
    for pipeline in pipelines:
        validate_batch_shape(pipeline, commands, value_bytes)
    return [(workload, pipeline) for workload in ("get", "set", "ttl-get", "ttl-set")
            for pipeline in pipelines]


@contextmanager
def launch(command, root):
    # Launch recipes are trusted operator input and must start a foreground,
    # private loopback-only server with persistence disabled. No shell.
    with tempfile.TemporaryDirectory(prefix="fabric-matrix-", dir=root) as tmp:
        directory = Path(tmp)
        port = free_port()
        args = render_command(command, port, directory)
        with (directory / "server.log").open("wb") as log:
            process = subprocess.Popen(args, stdout=log, stderr=subprocess.STDOUT)
            try:
                deadline = time.monotonic() + 30
                while True:
                    if process.poll() is not None:
                        raise RuntimeError(f"server exited: {(directory / 'server.log').read_text(errors='replace')[-2000:]}")
                    try:
                        with socket.create_connection(("127.0.0.1", port), timeout=.5) as probe:
                            exchange(probe, resp(b"PING"), b"+PONG\r\n")
                        break
                    except (OSError, RuntimeError):
                        if time.monotonic() >= deadline:
                            raise RuntimeError("server readiness timed out")
                        time.sleep(.05)
                yield ("127.0.0.1", port)
            finally:
                if process.poll() is None:
                    process.terminate()
                    try:
                        process.wait(timeout=10)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--recipes", required=True, type=Path)
    p.add_argument("--work-dir", required=True, type=Path)
    p.add_argument("--output", required=True, type=Path)
    p.add_argument("--rounds", type=int, default=5)
    p.add_argument("--clients", type=int, default=8)
    p.add_argument("--commands", type=int, default=8192)
    p.add_argument("--value-bytes", type=int, default=len(VALUE))
    p.add_argument("--pipeline", action="append", type=int, help="repeatable; defaults to 1 and 32")
    p.add_argument("--smoke", action="store_true")
    args = p.parse_args()
    if args.output.exists():
        p.error("output already exists")
    if not 1 <= args.clients <= 63 or args.rounds < 1:
        p.error("require 1..63 clients and positive rounds")
    pipelines = args.pipeline if args.pipeline is not None else [1, 32]
    try:
        cases = matrix_cases(args.commands, args.value_bytes, pipelines)
    except ValueError as error:
        p.error(str(error))
    specs = json.loads(args.recipes.read_text())
    engines = validate_specs(specs, args.smoke)
    if not args.smoke and args.rounds % len(engines):
        p.error("full matrix rounds must be a multiple of engine count")
    report = {
        "scope": "smoke" if args.smoke else "full memory-only matrix",
        "platform": platform.platform(), "cpu_count": os.cpu_count(),
        "load_average": os.getloadavg(), "recipes": specs,
        "launcher_sha256": {name: binary_hash(Path(shutil.which(specs[name][0])).resolve()) for name in engines},
        "clients": args.clients, "rounds": args.rounds, "commands_per_client": args.commands,
        "value_bytes": args.value_bytes, "pipelines": pipelines,
        "expected_cases": len(cases), "cases": [],
        "latency_unit": "closed-loop batch round trip microseconds",
    }
    for workload, pipeline in cases:
        samples = {name: [] for name in engines}
        for index in range(args.rounds):
            for name in order_for_round(engines, index):
                with launch(specs[name], args.work_dir) as address:
                    samples[name].append(measure_concurrent(address, workload, pipeline, args.commands,
                                                            args.clients, value_bytes=args.value_bytes))
        medians = {name: summarize([{k: v for k, v in s.items() if k != "client_completion_ms"}
                                     for s in rounds]) for name, rounds in samples.items()}
        report["cases"].append({"workload": workload, "pipeline": pipeline,
                                "samples": samples, "median": medians})
        print(workload, pipeline, {n: round(v["ops_per_second"]) for n, v in medians.items()}, flush=True)
    # Publish only complete reports and never overwrite evidence.
    with args.output.open("x") as out:
        json.dump(report, out, indent=2)
        out.write("\n")


if __name__ == "__main__":
    main()
