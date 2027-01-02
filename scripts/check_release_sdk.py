#!/usr/bin/env python3
"""Exercise the public CLI and the files unpacked from the same SDK archive."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory


def run(cwd, *args):
    result = subprocess.run(
        args, cwd=cwd, check=True, text=True, stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT, timeout=60,
    )
    print(result.stdout, end="", flush=True)
    return result.stdout


def initialize_tool(cwd, binary, flag, request):
    payload = json.dumps(request).encode("utf-8")
    frame = f"Content-Length: {len(payload)}\r\n\r\n".encode("ascii") + payload
    result = subprocess.run(
        [binary, flag], cwd=cwd, input=frame, capture_output=True, timeout=30,
    )
    if result.returncode:
        raise RuntimeError(f"{flag} exited {result.returncode}: {result.stderr!r}")

    header, separator, body = result.stdout.partition(b"\r\n\r\n")
    if not separator or not header.lower().startswith(b"content-length:"):
        raise RuntimeError(f"{flag} did not send a protocol response: {result.stdout!r}")
    length = int(header.splitlines()[0].split(b":", 1)[1])
    return json.loads(body[:length])


def check_sdk(binary, sdk):
    for file in ("README.md", "LICENSE", "NOTICE"):
        if not (sdk / file).is_file():
            raise RuntimeError(f"SDK is missing {file}")

    with TemporaryDirectory(prefix="nulang-sdk-") as directory:
        root = Path(directory)
        run(root, binary, "--version")
        lsp = initialize_tool(root, binary, "--lsp", {
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"capabilities": {}},
        })
        if lsp.get("id") != 1 or "capabilities" not in lsp.get("result", {}):
            raise RuntimeError(f"unexpected language-server response: {lsp}")
        dap = initialize_tool(root, binary, "--dap", {
            "seq": 1, "type": "request", "command": "initialize", "arguments": {},
        })
        if dap.get("request_seq") != 1 or dap.get("success") is not True:
            raise RuntimeError(f"unexpected debug-adapter response: {dap}")

        run(root, binary, "nula", "new", "release_app")
        run(root, binary, "nula", "new", "release_lib", "--template", "lib")

        app = root / "release_app"
        run(app, binary, "nula", "add", "release_lib", "--path", "../release_lib")
        (app / "src" / "main.nula").write_text(
            'import stdlib::math\n'
            'fn main() {\n'
            '  perform IO.print("SDK answer: " + perform Int.to_string(abs(-42)))\n'
            '}\n',
            encoding="utf-8",
        )
        run(app, binary, "fmt", "src/main.nula")
        run(app, binary, "fmt", "--check", "src/main.nula")
        run(app, binary, "nula", "build")
        lockfile = (app / "Nulang.lock").read_text(encoding="utf-8")
        if "release_lib" not in lockfile:
            raise RuntimeError("the local dependency was not recorded in Nulang.lock")
        test_output = run(root / "release_lib", binary, "nula", "test")
        if "test_add.nula" not in test_output:
            raise RuntimeError("the generated library test was not executed")

        artifact = app / ".nula" / "dist" / "release_app.nbc"
        if "SDK answer: 42" not in run(app, binary, str(artifact)).splitlines():
            raise RuntimeError("the compiled app did not execute the bundled stdlib function")
        run(root, sys.executable, str(sdk / "durable_jobs" / "check_recovery.py"), binary)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("sdk", type=Path)
    args = parser.parse_args()
    try:
        check_sdk(str(args.binary.resolve()), args.sdk.resolve())
    except subprocess.CalledProcessError as error:
        print(error.stdout, end="", file=sys.stderr)
        raise SystemExit(f"{error.cmd} exited with status {error.returncode}") from error
