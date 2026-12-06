# NuLang Fabric (experimental workspace extraction)

This crate owns the portable cache, RESP parsing, dispatch/routing, WAL and cache reactor. It is not a separate broker implementation. NuLang re-exports these same modules via its historical runtime paths. Actor-native messaging, durable stream replication, and consumer epochs remain in the NuLang runtime until their dependency boundaries are qualified.

```sh
cargo test --locked -p nulang-fabric --no-default-features
cargo test --locked -p nulang-fabric --features cache-server
cargo run --locked -p nulang-fabric --features cache-server --bin nulang-fabric-server -- --help
```

The new standalone executable is named `nulang-fabric-server` inside the monorepo to avoid Cargo output collisions with the existing `nulang-fabric` executable; both use the same CLI implementation. Existing durability, mTLS and loopback admission rules remain unchanged. Unix-only durable paths retain their platform gates. The package is intentionally not publishable until cross-platform qualification, independent review and release approval. It uses the parent Apache-2.0 license. No production-readiness, Redis parity or hosted-service claim is implied.

Cloud ADR-005 remains authoritative for hosted placement, tenancy, quotas and billing. A separate repository must preserve source and security provenance, exact qualified heads, dependency lock and downstream compatibility; do not fork the engine.
