#!/usr/bin/env python3
"""Run checked-in Nulang language-behavior conformance cases.

Every .nula fixture must have exactly one .json expectation; a missing or empty
suite is an error, not a green CI result. This module is importable without
building Rust so its discovery/runner contracts can be unit tested cheaply.
"""

import argparse
import json
import math
import os
import tempfile
from pathlib import Path
import subprocess
import signal
import sys

ROOT = Path(__file__).resolve().parent.parent
BEHAVIOR = ROOT / "conformance" / "behavior"

if __package__:
    from .fixture_options import build_command
else:
    from fixture_options import build_command


class SuiteError(Exception):
    """The conformance suite cannot be evaluated safely."""


def discover_fixtures(directory):
    """Return deterministic source/expectation pairs or reject incomplete suites."""
    directory = Path(directory)
    if not directory.is_dir():
        raise SuiteError(f"missing behavior fixture directory: {directory}")

    sources = sorted(directory.glob("*.nula"))
    expectations = sorted(directory.glob("*.json"))
    source_names = {path.stem for path in sources}
    expectation_names = {path.stem for path in expectations}
    missing = sorted(source_names - expectation_names)
    orphan = sorted(expectation_names - source_names)
    if missing:
        raise SuiteError(f"missing .json expectations for: {', '.join(missing)}")
    if orphan:
        raise SuiteError(f"orphan .json expectations without .nula: {', '.join(orphan)}")
    if not sources:
        raise SuiteError(f"no .nula fixtures found in {directory}")

    return [(path, directory / f"{path.stem}.json") for path in sources]


def load_expectation(path, *, include_options=False):
    with path.open(encoding="utf-8") as stream:
        expected = json.load(stream)
    if not isinstance(expected, dict):
        raise ValueError("expected a JSON object")
    code = expected.get("exit_code", 0)
    stdout = expected.get("stdout", "")
    stderr = expected.get("stderr", "")
    if isinstance(code, bool) or not isinstance(code, int):
        raise ValueError("exit_code must be an integer")
    if not isinstance(stdout, str) or not isinstance(stderr, str):
        raise ValueError("stdout and stderr must be strings")
    return (code, stdout, stderr, expected) if include_options else (code, stdout, stderr)


def execute_case(command, *, cwd, text, timeout, env):
    # The compiler can launch Process.run descendants. A direct-child timeout
    # is insufficient; terminate the fixture's dedicated process group.
    with subprocess.Popen(
        command, cwd=cwd, env=env, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, text=text, start_new_session=True,
    ) as proc:
        try:
            out, err = proc.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            proc.communicate()
            raise
        return subprocess.CompletedProcess(command, proc.returncode, out, err)


def run_suite(nulang_binary, fixtures, working_dir, timeout_seconds=60):
    """Execute cases. Return (passed, failed), without hiding failed fixtures."""
    passed = failed = 0
    for source, specification in fixtures:
        try:
            exp_code, exp_out, exp_err, expected = load_expectation(specification, include_options=True)
            # Each fixture runs as a separate program with a fresh durable
            # state directory. Reusing the CLI default `.nulang/store` silently
            # changes the output of persistent-entity fixtures across runs.
            with tempfile.TemporaryDirectory(prefix="nulang-conformance-") as work:
                store = Path(work) / "store"
                store.mkdir()
                env = os.environ.copy()
                env["NULANG_STORE_PATH"] = str(store)
                env["NULANG_STDLIB"] = str(ROOT / "src" / "stdlib")
                env.pop("NULANG_CONFORMANCE_UNSET_7f3a", None)
                command = build_command(
                    str(Path(nulang_binary).resolve()),
                    str((Path(working_dir) / source).resolve()),
                    expected,
                )
                result = execute_case(
                    command,
                    cwd=work,
                    text=True,
                    timeout=timeout_seconds,
                    env=env,
                )
        except (ValueError, OSError) as exc:
            print(f"FAIL: {source.name} (invalid fixture or execution: {exc})")
            failed += 1
            continue
        except subprocess.TimeoutExpired:
            print(f"FAIL: {source.name} (exceeded {timeout_seconds}s timeout)")
            failed += 1
            continue

        out = result.stdout.strip()
        err = result.stderr.strip()
        mismatches = []
        if result.returncode != exp_code:
            mismatches.append(f"Code: expected {exp_code}, got {result.returncode}")
        if out != exp_out:
            mismatches.append(f"Out: expected {exp_out!r}, got {out!r}")
        # Existing conformance semantics permit extra diagnostic stderr when
        # no substring is requested; preserve this for current runtime cases.
        if exp_err and exp_err not in err:
            mismatches.append(f"Err: expected to contain {exp_err!r}, got {err!r}")
        if mismatches:
            print(f"FAIL: {source.name}")
            for mismatch in mismatches:
                print(f"  {mismatch}")
            failed += 1
        else:
            print(f"PASS: {source.name}")
            passed += 1
    print(f"\n{passed} passed, {failed} failed.")
    return passed, failed


def positive_timeout(value):
    seconds = float(value)
    if not math.isfinite(seconds) or seconds <= 0:
        raise argparse.ArgumentTypeError("timeout must be positive and finite")
    return seconds


def main(argv=()):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, help="qualify this exact prebuilt CLI")
    parser.add_argument("--behavior-dir", type=Path, help="alternative fixture directory")
    parser.add_argument("--timeout", type=positive_timeout, default=60)
    args = parser.parse_args(argv)
    try:
        # Reject vacuous/incomplete suites *before* the expensive Rust build.
        fixtures = discover_fixtures((args.behavior_dir or BEHAVIOR).resolve())
        if args.binary is not None:
            nulang_binary = args.binary.resolve()
        else:
            subprocess.run(["cargo", "build", "--locked", "--quiet"], cwd=ROOT, check=True)
            metadata = json.loads(
                subprocess.check_output(
                    ["cargo", "metadata", "--format-version", "1", "--no-deps"],
                    cwd=ROOT,
                )
            )
            nulang_binary = Path(metadata["target_directory"]) / "debug" / "nulang"
        if not nulang_binary.is_file() or not os.access(nulang_binary, os.X_OK):
            raise SuiteError(f"compiled Nulang binary missing: {nulang_binary}")
        passed, failed = run_suite(nulang_binary, fixtures, ROOT, timeout_seconds=args.timeout)
        return 1 if failed or not passed else 0
    except (SuiteError, OSError, subprocess.CalledProcessError, ValueError, KeyError) as exc:
        print(f"conformance runner failed: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
