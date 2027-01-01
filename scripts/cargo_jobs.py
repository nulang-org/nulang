"""Conservative Linux Cargo job recommendation; does not count swap."""
import argparse
import os
from pathlib import Path

def choose_jobs(cpus, available_mib, reserve_mib, per_job_mib, cap):
    if min(cpus, per_job_mib, cap) < 1 or reserve_mib < 0:
        raise ValueError("invalid resource policy")
    if available_mib is None:
        return 0
    return max(0, min(cpus, cap, (available_mib - reserve_mib) // per_job_mib))

def cgroup_headroom(root, leaf):
    """Return tightest finite ancestor headroom in bytes, or None."""
    if not leaf.is_relative_to(root):
        raise ValueError("cgroup outside mount")
    limits = []
    while True:
        limit = leaf / "memory.max"
        if limit.exists():
            raw = limit.read_text().strip()
            if raw != "max":
                limits.append(max(0, int(raw) - int((leaf / "memory.current").read_text())))
        if leaf == root:
            break
        leaf = leaf.parent
    return min(limits) if limits else None

def available_memory():
    try:
        line = next(x for x in Path("/proc/meminfo").read_text().splitlines()
                    if x.startswith("MemAvailable:"))
        host = int(line.split()[1]) // 1024
        groups = Path("/proc/self/cgroup").read_text().splitlines()
        unified = next((x[3:] for x in groups if x.startswith("0::")), None)
        if unified is None or any("memory" in x.split(":")[1].split(",") for x in groups):
            return None
        root = Path("/sys/fs/cgroup")
        leaf = root / unified.lstrip("/")
        if not leaf.is_dir() or not (root / "cgroup.controllers").exists():
            return None
        headroom = cgroup_headroom(root, leaf)
        return host if headroom is None else min(host, headroom // (1024 * 1024))
    except (OSError, StopIteration, ValueError, IndexError):
        return None

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reserve-mib", type=int, default=4096)
    parser.add_argument("--per-job-mib", type=int, default=2048)
    parser.add_argument("--cap", type=int, default=4)
    args = parser.parse_args()
    try:
        jobs = choose_jobs(len(os.sched_getaffinity(0)), available_memory(),
                           args.reserve_mib, args.per_job_mib, args.cap)
    except (ValueError, OSError) as exc:
        parser.error(str(exc))
    if not jobs:
        parser.exit(1, "Insufficient or unknown available memory; defer build.\n")
    print(jobs)

if __name__ == "__main__":
    main()
