#[test]
fn runtime_cache_is_the_portable_engine_type() {
    let mut store: nulang_fabric::cache::CacheStore = nulang::runtime::CacheStore::new();
    store.set_bytes(b"key", b"value", None, 1).unwrap();
    assert_eq!(
        store.get(b"key", 1),
        Some(nulang::runtime::CacheValueView::Bytes(b"value"))
    );
}

#[cfg(all(unix, feature = "cache-server"))]
#[test]
fn legacy_cli_entrypoint_remains_available() {
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_nulang-fabric"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(result.status.success());
    assert!(String::from_utf8_lossy(&result.stdout).contains("nulang-fabric"));
}
