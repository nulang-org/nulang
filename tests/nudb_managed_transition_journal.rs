#![cfg(unix)]
use nulang::database::{
    generation_registry::GenerationRegistry,
    managed_storage::ManagedTablet,
    sst_manifest::ManifestStore,
    store::WalBackedTablet,
    tablet::{KeyRange, TabletDescriptor, TabletId, TabletMutation, TransactionId},
};
use nulang::runtime::{
    ActorSnapshot, DurableCommit, DurableOutboxMessage, DurableTailPosition, DurableTransition,
    EventEntry, JournalEntry, ManagedNuDbTransitionJournal, MemoryStore, PersistedValue,
    PersistenceStore, WorkflowEvent, DURABLE_TRANSITION_VERSION,
};
use std::{
    fs, io,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "managed-journal-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        for name in ["old", "next", "compact", "registry"] {
            fs::create_dir(p.join(name)).unwrap();
        }
        Self(p)
    }
    fn descriptor() -> TabletDescriptor {
        TabletDescriptor::new(
            TabletId::new(1).unwrap(),
            KeyRange::new(vec![], None).unwrap(),
            1,
        )
        .unwrap()
    }
    fn adopt(&self, seed: Vec<TabletMutation>) -> ManagedNuDbTransitionJournal {
        self.adopt_with_id(TransactionId::new([0; 16]), seed)
    }
    fn adopt_with_id(
        &self,
        id: TransactionId,
        seed: Vec<TabletMutation>,
    ) -> ManagedNuDbTransitionJournal {
        let mut raw = WalBackedTablet::open(Self::descriptor(), self.0.join("data.wal")).unwrap();
        raw.commit_idempotent(id, seed).unwrap();
        let mut old = ManifestStore::create(self.0.join("old"), 1, 1).unwrap();
        raw.flush_sst_shadow(&mut old, 64).unwrap();
        raw.seal_sst_recovery(&mut old).unwrap();
        raw.reclaim_to_sealed_sst(&old).unwrap();
        let registry = GenerationRegistry::create(self.0.join("registry"), 1, 1).unwrap();
        ManagedNuDbTransitionJournal::from_managed(
            ManagedTablet::adopt(raw, registry, old).unwrap(),
        )
        .unwrap()
    }
    fn reopen(&self, generation: &str) -> ManagedNuDbTransitionJournal {
        let registry = GenerationRegistry::open(self.0.join("registry"), 1, 1).unwrap();
        let managed = ManagedTablet::open(
            Self::descriptor(),
            self.0.join("data.wal"),
            self.0.join(generation),
            registry,
        )
        .unwrap();
        ManagedNuDbTransitionJournal::from_managed(managed).unwrap()
    }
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

#[test]
fn managed_journal_retries_survive_rotation_and_reopen() {
    let f = Fixture::new();
    let mut journal = f.adopt(vec![]);
    let first = journal.commit_transition(transition(41, 1, 4)).unwrap();
    journal.commit_transition(transition(42, 1, 1)).unwrap();
    let second = journal.commit_transition(transition(41, 2, 5)).unwrap();
    let before = journal.tablet_sequence();
    journal
        .rotate(
            ManifestStore::create(f.0.join("next"), 1, 1).unwrap(),
            before,
        )
        .unwrap();
    drop(journal);
    let mut journal = f.reopen("next");
    assert_eq!(journal.tablet_sequence(), before);
    assert_eq!(
        journal.verify_actor_history(41).unwrap().unwrap().sequence,
        2
    );
    assert_eq!(
        journal.commit_transition(transition(41, 1, 4)).unwrap(),
        first
    );
    assert_eq!(
        journal.commit_transition(transition(41, 2, 5)).unwrap(),
        second
    );
    assert_eq!(journal.tablet_sequence(), before);
    let mut conflict = transition(41, 1, 4);
    conflict.outbox[0].behavior_id = 99;
    assert_eq!(
        journal.commit_transition(conflict).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(
        journal
            .commit_transition(transition(41, 3, 4))
            .unwrap_err()
            .kind(),
        io::ErrorKind::PermissionDenied
    );
    let record = journal.load_transition(41, 1).unwrap().unwrap();
    assert_eq!(record.outbox.len(), 1);
    assert_eq!(record.workflow_events.len(), 1);
    assert_eq!(record.domain_events.len(), 1);
    assert_eq!(
        record.snapshot.unwrap().state["counter"],
        PersistedValue::Int(1)
    );
    assert_eq!(
        journal.verify_actor_history(42).unwrap().unwrap().sequence,
        1
    );
    journal.commit_transition(transition(41, 3, 5)).unwrap();
    assert_eq!(journal.tablet_sequence(), before + 1);
    drop(journal);
    let journal = f.reopen("next");
    assert_eq!(
        journal.verify_actor_history(41).unwrap().unwrap().sequence,
        3
    );
}

#[test]
fn managed_journal_rejects_orphan_history_before_commit() {
    let f = Fixture::new();
    let mut key = vec![b'T'];
    key.extend(41u64.to_be_bytes());
    key.extend(900u64.to_be_bytes());
    let mut journal = f.adopt(vec![TabletMutation::Put {
        key,
        value: b"orphan".to_vec(),
    }]);
    let before = journal.tablet_sequence();
    assert_eq!(
        journal.verify_actor_history(41).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(
        journal
            .commit_transition(transition(41, 1, 1))
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(journal.tablet_sequence(), before);
    journal.commit_transition(transition(42, 1, 1)).unwrap();
}

#[test]
fn managed_journal_compaction_preserves_history_and_wal_tail() {
    let f = Fixture::new();
    let mut journal = f.adopt(vec![]);
    let first = journal.commit_transition(transition(41, 1, 4)).unwrap();
    let second = journal.commit_transition(transition(41, 2, 5)).unwrap();
    let third = journal.commit_transition(transition(41, 3, 5)).unwrap();
    let floor = journal.tablet_sequence();
    journal
        .rotate(
            ManifestStore::create(f.0.join("next"), 1, 1).unwrap(),
            floor,
        )
        .unwrap();
    let fourth = journal.commit_transition(transition(41, 4, 5)).unwrap();
    let before = journal.tablet_sequence();
    let wal = f.0.join("data.wal");
    let prior_wal = fs::read(&wal).unwrap();
    journal
        .compact(ManifestStore::create(f.0.join("compact"), 1, 1).unwrap())
        .unwrap();
    let new_wal = fs::read(&wal).unwrap();
    assert_eq!(&prior_wal[128..], &new_wal[128..]);
    drop(journal);
    let mut journal = f.reopen("compact");
    for (sequence, epoch, receipt) in [(1, 4, first), (2, 5, second), (3, 5, third), (4, 5, fourth)]
    {
        assert_eq!(
            journal
                .commit_transition(transition(41, sequence, epoch))
                .unwrap(),
            receipt
        );
    }
    assert_eq!(journal.tablet_sequence(), before);
    assert_eq!(
        journal.verify_actor_history(41).unwrap().unwrap().sequence,
        4
    );
    journal.commit_transition(transition(41, 5, 5)).unwrap();
    assert_eq!(journal.tablet_sequence(), before + 1);
}

#[test]
fn managed_journal_process_kill_preserves_acknowledged_receipt() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    let f = Fixture::new();
    let journal = f.adopt(vec![]);
    drop(journal);
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "managed_journal_child_fixture",
            "--ignored",
            "--nocapture",
        ])
        .env("NUDB_MANAGED_JOURNAL_FIXTURE", &f.0)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // The child stays alive after durable acknowledgement. Bound the wait,
    // and always reap it even when the acknowledgement is missing.
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if line == "ACK MANAGED JOURNAL" {
                let _ = tx.send(());
                break;
            }
        }
    });
    let acknowledged = rx.recv_timeout(std::time::Duration::from_secs(15));
    let _ = child.kill();
    child.wait().unwrap();
    reader.join().unwrap();
    acknowledged.unwrap();
    let mut journal = f.reopen("old");
    let before = journal.tablet_sequence();
    assert_eq!(
        journal.verify_actor_history(41).unwrap().unwrap().sequence,
        2
    );
    let first = transition(41, 1, 4);
    assert_eq!(
        journal.commit_transition(first.clone()).unwrap().digest,
        first.digest().unwrap()
    );
    assert_eq!(journal.tablet_sequence(), before);
}

#[test]
#[ignore = "subprocess-only fixture invoked by process-kill test"]
fn managed_journal_child_fixture() {
    let f = Fixture(PathBuf::from(
        std::env::var_os("NUDB_MANAGED_JOURNAL_FIXTURE").unwrap(),
    ));
    let mut journal = f.reopen("old");
    journal.commit_transition(transition(41, 1, 4)).unwrap();
    journal.commit_transition(transition(41, 2, 5)).unwrap();
    println!("ACK MANAGED JOURNAL");
    std::io::Write::flush(&mut std::io::stdout()).unwrap();
    loop {
        std::thread::park();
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
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute(
            "DELETE FROM durable_transitions WHERE actor_id = 41 AND sequence = 2",
            [],
        )
        .unwrap();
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
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute(mutation, [])
        .unwrap();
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

fn fixture_dir(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "managed-conformance-{}-{}-{}",
        name,
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&p).unwrap();
    p
}

#[test]
fn managed_common_atomic_contract_after_rotation() {
    let f = Fixture::new();
    let mut journal = f.adopt(vec![]);
    let receipt = exercise(&mut journal);
    let before = journal.tablet_sequence();
    journal
        .rotate(
            ManifestStore::create(f.0.join("next"), 1, 1).unwrap(),
            before,
        )
        .unwrap();
    drop(journal);
    let mut journal = f.reopen("next");
    retry_after_reopen(&mut journal, receipt);
    assert_historical_retry(&mut journal);
    assert_eq!(journal.tablet_sequence(), before);
}

#[test]
fn managed_malformed_transition_key_is_rejected() {
    let f = Fixture::new();
    let mut key = vec![b'T'];
    key.extend(41u64.to_be_bytes());
    key.extend([0u8; 7]);
    let mut journal = f.adopt(vec![TabletMutation::Put {
        key,
        value: b"malformed".to_vec(),
    }]);
    let before = journal.tablet_sequence();
    assert_eq!(
        journal
            .commit_transition(transition(41, 1, 1))
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(journal.tablet_sequence(), before);
    journal.commit_transition(transition(42, 1, 1)).unwrap();
}

#[test]
fn managed_checked_projection_recovers_components_without_legacy_mutation() {
    use nulang::runtime::ManagedNuDbPersistence;
    let f = Fixture::new();
    let mut adapter = ManagedNuDbPersistence::new(f.adopt(vec![]));
    assert_eq!(adapter.latest_sequence_checked(41).unwrap(), 0);
    adapter.commit_transition(transition(41, 1, 4)).unwrap();
    adapter.commit_transition(transition(41, 2, 5)).unwrap();
    drop(adapter);
    let adapter = ManagedNuDbPersistence::new(f.reopen("old"));
    assert_eq!(adapter.latest_sequence_checked(41).unwrap(), 2);
    assert_eq!(
        adapter.load_snapshot_checked(41).unwrap().unwrap().sequence,
        2
    );
    assert_eq!(adapter.read_journal_checked(41).unwrap().len(), 2);
    assert_eq!(adapter.read_workflow_events_checked(41).unwrap().len(), 2);
    assert_eq!(adapter.read_events_checked(41).unwrap().len(), 2);
    assert!(adapter.load_snapshot_checked(42).unwrap().is_none());
}

#[test]
fn managed_checked_projection_never_reports_corrupt_history_as_missing() {
    use nulang::runtime::ManagedNuDbPersistence;
    let f = Fixture::new();
    let mut key = vec![b'T'];
    key.extend(41u64.to_be_bytes());
    key.extend(1u64.to_be_bytes());
    let adapter = ManagedNuDbPersistence::new(f.adopt(vec![TabletMutation::Put {
        key,
        value: b"orphan".to_vec(),
    }]));
    assert_eq!(
        adapter.load_snapshot_checked(41).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert!(adapter.read_journal_checked(41).is_err());
    assert!(adapter.read_workflow_events_checked(41).is_err());
    assert!(adapter.read_events_checked(41).is_err());
    assert!(adapter.latest_sequence_checked(41).is_err());
    assert_eq!(adapter.latest_sequence_checked(42).unwrap(), 0);
}

#[test]
fn managed_transaction_identity_collision_fences_without_acknowledging() {
    let f = Fixture::new();
    let mut id = [0u8; 16];
    id[..8].copy_from_slice(&41u64.to_be_bytes());
    id[8..].copy_from_slice(&1u64.to_be_bytes());
    let mut journal = f.adopt_with_id(TransactionId::new(id), vec![]);
    let before = journal.tablet_sequence();
    assert!(journal.commit_transition(transition(41, 1, 1)).is_err());
    assert_eq!(journal.tablet_sequence(), before);
    assert!(journal.verify_actor_history(41).is_err());
    assert!(journal.commit_transition(transition(42, 1, 1)).is_err());
    drop(journal);
    let mut journal = f.reopen("old");
    assert!(journal.verify_actor_history(41).unwrap().is_none());
    assert_eq!(journal.tablet_sequence(), before);
    journal.commit_transition(transition(42, 1, 1)).unwrap();
    assert_eq!(journal.tablet_sequence(), before + 1);
}
