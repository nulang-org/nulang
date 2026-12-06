#!/usr/bin/env python3
"""Non-vacuous stdio LSP integration check against an explicit executable.

Run: python3 scripts/test_lsp_cli.py --binary /path/to/nulang
Requires a binary built with LSP support; absence is a failure, not a skip.
"""
import argparse
import json
from pathlib import Path
import queue
import subprocess
import tempfile
import threading
import time


def read_messages(stream, messages):
    try:
        while True:
            headers = {}
            while True:
                line = stream.readline(8193)
                if not line:
                    raise EOFError("LSP closed stdout")
                if line == b"\r\n":
                    break
                if len(line) > 8192 or b":" not in line:
                    raise ValueError("invalid LSP header")
                name, value = line.split(b":", 1)
                headers[name.lower()] = value.strip()
            size = int(headers[b"content-length"])
            if not 0 < size <= 4 * 1024 * 1024:
                raise ValueError("invalid LSP frame size")
            payload = stream.read(size)
            if len(payload) != size:
                raise EOFError("truncated LSP frame")
            messages.put(json.loads(payload))
    except Exception as exc:
        messages.put(exc)


def qualify(binary):
    with tempfile.TemporaryDirectory(prefix="nulang-lsp-") as tmp:
        root = Path(tmp)
        with (root / "stderr.log").open("w+b") as stderr:
            proc = subprocess.Popen(
                [str(binary), "--lsp"], cwd=root,
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=stderr,
            )
            messages = queue.Queue()
            reader = threading.Thread(
                target=read_messages, args=(proc.stdout, messages), daemon=True
            )
            reader.start()

            def send(method, params=None, request_id=None):
                body = {"jsonrpc": "2.0", "method": method}
                if params is not None:
                    body["params"] = params
                if request_id is not None:
                    body["id"] = request_id
                data = json.dumps(body).encode()
                proc.stdin.write(
                    f"Content-Length: {len(data)}\r\n\r\n".encode() + data
                )
                proc.stdin.flush()

            def receive(predicate):
                deadline = time.monotonic() + 5
                while True:
                    remaining = deadline - time.monotonic()
                    if remaining <= 0:
                        raise TimeoutError("expected LSP response did not arrive")
                    message = messages.get(timeout=remaining)
                    if isinstance(message, Exception):
                        raise message
                    if predicate(message):
                        return message

            def result(request_id):
                reply = receive(lambda m: m.get("id") == request_id)
                assert "error" not in reply and "result" in reply, reply
                return reply["result"]

            uri = (root / "main.nula").as_uri()

            def diagnostics():
                return receive(
                    lambda m: m.get("method") == "textDocument/publishDiagnostics"
                    and m["params"]["uri"] == uri
                )["params"]["diagnostics"]

            try:
                send("initialize", {
                    "processId": None, "rootUri": root.as_uri(), "capabilities": {}
                }, 1)
                assert result(1)["capabilities"]["renameProvider"]
                print("PASS initialize")
                send("initialized", {})
                send("textDocument/didOpen", {"textDocument": {
                    "uri": uri, "languageId": "nulang", "version": 1,
                    "text": "fn main() = unknown_identifier + 1\n",
                }})
                assert diagnostics(), "invalid document must publish diagnostics"
                print("PASS didOpen diagnostics")
                source = "fn helper() = 42\nfn main() = helper()\n"
                send("textDocument/didChange", {
                    "textDocument": {"uri": uri, "version": 2},
                    "contentChanges": [{"text": source}],
                })
                assert not diagnostics(), "valid replacement must clear diagnostics"
                print("PASS didChange clears diagnostics")
                send("textDocument/completion", {
                    "textDocument": {"uri": uri},
                    "position": {"line": 0, "character": 0},
                }, 2)
                items = result(2)
                assert (items if isinstance(items, list) else items["items"])
                print("PASS completion")
                send("textDocument/rename", {
                    "textDocument": {"uri": uri},
                    "position": {"line": 0, "character": 4},
                    "newName": "renamed",
                }, 3)
                edits = result(3)["changes"][uri]
                assert len(edits) == 2, edits
                assert all(e["newText"] == "renamed" for e in edits), edits
                assert {e["range"]["start"]["line"] for e in edits} == {0, 1}, edits
                print("PASS rename declaration and reference")
                send("shutdown", request_id=4)
                assert result(4) is None
                send("exit")
                proc.stdin.close()
                assert proc.wait(timeout=5) == 0
                print("PASS shutdown and exit")
            except Exception:
                stderr.seek(0)
                print(stderr.read(16384).decode(errors="replace"))
                raise
            finally:
                if proc.poll() is None:
                    proc.kill()
                    proc.wait(timeout=5)
                proc.stdout.close()
                if not proc.stdin.closed:
                    proc.stdin.close()
                reader.join(timeout=1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    args = parser.parse_args()
    qualify(args.binary.resolve(strict=True))
