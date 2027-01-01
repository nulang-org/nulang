//! `NuDbStore` — experimental `PersistenceStore` backed by a NuDB tablet.
//!
//! This is the first runtime caller of the NuDB storage kernel in
//! `src/database/`. Every durable actor record lives in one single-node
//! [`WalBackedTablet`] that covers the whole key space. Each store operation
//! is one tablet write, so it is appended and `fsync`ed to the NuDB WAL before
//! it becomes visible, and multi-key operations such as [`clear`] commit as a
//! single atomic WAL record.
//!
//! Key layout (all integers big-endian so keys sort by actor then sequence):
//!
//! ```text
//! b's' actor_id:u64                 -> ActorSnapshot (JSON)
//! b'j' actor_id:u64 sequence:u64    -> JournalEntry (JSON)
//! b'w' actor_id:u64 sequence:u64    -> WorkflowEvent (JSON)
//! b'e' actor_id:u64 sequence:u64    -> EventEntry (JSON)
//! ```
//!
//! Status and limits (Experimental):
//!
//! - The atomic durable-transition API (`commit_transition`) is **not**
//!   implemented yet and keeps the trait's fail-closed `Unsupported` default.
//!   NuDB's multi-mutation writes are a natural fit for it; that is follow-up
//!   work rather than part of this adapter.
//! - The tablet keeps every committed version in memory (the current NuDB
//!   MVCC prototype has no version garbage collection). [`NuDbStore::checkpoint`]
//!   bounds WAL size and recovery time, not memory.
//! - One process must own the store directory at a time; NuDB on `main` does
//!   not yet take an exclusive directory lock.
//!
//! [`clear`]: PersistenceStore::clear

use std::io;
use std::path::{Path, PathBuf};

use crate::database::store::{WalBackedError, WalBackedTablet};
use crate::database::tablet::{KeyRange, TabletDescriptor, TabletId, TabletMutation};

use super::persistence::{
    ActorSnapshot, EventEntry, JournalEntry, PersistenceStore, WorkflowEvent,
};

const TAG_SNAPSHOT: u8 = b's';
const TAG_JOURNAL: u8 = b'j';
const TAG_WORKFLOW: u8 = b'w';
const TAG_EVENT: u8 = b'e';
const SEQUENCED_TAGS: [u8; 3] = [TAG_JOURNAL, TAG_WORKFLOW, TAG_EVENT];

/// The single tablet that backs a store. A fixed id and ownership epoch are
/// sufficient while NuDB is single-node; placement and epoch changes belong to
/// the future distributed tablet layer, not to this adapter.
const STORE_TABLET_ID: u64 = 1;
const STORE_OWNERSHIP_EPOCH: u64 = 1;
const WAL_FILE_NAME: &str = "nudb.wal";

/// Experimental NuDB-backed persistence store. See the module docs.
#[derive(Debug)]
pub struct NuDbStore {
    dir: PathBuf,
    tablet: WalBackedTablet,
}

impl NuDbStore {
    /// Open (or create) a NuDB store rooted at `dir`, recovering committed
    /// state from the latest checkpoint plus the valid WAL prefix.
    pub fn new(dir: impl AsRef<Path>) -> io::Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&dir)?;
        let descriptor = store_descriptor()?;
        let tablet =
            WalBackedTablet::open(descriptor, dir.join(WAL_FILE_NAME)).map_err(nudb_io_error)?;
        Ok(Self { dir, tablet })
    }

    /// Directory that holds the WAL and checkpoint files.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Committed NuDB tablet sequence (one per successful store write).
    pub fn committed_sequence(&self) -> u64 {
        self.tablet.current_sequence()
    }

    /// Publish a durable checkpoint and reclaim the WAL through it.
    ///
    /// Safe to call at any time; a crash between publication and reclamation
    /// leaves a valid recovery state (see `WalBackedTablet::checkpoint`).
    pub fn checkpoint(&mut self) -> io::Result<()> {
        self.tablet.checkpoint().map_err(nudb_io_error)
    }

    fn commit(&mut self, mutations: Vec<TabletMutation>) -> io::Result<()> {
        if mutations.is_empty() {
            return Ok(());
        }
        let write = self
            .tablet
            .prepare_write(
                STORE_OWNERSHIP_EPOCH,
                self.tablet.current_sequence(),
                mutations,
            )
            .map_err(|error| nudb_io_error(WalBackedError::from(error)))?;
        self.tablet.commit(write).map(|_| ()).map_err(nudb_io_error)
    }

    fn put_json<T: serde::Serialize>(&mut self, key: Vec<u8>, value: &T) -> io::Result<()> {
        let value = serde_json::to_vec(value)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        self.commit(vec![TabletMutation::Put { key, value }])
    }

    fn read_sequenced<T: serde::de::DeserializeOwned>(&self, tag: u8, actor_id: u64) -> Vec<T> {
        self.tablet
            .scan_prefix_latest(&actor_prefix(tag, actor_id))
            .into_iter()
            .filter_map(|(_, value)| serde_json::from_slice(value).ok())
            .collect()
    }
}

impl PersistenceStore for NuDbStore {
    fn save_snapshot(&mut self, snapshot: ActorSnapshot) -> io::Result<()> {
        self.put_json(actor_prefix(TAG_SNAPSHOT, snapshot.actor_id), &snapshot)
    }

    fn load_snapshot(&self, actor_id: u64) -> Option<ActorSnapshot> {
        let bytes = self
            .tablet
            .read_latest(&actor_prefix(TAG_SNAPSHOT, actor_id))?;
        serde_json::from_slice(bytes).ok()
    }

    fn append_journal(&mut self, actor_id: u64, entry: JournalEntry) -> io::Result<()> {
        self.put_json(sequenced_key(TAG_JOURNAL, actor_id, entry.sequence), &entry)
    }

    fn read_journal(&self, actor_id: u64) -> Vec<JournalEntry> {
        self.read_sequenced(TAG_JOURNAL, actor_id)
    }

    fn append_workflow_event(&mut self, actor_id: u64, event: WorkflowEvent) -> io::Result<()> {
        self.put_json(
            sequenced_key(TAG_WORKFLOW, actor_id, event.sequence()),
            &event,
        )
    }

    fn read_workflow_events(&self, actor_id: u64) -> Vec<WorkflowEvent> {
        self.read_sequenced(TAG_WORKFLOW, actor_id)
    }

    fn append_event(&mut self, actor_id: u64, entry: EventEntry) -> io::Result<()> {
        self.put_json(sequenced_key(TAG_EVENT, actor_id, entry.sequence), &entry)
    }

    fn read_events(&self, actor_id: u64) -> Vec<EventEntry> {
        self.read_sequenced(TAG_EVENT, actor_id)
    }

    fn latest_sequence(&self, actor_id: u64) -> u64 {
        let snapshot_seq = self
            .load_snapshot(actor_id)
            .map(|snapshot| snapshot.sequence)
            .unwrap_or(0);
        let journal_seq = self
            .read_journal(actor_id)
            .last()
            .map(|entry| entry.sequence)
            .unwrap_or(0);
        let workflow_seq = self
            .read_workflow_events(actor_id)
            .last()
            .map(WorkflowEvent::sequence)
            .unwrap_or(0);
        let event_seq = self
            .read_events(actor_id)
            .last()
            .map(|entry| entry.sequence)
            .unwrap_or(0);
        snapshot_seq
            .max(journal_seq)
            .max(workflow_seq)
            .max(event_seq)
    }

    /// Delete every record for `actor_id` in one atomic NuDB write.
    fn clear(&mut self, actor_id: u64) -> io::Result<()> {
        let mut mutations = Vec::new();
        let snapshot_key = actor_prefix(TAG_SNAPSHOT, actor_id);
        if self.tablet.read_latest(&snapshot_key).is_some() {
            mutations.push(TabletMutation::Delete { key: snapshot_key });
        }
        for tag in SEQUENCED_TAGS {
            mutations.extend(
                self.tablet
                    .scan_prefix_latest(&actor_prefix(tag, actor_id))
                    .into_iter()
                    .map(|(key, _)| TabletMutation::Delete { key: key.to_vec() }),
            );
        }
        self.commit(mutations)
    }
}

fn store_descriptor() -> io::Result<TabletDescriptor> {
    let id = TabletId::new(STORE_TABLET_ID)
        .map_err(|error| nudb_io_error(WalBackedError::from(error)))?;
    let range = KeyRange::new(Vec::new(), None)
        .map_err(|error| nudb_io_error(WalBackedError::from(error)))?;
    TabletDescriptor::new(id, range, STORE_OWNERSHIP_EPOCH)
        .map_err(|error| nudb_io_error(WalBackedError::from(error)))
}

fn actor_prefix(tag: u8, actor_id: u64) -> Vec<u8> {
    let mut key = Vec::with_capacity(17);
    key.push(tag);
    key.extend_from_slice(&actor_id.to_be_bytes());
    key
}

fn sequenced_key(tag: u8, actor_id: u64, sequence: u64) -> Vec<u8> {
    let mut key = actor_prefix(tag, actor_id);
    key.extend_from_slice(&sequence.to_be_bytes());
    key
}

fn nudb_io_error(error: WalBackedError) -> io::Error {
    io::Error::other(format!("NuDB store: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::persistence::PersistedValue;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nulang-nudb-store-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn journal(sequence: u64) -> JournalEntry {
        JournalEntry {
            sequence,
            behavior_id: 7,
            payload: vec![PersistedValue::Int(sequence as i64)],
        }
    }

    #[test]
    fn journal_round_trips_in_sequence_order_and_survives_reopen() {
        let dir = temp_dir("journal");
        {
            let mut store = NuDbStore::new(&dir).unwrap();
            // Append out of order: reads must still come back sorted.
            for sequence in [3, 1, 2, 300, 256] {
                store.append_journal(42, journal(sequence)).unwrap();
            }
            let read: Vec<u64> = store.read_journal(42).iter().map(|e| e.sequence).collect();
            assert_eq!(read, vec![1, 2, 3, 256, 300]);
        }
        let store = NuDbStore::new(&dir).unwrap();
        let read: Vec<u64> = store.read_journal(42).iter().map(|e| e.sequence).collect();
        assert_eq!(read, vec![1, 2, 3, 256, 300]);
        assert_eq!(store.latest_sequence(42), 300);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snapshot_overwrite_keeps_latest_and_feeds_latest_sequence() {
        let dir = temp_dir("snapshot");
        let mut store = NuDbStore::new(&dir).unwrap();
        let mut snapshot = ActorSnapshot {
            actor_id: 11,
            sequence: 4,
            ..ActorSnapshot::default()
        };
        snapshot
            .state
            .insert("count".to_string(), PersistedValue::Int(4));
        store.save_snapshot(snapshot.clone()).unwrap();
        snapshot.sequence = 9;
        snapshot
            .state
            .insert("count".to_string(), PersistedValue::Int(9));
        store.save_snapshot(snapshot).unwrap();
        store.append_journal(11, journal(7)).unwrap();
        drop(store);

        let store = NuDbStore::new(&dir).unwrap();
        let loaded = store.load_snapshot(11).unwrap();
        assert_eq!(loaded.sequence, 9);
        assert!(matches!(
            loaded.state.get("count"),
            Some(PersistedValue::Int(9))
        ));
        assert_eq!(store.latest_sequence(11), 9);
        assert!(store.load_snapshot(12).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn actors_do_not_bleed_into_each_other() {
        let dir = temp_dir("isolation");
        let mut store = NuDbStore::new(&dir).unwrap();
        store.append_journal(1, journal(1)).unwrap();
        // Actor 256 shares a low byte with actor 0 and a prefix byte pattern
        // with actor 1 only if keys were not fixed-width.
        store.append_journal(256, journal(9)).unwrap();
        store.append_journal(u64::MAX, journal(5)).unwrap();
        assert_eq!(store.read_journal(1).len(), 1);
        assert_eq!(store.read_journal(256)[0].sequence, 9);
        assert_eq!(store.read_journal(u64::MAX)[0].sequence, 5);
        assert!(store.read_journal(2).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_removes_every_record_for_one_actor_atomically() {
        let dir = temp_dir("clear");
        let mut store = NuDbStore::new(&dir).unwrap();
        store.append_journal(5, journal(1)).unwrap();
        store.append_journal(5, journal(2)).unwrap();
        store.append_journal(6, journal(1)).unwrap();
        let before = store.committed_sequence();
        store.clear(5).unwrap();
        assert_eq!(
            store.committed_sequence(),
            before + 1,
            "clear must be one NuDB write"
        );
        assert!(store.read_journal(5).is_empty());
        assert_eq!(store.latest_sequence(5), 0);
        assert_eq!(store.read_journal(6).len(), 1);

        // Clearing an actor with no records commits nothing.
        let before = store.committed_sequence();
        store.clear(99).unwrap();
        assert_eq!(store.committed_sequence(), before);

        drop(store);
        let store = NuDbStore::new(&dir).unwrap();
        assert!(store.read_journal(5).is_empty());
        assert_eq!(store.read_journal(6).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn checkpoint_then_more_writes_recover_after_reopen() {
        let dir = temp_dir("checkpoint");
        {
            let mut store = NuDbStore::new(&dir).unwrap();
            store.append_journal(8, journal(1)).unwrap();
            store.append_journal(8, journal(2)).unwrap();
            store.checkpoint().unwrap();
            store.append_journal(8, journal(3)).unwrap();
            store.clear(8).unwrap();
            store.append_journal(8, journal(4)).unwrap();
        }
        let store = NuDbStore::new(&dir).unwrap();
        let read: Vec<u64> = store.read_journal(8).iter().map(|e| e.sequence).collect();
        assert_eq!(read, vec![4]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn torn_wal_tail_recovers_the_committed_prefix() {
        let dir = temp_dir("torn-tail");
        {
            let mut store = NuDbStore::new(&dir).unwrap();
            store.append_journal(3, journal(1)).unwrap();
            store.append_journal(3, journal(2)).unwrap();
        }
        // Simulate a crash in the middle of appending a third record.
        let wal_path = dir.join(WAL_FILE_NAME);
        let mut bytes = std::fs::read(&wal_path).unwrap();
        bytes.extend_from_slice(b"NREC\x01\x00");
        std::fs::write(&wal_path, &bytes).unwrap();

        let mut store = NuDbStore::new(&dir).unwrap();
        let read: Vec<u64> = store.read_journal(3).iter().map(|e| e.sequence).collect();
        assert_eq!(read, vec![1, 2]);
        store.append_journal(3, journal(3)).unwrap();
        drop(store);
        let store = NuDbStore::new(&dir).unwrap();
        assert_eq!(store.read_journal(3).len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_transitions_stay_fail_closed() {
        let dir = temp_dir("fail-closed");
        let store = NuDbStore::new(&dir).unwrap();
        let error = store.load_durable_tail_position(1).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
