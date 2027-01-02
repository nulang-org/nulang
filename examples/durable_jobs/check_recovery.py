#!/usr/bin/env python3
"""Kill the reference service with an in-flight job and verify its recovery."""

import argparse
from pathlib import Path
from queue import Empty, Queue
import subprocess
from tempfile import TemporaryDirectory
from threading import Thread
from time import monotonic


TIMEOUT = 30
SOURCE = Path(__file__).resolve().with_name("jobs.nula")


def read_process_output(process):
    lines = Queue()

    def read_output():
        for line in process.stdout:
            lines.put(line.rstrip())
        lines.put(None)

    reader = Thread(target=read_output, daemon=True)
    reader.start()
    return lines, reader


def run_command(command, cwd, request):
    result = subprocess.run(
        command, cwd=cwd, input=request + "\n", text=True, stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT, timeout=TIMEOUT,
    )
    if result.returncode:
        raise RuntimeError(f"{request} exited {result.returncode}:\n{result.stdout}")
    return result.stdout.splitlines()


def check_recovery(binary):
    with TemporaryDirectory(prefix="nulang-jobs-") as directory:
        command = [binary, "--store", "json:store", str(SOURCE)]
        with subprocess.Popen(
            command, cwd=directory, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT, text=True,
        ) as process:
            lines, reader = read_process_output(process)
            seen = []
            try:
                process.stdin.write("start\n")
                process.stdin.flush()
                deadline = monotonic() + TIMEOUT
                while (line := lines.get(timeout=max(0, deadline - monotonic()))) is not None:
                    seen.append(line)
                    if line == "report-001 running":
                        break
                else:
                    raise RuntimeError(f"service exited before the crash point: {seen}")
                process.kill()
                if process.wait(timeout=TIMEOUT) == 0:
                    raise RuntimeError("expected the interrupted service to exit abnormally")
            except Empty as error:
                raise RuntimeError(f"service never reached the crash point: {seen}") from error
            finally:
                if process.poll() is None:
                    process.kill()
                process.wait(timeout=TIMEOUT)
                reader.join(timeout=TIMEOUT)

        interrupted = run_command(command, directory, "status")
        if "report-001 status=1 attempts=1" not in interrupted:
            raise RuntimeError(f"expected the first attempt to survive the crash: {interrupted}")

        recovered = run_command(command, directory, "recover")
        expected = ["report-001 recovered attempt=2", "report-001 completed"]
        if [line for line in recovered if line.startswith("report-001 ")] != expected:
            raise RuntimeError(f"unexpected recovery output: {recovered}")

        completed = run_command(command, directory, "status")
        if "report-001 status=2 attempts=2" not in completed:
            raise RuntimeError(f"expected completion to survive a second restart: {completed}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="path to the Nulang executable")
    check_recovery(str(parser.parse_args().binary.resolve()))
    print("PASS: durable job survived a process crash, retried, and stayed completed")
