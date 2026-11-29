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

def available_memory():
    try:
        line = next(x for x in Path("/proc/meminfo").read_text().splitlines()
                    if x.startswith("MemAvailable:"))
        return int(line.split()[1]) // 1024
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
