#![cfg(unix)]
use nulang::database::{
    managed_storage::ManagedTablet, sst_manifest::ManifestStore, tablet::TransactionId,
};
use nulang::runtime::{DurableTransition, ManagedNuDbTransitionJournal};
use std::io;

#[test]
fn managed_journal_ambiguous_commit_fences_until_reopen() {
    use nulang::database::interruption::{with_interruption, StorageInterruptionPoint};
    let f = JournalFaultFixture::new();
    let mut journal = f.open("old");
    let first = fault_transition(1);
    let receipt = journal.commit_transition(first.clone()).unwrap();
    let second = fault_transition(2);
    assert!(
        with_interruption(StorageInterruptionPoint::WalAfterSync, || journal
            .commit_transition(second.clone()))
        .is_err()
    );
    assert!(journal.load_transition(41, 1).is_err());
    assert!(journal.verify_actor_history(41).is_err());
    assert!(journal.commit_transition(first.clone()).is_err());
    drop(journal);
    let mut journal = f.open("old");
    assert_eq!(journal.commit_transition(first).unwrap(), receipt);
    let before = journal.tablet_sequence();
    assert_eq!(
        journal.commit_transition(second.clone()).unwrap().digest,
        second.digest().unwrap()
    );
    assert_eq!(journal.tablet_sequence(), before);
    assert_eq!(
        journal.verify_actor_history(41).unwrap().unwrap().sequence,
        2
    );
}

#[test]
fn managed_journal_interrupted_rotation_fences_and_recovers() {
    use nulang::database::interruption::{with_interruption, StorageInterruptionPoint};
    for point in [
        StorageInterruptionPoint::RegistryBeforeRename,
        StorageInterruptionPoint::WalReclaimAfterRename,
    ] {
        let f = JournalFaultFixture::new();
        let mut journal = f.open("old");
        let first = fault_transition(1);
        let receipt = journal.commit_transition(first.clone()).unwrap();
        let before = journal.tablet_sequence();
        let next = ManifestStore::create(f.0.join("next"), 1, 1).unwrap();
        assert!(with_interruption(point, || journal.rotate(next, before)).is_err());
        assert!(journal.load_tail_position(41).is_err());
        assert!(journal.commit_transition(first.clone()).is_err());
        drop(journal);
        let mut journal = f.try_open("old").or_else(|_| f.try_open("next")).unwrap();
        assert_eq!(journal.commit_transition(first).unwrap(), receipt);
        assert_eq!(journal.tablet_sequence(), before);
    }
}

struct JournalFaultFixture(std::path::PathBuf);
impl JournalFaultFixture {
    fn descriptor() -> nulang::database::tablet::TabletDescriptor {
        use nulang::database::tablet::{KeyRange, TabletDescriptor, TabletId};
        TabletDescriptor::new(
            TabletId::new(1).unwrap(),
            KeyRange::new(vec![], None).unwrap(),
            1,
        )
        .unwrap()
    }
    fn new() -> Self {
        use nulang::database::{generation_registry::GenerationRegistry, store::WalBackedTablet};
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "managed-fault-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&dir).unwrap();
        for name in ["old", "next", "registry"] {
            std::fs::create_dir(dir.join(name)).unwrap();
        }
        let mut raw = WalBackedTablet::open(Self::descriptor(), dir.join("data.wal")).unwrap();
        raw.commit_idempotent(TransactionId::new([0; 16]), vec![])
            .unwrap();
        let mut manifest = ManifestStore::create(dir.join("old"), 1, 1).unwrap();
        raw.flush_sst_shadow(&mut manifest, 64).unwrap();
        raw.seal_sst_recovery(&mut manifest).unwrap();
        raw.reclaim_to_sealed_sst(&manifest).unwrap();
        let registry = GenerationRegistry::create(dir.join("registry"), 1, 1).unwrap();
        drop(ManagedTablet::adopt(raw, registry, manifest).unwrap());
        Self(dir)
    }
    fn try_open(&self, generation: &str) -> io::Result<ManagedNuDbTransitionJournal> {
        use nulang::database::generation_registry::GenerationRegistry;
        let registry = GenerationRegistry::open(self.0.join("registry"), 1, 1)?;
        ManagedNuDbTransitionJournal::from_managed(ManagedTablet::open(
            Self::descriptor(),
            self.0.join("data.wal"),
            self.0.join(generation),
            registry,
        )?)
    }
    fn open(&self, generation: &str) -> ManagedNuDbTransitionJournal {
        self.try_open(generation).unwrap()
    }
}
fn fault_transition(sequence: u64) -> DurableTransition {
    DurableTransition {
        version: nulang::runtime::DURABLE_TRANSITION_VERSION,
        actor_id: 41,
        activation_epoch: 1,
        sequence,
        expected_previous_sequence: sequence - 1,
        command: None,
        snapshot: None,
        workflow_events: vec![],
        domain_events: vec![],
        durable_effects: vec![],
        outbox: vec![],
    }
}
