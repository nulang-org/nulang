#![cfg(unix)]
use nulang::database::{
    generation_registry::GenerationRegistry,
    managed_storage::ManagedTablet,
    sst_manifest::ManifestStore,
    store::WalBackedTablet,
    tablet::{KeyRange, TabletDescriptor, TabletError, TabletId, TabletMutation, TransactionId},
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

fn directory() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "nudb-managed-prefix-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&path).unwrap();
    for name in ["seal", "registry", "next"] {
        std::fs::create_dir(path.join(name)).unwrap();
    }
    path
}
fn descriptor() -> TabletDescriptor {
    TabletDescriptor::new(
        TabletId::new(97).unwrap(),
        KeyRange::new(b"a".to_vec(), Some(b"z".to_vec())).unwrap(),
        7,
    )
    .unwrap()
}
fn put(key: &[u8]) -> TabletMutation {
    TabletMutation::Put {
        key: key.to_vec(),
        value: vec![1],
    }
}
fn setup(root: &Path) -> ManagedTablet {
    let mut raw = WalBackedTablet::open(descriptor(), root.join("tablet.wal")).unwrap();
    raw.commit_idempotent(
        TransactionId::new([1; 16]),
        vec![put(b"p1"), put(b"p2"), put(b"q1")],
    )
    .unwrap();
    raw.commit_idempotent(TransactionId::new([9; 16]), vec![put(b"q2")])
        .unwrap();
    let mut seal = ManifestStore::create(root.join("seal"), 97, 7).unwrap();
    raw.flush_sst_shadow(&mut seal, 1).unwrap();
    raw.flush_sst_shadow(&mut seal, 1).unwrap();
    raw.seal_sst_recovery(&mut seal).unwrap();
    raw.reclaim_to_sealed_sst(&seal).unwrap();
    let registry = GenerationRegistry::create(root.join("registry"), 97, 7).unwrap();
    ManagedTablet::adopt(raw, registry, seal).unwrap()
}
fn reopen(root: &Path, seal: &str) -> ManagedTablet {
    ManagedTablet::open(
        descriptor(),
        root.join("tablet.wal"),
        root.join(seal),
        GenerationRegistry::open(root.join("registry"), 97, 7).unwrap(),
    )
    .unwrap()
}

#[test]
fn bounded_scan_counts_tombstones_and_nonmatches_without_crossing_prefix() {
    let root = directory();
    let mut managed = setup(&root);
    managed
        .commit_idempotent(
            TransactionId::new([2; 16]),
            vec![
                TabletMutation::Delete {
                    key: b"p1".to_vec(),
                },
                put(b"p3"),
            ],
        )
        .unwrap();
    assert_eq!(
        managed.has_matching_live_key_with_prefix_from(b"p", b"p", 2, |k| k == b"p3"),
        Err(TabletError::PrefixScanLimitExceeded { limit: 2 })
    );
    assert!(managed
        .has_matching_live_key_with_prefix_from(b"p", b"p", 3, |k| k == b"p3")
        .unwrap());
    assert!(!managed
        .has_matching_live_key_with_prefix_from(b"p", b"p", 3, |k| k == b"p1" || k == b"q1")
        .unwrap());
    assert!(managed
        .has_matching_live_key_with_prefix_from(b"p", b"p2", 1, |k| k == b"p2")
        .unwrap());
    assert_eq!(
        managed.has_matching_live_key_with_prefix_from(b"p", b"p", 0, |_| false),
        Err(TabletError::PrefixScanLimitExceeded { limit: 0 })
    );
    drop(managed);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn invalid_scan_ranges_fail_closed() {
    let root = directory();
    let managed = setup(&root);
    for (prefix, start) in [
        (&b""[..], &b"p"[..]),
        (&b"p"[..], &b"q"[..]),
        (&b"z"[..], &b"z"[..]),
    ] {
        assert_eq!(
            managed.has_matching_live_key_with_prefix_from(prefix, start, 10, |_| true),
            Err(TabletError::InvalidPrefixScanRange)
        );
    }
    assert!(!managed
        .has_matching_live_key_with_prefix_from(b"x", b"x", 0, |_| true)
        .unwrap());
    drop(managed);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn bounded_scan_survives_managed_compaction_and_reopen() {
    let root = directory();
    let mut managed = setup(&root);
    managed
        .commit_idempotent(TransactionId::new([2; 16]), vec![put(b"p3")])
        .unwrap();
    managed
        .compact(ManifestStore::create(root.join("next"), 97, 7).unwrap())
        .unwrap();
    drop(managed);
    let managed = reopen(&root, "next");
    assert!(managed
        .has_matching_live_key_with_prefix_from(b"p", b"p", 3, |k| k == b"p3")
        .unwrap());
    assert!(!managed
        .has_matching_live_key_with_prefix_from(b"p", b"p", 3, |k| k == b"q1")
        .unwrap());
    assert!(WalBackedTablet::open(descriptor(), root.join("tablet.wal")).is_err());
    drop(managed);
    std::fs::remove_dir_all(root).unwrap();
}
