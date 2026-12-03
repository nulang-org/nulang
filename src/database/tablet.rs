//! Range-tablet ownership and write-fencing primitives.
//!
//! This module is deliberately storage-engine agnostic. It defines the
//! invariants a future NuDB storage engine can enforce before mapping accepted
//! writes onto WAL/MVCC/Raft machinery.

use std::collections::BTreeMap;
use std::fmt;

/// Stable identifier for one logical tablet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TabletId(u64);

impl TabletId {
    /// Construct a non-zero tablet identifier.
    pub fn new(value: u64) -> Result<Self, TabletError> {
        if value == 0 {
            return Err(TabletError::InvalidTabletId);
        }
        Ok(Self(value))
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

/// Half-open byte-key interval: `[start, end)`.
///
/// `end = None` denotes positive infinity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRange {
    start: Vec<u8>,
    end: Option<Vec<u8>>,
}

impl KeyRange {
    pub fn new(start: Vec<u8>, end: Option<Vec<u8>>) -> Result<Self, TabletError> {
        if let Some(end_key) = end.as_deref() {
            if end_key <= start.as_slice() {
                return Err(TabletError::InvalidKeyRange);
            }
        }
        Ok(Self { start, end })
    }

    pub fn start(&self) -> &[u8] {
        &self.start
    }

    pub fn end(&self) -> Option<&[u8]> {
        self.end.as_deref()
    }

    pub fn contains(&self, key: &[u8]) -> bool {
        key >= self.start.as_slice() && self.end.as_deref().map(|end| key < end).unwrap_or(true)
    }

    fn contains_interior_split(&self, key: &[u8]) -> bool {
        key > self.start.as_slice() && self.end.as_deref().map(|end| key < end).unwrap_or(true)
    }

    fn split_at(&self, split_key: &[u8]) -> Result<(Self, Self), TabletError> {
        if !self.contains_interior_split(split_key) {
            return Err(TabletError::SplitKeyOutsideInterior);
        }

        let left = Self::new(self.start.clone(), Some(split_key.to_vec()))?;
        let right = Self::new(split_key.to_vec(), self.end.clone())?;
        Ok((left, right))
    }
}

/// Current ownership metadata for one tablet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabletDescriptor {
    id: TabletId,
    range: KeyRange,
    ownership_epoch: u64,
}

impl TabletDescriptor {
    pub fn new(id: TabletId, range: KeyRange, ownership_epoch: u64) -> Result<Self, TabletError> {
        if ownership_epoch == 0 {
            return Err(TabletError::InvalidOwnershipEpoch);
        }
        Ok(Self {
            id,
            range,
            ownership_epoch,
        })
    }

    pub fn id(&self) -> TabletId {
        self.id
    }

    pub fn range(&self) -> &KeyRange {
        &self.range
    }

    pub fn ownership_epoch(&self) -> u64 {
        self.ownership_epoch
    }

    /// Plan a deterministic range split.
    ///
    /// Child ranges exactly cover the source range and share a fresh ownership
    /// epoch. One child may intentionally retain the source tablet id, which is
    /// useful for implementations that keep the left-hand lineage stable.
    pub fn plan_split(
        &self,
        split_key: &[u8],
        left_id: TabletId,
        right_id: TabletId,
        child_epoch: u64,
    ) -> Result<TabletSplitPlan, TabletError> {
        if left_id == right_id {
            return Err(TabletError::DuplicateChildTablet);
        }
        if child_epoch <= self.ownership_epoch {
            return Err(TabletError::EpochNotAdvanced {
                current: self.ownership_epoch,
                proposed: child_epoch,
            });
        }

        let (left_range, right_range) = self.range.split_at(split_key)?;
        let left = Self::new(left_id, left_range, child_epoch)?;
        let right = Self::new(right_id, right_range, child_epoch)?;

        Ok(TabletSplitPlan {
            source: self.clone(),
            split_key: split_key.to_vec(),
            left,
            right,
        })
    }
}

/// Pure metadata describing one source tablet split into two children.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabletSplitPlan {
    pub source: TabletDescriptor,
    pub split_key: Vec<u8>,
    pub left: TabletDescriptor,
    pub right: TabletDescriptor,
}

/// One mutation staged for a tablet commit.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TabletMutation {
    Put { key: Vec<u8>, value: Vec<u8> },
    Delete { key: Vec<u8> },
}

impl TabletMutation {
    pub fn key(&self) -> &[u8] {
        match self {
            Self::Put { key, .. } | Self::Delete { key } => key,
        }
    }
}

/// Stable hash of the exact ordered mutation list, including key/value lengths.
/// The domain separator prevents reuse of this digest for unrelated records.
pub(crate) fn transaction_digest(mutations: &[TabletMutation]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"nudb/transaction-mutations/v1");
    hasher.update(&(mutations.len() as u64).to_le_bytes());
    for mutation in mutations {
        match mutation {
            TabletMutation::Put { key, value } => {
                hasher.update(&[1]);
                hasher.update(&(key.len() as u64).to_le_bytes());
                hasher.update(key);
                hasher.update(&(value.len() as u64).to_le_bytes());
                hasher.update(value);
            }
            TabletMutation::Delete { key } => {
                hasher.update(&[2]);
                hasher.update(&(key.len() as u64).to_le_bytes());
                hasher.update(key);
            }
        }
    }
    *hasher.finalize().as_bytes()
}

/// Caller-provided, stable transaction identifier within a single tablet.
/// Generate a distinct ID for each logical transaction, and reuse it on retry.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct TransactionId([u8; 16]);

impl TransactionId {
    pub fn new(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }
}

/// Durable receipt retained through WAL replay and checkpoint reclamation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TransactionReceipt {
    id: TransactionId,
    sequence: u64,
    digest: [u8; 32],
}

impl TransactionReceipt {
    pub fn id(self) -> TransactionId {
        self.id
    }

    pub fn sequence(self) -> u64 {
        self.sequence
    }

    pub(crate) fn digest(self) -> [u8; 32] {
        self.digest
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct TransactionIdentity {
    pub(crate) id: TransactionId,
    pub(crate) digest: [u8; 32],
}

impl TransactionIdentity {
    fn receipt(self, sequence: u64) -> TransactionReceipt {
        TransactionReceipt {
            id: self.id,
            sequence,
            digest: self.digest,
        }
    }
}

/// Immutable, prevalidated tablet write descriptor.
///
/// This is not a WAL record or consensus protocol. It is the admission
/// contract immediately above those layers: ownership epoch, predecessor
/// sequence, and key-range membership must all be valid before storage work is
/// scheduled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabletWrite {
    tablet_id: TabletId,
    ownership_epoch: u64,
    sequence: u64,
    expected_previous_sequence: u64,
    mutations: Vec<TabletMutation>,
    identity: Option<TransactionIdentity>,
}

impl TabletWrite {
    pub fn prepare(
        descriptor: &TabletDescriptor,
        presented_epoch: u64,
        expected_previous_sequence: u64,
        committed_sequence: u64,
        mutations: Vec<TabletMutation>,
    ) -> Result<Self, TabletError> {
        if presented_epoch < descriptor.ownership_epoch {
            return Err(TabletError::StaleEpoch {
                current: descriptor.ownership_epoch,
                presented: presented_epoch,
            });
        }
        if presented_epoch > descriptor.ownership_epoch {
            return Err(TabletError::UnknownEpoch {
                current: descriptor.ownership_epoch,
                presented: presented_epoch,
            });
        }
        if expected_previous_sequence != committed_sequence {
            return Err(TabletError::SequenceMismatch {
                committed: committed_sequence,
                expected_previous: expected_previous_sequence,
            });
        }
        if mutations
            .iter()
            .any(|mutation| !descriptor.range.contains(mutation.key()))
        {
            return Err(TabletError::KeyOutsideTabletRange);
        }

        let sequence = expected_previous_sequence
            .checked_add(1)
            .ok_or(TabletError::SequenceOverflow)?;

        Ok(Self {
            tablet_id: descriptor.id,
            ownership_epoch: descriptor.ownership_epoch,
            sequence,
            expected_previous_sequence,
            mutations,
            identity: None,
        })
    }

    pub fn tablet_id(&self) -> TabletId {
        self.tablet_id
    }

    pub fn ownership_epoch(&self) -> u64 {
        self.ownership_epoch
    }

    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    pub fn expected_previous_sequence(&self) -> u64 {
        self.expected_previous_sequence
    }

    pub fn mutations(&self) -> &[TabletMutation] {
        &self.mutations
    }

    pub(crate) fn with_identity(mut self, identity: TransactionIdentity) -> Self {
        self.identity = Some(identity);
        self
    }

    pub(crate) fn identity(&self) -> Option<TransactionIdentity> {
        self.identity
    }
}

/// One committed value version in the in-memory MVCC prototype.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct VersionedValue {
    pub(crate) sequence: u64,
    pub(crate) value: Option<Vec<u8>>,
}

/// Find the most recent committed value visible at a requested snapshot.
/// Most current-state reads take the constant-time latest-version path;
/// older snapshots use binary search over monotonically ordered versions.
/// If legacy data retains duplicate sequences, the last value wins.
fn visible_version_at(versions: &[VersionedValue], snapshot: u64) -> Option<&VersionedValue> {
    let latest = versions.last()?;
    if latest.sequence <= snapshot {
        return Some(latest);
    }
    let first_newer = versions.partition_point(|version| version.sequence <= snapshot);
    first_newer
        .checked_sub(1)
        .and_then(|index| versions.get(index))
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct TabletSnapshotRow {
    pub(crate) key: Vec<u8>,
    pub(crate) versions: Vec<VersionedValue>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct TabletSnapshotState {
    pub(crate) current_sequence: u64,
    pub(crate) rows: Vec<TabletSnapshotRow>,
    // Version-1 checkpoints omitted receipts; those remain readable.
    #[serde(default)]
    pub(crate) receipts: Vec<TransactionReceipt>,
}

/// Minimal single-node MVCC tablet used to prove transaction semantics before
/// introducing WAL and replication.
///
/// The structure is deliberately ordinary local computation rather than an
/// actor-per-key design. A future tablet actor can own this state while reads,
/// version lookup, and mutation application stay in the local hot path.
#[derive(Debug, Clone)]
pub struct MemoryTablet {
    descriptor: TabletDescriptor,
    current_sequence: u64,
    rows: BTreeMap<Vec<u8>, Vec<VersionedValue>>,
    receipts: BTreeMap<TransactionId, TransactionReceipt>,
}

impl MemoryTablet {
    pub fn new(descriptor: TabletDescriptor) -> Self {
        Self {
            descriptor,
            current_sequence: 0,
            rows: BTreeMap::new(),
            receipts: BTreeMap::new(),
        }
    }

    pub fn descriptor(&self) -> &TabletDescriptor {
        &self.descriptor
    }

    pub fn current_sequence(&self) -> u64 {
        self.current_sequence
    }

    /// Compare complete committed MVCC histories and durable receipts without
    /// cloning values or allocating a second snapshot representation.
    pub(crate) fn same_committed_state(&self, other: &Self) -> bool {
        self.descriptor == other.descriptor
            && self.current_sequence == other.current_sequence
            && self.rows == other.rows
            && self.receipts == other.receipts
    }

    pub(crate) fn snapshot_state(&self) -> TabletSnapshotState {
        TabletSnapshotState {
            current_sequence: self.current_sequence,
            rows: self
                .rows
                .iter()
                .map(|(key, versions)| TabletSnapshotRow {
                    key: key.clone(),
                    versions: versions.clone(),
                })
                .collect(),
            receipts: self.receipts.values().copied().collect(),
        }
    }

    pub(crate) fn restore_snapshot(
        descriptor: TabletDescriptor,
        state: TabletSnapshotState,
    ) -> Result<Self, TabletError> {
        let mut rows = BTreeMap::new();
        for row in state.rows {
            if !descriptor.range.contains(&row.key) {
                return Err(TabletError::KeyOutsideTabletRange);
            }

            // Before duplicate-key batches were normalized on commit, v1
            // checkpoints could contain consecutive versions with identical
            // sequences. Accept only that historical representation, and
            // retain its last value (including a tombstone) for each commit.
            // Zero, future, or decreasing sequences remain invalid.
            let mut versions = row.versions;
            let mut previous = 0_u64;
            for version in &versions {
                if version.sequence == 0
                    || version.sequence > state.current_sequence
                    || version.sequence < previous
                {
                    return Err(TabletError::InvalidSnapshotHistory);
                }
                previous = version.sequence;
            }
            // dedup_by passes the later item first. Transfer its value into
            // the retained earlier item without cloning or reallocating.
            versions.dedup_by(|later, earlier| {
                if later.sequence != earlier.sequence {
                    return false;
                }
                earlier.value = later.value.take();
                true
            });
            if rows.insert(row.key, versions).is_some() {
                return Err(TabletError::InvalidSnapshotHistory);
            }
        }

        let mut receipts = BTreeMap::new();
        let mut receipt_sequences = std::collections::BTreeSet::new();
        for receipt in state.receipts {
            if receipt.sequence == 0
                || receipt.sequence > state.current_sequence
                || !receipt_sequences.insert(receipt.sequence)
                || receipts.insert(receipt.id, receipt).is_some()
            {
                return Err(TabletError::InvalidSnapshotHistory);
            }
        }

        Ok(Self {
            descriptor,
            current_sequence: state.current_sequence,
            rows,
            receipts,
        })
    }

    pub(crate) fn transaction_receipt(&self, id: TransactionId) -> Option<TransactionReceipt> {
        self.receipts.get(&id).copied()
    }

    pub fn prepare_write(
        &self,
        presented_epoch: u64,
        expected_previous_sequence: u64,
        mutations: Vec<TabletMutation>,
    ) -> Result<TabletWrite, TabletError> {
        TabletWrite::prepare(
            &self.descriptor,
            presented_epoch,
            expected_previous_sequence,
            self.current_sequence,
            mutations,
        )
    }

    /// Validate a prepared write against the tablet's current ownership and
    /// committed tail without mutating state.
    pub(crate) fn validate_write(&self, write: &TabletWrite) -> Result<(), TabletError> {
        self.validate_write_at_sequence(write, self.current_sequence)
    }

    /// Validate a prepared write against a projected committed sequence.
    ///
    /// Group commit uses this to validate a complete consecutive batch before
    /// any WAL bytes are emitted. The tablet itself is not mutated until the
    /// entire batch has crossed its durability boundary.
    pub(crate) fn validate_write_at_sequence(
        &self,
        write: &TabletWrite,
        committed_sequence: u64,
    ) -> Result<(), TabletError> {
        if write.tablet_id != self.descriptor.id {
            return Err(TabletError::WrongTablet {
                expected: self.descriptor.id,
                presented: write.tablet_id,
            });
        }
        if write.ownership_epoch < self.descriptor.ownership_epoch {
            return Err(TabletError::StaleEpoch {
                current: self.descriptor.ownership_epoch,
                presented: write.ownership_epoch,
            });
        }
        if write.ownership_epoch > self.descriptor.ownership_epoch {
            return Err(TabletError::UnknownEpoch {
                current: self.descriptor.ownership_epoch,
                presented: write.ownership_epoch,
            });
        }
        if let Some(identity) = write.identity {
            if self.receipts.contains_key(&identity.id) {
                return Err(TabletError::DuplicateTransactionId(identity.id));
            }
        }
        if write.expected_previous_sequence != committed_sequence {
            return Err(TabletError::SequenceMismatch {
                committed: committed_sequence,
                expected_previous: write.expected_previous_sequence,
            });
        }
        if write
            .mutations
            .iter()
            .any(|mutation| !self.descriptor.range.contains(mutation.key()))
        {
            return Err(TabletError::KeyOutsideTabletRange);
        }

        let next_sequence = committed_sequence
            .checked_add(1)
            .ok_or(TabletError::SequenceOverflow)?;
        if write.sequence != next_sequence {
            return Err(TabletError::SequenceMismatch {
                committed: committed_sequence,
                expected_previous: write.expected_previous_sequence,
            });
        }

        Ok(())
    }

    /// Atomically apply one prevalidated write to the in-memory MVCC state.
    ///
    /// All ownership, predecessor, and key-range checks happen before the
    /// first row version is appended, so a rejected batch leaves the tablet
    /// unchanged.
    pub fn commit(&mut self, write: TabletWrite) -> Result<u64, TabletError> {
        self.validate_write(&write)?;
        Ok(self.publish_validated(write))
    }

    /// Publish a write after `validate_write` has succeeded.
    ///
    /// This operation is intentionally infallible so a WAL-backed coordinator
    /// can perform all fallible validation before fsync, then publish the
    /// already-durable write without creating an ambiguous commit result.
    pub(crate) fn publish_validated(&mut self, write: TabletWrite) -> u64 {
        let sequence = write.sequence;
        self.apply_mutations(sequence, write.mutations);
        if let Some(identity) = write.identity {
            self.receipts
                .insert(identity.id, identity.receipt(sequence));
        }
        sequence
    }

    /// Replay one already checksummed/validated WAL record into MVCC state.
    ///
    /// WAL replay intentionally does not re-check historical ownership epochs:
    /// an older owner epoch is valid history. It does re-check sequence order
    /// and current tablet range before mutating state.
    pub(crate) fn replay_committed_with_identity(
        &mut self,
        sequence: u64,
        expected_previous_sequence: u64,
        mutations: Vec<TabletMutation>,
        identity: Option<TransactionIdentity>,
    ) -> Result<(), TabletError> {
        if let Some(identity) = identity {
            if self.receipts.contains_key(&identity.id) {
                return Err(TabletError::DuplicateTransactionId(identity.id));
            }
        }
        if expected_previous_sequence != self.current_sequence {
            return Err(TabletError::SequenceMismatch {
                committed: self.current_sequence,
                expected_previous: expected_previous_sequence,
            });
        }
        let expected_sequence = self
            .current_sequence
            .checked_add(1)
            .ok_or(TabletError::SequenceOverflow)?;
        if sequence != expected_sequence {
            return Err(TabletError::RecoveredSequenceMismatch {
                expected: expected_sequence,
                presented: sequence,
            });
        }
        if mutations
            .iter()
            .any(|mutation| !self.descriptor.range.contains(mutation.key()))
        {
            return Err(TabletError::KeyOutsideTabletRange);
        }

        self.apply_mutations(sequence, mutations);
        if let Some(identity) = identity {
            self.receipts
                .insert(identity.id, identity.receipt(sequence));
        }
        Ok(())
    }

    fn apply_mutations(&mut self, sequence: u64, mutations: Vec<TabletMutation>) {
        // Within one committed sequence, the final mutation to each key
        // wins. Checkpoint restore requires strictly increasing versions.
        let mut final_values = BTreeMap::new();
        for mutation in mutations {
            match mutation {
                TabletMutation::Put { key, value } => {
                    final_values.insert(key, Some(value));
                }
                TabletMutation::Delete { key } => {
                    final_values.insert(key, None);
                }
            }
        }

        for (key, value) in final_values {
            self.rows
                .entry(key)
                .or_default()
                .push(VersionedValue { sequence, value });
        }
        self.current_sequence = sequence;
    }

    /// Read one key at an already committed snapshot sequence.
    pub fn read_at(&self, key: &[u8], snapshot: u64) -> Result<Option<&[u8]>, TabletError> {
        if snapshot > self.current_sequence {
            return Err(TabletError::SnapshotAhead {
                committed: self.current_sequence,
                requested: snapshot,
            });
        }
        if !self.descriptor.range.contains(key) {
            return Err(TabletError::KeyOutsideTabletRange);
        }

        Ok(self.rows.get(key).and_then(|versions| {
            visible_version_at(versions, snapshot).and_then(|version| version.value.as_deref())
        }))
    }

    /// Read the newest committed value. Out-of-range keys route as absent;
    /// callers that need a routing error can use `read_at`.
    pub fn read_latest(&self, key: &[u8]) -> Option<&[u8]> {
        self.read_at(key, self.current_sequence).ok().flatten()
    }

    /// Check for a live key at or after `start` within one ordered key prefix.
    ///
    /// The scan counts tombstoned rows too, so adversarial or corrupted history
    /// cannot make this recovery check traverse an unbounded number of keys.
    pub(crate) fn has_live_key_with_prefix_from(
        &self,
        prefix: &[u8],
        start: &[u8],
        max_scanned: usize,
    ) -> Result<bool, TabletError> {
        self.has_matching_live_key_with_prefix_from(prefix, start, max_scanned, |_| true)
    }

    /// Find a matching live key within a bounded prefix scan.
    /// Count all visited rows, including tombstones and non-matching live keys.
    pub(crate) fn has_matching_live_key_with_prefix_from(
        &self,
        prefix: &[u8],
        start: &[u8],
        max_scanned: usize,
        matches_key: impl Fn(&[u8]) -> bool,
    ) -> Result<bool, TabletError> {
        if prefix.is_empty() || !start.starts_with(prefix) {
            return Err(TabletError::InvalidPrefixScanRange);
        }

        for (scanned, (key, versions)) in self.rows.range(start.to_vec()..).enumerate() {
            if !key.starts_with(prefix) {
                break;
            }
            if scanned == max_scanned {
                return Err(TabletError::PrefixScanLimitExceeded { limit: max_scanned });
            }
            if versions
                .last()
                .is_some_and(|version| version.value.is_some())
                && matches_key(key)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// Invariant failures detected before a tablet operation reaches storage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabletError {
    InvalidTabletId,
    InvalidKeyRange,
    InvalidOwnershipEpoch,
    SplitKeyOutsideInterior,
    WrongTablet {
        expected: TabletId,
        presented: TabletId,
    },
    DuplicateChildTablet,
    EpochNotAdvanced {
        current: u64,
        proposed: u64,
    },
    StaleEpoch {
        current: u64,
        presented: u64,
    },
    UnknownEpoch {
        current: u64,
        presented: u64,
    },
    SequenceMismatch {
        committed: u64,
        expected_previous: u64,
    },
    SequenceOverflow,
    RecoveredSequenceMismatch {
        expected: u64,
        presented: u64,
    },
    SnapshotAhead {
        committed: u64,
        requested: u64,
    },
    InvalidSnapshotHistory,
    DuplicateTransactionId(TransactionId),
    KeyOutsideTabletRange,
    InvalidPrefixScanRange,
    PrefixScanLimitExceeded {
        limit: usize,
    },
}

impl fmt::Display for TabletError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTabletId => f.write_str("tablet id must be non-zero"),
            Self::InvalidKeyRange => f.write_str("tablet key range must have start < end"),
            Self::InvalidOwnershipEpoch => f.write_str("tablet ownership epoch must be non-zero"),
            Self::SplitKeyOutsideInterior => {
                f.write_str("tablet split key must be strictly inside the source range")
            }
            Self::WrongTablet {
                expected,
                presented,
            } => write!(
                f,
                "tablet write targets tablet {}; expected {}",
                presented.get(),
                expected.get()
            ),
            Self::DuplicateChildTablet => f.write_str("tablet split children must have distinct ids"),
            Self::EpochNotAdvanced { current, proposed } => write!(
                f,
                "tablet split epoch {proposed} must be newer than current epoch {current}"
            ),
            Self::StaleEpoch { current, presented } => write!(
                f,
                "stale tablet ownership epoch {presented}; current epoch is {current}"
            ),
            Self::UnknownEpoch { current, presented } => write!(
                f,
                "unrecognized future tablet ownership epoch {presented}; current epoch is {current}"
            ),
            Self::SequenceMismatch {
                committed,
                expected_previous,
            } => write!(
                f,
                "tablet predecessor {expected_previous} does not match committed sequence {committed}"
            ),
            Self::SequenceOverflow => f.write_str("tablet sequence overflow"),
            Self::RecoveredSequenceMismatch {
                expected,
                presented,
            } => write!(
                f,
                "recovered tablet sequence {presented} does not match expected sequence {expected}"
            ),
            Self::SnapshotAhead {
                committed,
                requested,
            } => write!(
                f,
                "snapshot {requested} is ahead of committed tablet sequence {committed}"
            ),
            Self::InvalidSnapshotHistory => {
                f.write_str("tablet snapshot contains invalid MVCC version history or receipt history")
            }
            Self::DuplicateTransactionId(id) => {
                write!(f, "transaction id {id:?} already committed in this tablet")
            }
            Self::KeyOutsideTabletRange => {
                f.write_str("tablet mutation key falls outside the owned key range")
            }
            Self::InvalidPrefixScanRange => {
                f.write_str("prefix scan requires a non-empty prefix that contains its start key")
            }
            Self::PrefixScanLimitExceeded { limit } => {
                write!(f, "prefix scan exceeded its {limit}-key bound")
            }
        }
    }
}

impl std::error::Error for TabletError {}

#[cfg(test)]
mod snapshot_binary_lookup_tests {
    use super::{visible_version_at, VersionedValue};

    #[test]
    fn sparse_versions_and_tombstones_preserve_snapshot_semantics() {
        let versions = vec![
            VersionedValue {
                sequence: 2,
                value: Some(b"first".to_vec()),
            },
            VersionedValue {
                sequence: 9,
                value: None,
            },
            VersionedValue {
                sequence: 25,
                value: Some(b"restored".to_vec()),
            },
        ];
        for (snapshot, expected) in [
            (0, None),
            (1, None),
            (2, Some(&b"first"[..])),
            (8, Some(&b"first"[..])),
            (9, None),
            (24, None),
            (25, Some(&b"restored"[..])),
            (u64::MAX, Some(&b"restored"[..])),
        ] {
            assert_eq!(
                visible_version_at(&versions, snapshot).and_then(|v| v.value.as_deref()),
                expected,
                "snapshot {snapshot}",
            );
        }
        assert!(visible_version_at(&[], 25).is_none());
    }

    #[test]
    fn long_sparse_history_matches_linear_reference_without_copying() {
        let versions: Vec<_> = (1u64..=4096)
            .map(|sequence| VersionedValue {
                sequence: sequence * 3,
                value: Some(sequence.to_le_bytes().to_vec()),
            })
            .collect();
        for snapshot in (0u64..=4096 * 3 + 1).step_by(17) {
            let expected = versions.iter().rev().find(|v| v.sequence <= snapshot);
            let actual = visible_version_at(&versions, snapshot);
            assert_eq!(actual, expected, "snapshot {snapshot}");
            if let (Some(a), Some(e)) = (actual, expected) {
                assert!(
                    std::ptr::eq(a, e),
                    "lookup must borrow the existing version"
                );
            }
        }
    }

    #[test]
    fn legacy_duplicate_sequence_uses_last_version() {
        let versions = vec![
            VersionedValue {
                sequence: 1,
                value: Some(b"a".to_vec()),
            },
            VersionedValue {
                sequence: 1,
                value: None,
            },
            VersionedValue {
                sequence: 3,
                value: Some(b"new".to_vec()),
            },
        ];
        assert!(visible_version_at(&versions, 1).unwrap().value.is_none());
        assert!(visible_version_at(&versions, 2).unwrap().value.is_none());
        assert_eq!(
            visible_version_at(&versions, 3).unwrap().value.as_deref(),
            Some(&b"new"[..])
        );
    }
}

#[cfg(test)]
mod key_prefix_scan_tests {
    use super::{KeyRange, MemoryTablet, TabletDescriptor, TabletError, TabletId, TabletMutation};

    fn tablet() -> MemoryTablet {
        let descriptor = TabletDescriptor::new(
            TabletId::new(1).unwrap(),
            KeyRange::new(Vec::new(), None).unwrap(),
            1,
        )
        .unwrap();
        MemoryTablet::new(descriptor)
    }

    fn commit(tablet: &mut MemoryTablet, mutation: TabletMutation) {
        let sequence = tablet.current_sequence();
        let write = tablet.prepare_write(1, sequence, vec![mutation]).unwrap();
        tablet.commit(write).unwrap();
        assert_eq!(tablet.current_sequence(), sequence + 1);
    }

    #[test]
    fn prefix_scan_skips_tombstones_and_stops_at_its_bound() {
        let mut tablet = tablet();
        let prefix = b"T\\0actor";
        let first = [prefix.as_slice(), b"\\0\\0\\0\\0\\0\\0\\0\\1"].concat();
        let second = [prefix.as_slice(), b"\\0\\0\\0\\0\\0\\0\\0\\2"].concat();

        commit(&mut tablet, TabletMutation::Delete { key: first.clone() });
        assert!(!tablet
            .has_live_key_with_prefix_from(prefix, prefix, 1)
            .unwrap());

        commit(
            &mut tablet,
            TabletMutation::Put {
                key: second.clone(),
                value: b"live".to_vec(),
            },
        );
        assert!(matches!(
            tablet.has_live_key_with_prefix_from(prefix, prefix, 1),
            Err(TabletError::PrefixScanLimitExceeded { limit: 1 })
        ));
        assert!(tablet
            .has_live_key_with_prefix_from(prefix, prefix, 2)
            .unwrap());

        commit(
            &mut tablet,
            TabletMutation::Delete {
                key: second.clone(),
            },
        );
        assert!(!tablet
            .has_live_key_with_prefix_from(prefix, prefix, 2)
            .unwrap());
    }

    #[test]
    fn prefix_scan_rejects_invalid_start_and_stops_at_next_prefix() {
        let mut tablet = tablet();
        let unrelated = b"Uother".to_vec();
        commit(
            &mut tablet,
            TabletMutation::Put {
                key: unrelated,
                value: b"live".to_vec(),
            },
        );
        assert!(!tablet
            .has_live_key_with_prefix_from(b"Tactor", b"Tactor", 1)
            .unwrap());
        assert_eq!(
            tablet
                .has_live_key_with_prefix_from(b"Tactor", b"Uother", 1)
                .unwrap_err(),
            TabletError::InvalidPrefixScanRange
        );
    }
}
