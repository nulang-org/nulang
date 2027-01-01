#!/usr/bin/env bash
set -euo pipefail

FEATURES="mobile-runtime"

echo "==> Checking interpreter-only mobile runtime"
cargo check --locked --lib --no-default-features --features "$FEATURES"

echo "==> Running library tests for mobile runtime profile"
cargo test --locked --lib --no-default-features --features "$FEATURES"

echo "==> Auditing runtime dependency graph"
tree="$(cargo tree --locked --no-default-features --features "$FEATURES" --edges normal,build)"
printf '%s\n' "$tree"

forbidden='(^|[[:space:]├└│─])(cranelift([[:alnum:]_-]*)?|wasmtime|libloading)[[:space:]]v'
if printf '%s\n' "$tree" | grep -Eiq "$forbidden"; then
  echo "ERROR: mobile-runtime dependency graph contains native codegen/dynamic-loader crates" >&2
  printf '%s\n' "$tree" | grep -Ei "$forbidden" >&2 || true
  exit 1
fi

cargo metadata --locked --format-version 1 --no-deps | \
  python3 "$(dirname "$0")/check_mobile_runtime_features.py"

echo "mobile-runtime profile: OK"
