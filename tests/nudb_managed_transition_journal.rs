#![cfg(unix)]
use nulang::database::{
    generation_registry::GenerationRegistry,
    managed_storage::ManagedTablet,
    sst_manifest::ManifestStore,
    store::WalBackedTablet,
    tablet::{KeyRange, TabletDescriptor, TabletId, TabletMutation, TransactionId},
};
use nulang::runtime::{
    ActorSnapshot, DurableOutboxMessage, DurableTransition, EventEntry, JournalEntry,
    ManagedNuDbTransitionJournal, PersistedValue, WorkflowEvent, DURABLE_TRANSITION_VERSION,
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
        let mut raw = WalBackedTablet::open(Self::descriptor(), self.0.join("data.wal")).unwrap();
        raw.commit_idempotent(TransactionId::new([0; 16]), seed)
            .unwrap();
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
