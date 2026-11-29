"""Opt-in, cooperative Linux host build admission."""
import argparse
import contextlib
import fcntl
import hashlib
import os
from pathlib import Path
import shutil
import subprocess

from cargo_jobs import available_memory, choose_jobs

@contextlib.contextmanager
def build_lock(path):
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    fd = os.open(path, os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield fd
    finally:
        os.close(fd)

def target_path(worktree, root):
    key = hashlib.sha256(os.fsencode(worktree.resolve())).hexdigest()
    return root / key

def check_space(path, minimum_bytes):
    if minimum_bytes < 0:
        raise ValueError("negative disk reserve")
    if shutil.disk_usage(path).free < minimum_bytes:
        raise OSError("Insufficient free build storage")

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target-root", type=Path, required=True)
    parser.add_argument("--reserve-mib", type=int, default=4096)
    parser.add_argument("--per-job-mib", type=int, default=2048)
    parser.add_argument("--cap", type=int, default=4)
    parser.add_argument("--min-free-gib", type=int, default=30)
    parser.add_argument("action", choices=["build", "check", "test", "bench", "clippy"])
    args = parser.parse_args()
    try:
        worktree = Path(subprocess.check_output(
            ["git", "rev-parse", "--show-toplevel"], text=True).strip())
        lock = Path.home() / ".local/state/nulang/build.lock"
        with build_lock(lock) as fd:
            jobs = choose_jobs(len(os.sched_getaffinity(0)), available_memory(),
                               args.reserve_mib, args.per_job_mib, args.cap)
            if not jobs:
                raise OSError("Insufficient or unknown memory")
            root = args.target_root.resolve(strict=True)
            check_space(root, args.min_free_gib * 1024**3)
            target = target_path(worktree, root)
            target.mkdir(exist_ok=True)
            if target.is_symlink():
                raise OSError("Symlink target directory refused")
            check_space(target, args.min_free_gib * 1024**3)
            env = dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS=str(jobs))
            return subprocess.call(["cargo", args.action, "--locked", "--jobs", str(jobs)],
                                   cwd=worktree, env=env, pass_fds=(fd,))
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        parser.exit(1, f"Build deferred: {exc}\n")

if __name__ == "__main__":
    raise SystemExit(main())
