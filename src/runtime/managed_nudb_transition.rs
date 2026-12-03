//! Experimental single-node adapter for registered managed NuDB storage.
//!
//! This is deliberately not a full `PersistenceStore` implementation: legacy
//! snapshot/journal writes, runtime recovery wiring, and distributed commits
//! need separate contracts. Never use it as a drop-in replacement for an
//! existing runtime persistence store.

use std::collections::HashSet;
use std::io;

use serde::{Deserialize, Serialize};

use crate::database::managed_storage::ManagedTablet;
use crate::database::sst_manifest::{CompactionStats, ManifestStore};
use crate::database::tablet::{transaction_digest, TabletMutation, TransactionId};
use crate::durable_effect_persistence::DurableEffectPersistenceRecord;

use super::{
    ActorSnapshot, DurableCommit, DurableOutboxMessage, DurableTailPosition, DurableTransition,
    EventEntry, JournalEntry, WorkflowEvent,
};

const ENVELOPE_VERSION: u16 = 1;
const TAIL_PREFIX: u8 = b'L';
const TRANSITION_PREFIX: u8 = b'T';
const MAX_TRANSITION_PREFIX_AUDIT_KEYS: usize = 100_000;

/// Proof-of-contract storage for atomic durable transitions in one NuDB tablet.
///
/// Each accepted transition stores an immutable envelope and advances its
/// actor's tail in the **same WAL-backed tablet write**. Different actors
/// share the tablet's global commit sequence but have independent actor
/// sequences. Multiple writable instances are excluded by the
/// managed WAL, registry and manifest ownership locks.
///
/// This is local, not replicated, and does not yet implement the runtime's
/// `PersistenceStore` trait or its legacy mutation APIs.
#[derive(Debug)]
pub struct ManagedNuDbTransitionJournal {
    tablet: ManagedTablet,
    fenced: bool,
    // Exclusive ownership makes a full per-actor history audit necessary only
    // before its first mutation on this process. Reopening clears the cache.
    audited_actors: HashSet<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TailEnvelope {
    activation_epoch: u64,
    sequence: u64,
    digest: [u8; 32],
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TransitionEnvelope {
    envelope_version: u16,
    digest: [u8; 32],
    version: u16,
    actor_id: u64,
    activation_epoch: u64,
    sequence: u64,
    expected_previous_sequence: u64,
    command: Option<JournalEntry>,
    snapshot: Option<ActorSnapshot>,
    workflow_events: Vec<WorkflowEvent>,
    domain_events: Vec<EventEntry>,
    durable_effects: Vec<Vec<u8>>,
    outbox: Vec<DurableOutboxMessage>,
}

impl TransitionEnvelope {
    fn encode(transition: &DurableTransition, digest: [u8; 32]) -> io::Result<Vec<u8>> {
        let durable_effects = transition
            .durable_effects
            .iter()
            .map(|record| record.to_json().map_err(invalid_data))
            .collect::<io::Result<Vec<_>>>()?;
        let envelope = Self {
            envelope_version: ENVELOPE_VERSION,
            digest,
            version: transition.version,
            actor_id: transition.actor_id,
            activation_epoch: transition.activation_epoch,
            sequence: transition.sequence,
            expected_previous_sequence: transition.expected_previous_sequence,
            command: transition.command.clone(),
            snapshot: transition.snapshot.clone(),
            workflow_events: transition.workflow_events.clone(),
            domain_events: transition.domain_events.clone(),
            durable_effects,
            outbox: transition.outbox.clone(),
        };
        serde_json::to_vec(&envelope).map_err(invalid_data)
    }

    fn decode(bytes: &[u8]) -> io::Result<DurableTransition> {
        let envelope: Self = serde_json::from_slice(bytes).map_err(invalid_data)?;
        if envelope.envelope_version != ENVELOPE_VERSION {
            return Err(invalid_data(format!(
                "unsupported NuDB durable-transition envelope {}",
                envelope.envelope_version
            )));
        }
        let durable_effects = envelope
            .durable_effects
            .iter()
            .map(|encoded| DurableEffectPersistenceRecord::from_json(encoded).map_err(invalid_data))
            .collect::<io::Result<Vec<_>>>()?;
        let transition = DurableTransition {
            version: envelope.version,
            actor_id: envelope.actor_id,
            activation_epoch: envelope.activation_epoch,
            sequence: envelope.sequence,
            expected_previous_sequence: envelope.expected_previous_sequence,
            command: envelope.command,
            snapshot: envelope.snapshot,
            workflow_events: envelope.workflow_events,
            domain_events: envelope.domain_events,
            durable_effects,
            outbox: envelope.outbox,
        };
        if transition.digest().map_err(invalid_data)? != envelope.digest {
            return Err(invalid_data("NuDB durable-transition digest mismatch"));
        }
        Ok(transition)
    }
}

impl ManagedNuDbTransitionJournal {
    /// Take exclusive ownership of an already registered, dedicated
    /// full-keyspace tablet. No raw access or alternate registry is opened.
    /// The caller must reserve the L/T keyspace and actor/sequence IDs for
    /// this journal; it is not safe to share with unrelated storage users.
    pub fn from_managed(tablet: ManagedTablet) -> io::Result<Self> {
        let range = tablet.journal_descriptor().range();
        if !range.start().is_empty() || range.end().is_some() {
            return Err(invalid_data(
                "managed transition journal requires full keyspace",
            ));
        }
        // Verify that the managed storage is readable before accepting it.
        tablet.journal_read_latest(&[]).map_err(invalid_data)?;
        Ok(Self {
            tablet,
            fenced: false,
            audited_actors: HashSet::new(),
        })
    }

    fn ready(&self) -> io::Result<()> {
        if self.fenced {
            Err(io::Error::other(
                "managed transition journal requires reopen",
            ))
        } else {
            Ok(())
        }
    }

    /// Current global NuDB tablet sequence (not an individual actor's sequence).
    pub fn tablet_sequence(&self) -> u64 {
        self.tablet.current_sequence()
    }

    fn load_tail(&self, actor_id: u64) -> io::Result<Option<TailEnvelope>> {
        self.ready()?;
        let tail: Option<TailEnvelope> = self
            .tablet
            .journal_read_latest(&tail_key(actor_id))
            .map_err(invalid_data)?
            .map(|bytes| serde_json::from_slice(bytes).map_err(invalid_data))
            .transpose()?;

        match tail.as_ref() {
            Some(tail) => {
                if tail.activation_epoch == 0 || tail.sequence == 0 {
                    return Err(invalid_data(
                        "NuDB actor tail has invalid epoch or sequence",
                    ));
                }
                let stored = self
                    .load_transition(actor_id, tail.sequence)?
                    .ok_or_else(|| invalid_data("NuDB actor tail references missing transition"))?;
                if stored.activation_epoch != tail.activation_epoch
                    || stored.digest().map_err(invalid_data)? != tail.digest
                {
                    return Err(invalid_data("NuDB actor tail and transition disagree"));
                }
            }
            None => {
                // Every new actor starts at sequence 1. Never reset an actor
                // whose first transition survived but whose tail disappeared.
                if self.has_live_transition_key_from(actor_id, None)? {
                    return Err(invalid_data("NuDB actor history exists without a tail"));
                }
            }
        }
        Ok(tail)
    }

    pub fn load_tail_position(&self, actor_id: u64) -> io::Result<Option<DurableTailPosition>> {
        Ok(self.load_tail(actor_id)?.map(|tail| DurableTailPosition {
            activation_epoch: tail.activation_epoch,
            sequence: tail.sequence,
        }))
    }

    /// Audit an actor's complete acknowledged transition chain before runtime
    /// replay or publication of recovered state. A valid tail alone does not
    /// establish that every intermediate transition survived.
    ///
    /// This is an explicit O(actor sequence) recovery operation, not a
    /// per-commit hot-path check. It retains only one decoded record at a time,
    /// performs no writes, and never repairs or silently skips missing data.
    /// Callers must complete this audit before applying any recovered effects.
    pub fn verify_actor_history(&self, actor_id: u64) -> io::Result<Option<DurableTailPosition>> {
        let Some(tail) = self.load_tail(actor_id)? else {
            return Ok(None);
        };
        if tail.sequence > self.tablet.current_sequence() {
            return Err(invalid_data(
                "NuDB actor tail exceeds the tablet's committed sequence",
            ));
        }

        let mut previous_epoch = 0;
        for sequence in 1..=tail.sequence {
            let record = self
                .load_transition(actor_id, sequence)?
                .ok_or_else(|| invalid_data("NuDB actor history has a missing transition"))?;
            if record.expected_previous_sequence != sequence - 1 {
                return Err(invalid_data("NuDB actor history predecessor mismatch"));
            }
            if record.activation_epoch < previous_epoch {
                return Err(invalid_data(
                    "NuDB actor history activation epoch regressed",
                ));
            }
            previous_epoch = record.activation_epoch;
        }
        if previous_epoch != tail.activation_epoch {
            return Err(invalid_data(
                "NuDB actor history final activation epoch disagrees with tail",
            ));
        }
        // Audit the entire ordered keyspace, not just the suffix after the
        // tail: a reserved zero sequence or malformed key can sort between
        // valid records and must not be silently ignored. Permit the expected
        // live history plus bounded extra rows (including tombstones).
        let prefix = transition_prefix(actor_id);
        let max_scanned = usize::try_from(tail.sequence)
            .ok()
            .and_then(|count| count.checked_add(MAX_TRANSITION_PREFIX_AUDIT_KEYS))
            .ok_or_else(|| invalid_data("NuDB actor history scan bound overflow"))?;
        let invalid_key = self
            .tablet
            .journal_has_matching_live_key(&prefix, &prefix, max_scanned, |key| {
                let Ok(sequence_bytes) = <[u8; 8]>::try_from(&key[prefix.len()..]) else {
                    return true;
                };
                let sequence = u64::from_be_bytes(sequence_bytes);
                sequence == 0 || sequence > tail.sequence
            })
            .map_err(invalid_data)?;
        if invalid_key {
            return Err(invalid_data(
                "NuDB actor transition key is outside the acknowledged history",
            ));
        }

        Ok(Some(DurableTailPosition {
            activation_epoch: tail.activation_epoch,
            sequence: tail.sequence,
        }))
    }

    fn has_live_transition_key_from(
        &self,
        actor_id: u64,
        sequence: Option<u64>,
    ) -> io::Result<bool> {
        let prefix = transition_prefix(actor_id);
        let start = sequence
            .map(|sequence| transition_key(actor_id, sequence))
            .unwrap_or_else(|| prefix.clone());
        self.tablet
            .journal_has_matching_live_key(
                &prefix,
                &start,
                MAX_TRANSITION_PREFIX_AUDIT_KEYS,
                |_| true,
            )
            .map_err(invalid_data)
    }

    pub fn load_transition(
        &self,
        actor_id: u64,
        sequence: u64,
    ) -> io::Result<Option<DurableTransition>> {
        self.ready()?;
        self.tablet
            .journal_read_latest(&transition_key(actor_id, sequence))
            .map_err(invalid_data)?
            .map(|bytes| {
                let transition = TransitionEnvelope::decode(bytes)?;
                if transition.actor_id != actor_id || transition.sequence != sequence {
                    return Err(invalid_data("NuDB transition key and envelope disagree"));
                }
                // Use original envelope bytes, not a reserialization of
                // unordered state maps. Reconstruct the exact original tail
                // mutation even when this is an older actor transition.
                let digest = transition.digest().map_err(invalid_data)?;
                let tail = serde_json::to_vec(&TailEnvelope {
                    activation_epoch: transition.activation_epoch,
                    sequence,
                    digest,
                })
                .map_err(invalid_data)?;
                let id = transition_id(actor_id, sequence);
                let receipt = self
                    .tablet
                    .journal_transaction_receipt(id)
                    .map_err(invalid_data)?
                    .ok_or_else(|| invalid_data("missing managed transition storage receipt"))?;
                if receipt.id() != id
                    || receipt.sequence() == 0
                    || receipt.sequence() > self.tablet.current_sequence()
                    || receipt.digest()
                        != transaction_digest(&transition_mutations(
                            actor_id,
                            sequence,
                            bytes.to_vec(),
                            tail,
                        ))
                {
                    return Err(invalid_data(
                        "managed transition storage receipt disagrees with envelope",
                    ));
                }
                Ok(transition)
            })
            .transpose()
    }

    /// Validate, serialize, and append the full transition plus its actor tail
    /// as a single durable NuDB write before publishing either key.
    pub fn commit_transition(
        &mut self,
        transition: DurableTransition,
    ) -> io::Result<DurableCommit> {
        self.ready()?;
        let digest = transition.digest()?;
        let envelope = TransitionEnvelope::encode(&transition, digest)?;
        // The final tail alone is insufficient proof that earlier durable
        // transitions survived recovery. Perform a read-only, fail-closed
        // full-history audit on the first request for each actor. This is
        // O(history) once per actor per process, not on every hot-path commit.
        // All later mutations are owned by this WAL-locked journal instance.
        if !self.audited_actors.contains(&transition.actor_id) {
            self.verify_actor_history(transition.actor_id)?;
            self.audited_actors.insert(transition.actor_id);
        }
        let tail = self.load_tail(transition.actor_id)?;
        if let Some(tail) = &tail {
            // A client may retry any previously acknowledged sequence, not only
            // the current tail. Consult its immutable committed envelope before
            // rejecting an old epoch. Identical retries are read-only; conflicts
            // and missing historical records fail closed without WAL mutation.
            if transition.sequence <= tail.sequence {
                let committed = self
                    .load_transition(transition.actor_id, transition.sequence)?
                    .ok_or_else(|| {
                        invalid_data("NuDB actor history is missing an acknowledged transition")
                    })?;
                if committed.digest().map_err(invalid_data)? == digest {
                    return Ok(DurableCommit {
                        actor_id: transition.actor_id,
                        activation_epoch: transition.activation_epoch,
                        sequence: transition.sequence,
                        digest,
                    });
                }
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "conflicting NuDB transition already committed at actor sequence",
                ));
            }
            if transition.activation_epoch < tail.activation_epoch {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "stale NuDB actor activation epoch",
                ));
            }
        }
        let committed_sequence = tail.map(|tail| tail.sequence).unwrap_or(0);
        if transition.expected_previous_sequence != committed_sequence {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "NuDB transition predecessor {} does not match actor tail {}",
                    transition.expected_previous_sequence, committed_sequence
                ),
            ));
        }

        let tail = TailEnvelope {
            activation_epoch: transition.activation_epoch,
            sequence: transition.sequence,
            digest,
        };
        let tail_bytes = serde_json::to_vec(&tail).map_err(invalid_data)?;
        let before = self.tablet.current_sequence();
        let id = transition_id(transition.actor_id, transition.sequence);
        let mutations = transition_mutations(
            transition.actor_id,
            transition.sequence,
            envelope,
            tail_bytes,
        );
        let expected_receipt_digest = transaction_digest(&mutations);
        let result = self.tablet.commit_idempotent(id, mutations);
        // An ambiguous failure or an old transaction ID without its actor
        // record is never a successful acknowledgement. Require reopen.
        let receipt = match result {
            Ok(receipt) => receipt,
            Err(error) => {
                self.fenced = true;
                return Err(io::Error::other(error.to_string()));
            }
        };
        if receipt.id() != id
            || receipt.digest() != expected_receipt_digest
            || before.checked_add(1) != Some(receipt.sequence())
            || self.tablet.current_sequence() != receipt.sequence()
        {
            self.fenced = true;
            return Err(invalid_data(
                "managed transaction receipt without expected new commit",
            ));
        }
        Ok(DurableCommit {
            actor_id: transition.actor_id,
            activation_epoch: transition.activation_epoch,
            sequence: transition.sequence,
            digest,
        })
    }

    /// Rotate only through the authoritative managed generation protocol.
    pub fn rotate(&mut self, next: ManifestStore, floor: u64) -> io::Result<()> {
        self.ready()?;
        self.fenced = true;
        self.tablet.rotate(next, floor)?;
        self.audited_actors.clear();
        self.fenced = false;
        Ok(())
    }

    /// Compact the sealed generation without exposing raw storage.
    pub fn compact(&mut self, next: ManifestStore) -> io::Result<CompactionStats> {
        self.ready()?;
        self.fenced = true;
        let result = self.tablet.compact(next)?;
        self.audited_actors.clear();
        self.fenced = false;
        Ok(result)
    }
}

fn transition_id(actor_id: u64, sequence: u64) -> TransactionId {
    let mut identity = [0u8; 16];
    identity[..8].copy_from_slice(&actor_id.to_be_bytes());
    identity[8..].copy_from_slice(&sequence.to_be_bytes());
    TransactionId::new(identity)
}

fn transition_mutations(
    actor_id: u64,
    sequence: u64,
    envelope: Vec<u8>,
    tail: Vec<u8>,
) -> Vec<TabletMutation> {
    vec![
        TabletMutation::Put {
            key: transition_key(actor_id, sequence),
            value: envelope,
        },
        TabletMutation::Put {
            key: tail_key(actor_id),
            value: tail,
        },
    ]
}

fn tail_key(actor_id: u64) -> Vec<u8> {
    let mut key = Vec::with_capacity(9);
    key.push(TAIL_PREFIX);
    key.extend_from_slice(&actor_id.to_be_bytes());
    key
}

fn transition_prefix(actor_id: u64) -> Vec<u8> {
    let mut key = Vec::with_capacity(9);
    key.push(TRANSITION_PREFIX);
    key.extend_from_slice(&actor_id.to_be_bytes());
    key
}

fn transition_key(actor_id: u64, sequence: u64) -> Vec<u8> {
    let mut key = transition_prefix(actor_id);
    key.extend_from_slice(&sequence.to_be_bytes());
    key
}

fn invalid_data(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

#[cfg(test)]
mod storage_receipt_binding_tests {
    use super::*;
    use crate::database::{
        generation_registry::GenerationRegistry,
        store::WalBackedTablet,
        tablet::{KeyRange, TabletDescriptor, TabletId},
    };
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    fn transition() -> DurableTransition {
        DurableTransition {
            version: crate::runtime::DURABLE_TRANSITION_VERSION,
            actor_id: 41,
            activation_epoch: 1,
            sequence: 1,
            expected_previous_sequence: 0,
            command: None,
            snapshot: None,
            workflow_events: vec![],
            domain_events: vec![],
            durable_effects: vec![],
            outbox: vec![],
        }
    }
    fn seed(mode: u8) -> (PathBuf, ManagedNuDbTransitionJournal) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "managed-receipt-binding-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        for name in ["old", "registry"] {
            fs::create_dir(root.join(name)).unwrap();
        }
        let desc = TabletDescriptor::new(
            TabletId::new(1).unwrap(),
            KeyRange::new(vec![], None).unwrap(),
            1,
        )
        .unwrap();
        let mut raw = WalBackedTablet::open(desc, root.join("data.wal")).unwrap();
        let tx = transition();
        let digest = tx.digest().unwrap();
        let mut id = [0; 16];
        id[..8].copy_from_slice(&41u64.to_be_bytes());
        id[8..].copy_from_slice(&1u64.to_be_bytes());
        let mutations = vec![
            TabletMutation::Put {
                key: transition_key(41, 1),
                value: TransitionEnvelope::encode(&tx, digest).unwrap(),
            },
            TabletMutation::Put {
                key: tail_key(41),
                value: serde_json::to_vec(&TailEnvelope {
                    activation_epoch: 1,
                    sequence: 1,
                    digest,
                })
                .unwrap(),
            },
        ];
        match mode {
            0 => {
                raw.commit_idempotent(TransactionId::new([9; 16]), mutations)
                    .unwrap();
            }
            1 => {
                raw.commit_idempotent(TransactionId::new(id), vec![])
                    .unwrap();
                raw.commit_idempotent(TransactionId::new([9; 16]), mutations)
                    .unwrap();
            }
            2 => {
                let mut wrong = mutations;
                wrong.reverse();
                raw.commit_idempotent(TransactionId::new(id), wrong)
                    .unwrap();
            }
            3 => {
                raw.commit_idempotent(TransactionId::new(id), mutations)
                    .unwrap();
            }
            _ => unreachable!(),
        }
        let mut old = ManifestStore::create(root.join("old"), 1, 1).unwrap();
        raw.flush_sst_shadow(&mut old, 64).unwrap();
        raw.seal_sst_recovery(&mut old).unwrap();
        raw.reclaim_to_sealed_sst(&old).unwrap();
        let registry = GenerationRegistry::create(root.join("registry"), 1, 1).unwrap();
        let journal = ManagedNuDbTransitionJournal::from_managed(
            ManagedTablet::adopt(raw, registry, old).unwrap(),
        )
        .unwrap();
        (root, journal)
    }
    fn reject(mode: u8) {
        let (_, mut journal) = seed(mode);
        let before = journal.tablet_sequence();
        assert_eq!(
            journal.verify_actor_history(41).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(
            journal.commit_transition(transition()).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(journal.tablet_sequence(), before);
        assert!(journal.verify_actor_history(42).unwrap().is_none());
    }
    #[test]
    fn missing_storage_receipt_rejects_valid_envelope() {
        reject(0);
    }
    #[test]
    fn unrelated_storage_receipt_rejects_valid_envelope() {
        reject(1);
    }
    #[test]
    fn reordered_storage_mutations_reject_valid_envelope() {
        reject(2);
    }
    #[test]
    fn exact_storage_receipt_accepts_valid_envelope() {
        let (_, mut journal) = seed(3);
        let before = journal.tablet_sequence();
        assert_eq!(
            journal.verify_actor_history(41).unwrap().unwrap().sequence,
            1
        );
        assert_eq!(
            journal.commit_transition(transition()).unwrap().digest,
            transition().digest().unwrap()
        );
        assert_eq!(journal.tablet_sequence(), before);
    }
}
