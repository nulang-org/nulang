"""Package the exact committed standard library alongside legacy CLI archives."""
import argparse
import hashlib
from pathlib import Path
import re
import subprocess
import sys


def package(repo, commit, output):
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("require an exact full commit SHA")

    def git(*args):
        return subprocess.check_output(["git", "-C", str(repo), *args])

    if git("cat-file", "-t", commit).strip() != b"commit":
        raise ValueError("not a commit")
    entries = git("ls-tree", "-r", "-z", commit, "--", "src/stdlib").split(b"\0")
    files = [entry for entry in entries if entry]
    if not files or any(entry.split(b" ", 1)[0] not in (b"100644", b"100755") for entry in files):
        raise ValueError("standard library must contain only regular committed files")
    archive = git("archive", "--format=tar.gz", commit, "--", "src/stdlib")
    output.mkdir(parents=True, exist_ok=True)
    name = "nulang-stdlib.tar.gz"
    (output / name).write_bytes(archive)
    (output / (name + ".sha256")).write_text(f"{hashlib.sha256(archive).hexdigest()}  {name}\n")
    (output / "nulang-stdlib.commit").write_text(commit + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path("."))
    parser.add_argument("--commit", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    try:
        package(args.repo, args.commit, args.output)
    except (ValueError, OSError, subprocess.CalledProcessError) as exc:
        print(exc, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
