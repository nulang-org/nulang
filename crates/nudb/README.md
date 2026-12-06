# NuDB storage engine (experimental)

Independent in-workspace Rust library. The package is deliberately unpublished and not an
SQL database or production persistence backend. NuLang re-exports its database module
for source compatibility; managed actor-transition codecs and runtime persistence
stay in NuLang. The crate has no reverse compiler, runtime, or cloud dependency.

Run `cargo test --locked -p nudb` from the workspace. The moved golden files must
retain their original Git blobs. The root integration test target names are retained
during migration; the independent suite owns storage correctness. The opt-in
`fault-injection` feature exists solely to exercise the runtime adapter's original
fault tests; normal consumer builds must not enable it. The release/hosted-admission
gates #2298, #1444, and dporkka/nulang-cloud#1180 remain mandatory.

Source baseline: nulang-org/nulang #2926
`ff66a7a0d1ef9562cc97ea740f7c19ffaef8b9fe`,
tree `a6d0452dd78b71ab098d78890a6f7f8748fdad06`.
It retains #2921 and #2910 ancestry. The fully owned prefix guard and its regression
and managed history scan tests are explicitly ported from independent #2908
`afb7becee8e552271c6c9c22de61de53bb42f150`; the newer receipt-bound adapter is retained. The donor shared backend
conformance tests are restored byte-for-byte on the consumer side.
The independent #2908 lineage is retained as a second merge parent. Its older
method spelling is reconciled against the newer receipt-bound adapter; the
checked sequence/recovery code from #2910 remains unchanged.
No format, receipt encoding, ownership protocol, or default runtime backend change
is intended. Repository migration requires independent review, exact candidate
qualification, and separate cross-repository checks. No production storage migration.
