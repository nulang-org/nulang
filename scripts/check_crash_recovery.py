#!/usr/bin/env python3
"""Smoke-test durable actor state across a native process crash on Linux/macOS."""

import argparse
import queue
import shutil
import signal
import subprocess
import tempfile
import threading
from pathlib import Path


TIMEOUT = 30
SOURCE = Path(__file__).resolve().parents[1] / "examples" / "crash_recovery.nula"


def expect_output(actual, expected, phase):
    if actual != expected + "\n":
        raise RuntimeError(f"{phase}: expected {expected!r}, got {actual!r}")


def increment_and_kill(command):
    with subprocess.Popen(
        command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, text=True
    ) as child:
        try:
            output = queue.Queue()
            # A bounded wait also handles a runtime that stops responding.
            threading.Thread(
                target=lambda: output.put(child.stdout.readline()), daemon=True
            ).start()
            try:
                line = output.get(timeout=TIMEOUT)
            except queue.Empty:
                raise RuntimeError("timed out waiting for the increment reply") from None
            expect_output(line, "After increment: 1", "increment")
            print(line.rstrip())
            child.kill()
            status = child.wait(timeout=TIMEOUT)
            if status != -signal.SIGKILL:
                raise RuntimeError(f"expected SIGKILL, got exit status {status}")
            print("Stopped the runtime with SIGKILL.")
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=TIMEOUT)


def read_count(command, expected, phase):
    result = subprocess.run(
        command,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        text=True,
        check=True,
        timeout=TIMEOUT,
    )
    expect_output(result.stdout, f"Count: {expected}", phase)
    print(f"{phase}: {expected}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", default="nulang", help="native Nulang executable")
    args = parser.parse_args()
    binary = shutil.which(args.binary)
    if binary is None:
        parser.error(f"executable not found: {args.binary}")

    try:
        source = SOURCE.read_text(encoding="utf-8")
        increment = source + "\nfn main() { increment_and_wait() }\n"
        read = source + "\nfn main() { read_count() }\n"
        with tempfile.TemporaryDirectory(prefix="nulang-crash-recovery-") as tmp:
            store = Path(tmp) / "durable"
            fresh_store = Path(tmp) / "fresh"
            command = [binary, "--store", f"json:{store}", "--eval"]
            increment_and_kill([*command, increment])
            read_count([*command, read], 1, "Recovered count")
            read_count(
                [binary, "--store", f"json:{fresh_store}", "--eval", read],
                0,
                "Fresh-store count",
            )
    except (OSError, RuntimeError, subprocess.SubprocessError) as error:
        parser.exit(1, f"Crash recovery check failed: {error}\n")


if __name__ == "__main__":
    main()
