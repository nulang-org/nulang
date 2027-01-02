# Durable jobs

This single-worker service tracks one job, `report-001`. A supervised actor
stores its status and attempt count in the JSON store. Status codes are
`0` (new), `1` (running), and `2` (completed).

## Reproduce a process crash

From this directory, with Python 3 and the Nulang executable available:

```text
python3 check_recovery.py /path/to/nulang
```

On Windows, use `python` and the path to `nulang.exe`. The check uses a fresh
store, kills the process after its first attempt is recorded, and restarts it
against the same store. It verifies that the second attempt completes and
that the completion and attempt count survive another restart.

To walk through it manually, start with a new store directory:

```text
nulang --store json:jobs-demo-store jobs.nula
```

1. Enter `start`. Wait for `report-001 running`, then end the process with
   Ctrl+C. The program waits for more input at this point. Entering `finish`
   instead would complete the first attempt without a crash.
2. Run the same command with the same store and enter `status`. You should
   see `report-001 status=1 attempts=1`.
3. Run it again and enter `recover`. You should see
   `report-001 recovered attempt=2` followed by `report-001 completed`.
4. Run it again and enter `status`. You should see
   `report-001 status=2 attempts=2`.

## Recovery contract

The entry point starts the same persistent actor first on each run. The
runtime uses its actor ID to locate the snapshot. Keep the spawn order and
state schema fixed across runs of this example. The job ID is a separate
application identifier.

Recovery runs a second attempt explicitly. The stdin command and pending
mailbox messages are process-local. Run one process per store directory. The
automated check covers process termination after the first attempt is recorded
and before completion. Host power loss and state schema upgrades need their
own tests.

A real job can crash after an external operation succeeds and before the
completed status is saved. When adding such an operation, send `report-001`
as an idempotency key and use a receiver that durably deduplicates repeated
requests with that key. This service performs no external operations.
