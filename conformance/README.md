# Nulang Conformance Suite

This directory is the independent, reference behavioral specification for Nulang.
It is an artifact of the language, not the implementation: any future runtime
(e.g., the bootstrap compiler) must pass these cases to be considered a
conforming Nulang implementation.

- `grammar/`: Syntax positive/negative cases (run against parser directly).
- `behavior/`: End-to-end execution cases (`.nula` + expected `.json` output).

Run with `./run.py`.

Use `./conformance/run.py --binary /path/to/nulang` to qualify an explicit
prebuilt executable without a debug rebuild. The runner uses the checked-in
stdlib, a separate working directory and persistence store for every case,
and a per-case timeout (`--timeout`, default 60 seconds).
Resource grants are denied by default; trusted fixtures may declare
`"capabilities": ["fs", "os"]` in their JSON. These are coarse resource
grants, not a security sandbox. Run only trusted fixture sources.
Run harness tests with:
`python3 -m unittest discover -s scripts/tests -p 'test_conformance*.py'`.
