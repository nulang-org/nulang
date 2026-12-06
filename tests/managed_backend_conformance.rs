#![cfg(unix)]
//! Common RFC 0022 admission and recovery fixture. NuDB remains a prototype
//! journal, not a full PersistenceStore; no runtime cutover is implied.
use nulang::database::{
    generation_registry::GenerationRegistry,
    managed_storage::ManagedTablet,
    sst_manifest::ManifestStore,
    store::WalBackedTablet,
    tablet::{KeyRange, TabletDescriptor, TabletId, TransactionId},
};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use nulang::runtime::{
    ActorSnapshot, DurableCommit, DurableOutboxMessage, DurableTailPosition, DurableTransition,
    EventEntry, JournalEntry, ManagedNuDbTransitionJournal, MemoryStore, PersistedValue,
    PersistenceStore, WorkflowEvent, DURABLE_TRANSITION_VERSION,
};

static NEXT: AtomicU64 = AtomicU64::new(0);

fn fixture_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "nulang-backend-conformance-{}-{}-{}",
        name,
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&dir).unwrap();
    dir
}

fn descriptor() -> TabletDescriptor {
    TabletDescriptor::new(
        TabletId::new(1).unwrap(),
        KeyRange::new(vec![], None).unwrap(),
        1,
    )
    .unwrap()
}

fn adopt(root: &Path) -> ManagedNuDbTransitionJournal {
    for name in ["old", "next", "registry"] {
        std::fs::create_dir(root.join(name)).unwrap();
    }
    let mut raw = WalBackedTablet::open(descriptor(), root.join("state.wal")).unwrap();
    raw.commit_idempotent(TransactionId::new([0; 16]), vec![])
        .unwrap();
    let mut seal = ManifestStore::create(root.join("old"), 1, 1).unwrap();
    raw.flush_sst_shadow(&mut seal, 1).unwrap();
    raw.seal_sst_recovery(&mut seal).unwrap();
    raw.reclaim_to_sealed_sst(&seal).unwrap();
    let registry = GenerationRegistry::create(root.join("registry"), 1, 1).unwrap();
    ManagedNuDbTransitionJournal::from_managed(ManagedTablet::adopt(raw, registry, seal).unwrap())
        .unwrap()
}

fn reopen(root: &Path) -> ManagedNuDbTransitionJournal {
    let registry = GenerationRegistry::open(root.join("registry"), 1, 1).unwrap();
    ManagedNuDbTransitionJournal::from_managed(
        ManagedTablet::open(
            descriptor(),
            root.join("state.wal"),
            root.join("next"),
            registry,
        )
        .unwrap(),
    )
    .unwrap()
}

fn transition(actor: u64, sequence: u64, epoch: u64) -> DurableTransition {
    DurableTransition {
        version: DURABLE_TRANSITION_VERSION,
        actor_id: actor,
        activation_epoch: epoch,
        sequence,
        expected_previous_sequence: sequence - 1,
        command: Some(JournalEntry {
            sequence,
            behavior_id: 7,
            payload: vec![PersistedValue::Int(sequence as i64)],
        }),
        snapshot: Some(ActorSnapshot {
            actor_id: actor,
            sequence,
            activation_epoch: epoch,
            state: [("counter".to_string(), PersistedValue::Int(sequence as i64))]
                .into_iter()
                .collect(),
            ..ActorSnapshot::default()
        }),
        workflow_events: vec![WorkflowEvent::TimerSet {
            sequence,
            replay_id: None,
            name: "retry".into(),
            duration_ms: 250,
        }],
        domain_events: vec![EventEntry {
            sequence,
            field_name: "counter".into(),
            event_name: "Updated".into(),
            args: vec![],
            value: PersistedValue::Int(sequence as i64),
        }],
        durable_effects: vec![],
        outbox: vec![DurableOutboxMessage {
            destination_actor_id: 999,
            ordinal: 0,
            behavior_id: 9,
            payload: vec![PersistedValue::Int(sequence as i64)],
        }],
    }
}

trait Backend {
    fn commit(&mut self, tx: DurableTransition) -> io::Result<DurableCommit>;
    fn tail(&self, actor: u64) -> io::Result<Option<DurableTailPosition>>;
    fn assert_records(&self, actor: u64, sequence: u64);
}

impl Backend for ManagedNuDbTransitionJournal {
    fn commit(&mut self, tx: DurableTransition) -> io::Result<DurableCommit> {
        self.commit_transition(tx)
    }
    fn tail(&self, actor: u64) -> io::Result<Option<DurableTailPosition>> {
        self.verify_actor_history(actor)
    }
    fn assert_records(&self, actor: u64, sequence: u64) {
        let tx = self.load_transition(actor, sequence).unwrap().unwrap();
        assert_eq!(
            tx.snapshot.unwrap().state["counter"],
            PersistedValue::Int(sequence as i64)
        );
        assert_eq!(
            tx.command.unwrap().payload,
            vec![PersistedValue::Int(sequence as i64)]
        );
        assert_eq!(tx.workflow_events.len(), 1);
        assert_eq!(tx.domain_events.len(), 1);
        assert_eq!(tx.outbox.len(), 1);
        assert!(self.load_transition(actor, sequence + 1).unwrap().is_none());
    }
}

struct Store<S>(S);

impl<S: PersistenceStore> Backend for Store<S> {
    fn commit(&mut self, tx: DurableTransition) -> io::Result<DurableCommit> {
        self.0.commit_transition(tx)
    }
    fn tail(&self, actor: u64) -> io::Result<Option<DurableTailPosition>> {
        self.0.load_durable_tail_position(actor)
    }
    fn assert_records(&self, actor: u64, sequence: u64) {
        let snapshot = self.0.load_snapshot(actor).unwrap();
        assert_eq!(snapshot.sequence, sequence);
        assert_eq!(
            snapshot.state["counter"],
            PersistedValue::Int(sequence as i64)
        );
        let journal = self.0.read_journal(actor);
        assert_eq!(journal.len(), sequence as usize);
        assert_eq!(
            journal.last().unwrap().payload,
            vec![PersistedValue::Int(sequence as i64)]
        );
        assert_eq!(self.0.read_workflow_events(actor).len(), sequence as usize);
        assert_eq!(self.0.read_events(actor).len(), sequence as usize);
        // PersistenceStore does not expose a common outbox read API on this
        // stack. The backend-specific checks below cover the stored outbox.
    }
}

fn assert_tail(backend: &impl Backend, actor: u64, sequence: u64, epoch: u64) {
    assert_eq!(
        backend.tail(actor).unwrap(),
        Some(DurableTailPosition {
            activation_epoch: epoch,
            sequence,
        })
    );
    backend.assert_records(actor, sequence);
}

fn exercise(backend: &mut impl Backend) -> DurableCommit {
    assert!(backend.tail(41).unwrap().is_none());
    let first = transition(41, 1, 4);
    let receipt = backend.commit(first.clone()).unwrap();
    assert_eq!(receipt.digest, first.digest().unwrap());
    assert_eq!(backend.commit(first.clone()).unwrap(), receipt);
    let mut conflict = first;
    conflict.outbox[0].behavior_id = 99;
    assert_eq!(
        backend.commit(conflict).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_tail(backend, 41, 1, 4);
    assert!(backend.commit(transition(41, 2, 3)).is_err());
    assert!(backend.commit(transition(41, 3, 4)).is_err());
    let mut invalid = transition(41, 2, 4);
    invalid.outbox.push(invalid.outbox[0].clone());
    assert_eq!(
        backend.commit(invalid).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    assert_tail(backend, 41, 1, 4);
    backend.commit(transition(42, 1, 1)).unwrap();
    let second = transition(41, 2, 5);
    let receipt = backend.commit(second.clone()).unwrap();
    assert_eq!(receipt.digest, second.digest().unwrap());
    assert_tail(backend, 41, 2, 5);
    assert_tail(backend, 42, 1, 1);
    receipt
}

fn retry_after_reopen(backend: &mut impl Backend, receipt: DurableCommit) {
    assert_tail(backend, 41, 2, 5);
    assert_tail(backend, 42, 1, 1);
    assert_eq!(backend.commit(transition(41, 2, 5)).unwrap(), receipt);
    assert_tail(backend, 41, 2, 5);
}

#[test]
fn memory_common_atomic_transition_contract() {
    let mut store = Store(MemoryStore::new());
    let receipt = exercise(&mut store);
    retry_after_reopen(&mut store, receipt); // live retry only; memory is not durable
    assert_eq!(store.0.committed_transitions(41).len(), 2);
    assert_eq!(store.0.committed_transitions(41)[1].outbox.len(), 1);
}

#[test]
fn nudb_common_atomic_transition_contract_reopens_after_rotation() {
    let dir = fixture_dir("nudb");
    let receipt = {
        let mut journal = adopt(&dir);
        let receipt = exercise(&mut journal);
        journal
            .rotate(
                ManifestStore::create(dir.join("next"), 1, 1).unwrap(),
                journal.tablet_sequence(),
            )
            .unwrap();
        receipt
    };
    let mut journal = reopen(&dir);
    retry_after_reopen(&mut journal, receipt);
    drop(journal);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(feature = "sqlite")]
#[test]
fn libsql_common_atomic_transition_contract_reopens() {
    use nulang::runtime::LibsqlStore;
    let dir = fixture_dir("libsql");
    let path = dir.join("state.sqlite");
    let receipt = {
        let mut store = Store(LibsqlStore::new(&path).unwrap());
        exercise(&mut store)
    };
    let mut store = Store(LibsqlStore::new(&path).unwrap());
    retry_after_reopen(&mut store, receipt);
    let rows = store
        .0
        .query(
            "SELECT COUNT(*) FROM durable_outbox WHERE actor_id = 41",
            &[],
        )
        .unwrap();
    assert_eq!(rows, vec!["[2]"]);
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
}

// Historical retries acknowledge only a previously committed exact identity.
// They do not authorize a new transition from a fenced activation.
fn assert_historical_retry(backend: &mut impl Backend) {
    let historical = transition(41, 1, 4);
    let digest = historical.digest().unwrap();
    let receipt = backend.commit(historical.clone()).unwrap();
    assert_eq!(
        receipt,
        DurableCommit {
            actor_id: 41,
            sequence: 1,
            activation_epoch: 4,
            digest,
        }
    );
    let mut conflict = historical;
    conflict.outbox[0].behavior_id = 99;
    assert_eq!(
        backend.commit(conflict).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(
        backend.commit(transition(41, 3, 4)).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    assert_tail(backend, 41, 2, 5);
    assert_tail(backend, 42, 1, 1);
}

#[test]
fn memory_historical_retry_is_read_only() {
    let mut memory = Store(MemoryStore::new());
    exercise(&mut memory);
    assert_historical_retry(&mut memory);
    assert_eq!(memory.0.committed_transitions(41).len(), 2);
}

#[test]
fn nudb_historical_retry_is_read_only_after_reopen() {
    let dir = fixture_dir("history");
    {
        let mut nudb = adopt(&dir);
        exercise(&mut nudb);
        nudb.rotate(
            ManifestStore::create(dir.join("next"), 1, 1).unwrap(),
            nudb.tablet_sequence(),
        )
        .unwrap();
    }
    let mut nudb = reopen(&dir);
    let before = nudb.tablet_sequence();
    assert_historical_retry(&mut nudb);
    assert_eq!(nudb.tablet_sequence(), before);
    drop(nudb);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(feature = "sqlite")]
#[test]
fn libsql_historical_retry_is_read_only_after_reopen() {
    use nulang::runtime::LibsqlStore;
    let dir = fixture_dir("libsql-history");
    let path = dir.join("state.sqlite");
    {
        let mut store = Store(LibsqlStore::new(&path).unwrap());
        exercise(&mut store);
    }
    let mut store = Store(LibsqlStore::new(&path).unwrap());
    assert_historical_retry(&mut store);
    for table in ["durable_transitions", "durable_outbox"] {
        assert_eq!(
            store
                .0
                .query(
                    &format!("SELECT COUNT(*) FROM {table} WHERE actor_id = 41"),
                    &[]
                )
                .unwrap(),
            vec!["[2]"]
        );
    }
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
}

fn assert_legacy_receipt_is_not_invented<S: PersistenceStore>(store: &mut S) {
    store
        .save_snapshot(ActorSnapshot {
            actor_id: 41,
            sequence: 5,
            activation_epoch: 4,
            ..ActorSnapshot::default()
        })
        .unwrap();
    let committed = store.commit_transition(transition(41, 6, 5)).unwrap();
    assert_eq!(
        store
            .commit_transition(transition(41, 5, 4))
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(
        store.commit_transition(transition(41, 6, 5)).unwrap(),
        committed
    );
    assert_eq!(
        store
            .load_durable_tail_position(41)
            .unwrap()
            .unwrap()
            .sequence,
        6
    );
}

#[test]
fn memory_does_not_invent_legacy_receipt() {
    assert_legacy_receipt_is_not_invented(&mut MemoryStore::new());
}

#[cfg(feature = "sqlite")]
#[test]
fn libsql_does_not_invent_legacy_receipt() {
    use nulang::runtime::LibsqlStore;
    assert_legacy_receipt_is_not_invented(&mut LibsqlStore::in_memory().unwrap());
}

#[cfg(feature = "sqlite")]
#[test]
fn libsql_missing_tail_receipt_does_not_acknowledge_retry() {
    use nulang::runtime::LibsqlStore;
    let dir = fixture_dir("libsql-missing-receipt");
    let path = dir.join("state.sqlite");
    {
        let mut store = Store(LibsqlStore::new(&path).unwrap());
        exercise(&mut store);
    }
    // Corrupt only the disposable fixture, using an independent connection.
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute(
            "DELETE FROM durable_transitions WHERE actor_id = 41 AND sequence = 2",
            [],
        )
        .unwrap();
    }
    let mut store = Store(LibsqlStore::new(&path).unwrap());
    assert_eq!(
        store.commit(transition(41, 2, 5)).unwrap_err().kind(),
        io::ErrorKind::InvalidData,
    );
    assert_tail(&store, 41, 2, 5);
    assert_eq!(
        store
            .0
            .query(
                "SELECT COUNT(*) FROM durable_outbox WHERE actor_id = 41",
                &[]
            )
            .unwrap(),
        vec!["[2]"]
    );
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(feature = "sqlite")]
fn assert_corrupt_tail_rejects_historical_retry(mutation: &str) {
    use nulang::runtime::LibsqlStore;
    let dir = fixture_dir("libsql-corrupt-tail");
    let path = dir.join("state.sqlite");
    {
        let mut store = Store(LibsqlStore::new(&path).unwrap());
        exercise(&mut store);
    }
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute(mutation, []).unwrap();
    }
    let mut store = Store(LibsqlStore::new(&path).unwrap());
    let historical = store.commit(transition(41, 1, 4));
    assert_eq!(historical.unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert_eq!(
        store.commit(transition(41, 3, 5)).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert_tail(&store, 42, 1, 1);
    assert_eq!(
        store
            .0
            .query(
                "SELECT COUNT(*) FROM durable_outbox WHERE actor_id = 41",
                &[]
            )
            .unwrap(),
        vec!["[2]"]
    );
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(feature = "sqlite")]
#[test]
fn libsql_historical_retry_rejects_missing_current_receipt() {
    assert_corrupt_tail_rejects_historical_retry(
        "DELETE FROM durable_transitions WHERE actor_id = 41 AND sequence = 2",
    );
}

#[cfg(feature = "sqlite")]
#[test]
fn libsql_historical_retry_rejects_mismatched_current_digest() {
    assert_corrupt_tail_rejects_historical_retry("UPDATE durable_transitions SET digest = lower(hex(zeroblob(32))) WHERE actor_id = 41 AND sequence = 2");
}

#[cfg(feature = "sqlite")]
#[test]
fn libsql_historical_retry_rejects_mismatched_current_epoch() {
    assert_corrupt_tail_rejects_historical_retry(
        "UPDATE durable_transitions SET activation_epoch = 4 WHERE actor_id = 41 AND sequence = 2",
    );
}

#[cfg(feature = "sqlite")]
#[test]
fn libsql_historical_retry_rejects_mismatched_current_predecessor() {
    assert_corrupt_tail_rejects_historical_retry("UPDATE durable_transitions SET expected_previous_sequence = 0 WHERE actor_id = 41 AND sequence = 2");
}

#[cfg(feature = "sqlite")]
#[test]
fn libsql_historical_retry_rejects_malformed_current_digest() {
    assert_corrupt_tail_rejects_historical_retry(
        "UPDATE durable_tails SET digest = 'invalid' WHERE actor_id = 41",
    );
}
