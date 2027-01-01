#!/usr/bin/env python3
"""Validate Cargo feature ownership for the interpreter-only mobile profile."""

import json
import sys

NATIVE_DEPENDENCIES = frozenset({
    "dep:cranelift", "dep:cranelift-jit", "dep:cranelift-module",
    "dep:cranelift-native", "dep:cranelift-frontend",
    "dep:cranelift-codegen", "dep:target-lexicon",
})
FORBIDDEN_MOBILE = frozenset({
    "native-codegen", "ffi", "dep:wasmtime", "dep:libloading", "dep:libffi",
})

def feature_closure(features, root):
    """Walk local feature aliases, retaining dependency activations as leaves."""
    if root not in features:
        raise ValueError("missing feature: " + root)
    seen = set()
    pending = [root]
    while pending:
        name = pending.pop()
        if name in seen:
            continue
        seen.add(name)
        pending.extend(features.get(name, []))
    return seen

def check_features(features):
    missing = sorted(NATIVE_DEPENDENCIES - set(features.get("native-codegen", [])))
    if missing:
        raise ValueError("native-codegen missing dependency ownership: " + ", ".join(missing))
    mobile = feature_closure(features, "mobile-runtime")
    forbidden = sorted(
        x for x in mobile if x in FORBIDDEN_MOBILE or x.startswith("dep:cranelift")
    )
    if forbidden:
        raise ValueError("mobile-runtime enables forbidden features: " + ", ".join(forbidden))
    if "native-codegen" not in feature_closure(features, "default"):
        raise ValueError("default builds must retain native-codegen")

def main():
    metadata = json.load(sys.stdin)
    root = next(p for p in metadata["packages"] if p["name"] == "nulang")
    try:
        check_features(root["features"])
    except ValueError as error:
        raise SystemExit(str(error)) from error
    print("mobile-runtime feature ownership: OK")

if __name__ == "__main__":
    main()
