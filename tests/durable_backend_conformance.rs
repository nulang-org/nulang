//! Common RFC 0022 admission and recovery fixture. NuDB remains a prototype
//! journal, not a full PersistenceStore; no runtime cutover is implied.
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use nulang::runtime::{
    ActorSnapshot, DurableCommit, DurableOutboxMessage, DurableTailPosition, DurableTransition,
    EventEntry, JournalEntry, MemoryStore, NuDbTransitionJournal, PersistedValue, PersistenceStore,
    WorkflowEvent, DURABLE_TRANSITION_VERSION,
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

impl Backend for NuDbTransitionJournal {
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
fn nudb_common_atomic_transition_contract_reopens_after_checkpoint() {
    let dir = fixture_dir("nudb");
    let path = dir.join("state.wal");
    let receipt = {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        let receipt = exercise(&mut journal);
        journal.checkpoint().unwrap();
        receipt
    };
    let mut journal = NuDbTransitionJournal::open(&path).unwrap();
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

#[test]
fn historical_retry_contract_difference_is_explicit() {
    let dir = fixture_dir("history");
    let mut nudb = NuDbTransitionJournal::open(dir.join("state.wal")).unwrap();
    let mut memory = Store(MemoryStore::new());
    exercise(&mut nudb);
    exercise(&mut memory);
    let historical = transition(41, 1, 4);
    assert_eq!(
        nudb.commit(historical.clone()).unwrap().digest,
        historical.digest().unwrap()
    );
    assert_eq!(
        memory.commit(historical).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    assert_tail(&nudb, 41, 2, 5);
    assert_tail(&memory, 41, 2, 5);
    drop(nudb);
    std::fs::remove_dir_all(dir).unwrap();
}
