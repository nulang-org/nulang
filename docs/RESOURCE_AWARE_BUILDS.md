# Resource-aware Cargo builds (initial host-only policy)

On a dedicated Linux host, run:

```sh
jobs=$(python3 scripts/cargo_jobs.py --reserve-mib 8192 --cap 6) &&
  CARGO_TARGET_DIR="$PWD/target" cargo build --locked --jobs "$jobs"
```

For Gertrude start with a 4096 MiB reserve and cap of four.
The 2048 MiB per-job estimate is provisional, not a measured peak.
Use a separate target directory for each worktree. Do not delete shared
build directories to recover space without checking active users.

This helper is advisory: it samples host memory once, does not enforce
a cross-process lock, accounts for finite cgroup v2 ancestor limits on the standard Linux mount, and
cannot guarantee that compiler or linker peaks fit. Do not use it as
a container admission controller. Legacy cgroup v1 and nonstandard mounts are not supported; the helper refuses unknown layouts. CI integration requires container validation and locking.

Measure elapsed time and peak RSS before changing the policy.

## Cooperative admission wrapper

Create a private target root on a verified SSD, then run:

```sh
mkdir -p "$HOME/.cache/nulang-targets"
python3 scripts/cargo_admission.py --target-root "$HOME/.cache/nulang-targets" --reserve-mib 8192 --cap 6 --min-free-gib 50 check
```

The wrapper refuses overlapping wrapper invocations by the same Unix user,
checks free disk space before launching Cargo, and hashes the canonical
worktree path for target isolation. It does not reserve disk blocks or
coordinate other users, containers, or direct Cargo invocations. Keep the
lock file in place; removing it while a build runs breaks coordination.
