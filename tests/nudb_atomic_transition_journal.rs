use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use nulang::database::store::WalBackedTablet;
use nulang::database::tablet::{KeyRange, TabletDescriptor, TabletId, TabletMutation};
use nulang::durable_effect::{DurableEffectId, DurableEffectRecord, DurableEffectSpec};
use nulang::durable_effect_persistence::DurableEffectPersistenceRecord;
use nulang::primitives::{DeliverySemantics, EffectBoundary};
use nulang::runtime::{
    ActorSnapshot, DurableOutboxMessage, DurableTransition, EventEntry, JournalEntry,
    NuDbTransitionJournal, PersistedValue, WorkflowEvent, DURABLE_TRANSITION_VERSION,
};
use nulang::semantic_identity::{effect_site_id, EffectSiteOwnerKind};

static NEXT_TEST: AtomicU64 = AtomicU64::new(1);

fn temp_wal(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "nulang_nudb_atomic_{name}_{}_{}.wal",
        std::process::id(),
        NEXT_TEST.fetch_add(1, Ordering::Relaxed)
    ))
}

fn cleanup(path: &PathBuf) {
    let _ = fs::remove_file(path);
    let _ = fs::remove_file(path.with_extension("checkpoint"));
}

fn transition(actor_id: u64, sequence: u64, epoch: u64) -> DurableTransition {
    DurableTransition {
        version: DURABLE_TRANSITION_VERSION,
        actor_id,
        activation_epoch: epoch,
        sequence,
        expected_previous_sequence: sequence - 1,
        command: Some(JournalEntry {
            sequence,
            behavior_id: 7,
            payload: vec![PersistedValue::String("accepted".to_string())],
        }),
        snapshot: Some(ActorSnapshot {
            actor_id,
            sequence,
            activation_epoch: epoch,
            ..ActorSnapshot::default()
        }),
        workflow_events: vec![WorkflowEvent::TimerSet {
            sequence,
            replay_id: None,
            name: "retry".to_string(),
            duration_ms: 250,
        }],
        domain_events: vec![EventEntry {
            sequence,
            field_name: "status".to_string(),
            event_name: "Updated".to_string(),
            args: vec![],
            value: PersistedValue::String("accepted".to_string()),
        }],
        durable_effects: vec![],
        outbox: vec![DurableOutboxMessage {
            destination_actor_id: actor_id + 1,
            ordinal: 0,
            behavior_id: 9,
            payload: vec![PersistedValue::Int(42)],
        }],
    }
}

#[test]
fn full_transition_round_trips_after_checkpoint_and_restart() {
    let path = temp_wal("roundtrip");
    cleanup(&path);
    let original = {
        let mut record = transition(42, 1, 2);
        let site = effect_site_id(
            "nudb-atomic-journal",
            EffectSiteOwnerKind::Behavior,
            "Order.run",
            "Provider.ask",
            0,
        );
        let spec = DurableEffectSpec::new(
            DurableEffectId::derive_from_site(42, "turn:1", site, 0),
            "Provider.ask",
            EffectBoundary::External,
            DeliverySemantics::AtLeastOnce,
        );
        record
            .durable_effects
            .push(DurableEffectPersistenceRecord::from_effect(
                DurableEffectRecord::prepare(spec, b"prompt"),
            ));
        record
    };
    let digest = original.digest().unwrap();

    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        let committed = journal.commit_transition(original).unwrap();
        assert_eq!(committed.digest, digest);
        assert_eq!(journal.tablet_sequence(), 1);
        journal.checkpoint().unwrap();
    }

    let journal = NuDbTransitionJournal::open(&path).unwrap();
    let restored = journal.load_transition(42, 1).unwrap().unwrap();
    assert_eq!(restored.digest().unwrap(), digest);
    assert_eq!(restored.snapshot.unwrap().activation_epoch, 2);
    assert_eq!(restored.workflow_events.len(), 1);
    assert_eq!(restored.domain_events.len(), 1);
    assert_eq!(restored.durable_effects.len(), 1);
    assert_eq!(restored.outbox.len(), 1);
    let tail = journal.load_tail_position(42).unwrap().unwrap();
    assert_eq!(tail.activation_epoch, 2);
    assert_eq!(tail.sequence, 1);
    drop(journal);
    cleanup(&path);
}

#[test]
fn retries_are_idempotent_and_conflicts_or_stale_epochs_do_not_advance_wal() {
    let path = temp_wal("fencing");
    cleanup(&path);

    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        let first = transition(99, 1, 4);
        let acknowledged = journal.commit_transition(first.clone()).unwrap();
        assert_eq!(journal.commit_transition(first).unwrap(), acknowledged);
        assert_eq!(journal.tablet_sequence(), 1);

        let mut conflict = transition(99, 1, 4);
        conflict.outbox[0].behavior_id = 10;
        assert_eq!(
            journal.commit_transition(conflict).unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert_eq!(
            journal
                .commit_transition(transition(99, 2, 3))
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::PermissionDenied
        );
        assert_eq!(
            journal
                .commit_transition(transition(99, 3, 4))
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::InvalidData
        );
        assert_eq!(journal.tablet_sequence(), 1);

        let next = transition(99, 2, 5);
        assert_eq!(journal.commit_transition(next).unwrap().sequence, 2);
        assert_eq!(journal.tablet_sequence(), 2);
        journal.checkpoint().unwrap();
    }

    let journal = NuDbTransitionJournal::open(&path).unwrap();
    assert_eq!(journal.load_tail_position(99).unwrap().unwrap().sequence, 2);
    assert_eq!(
        journal
            .load_transition(99, 1)
            .unwrap()
            .unwrap()
            .activation_epoch,
        4
    );
    assert_eq!(
        journal
            .load_transition(99, 2)
            .unwrap()
            .unwrap()
            .activation_epoch,
        5
    );
    drop(journal);
    cleanup(&path);
}

#[test]
fn historical_retry_after_checkpoint_returns_original_receipt_without_new_commit() {
    let path = temp_wal("historical_retry");
    cleanup(&path);
    let first = transition(42, 1, 2);
    let second = transition(42, 2, 3);
    let original_digest = first.digest().unwrap();

    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        journal.commit_transition(first.clone()).unwrap();
        journal.commit_transition(second).unwrap();
        journal.checkpoint().unwrap();
    }

    let mut journal = NuDbTransitionJournal::open(&path).unwrap();
    let sequence_before = journal.tablet_sequence();
    let receipt = journal
        .commit_transition(first.clone())
        .expect("an exact historical retry must return its original receipt");

    assert_eq!(receipt.actor_id, 42);
    assert_eq!(receipt.sequence, 1);
    assert_eq!(receipt.activation_epoch, 2);
    assert_eq!(receipt.digest, original_digest);
    assert_eq!(journal.tablet_sequence(), sequence_before);
    assert_eq!(journal.load_tail_position(42).unwrap().unwrap().sequence, 2);

    let mut conflicting = first;
    conflicting.outbox[0].payload.push(PersistedValue::Int(99));
    assert_eq!(
        journal.commit_transition(conflicting).unwrap_err().kind(),
        std::io::ErrorKind::AlreadyExists
    );
    assert_eq!(
        journal
            .commit_transition(transition(42, 3, 2))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::PermissionDenied
    );
    assert_eq!(journal.tablet_sequence(), sequence_before);
    drop(journal);
    cleanup(&path);
}

#[test]
fn missing_historical_transition_fails_closed_on_retry() {
    let path = temp_wal("historical_missing");
    cleanup(&path);
    let first = transition(77, 1, 1);
    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        journal.commit_transition(first.clone()).unwrap();
        journal.commit_transition(transition(77, 2, 1)).unwrap();
    }
    mutate_raw_tablet(
        &path,
        TabletMutation::Delete {
            key: raw_transition_key(77, 1),
        },
    );

    let mut journal = NuDbTransitionJournal::open(&path).unwrap();
    let sequence_before = journal.tablet_sequence();
    assert_eq!(
        journal.commit_transition(first).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(journal.tablet_sequence(), sequence_before);
    assert_eq!(journal.load_tail_position(77).unwrap().unwrap().sequence, 2);
    drop(journal);
    cleanup(&path);
}

#[test]
fn actor_sequences_are_independent_within_one_tablet() {
    let path = temp_wal("multi_actor");
    cleanup(&path);
    let mut journal = NuDbTransitionJournal::open(&path).unwrap();

    journal.commit_transition(transition(11, 1, 1)).unwrap();
    journal.commit_transition(transition(22, 1, 2)).unwrap();
    journal.commit_transition(transition(11, 2, 1)).unwrap();
    assert_eq!(journal.tablet_sequence(), 3);
    assert_eq!(journal.load_tail_position(11).unwrap().unwrap().sequence, 2);
    assert_eq!(journal.load_tail_position(22).unwrap().unwrap().sequence, 1);
    assert!(journal.load_transition(22, 2).unwrap().is_none());

    drop(journal);
    cleanup(&path);
}

#[test]
fn invalid_transition_is_rejected_without_publishing_partial_state() {
    let path = temp_wal("invalid");
    cleanup(&path);
    let mut journal = NuDbTransitionJournal::open(&path).unwrap();
    let mut invalid = transition(8, 1, 1);
    invalid.outbox.push(invalid.outbox[0].clone());

    assert_eq!(
        journal.commit_transition(invalid).unwrap_err().kind(),
        std::io::ErrorKind::InvalidInput
    );
    assert_eq!(journal.tablet_sequence(), 0);
    assert!(journal.load_tail_position(8).unwrap().is_none());
    assert!(journal.load_transition(8, 1).unwrap().is_none());
    drop(journal);
    cleanup(&path);
}

fn mutate_raw_tablet(path: &PathBuf, mutation: TabletMutation) {
    let descriptor = TabletDescriptor::new(
        TabletId::new(1).unwrap(),
        KeyRange::new(Vec::new(), None).unwrap(),
        1,
    )
    .unwrap();
    let mut tablet = WalBackedTablet::open(descriptor, path).unwrap();
    let write = tablet
        .prepare_write(1, tablet.current_sequence(), vec![mutation])
        .unwrap();
    tablet.commit(write).unwrap();
}

fn raw_transition_key(actor_id: u64, sequence: u64) -> Vec<u8> {
    let mut key = vec![b'T'];
    key.extend_from_slice(&actor_id.to_be_bytes());
    key.extend_from_slice(&sequence.to_be_bytes());
    key
}

fn raw_tail_key(actor_id: u64) -> Vec<u8> {
    let mut key = vec![b'L'];
    key.extend_from_slice(&actor_id.to_be_bytes());
    key
}

#[test]
fn missing_tail_transition_is_not_reported_as_committed_on_retry() {
    let path = temp_wal("missing_last_transition");
    cleanup(&path);
    let original = transition(42, 1, 2);
    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        journal.commit_transition(original.clone()).unwrap();
    }
    mutate_raw_tablet(
        &path,
        TabletMutation::Delete {
            key: raw_transition_key(42, 1),
        },
    );

    let mut journal = NuDbTransitionJournal::open(&path).unwrap();
    assert_eq!(
        journal.load_tail_position(42).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(
        journal.commit_transition(original).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(journal.tablet_sequence(), 2);
    drop(journal);
    cleanup(&path);
}

#[test]
fn forged_actor_tail_cannot_override_recovered_transition_digest() {
    let path = temp_wal("forged_tail");
    cleanup(&path);
    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        journal.commit_transition(transition(55, 1, 1)).unwrap();
    }
    let forged_tail = serde_json::to_vec(&serde_json::json!({
        "activation_epoch": 1,
        "sequence": 1,
        "digest": vec![0u8; 32],
    }))
    .unwrap();
    mutate_raw_tablet(
        &path,
        TabletMutation::Put {
            key: raw_tail_key(55),
            value: forged_tail,
        },
    );

    let journal = NuDbTransitionJournal::open(&path).unwrap();
    assert_eq!(
        journal.load_tail_position(55).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    drop(journal);
    cleanup(&path);
}

#[test]
fn deleted_actor_tail_does_not_allow_resetting_existing_history() {
    let path = temp_wal("missing_tail");
    cleanup(&path);
    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        journal.commit_transition(transition(77, 1, 1)).unwrap();
    }
    mutate_raw_tablet(
        &path,
        TabletMutation::Delete {
            key: raw_tail_key(77),
        },
    );

    let mut journal = NuDbTransitionJournal::open(&path).unwrap();
    assert_eq!(
        journal.load_tail_position(77).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(
        journal
            .commit_transition(transition(77, 1, 1))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(journal.tablet_sequence(), 2);
    drop(journal);
    cleanup(&path);
}

#[test]
fn actor_history_audit_accepts_contiguous_interleaved_history_after_checkpoint() {
    let path = temp_wal("history_audit_valid");
    cleanup(&path);
    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        journal.commit_transition(transition(100, 1, 1)).unwrap();
        journal.commit_transition(transition(200, 1, 3)).unwrap();
        journal.commit_transition(transition(100, 2, 2)).unwrap();
        journal.commit_transition(transition(100, 3, 2)).unwrap();
        journal.checkpoint().unwrap();
    }

    let journal = NuDbTransitionJournal::open(&path).unwrap();
    let sequence_before = journal.tablet_sequence();
    assert_eq!(
        journal.verify_actor_history(100).unwrap().unwrap().sequence,
        3
    );
    assert_eq!(
        journal
            .verify_actor_history(100)
            .unwrap()
            .unwrap()
            .activation_epoch,
        2
    );
    assert_eq!(
        journal.verify_actor_history(200).unwrap().unwrap().sequence,
        1
    );
    assert!(journal.verify_actor_history(300).unwrap().is_none());
    assert_eq!(journal.tablet_sequence(), sequence_before);
    drop(journal);
    cleanup(&path);
}

#[test]
fn actor_history_audit_rejects_missing_middle_transition_after_checkpoint() {
    let path = temp_wal("history_audit_missing_middle");
    cleanup(&path);
    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        for sequence in 1..=3 {
            journal
                .commit_transition(transition(900, sequence, 2))
                .unwrap();
        }
    }
    mutate_raw_tablet(
        &path,
        TabletMutation::Delete {
            key: raw_transition_key(900, 2),
        },
    );
    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        journal.checkpoint().unwrap();
    }

    let journal = NuDbTransitionJournal::open(&path).unwrap();
    // Tail-only checks still see an intact final transition.
    assert_eq!(
        journal.load_tail_position(900).unwrap().unwrap().sequence,
        3
    );
    let sequence_before = journal.tablet_sequence();
    assert_eq!(
        journal.verify_actor_history(900).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(journal.tablet_sequence(), sequence_before);
    drop(journal);
    cleanup(&path);
}

#[test]
fn actor_history_audit_rejects_corrupt_intermediate_payload() {
    let path = temp_wal("history_audit_corrupt_middle");
    cleanup(&path);
    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        for sequence in 1..=3 {
            journal
                .commit_transition(transition(901, sequence, 1))
                .unwrap();
        }
    }
    mutate_raw_tablet(
        &path,
        TabletMutation::Put {
            key: raw_transition_key(901, 2),
            value: b"not-a-valid-transition-envelope".to_vec(),
        },
    );

    let journal = NuDbTransitionJournal::open(&path).unwrap();
    assert_eq!(
        journal.load_tail_position(901).unwrap().unwrap().sequence,
        3
    );
    assert_eq!(
        journal.verify_actor_history(901).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    drop(journal);
    cleanup(&path);
}

#[test]
fn actor_history_audit_rejects_orphan_transition_beyond_rewritten_tail() {
    let path = temp_wal("history_audit_orphan");
    cleanup(&path);
    let first = transition(902, 1, 1);
    let digest = first.digest().unwrap();
    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        journal.commit_transition(first).unwrap();
        journal.commit_transition(transition(902, 2, 1)).unwrap();
    }
    mutate_raw_tablet(
        &path,
        TabletMutation::Put {
            key: raw_tail_key(902),
            value: serde_json::to_vec(&serde_json::json!({
                "activation_epoch": 1,
                "sequence": 1,
                "digest": digest,
            }))
            .unwrap(),
        },
    );

    let journal = NuDbTransitionJournal::open(&path).unwrap();
    assert_eq!(
        journal.load_tail_position(902).unwrap().unwrap().sequence,
        1
    );
    assert_eq!(
        journal.verify_actor_history(902).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    drop(journal);
    cleanup(&path);
}

#[test]
fn actor_history_audit_rejects_sparse_orphan_beyond_tail() {
    let path = temp_wal("history_audit_sparse_orphan");
    cleanup(&path);
    let first = transition(902, 1, 1);
    let digest = first.digest().unwrap();
    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        journal.commit_transition(first).unwrap();
        journal.commit_transition(transition(902, 2, 1)).unwrap();
        journal.commit_transition(transition(902, 3, 1)).unwrap();
    }
    mutate_raw_tablet(
        &path,
        TabletMutation::Delete {
            key: raw_transition_key(902, 2),
        },
    );
    mutate_raw_tablet(
        &path,
        TabletMutation::Put {
            key: raw_tail_key(902),
            value: serde_json::to_vec(
                &serde_json::json!({"activation_epoch": 1, "sequence": 1, "digest": digest}),
            )
            .unwrap(),
        },
    );
    let mut journal = NuDbTransitionJournal::open(&path).unwrap();
    let before = journal.tablet_sequence();
    assert_eq!(
        journal.verify_actor_history(902).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(
        journal
            .commit_transition(transition(902, 2, 1))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(journal.tablet_sequence(), before);
    drop(journal);
    cleanup(&path);
}

#[test]
fn actor_history_audit_rejects_sparse_orphan_without_tail() {
    let path = temp_wal("history_audit_sparse_orphan_without_tail");
    cleanup(&path);
    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        journal.commit_transition(transition(903, 1, 1)).unwrap();
        journal.commit_transition(transition(903, 2, 1)).unwrap();
        journal.commit_transition(transition(903, 3, 1)).unwrap();
    }
    mutate_raw_tablet(
        &path,
        TabletMutation::Delete {
            key: raw_transition_key(903, 1),
        },
    );
    mutate_raw_tablet(
        &path,
        TabletMutation::Delete {
            key: raw_transition_key(903, 2),
        },
    );
    mutate_raw_tablet(
        &path,
        TabletMutation::Delete {
            key: raw_tail_key(903),
        },
    );

    let mut journal = NuDbTransitionJournal::open(&path).unwrap();
    let before = journal.tablet_sequence();
    assert_eq!(
        journal.load_tail_position(903).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(
        journal.verify_actor_history(903).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(
        journal
            .commit_transition(transition(903, 1, 1))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(journal.tablet_sequence(), before);
    drop(journal);
    cleanup(&path);
}

#[test]
fn commit_refuses_to_extend_an_actor_with_missing_middle_history() {
    let path = temp_wal("refuse_extend_incomplete_history");
    cleanup(&path);
    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        journal.commit_transition(transition(405, 1, 1)).unwrap();
        journal.commit_transition(transition(405, 2, 1)).unwrap();
        journal.commit_transition(transition(405, 3, 2)).unwrap();
    }
    mutate_raw_tablet(
        &path,
        TabletMutation::Delete {
            key: raw_transition_key(405, 2),
        },
    );

    let mut journal = NuDbTransitionJournal::open(&path).unwrap();
    let before = journal.tablet_sequence();
    assert_eq!(
        journal
            .commit_transition(transition(405, 4, 2))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::InvalidData,
        "an apparently valid actor tail must not hide a corrupt middle transition"
    );
    assert_eq!(journal.tablet_sequence(), before);
    assert!(journal.load_transition(405, 4).unwrap().is_none());
    drop(journal);
    cleanup(&path);
}

#[test]
fn historical_retry_does_not_skip_missing_intermediate_history() {
    let path = temp_wal("refuse_retry_incomplete_history");
    cleanup(&path);
    let first = transition(406, 1, 1);
    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        journal.commit_transition(first.clone()).unwrap();
        journal.commit_transition(transition(406, 2, 1)).unwrap();
        journal.commit_transition(transition(406, 3, 2)).unwrap();
    }
    mutate_raw_tablet(
        &path,
        TabletMutation::Delete {
            key: raw_transition_key(406, 2),
        },
    );

    let mut journal = NuDbTransitionJournal::open(&path).unwrap();
    let before = journal.tablet_sequence();
    assert_eq!(
        journal.commit_transition(first).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData,
        "a matching old digest is insufficient proof of an intact acknowledged history"
    );
    assert_eq!(journal.tablet_sequence(), before);
    drop(journal);
    cleanup(&path);
}

#[test]
fn acknowledged_actor_transition_survives_process_kill_and_retry() {
    let path = temp_wal("actor_transition_process_kill");
    let ack_path = path.with_extension("ack");
    cleanup(&path);
    let _ = fs::remove_file(&ack_path);

    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "atomic_transition_process_kill_fixture",
            "--ignored",
            "--nocapture",
        ])
        .env("NULANG_NUDB_TRANSITION_KILL_WAL", &path)
        .env("NULANG_NUDB_TRANSITION_KILL_ACK", &ack_path)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::inherit())
        .spawn()
        .expect("start isolated transition writer");

    let mut ack = None;
    for _ in 0..2_000 {
        if let Ok(message) = fs::read_to_string(&ack_path) {
            ack = Some(message);
            break;
        }
        if let Some(status) = child.try_wait().unwrap() {
            panic!("transition child exited before acknowledgement: {status}");
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    child
        .kill()
        .expect("kill acknowledged writer without graceful shutdown");
    let status = child.wait().expect("reap killed writer");
    assert!(!status.success());
    assert_eq!(ack.as_deref(), Some("ACK 1\n"));

    let mut recovered = NuDbTransitionJournal::open(&path).unwrap();
    assert_eq!(recovered.tablet_sequence(), 1);
    assert_eq!(
        recovered
            .verify_actor_history(601)
            .unwrap()
            .unwrap()
            .sequence,
        1
    );
    let expected = transition(601, 1, 5);
    let receipt = recovered.commit_transition(expected.clone()).unwrap();
    assert_eq!(receipt.digest, expected.digest().unwrap());
    assert_eq!(recovered.tablet_sequence(), 1);
    recovered.commit_transition(transition(601, 2, 5)).unwrap();
    recovered.checkpoint().unwrap();
    drop(recovered);

    let reopened = NuDbTransitionJournal::open(&path).unwrap();
    assert_eq!(reopened.tablet_sequence(), 2);
    assert_eq!(
        reopened
            .verify_actor_history(601)
            .unwrap()
            .unwrap()
            .sequence,
        2
    );
    drop(reopened);
    cleanup(&path);
    let _ = fs::remove_file(ack_path);
}

#[test]
#[ignore = "subprocess-only fixture invoked by actor transition process-kill test"]
fn atomic_transition_process_kill_fixture() {
    let Some(path) = std::env::var_os("NULANG_NUDB_TRANSITION_KILL_WAL") else {
        return;
    };
    let ack_path = std::env::var_os("NULANG_NUDB_TRANSITION_KILL_ACK")
        .expect("ack path supplied by parent test");
    let mut journal = NuDbTransitionJournal::open(path).unwrap();
    let receipt = journal.commit_transition(transition(601, 1, 5)).unwrap();
    assert_eq!(receipt.sequence, 1);
    fs::write(ack_path, b"ACK 1\n").expect("publish test-only acknowledgement");
    loop {
        std::thread::park();
    }
}

#[test]
fn actor_history_audit_rejects_live_zero_sequence_key() {
    let path = temp_wal("history_zero_key");
    cleanup(&path);
    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        journal.commit_transition(transition(904, 1, 1)).unwrap();
    }
    mutate_raw_tablet(
        &path,
        TabletMutation::Put {
            key: raw_transition_key(904, 0),
            value: b"invalid reserved sequence".to_vec(),
        },
    );
    let mut journal = NuDbTransitionJournal::open(&path).unwrap();
    let before = journal.tablet_sequence();
    assert_eq!(
        journal.verify_actor_history(904).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(
        journal
            .commit_transition(transition(904, 2, 1))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(journal.tablet_sequence(), before);
    drop(journal);
    cleanup(&path);
}

#[test]
fn actor_history_audit_rejects_live_malformed_interleaved_key() {
    let path = temp_wal("history_malformed_key");
    cleanup(&path);
    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        journal.commit_transition(transition(905, 1, 1)).unwrap();
        journal.commit_transition(transition(905, 2, 1)).unwrap();
    }
    let mut malformed = raw_transition_key(905, 1);
    malformed.push(0);
    mutate_raw_tablet(
        &path,
        TabletMutation::Put {
            key: malformed,
            value: b"invalid key width".to_vec(),
        },
    );
    let mut journal = NuDbTransitionJournal::open(&path).unwrap();
    let before = journal.tablet_sequence();
    assert_eq!(
        journal.verify_actor_history(905).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(
        journal
            .commit_transition(transition(905, 3, 1))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::InvalidData
    );
    assert_eq!(journal.tablet_sequence(), before);
    drop(journal);
    cleanup(&path);
}

#[test]
fn actor_history_audit_isolates_foreign_keys_and_ignores_tombstoned_invalid_keys() {
    let path = temp_wal("history_key_isolation");
    cleanup(&path);
    {
        let mut journal = NuDbTransitionJournal::open(&path).unwrap();
        journal.commit_transition(transition(906, 1, 1)).unwrap();
        journal.commit_transition(transition(907, 1, 1)).unwrap();
    }
    let mut malformed = raw_transition_key(906, 1);
    malformed.push(0);
    mutate_raw_tablet(
        &path,
        TabletMutation::Put {
            key: malformed.clone(),
            value: b"tombstoned malformed key".to_vec(),
        },
    );
    mutate_raw_tablet(&path, TabletMutation::Delete { key: malformed });
    mutate_raw_tablet(
        &path,
        TabletMutation::Put {
            key: raw_transition_key(907, 0),
            value: b"foreign invalid record".to_vec(),
        },
    );
    let mut journal = NuDbTransitionJournal::open(&path).unwrap();
    assert_eq!(
        journal.verify_actor_history(906).unwrap().unwrap().sequence,
        1
    );
    assert_eq!(
        journal
            .commit_transition(transition(906, 2, 1))
            .unwrap()
            .sequence,
        2
    );
    assert_eq!(
        journal.verify_actor_history(907).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    drop(journal);
    cleanup(&path);
}
