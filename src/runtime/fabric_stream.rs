//! Durable local storage for Nulang Fabric streams.
//!
//! This is the first stream-storage slice: an append-only segmented log with
//! monotonic sequence numbers, per-record checksums, crash-tail repair,
//! persisted consumer cursors, and replay. Replication, retention, consumer
//! groups, and ACK/NACK redelivery build on this storage contract later.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::runtime::Runtime;

const STREAM_FORMAT_VERSION: u16 = 1;
const SEGMENT_MAGIC: &[u8; 4] = b"FSTR";
const SEGMENT_HEADER_LEN: usize = 4 + 2 + 8;
const RECORD_HEADER_LEN: usize = 8 + 4 + 16;
const MIN_SEGMENT_BYTES: u64 = (SEGMENT_HEADER_LEN + RECORD_HEADER_LEN + 1) as u64;
const DEFAULT_SEGMENT_MAX_BYTES: u64 = 4 * 1024 * 1024;
const DEFAULT_MAX_PENDING_REPLICATIONS: usize = 1024;

pub(crate) const FABRIC_STREAM_INITIAL_EPOCH: u64 = 1;

fn initial_stream_epoch() -> u64 {
    FABRIC_STREAM_INITIAL_EPOCH
}

/// One in `INDEX_STRIDE` records has its byte offset kept in memory so reads can
/// seek close to the requested sequence instead of decoding the log from the start.
const INDEX_STRIDE: u64 = 64;

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FabricStreamConfig {
    /// Maximum segment size before rotation. A single record larger than this
    /// limit is still accepted into its own segment.
    pub segment_max_bytes: u64,
}

impl Default for FabricStreamConfig {
    fn default() -> Self {
        Self {
            segment_max_bytes: DEFAULT_SEGMENT_MAX_BYTES,
        }
    }
}

impl FabricStreamConfig {
    fn validate(self) -> io::Result<Self> {
        if self.segment_max_bytes < MIN_SEGMENT_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Fabric stream segment_max_bytes must be at least {MIN_SEGMENT_BYTES}"),
            ));
        }
        Ok(self)
    }
}

/// Admission limits applied by the node that originates writes.
///
/// Limits belong to the open store, not to the stream's durable metadata, so an
/// operator can change them without rewriting streams. Followers never apply
/// them to replicated records: refusing a record the leader already accepted
/// would only stall the quorum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FabricStreamLimits {
    /// Segment bytes one stream may hold. Appends that would exceed it fail
    /// with [`io::ErrorKind::QuotaExceeded`]; nothing is evicted.
    pub max_stream_bytes: Option<u64>,
    /// Replicated appends one stream may have awaiting quorum. Further appends
    /// fail with [`io::ErrorKind::WouldBlock`].
    pub max_pending_replications: usize,
}

impl Default for FabricStreamLimits {
    fn default() -> Self {
        Self {
            max_stream_bytes: None,
            max_pending_replications: DEFAULT_MAX_PENDING_REPLICATIONS,
        }
    }
}

/// Outcome of [`FileFabricStreamStore::trim_through`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FabricStreamTrimReport {
    /// Oldest sequence still stored (or the next one, if none is).
    pub first_sequence: u64,
    pub removed_segments: usize,
    pub removed_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FabricStreamRecord {
    pub sequence: u64,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FabricStreamInfo {
    pub name: String,
    pub segment_max_bytes: u64,
    pub segment_count: usize,
    /// Segment bytes on disk, the quantity `max_stream_bytes` limits.
    pub stored_bytes: u64,
    /// Oldest retained sequence. Greater than 1 once the log has been trimmed.
    pub first_sequence: u64,
    pub next_sequence: u64,
    pub last_sequence: Option<u64>,
    /// Highest sequence known committed by the stream's replication policy.
    /// Local/raw appends may exist beyond this boundary.
    pub committed_sequence: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StreamMetadata {
    version: u16,
    config: FabricStreamConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CursorFile {
    version: u16,
    cursors: BTreeMap<String, u64>,
}

/// Present only once a stream has been trimmed.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct LogStartFile {
    version: u16,
    first_sequence: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CommitFile {
    version: u16,
    committed_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FabricStreamReplicationPolicy {
    pub partition: u16,
    #[serde(default = "initial_stream_epoch")]
    pub epoch: u64,
    pub leader: u64,
    pub membership_fingerprint: u64,
    pub replication_factor: usize,
    pub replicas: Vec<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ReplicationPolicyFile {
    version: u16,
    policy: FabricStreamReplicationPolicy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FabricStreamEpochProposalState {
    pub proposal_hash: String,
    pub from_policy: FabricStreamReplicationPolicy,
    pub to_policy: FabricStreamReplicationPolicy,
    pub candidate_tail: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FabricStreamEpochVoteState {
    pub voter: u64,
    pub epoch: u64,
    pub proposal_hash: String,
    pub tail: u64,
    pub committed_sequence: u64,
    pub accepted: bool,
    /// The voter had already voted yes for a proposal with a different
    /// leader under the same installed policy. Such a vote still fences older
    /// terms but must not count toward finalization: the earlier proposal may
    /// already hold this voter in its own quorum.
    #[serde(default)]
    pub conflicting_accept: bool,
}

impl FabricStreamEpochVoteState {
    /// Whether this vote counts toward an old-policy finalization quorum.
    pub(crate) fn counts_toward_quorum(&self) -> bool {
        self.accepted && !self.conflicting_accept
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FabricStreamEpochTransitionState {
    pub proposal: FabricStreamEpochProposalState,
    pub votes: BTreeMap<u64, FabricStreamEpochVoteState>,
    pub finalized: bool,
    pub quorum_committed_sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FabricStreamEpochPromise {
    pub epoch: u64,
    pub proposal_hash: String,
    /// Leaders this node has voted yes for since its installed policy was
    /// established. Carried across superseding promises and reset when a new
    /// policy is installed.
    #[serde(default)]
    pub accepted_leaders: Vec<u64>,
}

impl FabricStreamEpochPromise {
    /// Whether this promise records a yes vote for a leader other than
    /// `leader` under the policy installed at `installed_epoch`.
    pub(crate) fn conflicts_with_leader(&self, installed_epoch: u64, leader: u64) -> bool {
        self.epoch > installed_epoch && self.accepted_leaders.iter().any(|&l| l != leader)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct EpochPromiseFile {
    version: u16,
    promise: FabricStreamEpochPromise,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct EpochTransitionFile {
    version: u16,
    transition: FabricStreamEpochTransitionState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FabricStreamPendingIntent {
    pub partition: u16,
    #[serde(default = "initial_stream_epoch")]
    pub epoch: u64,
    pub leader: u64,
    pub membership_fingerprint: u64,
    pub replication_factor: usize,
    pub replicas: Vec<u64>,
    pub sequence: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ReplicationFile {
    version: u16,
    pending: BTreeMap<u64, FabricStreamPendingIntent>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ReplicaProgressFile {
    version: u16,
    replicas: BTreeMap<u64, u64>,
}

impl Default for ReplicaProgressFile {
    fn default() -> Self {
        Self {
            version: STREAM_FORMAT_VERSION,
            replicas: BTreeMap::new(),
        }
    }
}

impl Default for ReplicationFile {
    fn default() -> Self {
        Self {
            version: STREAM_FORMAT_VERSION,
            pending: BTreeMap::new(),
        }
    }
}

impl Default for CommitFile {
    fn default() -> Self {
        Self {
            version: STREAM_FORMAT_VERSION,
            committed_sequence: 0,
        }
    }
}

impl Default for CursorFile {
    fn default() -> Self {
        Self {
            version: STREAM_FORMAT_VERSION,
            cursors: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone)]
struct StreamState {
    config: FabricStreamConfig,
    first_sequence: u64,
    next_sequence: u64,
    /// Bytes in every segment except the current one.
    sealed_bytes: u64,
    current_segment_base: u64,
    current_segment_len: u64,
    /// Segments in base-sequence order.
    segments: Vec<SegmentIndex>,
    /// An fsync failed, so what reached the disk is unknown.
    sync_failed: bool,
}

impl StreamState {
    fn stored_bytes(&self) -> u64 {
        self.sealed_bytes + self.current_segment_len
    }

    fn last_sequence(&self) -> u64 {
        self.next_sequence.saturating_sub(1)
    }

    fn must_rotate(&self, current_len: u64, frame_len: u64) -> bool {
        current_len == 0
            || (current_len > SEGMENT_HEADER_LEN as u64
                && current_len.saturating_add(frame_len) > self.config.segment_max_bytes)
    }
}

/// Sparse in-memory offset index for one segment, rebuilt during recovery.
#[derive(Debug, Clone)]
struct SegmentIndex {
    base: u64,
    /// `(sequence, byte offset of its frame)`, ascending.
    checkpoints: Vec<(u64, u64)>,
}

impl SegmentIndex {
    fn new(base: u64) -> Self {
        Self {
            base,
            checkpoints: Vec::new(),
        }
    }

    fn note(&mut self, sequence: u64, offset: u64) {
        if (sequence - self.base).is_multiple_of(INDEX_STRIDE) {
            self.checkpoints.push((sequence, offset));
        }
    }

    /// Closest indexed position at or before `sequence`.
    fn seek_point(&self, sequence: u64) -> (u64, u64) {
        let after = self
            .checkpoints
            .partition_point(|&(seq, _)| seq <= sequence);
        match after.checked_sub(1) {
            Some(index) => self.checkpoints[index],
            None => (self.base, SEGMENT_HEADER_LEN as u64),
        }
    }
}

/// File-backed segmented Fabric stream store.
///
/// Every append is flushed and `sync_data`'d before success is reported.
/// Stream metadata and cursor files use atomic temp-file + rename replacement.
/// On open, a truncated final record is repaired back to the last complete
/// frame; checksum or sequence corruption fails closed, as does a log that ends
/// before a sequence already committed by quorum or by a consumer.
#[derive(Debug)]
pub struct FileFabricStreamStore {
    root: PathBuf,
    states: HashMap<String, StreamState>,
    cursor_logs: HashMap<String, CursorLog>,
    limits: FabricStreamLimits,
    /// Streams refused until the store is reopened, after a failed fsync.
    poisoned: HashSet<String>,
    /// Exclusive lock on `<root>/.lock`, held for the life of the store.
    _lock: File,
}

impl FileFabricStreamStore {
    pub fn open(root: impl AsRef<Path>) -> io::Result<Self> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(&root)?;
        let lock = lock_root(&root)?;
        Ok(Self {
            root,
            states: HashMap::new(),
            cursor_logs: HashMap::new(),
            limits: FabricStreamLimits::default(),
            poisoned: HashSet::new(),
            _lock: lock,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn limits(&self) -> FabricStreamLimits {
        self.limits
    }

    pub fn set_limits(&mut self, limits: FabricStreamLimits) -> io::Result<()> {
        if limits.max_pending_replications == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Fabric max_pending_replications must be greater than zero",
            ));
        }
        self.limits = limits;
        Ok(())
    }

    pub fn create_stream(&mut self, name: &str, config: FabricStreamConfig) -> io::Result<()> {
        validate_name("stream", name)?;
        let config = config.validate()?;
        let dir = self.stream_dir(name);
        let metadata_path = dir.join("meta.json");
        if metadata_path.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("Fabric stream `{name}` already exists"),
            ));
        }

        fs::create_dir_all(&dir)?;
        let metadata = StreamMetadata {
            version: STREAM_FORMAT_VERSION,
            config,
        };
        write_json_atomic(&metadata_path, &metadata)?;
        // Make the new stream directory itself durable.
        sync_dir(&self.root)?;
        self.states.insert(
            name.to_string(),
            StreamState {
                config,
                first_sequence: 1,
                next_sequence: 1,
                sealed_bytes: 0,
                current_segment_base: 1,
                current_segment_len: 0,
                segments: Vec::new(),
                sync_failed: false,
            },
        );
        Ok(())
    }

    pub fn stream_names(&self) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() || !entry.path().join("meta.json").is_file() {
                continue;
            }
            let name = entry.file_name().into_string().map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Fabric stream directory name is not valid UTF-8",
                )
            })?;
            validate_name("stream", &name)?;
            names.push(name);
        }
        names.sort();
        Ok(names)
    }

    pub fn stream_info(&mut self, name: &str) -> io::Result<FabricStreamInfo> {
        self.ensure_state(name)?;
        let state = self
            .states
            .get(name)
            .expect("stream state must exist after ensure_state");
        let segment_count = state.segments.len();
        let committed_sequence =
            read_commit(&self.stream_dir(name).join("commit.json"))?.committed_sequence;
        Ok(FabricStreamInfo {
            name: name.to_string(),
            segment_max_bytes: state.config.segment_max_bytes,
            segment_count,
            stored_bytes: state.stored_bytes(),
            first_sequence: state.first_sequence,
            next_sequence: state.next_sequence,
            last_sequence: state.next_sequence.checked_sub(1).filter(|&seq| seq > 0),
            committed_sequence,
        })
    }

    pub fn append(&mut self, name: &str, payload: &[u8]) -> io::Result<u64> {
        self.append_batch(name, &[payload])
    }

    /// Append `payloads` in order with one `fdatasync` per segment touched.
    ///
    /// Returns the sequence of the first record; the rest follow contiguously.
    /// Success means every record is durable. The batch is not atomic: after a
    /// failure or crash a prefix of it may be present in the log.
    ///
    /// Fails with [`io::ErrorKind::PermissionDenied`] once the stream has a
    /// replication policy: a local-only write would bypass quorum and epoch
    /// fencing. Use `fabric_stream_replicated_append` for those streams.
    pub fn append_batch<P: AsRef<[u8]>>(&mut self, name: &str, payloads: &[P]) -> io::Result<u64> {
        validate_name("stream", name)?;
        if self
            .stream_dir(name)
            .join("replication_policy.json")
            .try_exists()?
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("Fabric stream `{name}` is replicated; local append is not allowed"),
            ));
        }
        self.append_local(name, payloads)
    }

    /// Append without the replication guard. The caller must already have
    /// established that this node may write the stream.
    pub(crate) fn append_local<P: AsRef<[u8]>>(
        &mut self,
        name: &str,
        payloads: &[P],
    ) -> io::Result<u64> {
        if payloads.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Fabric append batch cannot be empty",
            ));
        }
        self.check_quota(name, payloads)?;
        let first = self
            .states
            .get(name)
            .expect("stream state must exist after ensure_state")
            .next_sequence;
        self.append_frames(name, first, payloads)?;
        Ok(first)
    }

    /// Fail if appending `payloads` would take the stream past its quota.
    pub(crate) fn check_quota<P: AsRef<[u8]>>(
        &mut self,
        name: &str,
        payloads: &[P],
    ) -> io::Result<()> {
        self.ensure_state(name)?;
        let Some(max) = self.limits.max_stream_bytes else {
            return Ok(());
        };
        let state = self
            .states
            .get(name)
            .expect("stream state must exist after ensure_state");
        let mut total = state.stored_bytes();
        let mut current_len = state.current_segment_len;
        for payload in payloads {
            let frame_len = (RECORD_HEADER_LEN + payload.as_ref().len()) as u64;
            if state.must_rotate(current_len, frame_len) {
                total += SEGMENT_HEADER_LEN as u64;
                current_len = SEGMENT_HEADER_LEN as u64;
            }
            total += frame_len;
            current_len += frame_len;
        }
        if total > max {
            return Err(io::Error::new(
                io::ErrorKind::QuotaExceeded,
                format!("Fabric stream `{name}` would hold {total} bytes; its quota is {max}"),
            ));
        }
        Ok(())
    }

    /// Apply a replicated record at an exact sequence.
    ///
    /// Returns `Ok(true)` when a new record was appended and `Ok(false)`
    /// when the same sequence+payload was already present (idempotent retry).
    /// Sequence gaps and conflicting duplicates fail closed.
    pub fn append_replica(
        &mut self,
        name: &str,
        sequence: u64,
        payload: &[u8],
    ) -> io::Result<bool> {
        self.ensure_state(name)?;
        let next_sequence = self
            .states
            .get(name)
            .expect("stream state must exist after ensure_state")
            .next_sequence;

        if sequence < next_sequence {
            let existing = self.read_from(name, sequence, 1)?;
            return match existing.first() {
                Some(record) if record.sequence == sequence && record.payload == payload => Ok(false),
                Some(_) => Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "Fabric replica conflict at sequence {sequence}: existing payload differs"
                    ),
                )),
                None => Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "Fabric replica sequence {sequence} is below next sequence {next_sequence} but missing from the log"
                    ),
                )),
            };
        }
        if sequence > next_sequence {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Fabric replica sequence gap: got {sequence}, expected {next_sequence}"),
            ));
        }

        self.append_exact(name, sequence, payload)?;
        Ok(true)
    }

    pub fn stream_config(&mut self, name: &str) -> io::Result<FabricStreamConfig> {
        self.ensure_state(name)?;
        Ok(self
            .states
            .get(name)
            .expect("stream state must exist after ensure_state")
            .config)
    }

    fn append_exact(&mut self, name: &str, sequence: u64, payload: &[u8]) -> io::Result<()> {
        self.append_frames(name, sequence, &[payload])
    }

    fn append_frames<P: AsRef<[u8]>>(
        &mut self,
        name: &str,
        first_sequence: u64,
        payloads: &[P],
    ) -> io::Result<()> {
        // Reject the whole call before writing anything.
        if payloads
            .iter()
            .any(|payload| payload.as_ref().len() > u32::MAX as usize)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Fabric stream record exceeds u32 payload limit",
            ));
        }
        u64::try_from(payloads.len())
            .ok()
            .and_then(|count| first_sequence.checked_add(count))
            .ok_or_else(|| io::Error::other("Fabric sequence overflow"))?;

        let dir = self.stream_dir(name);
        let state = self
            .states
            .get_mut(name)
            .expect("stream state must exist before append");
        if state.next_sequence != first_sequence {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "Fabric append sequence mismatch: got {first_sequence}, expected {}",
                    state.next_sequence
                ),
            ));
        }

        let result = write_frames(&dir, state, payloads);
        if result.is_err() {
            // Force the next operation to rescan/recover rather than trusting
            // cached state. After a failed fsync even a rescan is unsafe: the
            // kernel may have dropped the dirty pages yet still serve them from
            // cache, and a second fsync would then report success.
            let sync_failed = state.sync_failed;
            self.states.remove(name);
            if sync_failed {
                self.poisoned.insert(name.to_string());
            }
        }
        result
    }

    pub fn read_from(
        &mut self,
        name: &str,
        start_sequence: u64,
        limit: usize,
    ) -> io::Result<Vec<FabricStreamRecord>> {
        self.ensure_state(name)?;
        let state = self
            .states
            .get(name)
            .expect("stream state must exist after ensure_state");
        if limit == 0 || start_sequence >= state.next_sequence {
            return Ok(Vec::new());
        }

        let dir = self.stream_dir(name);
        let first = state
            .segments
            .partition_point(|segment| segment.base <= start_sequence)
            .saturating_sub(1);
        let mut result = Vec::with_capacity(limit.min(256));
        for segment in &state.segments[first..] {
            let path = segment_path(&dir, segment.base);
            read_segment_from(&path, segment, start_sequence, limit, &mut result)?;
            if result.len() == limit {
                break;
            }
        }
        Ok(result)
    }

    /// Delete whole segments whose records are all at or below `sequence`.
    ///
    /// Trimming never passes the slowest consumer's cursor, so a record is kept
    /// until every consumer that has committed a cursor is done with it. A
    /// consumer that has never committed does not hold records back, and one
    /// that is gone for good must be removed with [`Self::remove_consumer`].
    /// The current segment is always kept.
    ///
    /// Replicated streams are refused: follower catch-up and leader failover
    /// still assume that the whole log is present.
    pub fn trim_through(
        &mut self,
        name: &str,
        sequence: u64,
    ) -> io::Result<FabricStreamTrimReport> {
        if self.replication_policy(name)?.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!("Fabric stream `{name}` is replicated; trimming is not supported"),
            ));
        }
        let slowest = self.cursor_log(name)?.cursors.values().min().copied();
        let through = slowest.map_or(sequence, |cursor| cursor.min(sequence));

        let dir = self.stream_dir(name);
        let state = self
            .states
            .get_mut(name)
            .expect("stream state must exist after ensure_state");
        // A segment ends just before the next one starts.
        let removed_segments = state
            .segments
            .iter()
            .skip(1)
            .take_while(|next| next.base - 1 <= through)
            .count();
        if removed_segments == 0 {
            return Ok(FabricStreamTrimReport {
                first_sequence: state.first_sequence,
                removed_segments: 0,
                removed_bytes: 0,
            });
        }

        // Record the new start first: recovery finishes an interrupted delete,
        // but would reject a log whose first segment is unexpectedly missing.
        let first_sequence = state.segments[removed_segments].base;
        write_json_atomic(
            &dir.join("log_start.json"),
            &LogStartFile {
                version: STREAM_FORMAT_VERSION,
                first_sequence,
            },
        )?;
        let result = remove_segments(
            &dir,
            state.segments[..removed_segments]
                .iter()
                .map(|segment| segment_path(&dir, segment.base)),
        );
        match result {
            Ok(removed_bytes) => {
                state.segments.drain(..removed_segments);
                state.first_sequence = first_sequence;
                state.sealed_bytes -= removed_bytes;
                Ok(FabricStreamTrimReport {
                    first_sequence,
                    removed_segments,
                    removed_bytes,
                })
            }
            Err(error) => {
                self.states.remove(name);
                Err(error)
            }
        }
    }

    /// Forget a consumer's cursor so that it no longer holds back trimming.
    ///
    /// Returns whether the consumer had one. If the consumer returns, it starts
    /// again from the oldest retained record.
    pub fn remove_consumer(&mut self, name: &str, consumer: &str) -> io::Result<bool> {
        validate_name("consumer", consumer)?;
        self.ensure_state(name)?;
        let log = self.cursor_log(name)?;
        if log.cursors.remove(consumer).is_none() {
            return Ok(false);
        }
        let result = log.compact();
        if result.is_err() {
            self.cursor_logs.remove(name);
        }
        result.map(|()| true)
    }

    /// Highest sequence made visible by the stream replication policy.
    pub fn committed_sequence(&mut self, name: &str) -> io::Result<u64> {
        self.ensure_state(name)?;
        Ok(read_commit(&self.stream_dir(name).join("commit.json"))?.committed_sequence)
    }

    /// Persist a monotonic committed boundary.
    ///
    /// The boundary may never move past the local durable tail. This method
    /// does not decide quorum; it only durably records a decision made by the
    /// replication layer.
    pub fn commit_through(&mut self, name: &str, sequence: u64) -> io::Result<()> {
        self.ensure_state(name)?;
        let tail = self
            .states
            .get(name)
            .and_then(|state| state.next_sequence.checked_sub(1))
            .filter(|&seq| seq > 0)
            .unwrap_or(0);
        if sequence > tail {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Fabric committed sequence {sequence} is beyond local stream tail {tail}"),
            ));
        }

        let path = self.stream_dir(name).join("commit.json");
        let mut commit = read_commit(&path)?;
        if sequence < commit.committed_sequence {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "Fabric committed sequence cannot move backwards from {} to {sequence}",
                    commit.committed_sequence
                ),
            ));
        }
        if sequence == commit.committed_sequence {
            return Ok(());
        }
        commit.committed_sequence = sequence;
        write_json_atomic(&path, &commit)?;
        Ok(())
    }

    /// Read only records at or below the persisted committed boundary.
    pub fn read_committed(
        &mut self,
        name: &str,
        start_sequence: u64,
        limit: usize,
    ) -> io::Result<Vec<FabricStreamRecord>> {
        let committed = self.committed_sequence(name)?;
        if committed == 0 || start_sequence > committed || limit == 0 {
            return Ok(Vec::new());
        }
        let mut records = self.read_from(name, start_sequence, limit)?;
        records.retain(|record| record.sequence <= committed);
        Ok(records)
    }

    pub(crate) fn replication_policy(
        &mut self,
        name: &str,
    ) -> io::Result<Option<FabricStreamReplicationPolicy>> {
        self.ensure_state(name)?;
        read_replication_policy(&self.stream_dir(name).join("replication_policy.json"))
    }

    /// Atomically establish the stream's durable replication policy.
    ///
    /// This layer only establishes epoch 1. Any different existing policy
    /// fails closed until a future quorum-backed epoch transition protocol
    /// explicitly replaces it.
    pub(crate) fn establish_replication_policy(
        &mut self,
        name: &str,
        policy: FabricStreamReplicationPolicy,
    ) -> io::Result<FabricStreamReplicationPolicy> {
        self.ensure_state(name)?;
        if policy.epoch == 0
            || policy.replication_factor == 0
            || policy.replicas.len() != policy.replication_factor
            || !policy.replicas.contains(&policy.leader)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid Fabric stream replication policy",
            ));
        }

        let path = self.stream_dir(name).join("replication_policy.json");
        if let Some(existing) = read_replication_policy(&path)? {
            if existing == policy {
                return Ok(existing);
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "Fabric stream replication policy conflict: durable epoch {} cannot be reinterpreted as epoch {}",
                    existing.epoch, policy.epoch
                ),
            ));
        }

        let file = ReplicationPolicyFile {
            version: STREAM_FORMAT_VERSION,
            policy: policy.clone(),
        };
        write_json_atomic(&path, &file)?;
        Ok(policy)
    }

    pub(crate) fn epoch_promise(
        &mut self,
        name: &str,
    ) -> io::Result<Option<FabricStreamEpochPromise>> {
        self.ensure_state(name)?;
        read_epoch_promise(&self.stream_dir(name).join("epoch_promise.json"))
    }

    /// Durably promise not to accept an older stream epoch.
    ///
    /// Repeating the same proposal is idempotent. A conflicting proposal for
    /// the same epoch, a stale epoch, or skipping directly past the next epoch
    /// is rejected.
    pub(crate) fn promise_epoch(
        &mut self,
        name: &str,
        epoch: u64,
        proposal_hash: &str,
        leader: u64,
    ) -> io::Result<FabricStreamEpochPromise> {
        self.ensure_state(name)?;
        if proposal_hash.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Fabric epoch proposal hash cannot be empty",
            ));
        }
        let policy = self.replication_policy(name)?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Fabric replication policy is not established",
            )
        })?;
        if epoch <= policy.epoch {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "Fabric epoch promise {epoch} must be greater than installed epoch {}",
                    policy.epoch
                ),
            ));
        }

        let path = self.stream_dir(name).join("epoch_promise.json");
        let mut accepted_leaders = Vec::new();
        if let Some(existing) = read_epoch_promise(&path)? {
            if existing.epoch == epoch && existing.proposal_hash == proposal_hash {
                return Ok(existing);
            }
            if existing.epoch >= epoch {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!(
                        "Fabric stream already promised epoch {} to a different or newer proposal",
                        existing.epoch
                    ),
                ));
            }
            // A strictly higher term supersedes an abandoned lower promise.
            // The higher promise fences every older term immediately.
            //
            // Leaders already voted for under this installed policy are kept,
            // so a later vote can report that an earlier, different proposal
            // may still finalize with this node in its quorum.
            if existing.epoch > policy.epoch {
                accepted_leaders = existing.accepted_leaders;
            }
        }
        if !accepted_leaders.contains(&leader) {
            accepted_leaders.push(leader);
        }

        let promise = FabricStreamEpochPromise {
            epoch,
            proposal_hash: proposal_hash.to_string(),
            accepted_leaders,
        };
        write_json_atomic(
            &path,
            &EpochPromiseFile {
                version: STREAM_FORMAT_VERSION,
                promise: promise.clone(),
            },
        )?;
        Ok(promise)
    }

    pub(crate) fn begin_epoch_transition(
        &mut self,
        name: &str,
        proposal: FabricStreamEpochProposalState,
    ) -> io::Result<FabricStreamEpochTransitionState> {
        self.ensure_state(name)?;
        if proposal.proposal_hash.is_empty()
            || proposal.to_policy.epoch <= proposal.from_policy.epoch
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid Fabric epoch transition proposal",
            ));
        }
        let current = self.replication_policy(name)?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Fabric replication policy is not established",
            )
        })?;
        if current != proposal.from_policy {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Fabric epoch transition source policy does not match durable policy",
            ));
        }

        let path = self.stream_dir(name).join("epoch_transition.json");
        if let Some(existing) = read_epoch_transition(&path)? {
            if existing.proposal == proposal {
                return Ok(existing);
            }
            let supersedes_abandoned = !existing.finalized
                && existing.proposal.from_policy == proposal.from_policy
                && proposal.to_policy.epoch > existing.proposal.to_policy.epoch;
            let follows_finalized =
                existing.finalized && existing.proposal.to_policy == proposal.from_policy;
            if !supersedes_abandoned && !follows_finalized {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "a different Fabric epoch transition cannot be superseded by this proposal",
                ));
            }
            // Higher terms may supersede an abandoned proposal; finalized
            // transitions roll forward only from the installed to_policy.
        }

        let state = FabricStreamEpochTransitionState {
            proposal,
            votes: BTreeMap::new(),
            finalized: false,
            quorum_committed_sequence: 0,
        };
        write_json_atomic(
            &path,
            &EpochTransitionFile {
                version: STREAM_FORMAT_VERSION,
                transition: state.clone(),
            },
        )?;
        Ok(state)
    }

    pub(crate) fn epoch_transition(
        &mut self,
        name: &str,
    ) -> io::Result<Option<FabricStreamEpochTransitionState>> {
        self.ensure_state(name)?;
        read_epoch_transition(&self.stream_dir(name).join("epoch_transition.json"))
    }

    pub(crate) fn record_epoch_vote(
        &mut self,
        name: &str,
        vote: FabricStreamEpochVoteState,
    ) -> io::Result<FabricStreamEpochTransitionState> {
        self.ensure_state(name)?;
        let path = self.stream_dir(name).join("epoch_transition.json");
        let mut transition = read_epoch_transition(&path)?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Fabric epoch transition is not in progress",
            )
        })?;
        if transition.finalized {
            return Ok(transition);
        }
        if vote.epoch != transition.proposal.to_policy.epoch
            || vote.proposal_hash != transition.proposal.proposal_hash
            || !transition
                .proposal
                .from_policy
                .replicas
                .contains(&vote.voter)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Fabric epoch vote does not match the active proposal",
            ));
        }
        if let Some(existing) = transition.votes.get(&vote.voter) {
            if existing == &vote {
                return Ok(transition);
            }
            if existing.accepted {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "affirmative Fabric epoch vote is immutable",
                ));
            }
            if existing.epoch != vote.epoch
                || existing.proposal_hash != vote.proposal_hash
                || existing.voter != vote.voter
            {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "Fabric replica vote conflicts with the active epoch proposal",
                ));
            }
            // A prior rejection may be replaced after the replica catches up
            // to the exact candidate tail.
        }
        transition.votes.insert(vote.voter, vote);
        write_json_atomic(
            &path,
            &EpochTransitionFile {
                version: STREAM_FORMAT_VERSION,
                transition: transition.clone(),
            },
        )?;
        Ok(transition)
    }

    pub(crate) fn finalize_epoch_transition(
        &mut self,
        name: &str,
        quorum_committed_sequence: u64,
    ) -> io::Result<FabricStreamEpochTransitionState> {
        self.ensure_state(name)?;
        let path = self.stream_dir(name).join("epoch_transition.json");
        let mut transition = read_epoch_transition(&path)?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Fabric epoch transition is not in progress",
            )
        })?;
        if transition.finalized {
            if transition.quorum_committed_sequence == quorum_committed_sequence {
                return Ok(transition);
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Fabric finalized epoch transition has a different committed boundary",
            ));
        }
        transition.finalized = true;
        transition.quorum_committed_sequence = quorum_committed_sequence;
        write_json_atomic(
            &path,
            &EpochTransitionFile {
                version: STREAM_FORMAT_VERSION,
                transition: transition.clone(),
            },
        )?;
        Ok(transition)
    }

    /// Atomically replace the durable replication policy after a matching
    /// promise has fenced the old epoch.
    pub(crate) fn install_epoch_policy(
        &mut self,
        name: &str,
        from_policy: &FabricStreamReplicationPolicy,
        to_policy: &FabricStreamReplicationPolicy,
        proposal_hash: &str,
    ) -> io::Result<()> {
        self.ensure_state(name)?;
        if to_policy.epoch <= from_policy.epoch {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Fabric epoch policy must advance to a higher term",
            ));
        }

        let current = self.replication_policy(name)?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Fabric replication policy is not established",
            )
        })?;
        if current == *to_policy {
            return Ok(());
        }
        if current != *from_policy {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Fabric epoch transition source policy changed",
            ));
        }
        let promise = self.epoch_promise(name)?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Fabric epoch policy cannot advance without a durable promise",
            )
        })?;
        if promise.epoch != to_policy.epoch || promise.proposal_hash != proposal_hash {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Fabric epoch policy does not match the durable promise",
            ));
        }

        write_json_atomic(
            &self.stream_dir(name).join("replication_policy.json"),
            &ReplicationPolicyFile {
                version: STREAM_FORMAT_VERSION,
                policy: to_policy.clone(),
            },
        )?;
        Ok(())
    }

    /// Persist replication intent before the matching leader append.
    ///
    /// Reserving first closes the crash window where an uncommitted durable
    /// record could exist without enough metadata to reconstruct replication.
    pub(crate) fn reserve_replication_intent(
        &mut self,
        name: &str,
        intent: FabricStreamPendingIntent,
    ) -> io::Result<()> {
        self.ensure_state(name)?;
        let next_sequence = self
            .states
            .get(name)
            .expect("stream state must exist after ensure_state")
            .next_sequence;
        if intent.sequence != next_sequence {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "Fabric replication intent sequence {} must equal next stream sequence {}",
                    intent.sequence, next_sequence
                ),
            ));
        }
        if intent.epoch == 0
            || intent.replication_factor == 0
            || intent.replicas.len() != intent.replication_factor
            || !intent.replicas.contains(&intent.leader)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid Fabric replication intent replica set",
            ));
        }

        let path = self.stream_dir(name).join("replication.json");
        let mut file = read_replication(&path)?;
        if let Some(existing) = file.pending.get(&intent.sequence) {
            if existing == &intent {
                return Ok(());
            }
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "conflicting Fabric replication intent already exists",
            ));
        }
        let max_pending = self.limits.max_pending_replications;
        if file.pending.len() >= max_pending {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                format!("Fabric stream `{name}` already has {max_pending} records awaiting quorum"),
            ));
        }
        file.pending.insert(intent.sequence, intent);
        write_json_atomic(&path, &file)?;
        Ok(())
    }

    pub(crate) fn pending_replication_intents(
        &mut self,
        name: &str,
    ) -> io::Result<Vec<FabricStreamPendingIntent>> {
        self.ensure_state(name)?;
        Ok(
            read_replication(&self.stream_dir(name).join("replication.json"))?
                .pending
                .into_values()
                .collect(),
        )
    }

    pub(crate) fn remove_replication_intent(
        &mut self,
        name: &str,
        sequence: u64,
    ) -> io::Result<bool> {
        self.ensure_state(name)?;
        let path = self.stream_dir(name).join("replication.json");
        let mut file = read_replication(&path)?;
        let removed = file.pending.remove(&sequence).is_some();
        if removed {
            write_json_atomic(&path, &file)?;
        }
        Ok(removed)
    }

    pub(crate) fn replica_progress(&mut self, name: &str, replica: u64) -> io::Result<u64> {
        self.ensure_state(name)?;
        Ok(
            read_replica_progress(&self.stream_dir(name).join("replica_progress.json"))?
                .replicas
                .get(&replica)
                .copied()
                .unwrap_or(0),
        )
    }

    pub(crate) fn record_replica_progress(
        &mut self,
        name: &str,
        replica: u64,
        sequence: u64,
    ) -> io::Result<()> {
        self.ensure_state(name)?;
        if sequence == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Fabric replica progress sequence must be non-zero",
            ));
        }
        let path = self.stream_dir(name).join("replica_progress.json");
        let mut progress = read_replica_progress(&path)?;
        let current = progress.replicas.get(&replica).copied().unwrap_or(0);
        if sequence <= current {
            return Ok(());
        }
        progress.replicas.insert(replica, sequence);
        write_json_atomic(&path, &progress)?;
        Ok(())
    }

    pub(crate) fn append_reserved_replica(
        &mut self,
        name: &str,
        sequence: u64,
        payload: &[u8],
    ) -> io::Result<()> {
        let intents = self.pending_replication_intents(name)?;
        if !intents.iter().any(|intent| intent.sequence == sequence) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Fabric reserved append has no durable replication intent",
            ));
        }
        let appended = self.append_replica(name, sequence, payload)?;
        if !appended {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Fabric reserved append sequence already exists",
            ));
        }
        Ok(())
    }

    /// Read records after the consumer's last committed sequence.
    ///
    /// On a replicated stream only quorum-committed records are returned; the
    /// rest may still be lost or replaced by a failover.
    pub fn read_consumer(
        &mut self,
        name: &str,
        consumer: &str,
        limit: usize,
    ) -> io::Result<Vec<FabricStreamRecord>> {
        let cursor = self.cursor(name, consumer)?;
        let start = cursor.saturating_add(1);
        if self.replication_policy(name)?.is_none() {
            return self.read_from(name, start, limit);
        }
        let committed = self.committed_sequence(name)?;
        if cursor > committed {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "Fabric consumer cursor {cursor} exceeds quorum-committed sequence {committed}"
                ),
            ));
        }
        self.read_committed(name, start, limit)
    }

    /// Persist a consumer's last fully processed sequence.
    ///
    /// Cursors are monotonic. Committing beyond the stream tail (on a replicated
    /// stream, the quorum-committed sequence) or moving a cursor backwards is
    /// rejected.
    pub fn commit_cursor(&mut self, name: &str, consumer: &str, sequence: u64) -> io::Result<()> {
        validate_name("consumer", consumer)?;
        self.ensure_state(name)?;
        let (bound, last_sequence) = if self.replication_policy(name)?.is_some() {
            ("quorum-committed sequence", self.committed_sequence(name)?)
        } else {
            let state = self
                .states
                .get(name)
                .expect("stream state must exist after ensure_state");
            ("stream tail", state.last_sequence())
        };
        if sequence > last_sequence {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Fabric cursor {sequence} is beyond {bound} {last_sequence}"),
            ));
        }

        let log = self.cursor_log(name)?;
        let current = log.cursors.get(consumer).copied();
        if let Some(current) = current.filter(|&current| sequence < current) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Fabric cursor cannot move backwards from {current} to {sequence}"),
            ));
        }
        if current == Some(sequence) {
            return Ok(());
        }
        let result = log.commit(consumer, sequence);
        if result.is_err() {
            // The file may hold a partial record; reload before the next use.
            self.cursor_logs.remove(name);
        }
        result
    }

    pub fn cursor(&mut self, name: &str, consumer: &str) -> io::Result<u64> {
        validate_name("consumer", consumer)?;
        self.ensure_state(name)?;
        Ok(self
            .cursor_log(name)?
            .cursors
            .get(consumer)
            .copied()
            .unwrap_or(0))
    }

    fn cursor_log(&mut self, name: &str) -> io::Result<&mut CursorLog> {
        if !self.cursor_logs.contains_key(name) {
            let log = CursorLog::open(&self.stream_dir(name))?;
            self.cursor_logs.insert(name.to_string(), log);
        }
        Ok(self
            .cursor_logs
            .get_mut(name)
            .expect("cursor log was just inserted"))
    }

    fn stream_dir(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn ensure_state(&mut self, name: &str) -> io::Result<()> {
        validate_name("stream", name)?;
        if self.poisoned.contains(name) {
            return Err(io::Error::other(format!(
                "Fabric stream `{name}` is unavailable after a failed fsync; \
                 check the storage device, then reopen the store"
            )));
        }
        if self.states.contains_key(name) {
            return Ok(());
        }
        let mut sync_failed = false;
        let recovered = recover_stream(&self.stream_dir(name), &mut sync_failed);
        if sync_failed {
            self.poisoned.insert(name.to_string());
        }
        self.states.insert(name.to_string(), recovered?);
        Ok(())
    }
}

impl Runtime {
    /// Enable durable local Fabric stream storage rooted at `path`.
    pub fn fabric_stream_open(&mut self, path: impl AsRef<Path>) -> io::Result<()> {
        self.distributed.fabric_streams = Some(FileFabricStreamStore::open(path)?);
        Ok(())
    }

    pub fn fabric_stream_create(
        &mut self,
        name: &str,
        config: FabricStreamConfig,
    ) -> io::Result<()> {
        self.fabric_stream_store_mut()?.create_stream(name, config)
    }

    pub fn fabric_stream_append(&mut self, name: &str, payload: &[u8]) -> io::Result<u64> {
        self.fabric_stream_store_mut()?.append(name, payload)
    }

    /// Append several records with one `fdatasync` per segment touched.
    ///
    /// Returns the first sequence. See [`FileFabricStreamStore::append_batch`].
    pub fn fabric_stream_append_batch<P: AsRef<[u8]>>(
        &mut self,
        name: &str,
        payloads: &[P],
    ) -> io::Result<u64> {
        self.fabric_stream_store_mut()?.append_batch(name, payloads)
    }

    pub fn fabric_stream_read(
        &mut self,
        name: &str,
        start_sequence: u64,
        limit: usize,
    ) -> io::Result<Vec<FabricStreamRecord>> {
        self.fabric_stream_store_mut()?
            .read_from(name, start_sequence, limit)
    }

    pub fn fabric_stream_read_consumer(
        &mut self,
        name: &str,
        consumer: &str,
        limit: usize,
    ) -> io::Result<Vec<FabricStreamRecord>> {
        self.fabric_stream_store_mut()?
            .read_consumer(name, consumer, limit)
    }

    pub fn fabric_stream_commit_cursor(
        &mut self,
        name: &str,
        consumer: &str,
        sequence: u64,
    ) -> io::Result<()> {
        self.fabric_stream_store_mut()?
            .commit_cursor(name, consumer, sequence)
    }

    /// Set admission limits for every stream in the open store.
    pub fn fabric_stream_set_limits(&mut self, limits: FabricStreamLimits) -> io::Result<()> {
        self.fabric_stream_store_mut()?.set_limits(limits)
    }

    /// Delete segments that no consumer needs. See
    /// [`FileFabricStreamStore::trim_through`].
    pub fn fabric_stream_trim_through(
        &mut self,
        name: &str,
        sequence: u64,
    ) -> io::Result<FabricStreamTrimReport> {
        self.fabric_stream_store_mut()?.trim_through(name, sequence)
    }

    /// Forget a consumer's cursor. See [`FileFabricStreamStore::remove_consumer`].
    pub fn fabric_stream_remove_consumer(
        &mut self,
        name: &str,
        consumer: &str,
    ) -> io::Result<bool> {
        self.fabric_stream_store_mut()?
            .remove_consumer(name, consumer)
    }

    pub fn fabric_stream_cursor(&mut self, name: &str, consumer: &str) -> io::Result<u64> {
        self.fabric_stream_store_mut()?.cursor(name, consumer)
    }

    pub fn fabric_stream_info(&mut self, name: &str) -> io::Result<FabricStreamInfo> {
        self.fabric_stream_store_mut()?.stream_info(name)
    }

    pub fn fabric_stream_names(&mut self) -> io::Result<Vec<String>> {
        self.fabric_stream_store_mut()?.stream_names()
    }

    pub fn fabric_stream_committed_sequence(&mut self, name: &str) -> io::Result<u64> {
        self.fabric_stream_store_mut()?.committed_sequence(name)
    }

    /// Return the durable replication epoch, if replication policy has been established.
    pub fn fabric_stream_epoch(&mut self, name: &str) -> io::Result<Option<u64>> {
        Ok(self
            .fabric_stream_store_mut()?
            .replication_policy(name)?
            .map(|policy| policy.epoch))
    }

    pub fn fabric_stream_read_committed(
        &mut self,
        name: &str,
        start_sequence: u64,
        limit: usize,
    ) -> io::Result<Vec<FabricStreamRecord>> {
        self.fabric_stream_store_mut()?
            .read_committed(name, start_sequence, limit)
    }

    pub(crate) fn fabric_stream_commit_through(
        &mut self,
        name: &str,
        sequence: u64,
    ) -> io::Result<()> {
        self.fabric_stream_store_mut()?
            .commit_through(name, sequence)
    }

    pub(crate) fn fabric_stream_replication_policy(
        &mut self,
        name: &str,
    ) -> io::Result<Option<FabricStreamReplicationPolicy>> {
        self.fabric_stream_store_mut()?.replication_policy(name)
    }

    pub(crate) fn fabric_stream_establish_replication_policy(
        &mut self,
        name: &str,
        policy: FabricStreamReplicationPolicy,
    ) -> io::Result<FabricStreamReplicationPolicy> {
        self.fabric_stream_store_mut()?
            .establish_replication_policy(name, policy)
    }

    pub(crate) fn fabric_stream_epoch_promise(
        &mut self,
        name: &str,
    ) -> io::Result<Option<FabricStreamEpochPromise>> {
        self.fabric_stream_store_mut()?.epoch_promise(name)
    }

    pub(crate) fn fabric_stream_promise_epoch(
        &mut self,
        name: &str,
        epoch: u64,
        proposal_hash: &str,
        leader: u64,
    ) -> io::Result<FabricStreamEpochPromise> {
        self.fabric_stream_store_mut()?
            .promise_epoch(name, epoch, proposal_hash, leader)
    }

    pub(crate) fn fabric_stream_begin_epoch_transition_state(
        &mut self,
        name: &str,
        proposal: FabricStreamEpochProposalState,
    ) -> io::Result<FabricStreamEpochTransitionState> {
        self.fabric_stream_store_mut()?
            .begin_epoch_transition(name, proposal)
    }

    pub(crate) fn fabric_stream_epoch_transition_state(
        &mut self,
        name: &str,
    ) -> io::Result<Option<FabricStreamEpochTransitionState>> {
        self.fabric_stream_store_mut()?.epoch_transition(name)
    }

    pub(crate) fn fabric_stream_record_epoch_vote(
        &mut self,
        name: &str,
        vote: FabricStreamEpochVoteState,
    ) -> io::Result<FabricStreamEpochTransitionState> {
        self.fabric_stream_store_mut()?
            .record_epoch_vote(name, vote)
    }

    pub(crate) fn fabric_stream_finalize_epoch_transition_state(
        &mut self,
        name: &str,
        quorum_committed_sequence: u64,
    ) -> io::Result<FabricStreamEpochTransitionState> {
        self.fabric_stream_store_mut()?
            .finalize_epoch_transition(name, quorum_committed_sequence)
    }

    pub(crate) fn fabric_stream_install_epoch_policy(
        &mut self,
        name: &str,
        from_policy: &FabricStreamReplicationPolicy,
        to_policy: &FabricStreamReplicationPolicy,
        proposal_hash: &str,
    ) -> io::Result<()> {
        self.fabric_stream_store_mut()?.install_epoch_policy(
            name,
            from_policy,
            to_policy,
            proposal_hash,
        )
    }

    pub(crate) fn fabric_stream_reserve_replication_intent(
        &mut self,
        name: &str,
        intent: FabricStreamPendingIntent,
    ) -> io::Result<()> {
        self.fabric_stream_store_mut()?
            .reserve_replication_intent(name, intent)
    }

    pub(crate) fn fabric_stream_pending_replication_intents(
        &mut self,
        name: &str,
    ) -> io::Result<Vec<FabricStreamPendingIntent>> {
        self.fabric_stream_store_mut()?
            .pending_replication_intents(name)
    }

    pub(crate) fn fabric_stream_remove_replication_intent(
        &mut self,
        name: &str,
        sequence: u64,
    ) -> io::Result<bool> {
        self.fabric_stream_store_mut()?
            .remove_replication_intent(name, sequence)
    }

    pub(crate) fn fabric_stream_append_reserved_replica(
        &mut self,
        name: &str,
        sequence: u64,
        payload: &[u8],
    ) -> io::Result<()> {
        self.fabric_stream_store_mut()?
            .append_reserved_replica(name, sequence, payload)
    }

    pub(crate) fn fabric_stream_apply_transition_repair_record(
        &mut self,
        name: &str,
        sequence: u64,
        payload: &[u8],
    ) -> io::Result<()> {
        let appended = self
            .fabric_stream_store_mut()?
            .append_replica(name, sequence, payload)?;
        if !appended {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Fabric epoch repair record already exists",
            ));
        }
        Ok(())
    }

    pub(crate) fn fabric_stream_replica_progress(
        &mut self,
        name: &str,
        replica: u64,
    ) -> io::Result<u64> {
        self.fabric_stream_store_mut()?
            .replica_progress(name, replica)
    }

    pub(crate) fn fabric_stream_record_replica_progress(
        &mut self,
        name: &str,
        replica: u64,
        sequence: u64,
    ) -> io::Result<()> {
        self.fabric_stream_store_mut()?
            .record_replica_progress(name, replica, sequence)
    }

    pub fn fabric_stream_config(&mut self, name: &str) -> io::Result<FabricStreamConfig> {
        self.fabric_stream_store_mut()?.stream_config(name)
    }

    pub(crate) fn fabric_stream_store_mut(&mut self) -> io::Result<&mut FileFabricStreamStore> {
        self.distributed.fabric_streams.as_mut().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotConnected,
                "Fabric stream storage is not open; call fabric_stream_open first",
            )
        })
    }
}

/// Rebuild a stream's state from disk, repairing only an unacknowledged tail.
///
/// Sets `sync_failed` if the error came from syncing the recovered records.
fn recover_stream(dir: &Path, sync_failed: &mut bool) -> io::Result<StreamState> {
    let metadata_path = dir.join("meta.json");
    let metadata_bytes = fs::read(&metadata_path).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "Fabric stream metadata not found at {}",
                    metadata_path.display()
                ),
            )
        } else {
            error
        }
    })?;
    let metadata: StreamMetadata = serde_json::from_slice(&metadata_bytes).map_err(json_error)?;
    if metadata.version != STREAM_FORMAT_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "unsupported Fabric stream metadata version {}",
                metadata.version
            ),
        ));
    }
    let config = metadata.config.validate()?;

    let first_sequence = read_log_start(&dir.join("log_start.json"))?;
    let mut segments = list_segments(dir)?;
    // Left behind by a trim that was interrupted while deleting.
    let trimmed = segments.partition_point(|(base, _)| *base < first_sequence);
    let trimmed: Vec<_> = segments.drain(..trimmed).map(|(_, path)| path).collect();
    // A crash while rotating can leave a final segment with a partial header.
    // Records are only written after the header is synced, so it holds none.
    let mut partial_segment = None;
    if let Some((_, path)) = segments.last() {
        if fs::metadata(path)?.len() < SEGMENT_HEADER_LEN as u64 {
            partial_segment = segments.pop().map(|(_, path)| path);
        }
    }
    // Trimming always keeps a segment, so an empty log here is lost data.
    if segments.is_empty() && first_sequence > 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "Fabric segment {first_sequence} is missing in {}",
                dir.display()
            ),
        ));
    }

    let mut expected_sequence = first_sequence;
    let mut sealed_bytes = 0_u64;
    let mut current_segment_base = first_sequence;
    let mut current_segment_len = 0_u64;
    let mut torn_segment = None;
    let mut indexes = Vec::with_capacity(segments.len());

    for (index, (base, path)) in segments.iter().enumerate() {
        if *base != expected_sequence {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "Fabric segment {} starts at {}, expected {}",
                    path.display(),
                    base,
                    expected_sequence
                ),
            ));
        }
        let is_last = index + 1 == segments.len();
        let (records, valid_len) = decode_segment(path, *base, is_last)?;
        let file_len = fs::metadata(path)?.len();
        if valid_len < file_len {
            torn_segment = Some((path, valid_len));
        }
        let mut segment = SegmentIndex::new(*base);
        let mut offset = SEGMENT_HEADER_LEN as u64;
        for record in &records {
            segment.note(record.sequence, offset);
            offset += (RECORD_HEADER_LEN + record.payload.len()) as u64;
        }
        indexes.push(segment);
        expected_sequence = records
            .last()
            .map(|record| record.sequence.saturating_add(1))
            .unwrap_or(*base);
        sealed_bytes += current_segment_len;
        current_segment_base = *base;
        current_segment_len = valid_len;
    }

    // Anything committed was durable first, so a shorter log has lost
    // acknowledged records. Continuing would reuse their sequences. Check
    // before repairing, so that the evidence survives.
    let last_sequence = expected_sequence - 1;
    let committed = read_commit(&dir.join("commit.json"))?.committed_sequence;
    // Unreadable cursors are reported by the cursor APIs; they do not block the log.
    let consumed = CursorLog::load(dir)
        .ok()
        .and_then(|(cursors, _)| cursors.into_values().max())
        .unwrap_or(0);
    if last_sequence < committed.max(consumed) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "Fabric log in {} ends at sequence {last_sequence}, but {committed} was committed \
                 and {consumed} was consumed; restore it from a replica or backup",
                dir.display()
            ),
        ));
    }

    remove_segments(dir, trimmed.into_iter().chain(partial_segment))?;
    if let Some((path, valid_len)) = torn_segment {
        truncate_segment(path, valid_len)?;
    }
    if let Some((_, path)) = segments.last() {
        // A process killed between write and fsync leaves records, or a new
        // segment, that are readable but not yet durable. Sync before use.
        let file = OpenOptions::new().append(true).open(path)?;
        let synced = sync_data(&file).and_then(|()| sync_dir(dir));
        *sync_failed = synced.is_err();
        synced?;
    }

    Ok(StreamState {
        config,
        first_sequence,
        next_sequence: expected_sequence,
        sealed_bytes,
        current_segment_base,
        current_segment_len,
        segments: indexes,
        sync_failed: false,
    })
}

/// Encode and durably append `payloads`, rotating segments as needed.
fn write_frames<P: AsRef<[u8]>>(
    dir: &Path,
    state: &mut StreamState,
    payloads: &[P],
) -> io::Result<()> {
    let mut pending = Vec::new();
    for payload in payloads {
        let sequence = state.next_sequence;
        let frame = encode_record(sequence, payload.as_ref());
        if state.must_rotate(state.current_segment_len, frame.len() as u64) {
            flush_frames(dir, state, &mut pending)?;
            let file = create_segment(&segment_path(dir, sequence), sequence)?;
            // Without the directory sync the new file can vanish on power
            // loss, taking acknowledged records with it.
            let synced = sync_data(&file).and_then(|()| sync_dir(dir));
            state.sync_failed |= synced.is_err();
            synced?;
            state.sealed_bytes += state.current_segment_len;
            state.current_segment_base = sequence;
            state.current_segment_len = SEGMENT_HEADER_LEN as u64;
            state.segments.push(SegmentIndex::new(sequence));
        }
        state
            .segments
            .last_mut()
            .expect("a segment exists once current_segment_len is non-zero")
            .note(sequence, state.current_segment_len);
        state.current_segment_len += frame.len() as u64;
        state.next_sequence = sequence + 1;
        pending.extend_from_slice(&frame);
    }
    flush_frames(dir, state, &mut pending)
}

fn flush_frames(dir: &Path, state: &mut StreamState, pending: &mut Vec<u8>) -> io::Result<()> {
    if pending.is_empty() {
        return Ok(());
    }
    let path = segment_path(dir, state.current_segment_base);
    let mut file = OpenOptions::new().append(true).open(path)?;
    file.write_all(pending)?;
    let synced = sync_data(&file);
    state.sync_failed |= synced.is_err();
    synced?;
    pending.clear();
    Ok(())
}

/// `File::sync_data`, with a fault-injection point for tests.
fn sync_data(file: &File) -> io::Result<()> {
    #[cfg(test)]
    if tests::FAIL_NEXT_SYNC.replace(false) {
        return Err(io::Error::other("injected fsync failure"));
    }
    file.sync_data()
}

/// Delete segment files durably and return the bytes they held.
fn remove_segments(dir: &Path, paths: impl IntoIterator<Item = PathBuf>) -> io::Result<u64> {
    let mut removed = None;
    for path in paths {
        *removed.get_or_insert(0) += fs::metadata(&path)?.len();
        fs::remove_file(&path)?;
    }
    if removed.is_some() {
        sync_dir(dir)?;
    }
    Ok(removed.unwrap_or(0))
}

/// Read verified records at or after `start_sequence`, seeking via the index.
fn read_segment_from(
    path: &Path,
    segment: &SegmentIndex,
    start_sequence: u64,
    limit: usize,
    out: &mut Vec<FabricStreamRecord>,
) -> io::Result<()> {
    let (mut expected, mut offset) = segment.seek_point(start_sequence);
    let mut file = File::open(path)?;
    let file_len = file.metadata()?.len();
    file.seek(SeekFrom::Start(offset))?;
    let mut reader = BufReader::new(file);

    while offset < file_len && out.len() < limit {
        let remaining = file_len - offset;
        if remaining < RECORD_HEADER_LEN as u64 {
            return Err(truncated_record_error(path));
        }
        let mut header = [0_u8; RECORD_HEADER_LEN];
        reader.read_exact(&mut header)?;
        let sequence = u64::from_be_bytes(header[..8].try_into().expect("8-byte sequence"));
        let payload_len = u32::from_be_bytes(header[8..12].try_into().expect("4-byte length"));
        if u64::from(payload_len) > remaining - RECORD_HEADER_LEN as u64 {
            return Err(truncated_record_error(path));
        }
        if sequence != expected {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "Fabric sequence gap in {}: got {sequence}, expected {expected}",
                    path.display()
                ),
            ));
        }
        if sequence < start_sequence {
            reader.seek_relative(i64::from(payload_len))?;
        } else {
            let mut payload = vec![0_u8; payload_len as usize];
            reader.read_exact(&mut payload)?;
            let mut hasher = blake3::Hasher::new();
            hasher.update(&sequence.to_be_bytes());
            hasher.update(&payload);
            if hasher.finalize().as_bytes()[..16] != header[12..] {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "Fabric checksum mismatch at sequence {sequence} in {}",
                        path.display()
                    ),
                ));
            }
            out.push(FabricStreamRecord { sequence, payload });
        }
        expected += 1;
        offset += (RECORD_HEADER_LEN as u64) + u64::from(payload_len);
    }
    Ok(())
}

/// Create a segment and write its header. The caller syncs it.
fn create_segment(path: &Path, base_sequence: u64) -> io::Result<File> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(SEGMENT_MAGIC)?;
    file.write_all(&STREAM_FORMAT_VERSION.to_be_bytes())?;
    file.write_all(&base_sequence.to_be_bytes())?;
    Ok(file)
}

fn record_checksum(sequence: u64, payload: &[u8]) -> [u8; 16] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&sequence.to_be_bytes());
    hasher.update(payload);
    let mut checksum = [0; 16];
    checksum.copy_from_slice(&hasher.finalize().as_bytes()[..16]);
    checksum
}

fn encode_record(sequence: u64, payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(RECORD_HEADER_LEN + payload.len());
    frame.extend_from_slice(&sequence.to_be_bytes());
    frame.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    frame.extend_from_slice(&record_checksum(sequence, payload));
    frame.extend_from_slice(payload);
    frame
}

/// Decode a segment, returning its records and the length they occupy.
///
/// With `allow_torn_tail`, an incomplete final frame ends the segment instead of
/// failing it, and the returned length is shorter than the file.
fn decode_segment(
    path: &Path,
    expected_base: u64,
    allow_torn_tail: bool,
) -> io::Result<(Vec<FabricStreamRecord>, u64)> {
    let bytes = fs::read(path)?;
    if bytes.len() < SEGMENT_HEADER_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("truncated Fabric segment header: {}", path.display()),
        ));
    }
    if &bytes[..4] != SEGMENT_MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid Fabric segment magic: {}", path.display()),
        ));
    }
    let version = u16::from_be_bytes([bytes[4], bytes[5]]);
    if version != STREAM_FORMAT_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported Fabric segment version {version}"),
        ));
    }
    let base = u64::from_be_bytes(
        bytes[6..14]
            .try_into()
            .expect("segment header slice has exact base-sequence length"),
    );
    if base != expected_base {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "Fabric segment header base {base} disagrees with filename base {expected_base}"
            ),
        ));
    }

    let mut offset = SEGMENT_HEADER_LEN;
    let mut expected_sequence = base;
    let mut records = Vec::new();
    while offset < bytes.len() {
        let record_start = offset;
        if bytes.len() - offset < RECORD_HEADER_LEN {
            if allow_torn_tail {
                return Ok((records, record_start as u64));
            }
            return Err(truncated_record_error(path));
        }

        let sequence = u64::from_be_bytes(
            bytes[offset..offset + 8]
                .try_into()
                .expect("record sequence slice has exact length"),
        );
        offset += 8;
        let payload_len = u32::from_be_bytes(
            bytes[offset..offset + 4]
                .try_into()
                .expect("record length slice has exact length"),
        ) as usize;
        offset += 4;
        let checksum: [u8; 16] = bytes[offset..offset + 16]
            .try_into()
            .expect("record checksum slice has exact length");
        offset += 16;

        let Some(payload_end) = offset.checked_add(payload_len) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Fabric record length overflow",
            ));
        };
        if payload_end > bytes.len() {
            // The length is not covered by the checksum. If the next record is
            // intact further on, this is a damaged length, not a torn append,
            // and truncating here would drop acknowledged records.
            if contains_record(&bytes[offset..], sequence.wrapping_add(1)) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "corrupt Fabric record length at sequence {sequence} in {}",
                        path.display()
                    ),
                ));
            }
            if allow_torn_tail {
                return Ok((records, record_start as u64));
            }
            return Err(truncated_record_error(path));
        }
        if sequence != expected_sequence {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "Fabric sequence gap in {}: got {}, expected {}",
                    path.display(),
                    sequence,
                    expected_sequence
                ),
            ));
        }

        let payload = &bytes[offset..payload_end];
        let mut hasher = blake3::Hasher::new();
        hasher.update(&sequence.to_be_bytes());
        hasher.update(payload);
        let digest = hasher.finalize();
        if digest.as_bytes()[..16] != checksum {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "Fabric checksum mismatch at sequence {sequence} in {}",
                    path.display()
                ),
            ));
        }

        records.push(FabricStreamRecord {
            sequence,
            payload: payload.to_vec(),
        });
        expected_sequence = expected_sequence.checked_add(1).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "Fabric sequence overflow")
        })?;
        offset = payload_end;
    }
    Ok((records, offset as u64))
}

/// Whether `bytes` holds a complete, checksummed frame for `sequence` anywhere.
fn contains_record(bytes: &[u8], sequence: u64) -> bool {
    let needle = sequence.to_be_bytes();
    bytes
        .windows(RECORD_HEADER_LEN)
        .enumerate()
        .filter(|(_, header)| header[..8] == needle)
        .any(|(start, header)| {
            let len = u32::from_be_bytes(header[8..12].try_into().expect("4-byte length"));
            let payload = &bytes[start + RECORD_HEADER_LEN..];
            payload
                .get(..len as usize)
                .is_some_and(|payload| record_checksum(sequence, payload) == header[12..])
        })
}

fn truncate_segment(path: &Path, len: u64) -> io::Result<()> {
    let file = OpenOptions::new().write(true).open(path)?;
    file.set_len(len)?;
    file.sync_all()
}

fn truncated_record_error(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::UnexpectedEof,
        format!("truncated Fabric record in {}", path.display()),
    )
}

fn list_segments(dir: &Path) -> io::Result<Vec<(u64, PathBuf)>> {
    let mut segments = Vec::new();
    if !dir.exists() {
        return Ok(segments);
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("seg") {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "invalid segment filename")
            })?;
        let base = stem.parse::<u64>().map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("invalid Fabric segment filename {}", path.display()),
            )
        })?;
        segments.push((base, path));
    }
    segments.sort_by_key(|(base, _)| *base);
    Ok(segments)
}

fn segment_path(dir: &Path, base_sequence: u64) -> PathBuf {
    dir.join(format!("{base_sequence:020}.seg"))
}

fn read_epoch_promise(path: &Path) -> io::Result<Option<FabricStreamEpochPromise>> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(path)?;
    let file: EpochPromiseFile = serde_json::from_slice(&bytes).map_err(json_error)?;
    if file.version != STREAM_FORMAT_VERSION
        || file.promise.epoch == 0
        || file.promise.proposal_hash.is_empty()
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid durable Fabric epoch promise",
        ));
    }
    Ok(Some(file.promise))
}

fn read_epoch_transition(path: &Path) -> io::Result<Option<FabricStreamEpochTransitionState>> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(path)?;
    let file: EpochTransitionFile = serde_json::from_slice(&bytes).map_err(json_error)?;
    if file.version != STREAM_FORMAT_VERSION
        || file.transition.proposal.proposal_hash.is_empty()
        || file.transition.proposal.to_policy.epoch == 0
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid durable Fabric epoch transition state",
        ));
    }
    Ok(Some(file.transition))
}

fn read_replication_policy(path: &Path) -> io::Result<Option<FabricStreamReplicationPolicy>> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(path)?;
    let file: ReplicationPolicyFile = serde_json::from_slice(&bytes).map_err(json_error)?;
    if file.version != STREAM_FORMAT_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "unsupported Fabric replication policy version {}",
                file.version
            ),
        ));
    }
    if file.policy.epoch == 0
        || file.policy.replication_factor == 0
        || file.policy.replicas.len() != file.policy.replication_factor
        || !file.policy.replicas.contains(&file.policy.leader)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid durable Fabric replication policy",
        ));
    }
    Ok(Some(file.policy))
}

fn read_replica_progress(path: &Path) -> io::Result<ReplicaProgressFile> {
    if !path.exists() {
        return Ok(ReplicaProgressFile::default());
    }
    let bytes = fs::read(path)?;
    let progress: ReplicaProgressFile = serde_json::from_slice(&bytes).map_err(json_error)?;
    if progress.version != STREAM_FORMAT_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "unsupported Fabric replica progress version {}",
                progress.version
            ),
        ));
    }
    Ok(progress)
}

fn read_replication(path: &Path) -> io::Result<ReplicationFile> {
    if !path.exists() {
        return Ok(ReplicationFile::default());
    }
    let bytes = fs::read(path)?;
    let replication: ReplicationFile = serde_json::from_slice(&bytes).map_err(json_error)?;
    if replication.version != STREAM_FORMAT_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "unsupported Fabric replication metadata version {}",
                replication.version
            ),
        ));
    }
    Ok(replication)
}

fn read_log_start(path: &Path) -> io::Result<u64> {
    if !path.exists() {
        return Ok(1);
    }
    let file: LogStartFile = serde_json::from_slice(&fs::read(path)?).map_err(json_error)?;
    if file.version != STREAM_FORMAT_VERSION || file.first_sequence == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid Fabric log start",
        ));
    }
    Ok(file.first_sequence)
}

fn read_commit(path: &Path) -> io::Result<CommitFile> {
    if !path.exists() {
        return Ok(CommitFile::default());
    }
    let bytes = fs::read(path)?;
    let commit: CommitFile = serde_json::from_slice(&bytes).map_err(json_error)?;
    if commit.version != STREAM_FORMAT_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported Fabric commit version {}", commit.version),
        ));
    }
    Ok(commit)
}

fn read_cursors(path: &Path) -> io::Result<CursorFile> {
    if !path.exists() {
        return Ok(CursorFile::default());
    }
    let bytes = fs::read(path)?;
    let cursors: CursorFile = serde_json::from_slice(&bytes).map_err(json_error)?;
    if cursors.version != STREAM_FORMAT_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported Fabric cursor version {}", cursors.version),
        ));
    }
    Ok(cursors)
}

/// Consumer cursors for one stream: a `cursors.json` snapshot plus an
/// append-only `cursors.log`, so that a commit costs one `fdatasync`.
///
/// Log record: `u16 name_len | name | u64 sequence | 8-byte BLAKE3 prefix`,
/// little-endian. Cursors only move forward, so replaying the log over a newer
/// snapshot (a crash during compaction) is harmless.
#[derive(Debug)]
struct CursorLog {
    dir: PathBuf,
    cursors: BTreeMap<String, u64>,
    file: File,
    len: u64,
}

/// Log size at which it is folded back into the snapshot.
const CURSOR_LOG_COMPACT_BYTES: u64 = 64 * 1024;
const CURSOR_CHECKSUM_BYTES: usize = 8;

impl CursorLog {
    /// Read the cursors and the length of the log's intact prefix, without
    /// modifying anything.
    fn load(dir: &Path) -> io::Result<(BTreeMap<String, u64>, u64)> {
        let mut cursors = read_cursors(&dir.join("cursors.json"))?.cursors;
        let bytes = match fs::read(dir.join("cursors.log")) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error),
        };

        let mut offset = 0;
        while offset < bytes.len() {
            let rest = &bytes[offset..];
            // A crash can leave a short or zero-filled tail that was never
            // acknowledged.
            if rest.iter().all(|&byte| byte == 0) || rest.len() < 2 {
                break;
            }
            let name_len = usize::from(u16::from_le_bytes([rest[0], rest[1]]));
            let body_len = 2 + name_len + 8;
            let record_len = body_len + CURSOR_CHECKSUM_BYTES;
            if rest.len() < record_len {
                break;
            }
            let digest = blake3::hash(&rest[..body_len]);
            if digest.as_bytes()[..CURSOR_CHECKSUM_BYTES] != rest[body_len..record_len] {
                if rest.len() == record_len {
                    break;
                }
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "corrupt Fabric cursor log record",
                ));
            }
            let consumer = std::str::from_utf8(&rest[2..2 + name_len])
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
            let mut sequence = [0u8; 8];
            sequence.copy_from_slice(&rest[2 + name_len..body_len]);
            let sequence = u64::from_le_bytes(sequence);
            let entry = cursors.entry(consumer.to_string()).or_insert(0);
            *entry = (*entry).max(sequence);
            offset += record_len;
        }
        Ok((cursors, offset as u64))
    }

    fn open(dir: &Path) -> io::Result<Self> {
        let (cursors, len) = Self::load(dir)?;
        let path = dir.join("cursors.log");
        let created = !path.try_exists()?;
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(&path)?;
        if created {
            sync_dir(dir)?;
        }
        if len < file.metadata()?.len() {
            file.set_len(len)?;
            file.sync_data()?;
        }

        Ok(Self {
            dir: dir.to_path_buf(),
            cursors,
            file,
            len,
        })
    }

    fn commit(&mut self, consumer: &str, sequence: u64) -> io::Result<()> {
        let mut record = Vec::with_capacity(2 + consumer.len() + 8 + CURSOR_CHECKSUM_BYTES);
        record.extend_from_slice(&(consumer.len() as u16).to_le_bytes());
        record.extend_from_slice(consumer.as_bytes());
        record.extend_from_slice(&sequence.to_le_bytes());
        let digest = blake3::hash(&record);
        record.extend_from_slice(&digest.as_bytes()[..CURSOR_CHECKSUM_BYTES]);

        self.file.write_all(&record)?;
        self.file.sync_data()?;
        self.len += record.len() as u64;
        self.cursors.insert(consumer.to_string(), sequence);

        if self.len >= CURSOR_LOG_COMPACT_BYTES {
            // The commit is already durable, so a failed compaction is not a
            // failed commit; it is retried by the next one.
            let _ = self.compact();
        }
        Ok(())
    }

    fn compact(&mut self) -> io::Result<()> {
        let snapshot = CursorFile {
            version: STREAM_FORMAT_VERSION,
            cursors: self.cursors.clone(),
        };
        write_json_atomic(&self.dir.join("cursors.json"), &snapshot)?;
        self.file.set_len(0)?;
        self.file.sync_data()?;
        self.len = 0;
        Ok(())
    }
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(value).map_err(json_error)?;
    let counter = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = path.with_extension(format!("tmp-{}-{counter}", std::process::id()));

    let write_result = (|| -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        file.write_all(&bytes)?;
        file.flush()?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        if let Some(parent) = path.parent() {
            sync_dir(parent)?;
        }
        Ok(())
    })();

    if write_result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    write_result
}

fn sync_dir(path: &Path) -> io::Result<()> {
    File::open(path)?.sync_all()
}

fn json_error(error: serde_json::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

fn lock_root(root: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join(".lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(fs::TryLockError::WouldBlock) => Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            format!(
                "Fabric stream store `{}` is already open by another writer",
                root.display()
            ),
        )),
        Err(fs::TryLockError::Error(error)) => Err(error),
    }
}

fn validate_name(kind: &str, name: &str) -> io::Result<()> {
    if name.is_empty() || name.len() > 128 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Fabric {kind} name must contain 1..=128 characters"),
        ));
    }
    if name == "." || name == ".." || name.starts_with('.') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid Fabric {kind} name `{name}`"),
        ));
    }
    if !name
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "Fabric {kind} name `{name}` may contain only ASCII letters, digits, '.', '_', and '-'"
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        pub(super) static FAIL_NEXT_SYNC: std::cell::Cell<bool> =
            const { std::cell::Cell::new(false) };
    }

    fn test_dir(label: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "nulang-fabric-stream-{label}-{}-{id}",
            std::process::id()
        ))
    }

    #[test]
    fn segmented_append_replay_and_rotation() {
        let root = test_dir("rotation");
        let mut store = FileFabricStreamStore::open(&root).unwrap();
        store
            .create_stream(
                "orders",
                FabricStreamConfig {
                    segment_max_bytes: 96,
                },
            )
            .unwrap();

        assert_eq!(store.append("orders", b"one").unwrap(), 1);
        assert_eq!(store.append("orders", &[2; 48]).unwrap(), 2);
        assert_eq!(store.append("orders", b"three").unwrap(), 3);

        let records = store.read_from("orders", 2, 10).unwrap();
        assert_eq!(
            records
                .iter()
                .map(|record| record.sequence)
                .collect::<Vec<_>>(),
            vec![2, 3]
        );
        assert_eq!(records[1].payload, b"three");

        let info = store.stream_info("orders").unwrap();
        assert!(info.segment_count >= 2);
        assert_eq!(info.last_sequence, Some(3));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn batch_append_and_indexed_reads_span_segments() {
        let root = test_dir("batch-index");
        let mut store = FileFabricStreamStore::open(&root).unwrap();
        let config = FabricStreamConfig {
            segment_max_bytes: 4096,
        };
        store.create_stream("s", config).unwrap();
        let payloads: Vec<Vec<u8>> = (1..=500_u32).map(|i| i.to_be_bytes().to_vec()).collect();
        assert_eq!(store.append_batch("s", &payloads).unwrap(), 1);
        assert_eq!(store.append("s", b"tail").unwrap(), 501);
        assert!(store.stream_info("s").unwrap().segment_count > 1);

        let check = |store: &mut FileFabricStreamStore| {
            for start in [0_u64, 1, 2, 64, 65, 66, 128, 250, 499, 500] {
                let got = store.read_from("s", start, 3).unwrap();
                let first = start.max(1);
                assert_eq!(
                    got.iter().map(|r| r.sequence).collect::<Vec<_>>(),
                    (first..first + got.len() as u64).collect::<Vec<_>>()
                );
                assert_eq!(got[0].payload, (first as u32).to_be_bytes().to_vec());
            }
            assert_eq!(store.read_from("s", 1, usize::MAX).unwrap().len(), 501);
            assert!(store.read_from("s", 502, 10).unwrap().is_empty());
        };
        check(&mut store);
        drop(store);
        // The index rebuilt by recovery must agree with the one built by appends.
        check(&mut FileFabricStreamStore::open(&root).unwrap());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recovery_discards_final_segment_with_partial_header() {
        let root = test_dir("partial-header");
        let mut store = FileFabricStreamStore::open(&root).unwrap();
        store
            .create_stream("s", FabricStreamConfig::default())
            .unwrap();
        store.append("s", b"one").unwrap();
        drop(store);
        let torn = segment_path(&root.join("s"), 2);
        fs::write(&torn, &SEGMENT_MAGIC[..3]).unwrap();

        let mut store = FileFabricStreamStore::open(&root).unwrap();
        assert_eq!(store.append("s", b"two").unwrap(), 2);
        assert_eq!(store.read_from("s", 1, 10).unwrap().len(), 2);
        assert!(!torn.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reopen_preserves_records_and_consumer_cursor() {
        let root = test_dir("reopen");
        {
            let mut store = FileFabricStreamStore::open(&root).unwrap();
            store
                .create_stream("events", FabricStreamConfig::default())
                .unwrap();
            store.append("events", b"a").unwrap();
            store.append("events", b"b").unwrap();
            store.commit_cursor("events", "billing", 1).unwrap();
        }

        let mut reopened = FileFabricStreamStore::open(&root).unwrap();
        assert_eq!(reopened.cursor("events", "billing").unwrap(), 1);
        let replay = reopened.read_consumer("events", "billing", 10).unwrap();
        assert_eq!(replay.len(), 1);
        assert_eq!(replay[0].sequence, 2);
        assert_eq!(replay[0].payload, b"b");
        assert_eq!(reopened.append("events", b"c").unwrap(), 3);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn recovery_truncates_only_incomplete_final_record() {
        let root = test_dir("tail-repair");
        let mut store = FileFabricStreamStore::open(&root).unwrap();
        store
            .create_stream("events", FabricStreamConfig::default())
            .unwrap();
        store.append("events", b"a").unwrap();
        store.append("events", b"b").unwrap();

        let segments = list_segments(&root.join("events")).unwrap();
        let last = &segments.last().unwrap().1;
        let mut file = OpenOptions::new().append(true).open(last).unwrap();
        file.write_all(&[0xAA, 0xBB, 0xCC]).unwrap();
        file.sync_all().unwrap();
        drop(file);
        drop(store);

        let mut reopened = FileFabricStreamStore::open(&root).unwrap();
        assert_eq!(reopened.append("events", b"c").unwrap(), 3);
        let all = reopened.read_from("events", 1, 10).unwrap();
        assert_eq!(
            all.iter().map(|record| record.sequence).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn recovery_rejects_checksum_corruption() {
        let root = test_dir("checksum");
        let mut store = FileFabricStreamStore::open(&root).unwrap();
        store
            .create_stream("events", FabricStreamConfig::default())
            .unwrap();
        store.append("events", b"original").unwrap();
        drop(store);

        let segments = list_segments(&root.join("events")).unwrap();
        let path = &segments[0].1;
        let mut bytes = fs::read(path).unwrap();
        let payload_offset = SEGMENT_HEADER_LEN + RECORD_HEADER_LEN;
        bytes[payload_offset] ^= 0xFF;
        fs::write(path, bytes).unwrap();

        let mut reopened = FileFabricStreamStore::open(&root).unwrap();
        let error = reopened
            .read_from("events", 1, 10)
            .expect_err("checksum corruption must fail closed");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("checksum mismatch"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn replica_append_is_exact_and_idempotent() {
        let root = test_dir("replica");
        let mut store = FileFabricStreamStore::open(&root).unwrap();
        store
            .create_stream("events", FabricStreamConfig::default())
            .unwrap();

        assert!(store.append_replica("events", 1, b"a").unwrap());
        assert!(!store.append_replica("events", 1, b"a").unwrap());
        assert!(store.append_replica("events", 1, b"different").is_err());
        assert!(store.append_replica("events", 3, b"gap").is_err());
        assert!(store.append_replica("events", 2, b"b").unwrap());

        let records = store.read_from("events", 1, 10).unwrap();
        assert_eq!(
            records
                .iter()
                .map(|record| record.sequence)
                .collect::<Vec<_>>(),
            vec![1, 2]
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn cursor_is_monotonic_and_bounded_by_tail() {
        let root = test_dir("cursor");
        let mut store = FileFabricStreamStore::open(&root).unwrap();
        store
            .create_stream("events", FabricStreamConfig::default())
            .unwrap();
        store.append("events", b"a").unwrap();
        store.append("events", b"b").unwrap();

        store.commit_cursor("events", "worker", 2).unwrap();
        assert!(store.commit_cursor("events", "worker", 1).is_err());
        assert!(store.commit_cursor("events", "worker", 3).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn epoch_promise_is_durable_and_single_proposal_per_epoch() {
        let root = test_dir("epoch-promise");
        let policy = FabricStreamReplicationPolicy {
            partition: 0,
            epoch: FABRIC_STREAM_INITIAL_EPOCH,
            leader: 10,
            membership_fingerprint: 44,
            replication_factor: 2,
            replicas: vec![10, 11],
        };
        {
            let mut store = FileFabricStreamStore::open(&root).unwrap();
            store
                .create_stream("events", FabricStreamConfig::default())
                .unwrap();
            store
                .establish_replication_policy("events", policy)
                .unwrap();
            let promised = store.promise_epoch("events", 2, "proposal-a", 10).unwrap();
            assert_eq!(promised.epoch, 2);
            assert_eq!(promised.accepted_leaders, vec![10]);
            assert_eq!(
                store.promise_epoch("events", 2, "proposal-a", 10).unwrap(),
                promised
            );
            assert!(store.promise_epoch("events", 2, "proposal-b", 10).is_err());
            let superseding = store.promise_epoch("events", 3, "proposal-c", 11).unwrap();
            assert_eq!(superseding.epoch, 3);
            // The earlier yes vote for leader 10 is remembered.
            assert_eq!(superseding.accepted_leaders, vec![10, 11]);
            assert!(superseding.conflicts_with_leader(FABRIC_STREAM_INITIAL_EPOCH, 11));
            assert!(superseding.conflicts_with_leader(FABRIC_STREAM_INITIAL_EPOCH, 10));
            // Once a higher policy is installed, the old record is stale.
            assert!(!superseding.conflicts_with_leader(3, 11));
        }

        let mut reopened = FileFabricStreamStore::open(&root).unwrap();
        let promise = reopened.epoch_promise("events").unwrap().unwrap();
        assert_eq!(promise.epoch, 3);
        assert_eq!(promise.proposal_hash, "proposal-c");
        assert_eq!(promise.accepted_leaders, vec![10, 11]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn replication_policy_is_durable_and_conflicts_fail_closed() {
        let root = test_dir("replication-policy");
        let policy = FabricStreamReplicationPolicy {
            partition: 0,
            epoch: FABRIC_STREAM_INITIAL_EPOCH,
            leader: 10,
            membership_fingerprint: 44,
            replication_factor: 2,
            replicas: vec![10, 11],
        };
        {
            let mut store = FileFabricStreamStore::open(&root).unwrap();
            store
                .create_stream("events", FabricStreamConfig::default())
                .unwrap();
            assert_eq!(
                store
                    .establish_replication_policy("events", policy.clone())
                    .unwrap(),
                policy
            );
        }

        let mut reopened = FileFabricStreamStore::open(&root).unwrap();
        assert_eq!(
            reopened.replication_policy("events").unwrap(),
            Some(policy.clone())
        );
        let mut conflicting = policy;
        conflicting.epoch = 2;
        assert!(reopened
            .establish_replication_policy("events", conflicting)
            .is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn replica_progress_is_monotonic_and_persists() {
        let root = test_dir("replica-progress");
        {
            let mut store = FileFabricStreamStore::open(&root).unwrap();
            store
                .create_stream("events", FabricStreamConfig::default())
                .unwrap();
            store.record_replica_progress("events", 42, 3).unwrap();
            store.record_replica_progress("events", 42, 2).unwrap();
            assert_eq!(store.replica_progress("events", 42).unwrap(), 3);
        }

        let mut reopened = FileFabricStreamStore::open(&root).unwrap();
        assert_eq!(reopened.replica_progress("events", 42).unwrap(), 3);
        reopened.record_replica_progress("events", 42, 5).unwrap();
        assert_eq!(reopened.replica_progress("events", 42).unwrap(), 5);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn replication_intent_persists_before_append_and_can_be_removed() {
        let root = test_dir("replication-intent");
        {
            let mut store = FileFabricStreamStore::open(&root).unwrap();
            store
                .create_stream("events", FabricStreamConfig::default())
                .unwrap();
            let intent = FabricStreamPendingIntent {
                partition: 0,
                epoch: FABRIC_STREAM_INITIAL_EPOCH,
                leader: 10,
                membership_fingerprint: 44,
                replication_factor: 2,
                replicas: vec![10, 11],
                sequence: 1,
            };
            store
                .reserve_replication_intent("events", intent.clone())
                .unwrap();
            assert_eq!(
                store.pending_replication_intents("events").unwrap(),
                vec![intent]
            );
        }

        let mut reopened = FileFabricStreamStore::open(&root).unwrap();
        assert_eq!(
            reopened
                .pending_replication_intents("events")
                .unwrap()
                .len(),
            1
        );
        assert!(reopened.remove_replication_intent("events", 1).unwrap());
        assert!(reopened
            .pending_replication_intents("events")
            .unwrap()
            .is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn reserved_replica_append_requires_matching_durable_intent() {
        let root = test_dir("reserved-append");
        let mut store = FileFabricStreamStore::open(&root).unwrap();
        store
            .create_stream("events", FabricStreamConfig::default())
            .unwrap();
        assert!(store.append_reserved_replica("events", 1, b"a").is_err());

        store
            .reserve_replication_intent(
                "events",
                FabricStreamPendingIntent {
                    partition: 0,
                    epoch: FABRIC_STREAM_INITIAL_EPOCH,
                    leader: 10,
                    membership_fingerprint: 44,
                    replication_factor: 2,
                    replicas: vec![10, 11],
                    sequence: 1,
                },
            )
            .unwrap();
        store.append_reserved_replica("events", 1, b"a").unwrap();
        assert_eq!(store.read_from("events", 1, 10).unwrap().len(), 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn committed_boundary_is_persisted_and_hides_uncommitted_tail() {
        let root = test_dir("commit-boundary");
        {
            let mut store = FileFabricStreamStore::open(&root).unwrap();
            store
                .create_stream("events", FabricStreamConfig::default())
                .unwrap();
            store.append("events", b"one").unwrap();
            store.append("events", b"two").unwrap();
            store.commit_through("events", 1).unwrap();

            let committed = store.read_committed("events", 1, 10).unwrap();
            assert_eq!(committed.len(), 1);
            assert_eq!(committed[0].sequence, 1);
        }

        let mut reopened = FileFabricStreamStore::open(&root).unwrap();
        assert_eq!(reopened.committed_sequence("events").unwrap(), 1);
        let committed = reopened.read_committed("events", 1, 10).unwrap();
        assert_eq!(committed.len(), 1);
        assert_eq!(reopened.read_from("events", 1, 10).unwrap().len(), 2);
        assert!(reopened.commit_through("events", 3).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn local_append_is_refused_on_replicated_stream() {
        let root = test_dir("replicated-guard");
        let mut store = FileFabricStreamStore::open(&root).unwrap();
        store
            .create_stream("s", FabricStreamConfig::default())
            .unwrap();
        store.append("s", b"before").unwrap();
        store
            .establish_replication_policy(
                "s",
                FabricStreamReplicationPolicy {
                    partition: 0,
                    epoch: 1,
                    leader: 1,
                    membership_fingerprint: 7,
                    replication_factor: 1,
                    replicas: vec![1],
                },
            )
            .unwrap();
        let error = store.append_batch("s", &[b"after"]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(store.stream_info("s").unwrap().next_sequence, 2);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn cursor_log_survives_compaction_and_torn_tail() {
        let root = test_dir("cursor-log");
        let log_path = root.join("s").join("cursors.log");
        {
            let mut store = FileFabricStreamStore::open(&root).unwrap();
            store
                .create_stream("s", FabricStreamConfig::default())
                .unwrap();
            let payloads = vec![[0u8; 1]; 4_000];
            store.append_batch("s", &payloads).unwrap();
            store.commit_cursor("s", "slow", 1).unwrap();
            // Enough commits to cross the compaction threshold.
            for sequence in 1..=4_000 {
                store.commit_cursor("s", "fast", sequence).unwrap();
            }
        }
        assert!(root.join("s").join("cursors.json").is_file());
        assert!(fs::metadata(&log_path).unwrap().len() < CURSOR_LOG_COMPACT_BYTES);

        let mut file = OpenOptions::new().append(true).open(&log_path).unwrap();
        file.write_all(&[4, 0, b'f']).unwrap();
        let mut store = FileFabricStreamStore::open(&root).unwrap();
        assert_eq!(store.cursor("s", "fast").unwrap(), 4_000);
        assert_eq!(store.cursor("s", "slow").unwrap(), 1);
        store.commit_cursor("s", "slow", 2).unwrap();
        drop(store);

        // Damage before the final record fails closed.
        let mut bytes = fs::read(&log_path).unwrap();
        bytes[3] ^= 1;
        fs::write(&log_path, bytes).unwrap();
        let mut store = FileFabricStreamStore::open(&root).unwrap();
        assert_eq!(
            store.cursor("s", "fast").unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn runtime_stream_api_survives_reopen() {
        let root = test_dir("runtime");
        let mut runtime = Runtime::new();
        runtime.fabric_stream_open(&root).unwrap();
        runtime
            .fabric_stream_create("audit", FabricStreamConfig::default())
            .unwrap();
        assert_eq!(runtime.fabric_stream_append("audit", b"first").unwrap(), 1);
        runtime
            .fabric_stream_commit_cursor("audit", "consumer-a", 1)
            .unwrap();

        assert_eq!(
            Runtime::new().fabric_stream_open(&root).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(runtime);

        let mut restarted = Runtime::new();
        restarted.fabric_stream_open(&root).unwrap();
        assert_eq!(
            restarted
                .fabric_stream_cursor("audit", "consumer-a")
                .unwrap(),
            1
        );
        assert_eq!(
            restarted.fabric_stream_append("audit", b"second").unwrap(),
            2
        );
        let _ = fs::remove_dir_all(root);
    }

    fn sequences(records: &[FabricStreamRecord]) -> Vec<u64> {
        records.iter().map(|record| record.sequence).collect()
    }

    /// A stream `s` holding one 40-byte record per segment.
    fn store_with_segments(root: &Path, records: u64) -> FileFabricStreamStore {
        let mut store = FileFabricStreamStore::open(root).unwrap();
        store
            .create_stream(
                "s",
                FabricStreamConfig {
                    segment_max_bytes: 80,
                },
            )
            .unwrap();
        for sequence in 1..=records {
            assert_eq!(store.append("s", &[7; 40]).unwrap(), sequence);
        }
        store
    }

    fn test_policy() -> FabricStreamReplicationPolicy {
        FabricStreamReplicationPolicy {
            partition: 0,
            epoch: 1,
            leader: 1,
            membership_fingerprint: 0,
            replication_factor: 1,
            replicas: vec![1],
        }
    }

    #[test]
    fn recovery_refuses_a_log_that_lost_acknowledged_records() {
        for by_cursor in [false, true] {
            let root = test_dir("lost-tail");
            let mut store = FileFabricStreamStore::open(&root).unwrap();
            store
                .create_stream("s", FabricStreamConfig::default())
                .unwrap();
            for _ in 0..3 {
                store.append("s", b"payload").unwrap();
            }
            if by_cursor {
                store.commit_cursor("s", "c", 3).unwrap();
            } else {
                store.commit_through("s", 3).unwrap();
            }
            drop(store);

            // Cut into record 3, as a filesystem repair or bad copy would.
            let path = segment_path(&root.join("s"), 1);
            let len = fs::metadata(&path).unwrap().len() - 2;
            truncate_segment(&path, len).unwrap();

            let mut store = FileFabricStreamStore::open(&root).unwrap();
            for _ in 0..2 {
                assert_eq!(
                    store.append("s", b"replacement").unwrap_err().kind(),
                    io::ErrorKind::InvalidData
                );
            }
            // The evidence is left alone.
            assert_eq!(fs::metadata(&path).unwrap().len(), len);
            let _ = fs::remove_dir_all(root);
        }
    }

    #[test]
    fn recovery_refuses_to_treat_a_damaged_length_as_a_torn_tail() {
        let root = test_dir("bad-length");
        let mut store = FileFabricStreamStore::open(&root).unwrap();
        store
            .create_stream("s", FabricStreamConfig::default())
            .unwrap();
        for _ in 0..4 {
            store.append("s", b"payload").unwrap();
        }
        drop(store);

        let path = segment_path(&root.join("s"), 1);
        let mut bytes = fs::read(&path).unwrap();
        let second = SEGMENT_HEADER_LEN + RECORD_HEADER_LEN + b"payload".len();
        bytes[second + 8] = 0x7F;
        fs::write(&path, &bytes).unwrap();

        let mut store = FileFabricStreamStore::open(&root).unwrap();
        assert_eq!(
            store.read_from("s", 1, 10).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn failed_fsync_blocks_the_stream_until_reopen() {
        // The failure hits the record's own sync, or the new segment's.
        for segment_max_bytes in [1024, 43] {
            let root = test_dir("fsync");
            let mut store = FileFabricStreamStore::open(&root).unwrap();
            for name in ["s", "other"] {
                store
                    .create_stream(name, FabricStreamConfig { segment_max_bytes })
                    .unwrap();
                store.append(name, b"one").unwrap();
            }

            FAIL_NEXT_SYNC.set(true);
            assert!(store.append("s", b"two").is_err());
            assert!(!FAIL_NEXT_SYNC.get());
            // The device works again, but the lost write must not be trusted.
            assert!(store.append("s", b"two").is_err());
            assert!(store.read_from("s", 1, 10).is_err());
            assert!(store.stream_info("s").is_err());
            assert_eq!(store.append("other", b"two").unwrap(), 2);
            drop(store);

            let mut store = FileFabricStreamStore::open(&root).unwrap();
            // Recovery syncs what it found, and that can fail as well.
            FAIL_NEXT_SYNC.set(true);
            assert!(store.stream_info("s").is_err());
            assert!(!FAIL_NEXT_SYNC.get());
            assert!(store.stream_info("s").is_err());
            drop(store);

            let mut store = FileFabricStreamStore::open(&root).unwrap();
            let next = store.stream_info("s").unwrap().next_sequence;
            assert_eq!(store.append("s", b"after").unwrap(), next);
            let _ = fs::remove_dir_all(root);
        }
    }

    #[test]
    fn quota_refuses_appends_without_evicting() {
        let root = test_dir("quota");
        let mut store = store_with_segments(&root, 3);
        let info = store.stream_info("s").unwrap();
        let on_disk: u64 = list_segments(&root.join("s"))
            .unwrap()
            .iter()
            .map(|(_, path)| fs::metadata(path).unwrap().len())
            .sum();
        assert_eq!(info.stored_bytes, on_disk);
        let segment = on_disk / 3;

        // Room for exactly one more segment.
        store
            .set_limits(FabricStreamLimits {
                max_stream_bytes: Some(on_disk + segment),
                ..FabricStreamLimits::default()
            })
            .unwrap();
        let batch = [[7_u8; 40]; 2];
        assert_eq!(
            store.append_batch("s", &batch).unwrap_err().kind(),
            io::ErrorKind::QuotaExceeded
        );
        assert_eq!(store.append("s", &[7; 40]).unwrap(), 4);
        assert_eq!(
            store.append("s", b"x").unwrap_err().kind(),
            io::ErrorKind::QuotaExceeded
        );
        assert_eq!(
            sequences(&store.read_from("s", 1, 10).unwrap()),
            [1, 2, 3, 4]
        );

        // Space comes back only when an operator trims.
        assert_eq!(store.trim_through("s", 1).unwrap().removed_bytes, segment);
        assert_eq!(store.append("s", &[7; 40]).unwrap(), 5);
        assert_eq!(
            store.stream_info("s").unwrap().stored_bytes,
            on_disk + segment
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn trim_keeps_what_the_slowest_consumer_needs() {
        let root = test_dir("trim");
        let mut store = store_with_segments(&root, 5);
        store.commit_cursor("s", "fast", 5).unwrap();
        store.commit_cursor("s", "slow", 2).unwrap();

        let report = store.trim_through("s", 4).unwrap();
        assert_eq!((report.first_sequence, report.removed_segments), (3, 2));
        assert_eq!(
            sequences(&store.read_consumer("s", "slow", 10).unwrap()),
            [3, 4, 5]
        );

        assert!(store.remove_consumer("s", "slow").unwrap());
        assert!(!store.remove_consumer("s", "slow").unwrap());
        // The current segment stays, even when every record is consumed.
        assert_eq!(store.trim_through("s", u64::MAX).unwrap().first_sequence, 5);
        assert_eq!(store.trim_through("s", 5).unwrap().removed_segments, 0);
        drop(store);

        let mut store = FileFabricStreamStore::open(&root).unwrap();
        assert_eq!(store.cursor("s", "slow").unwrap(), 0);
        let info = store.stream_info("s").unwrap();
        assert_eq!((info.first_sequence, info.next_sequence), (5, 6));
        assert_eq!(sequences(&store.read_from("s", 1, 10).unwrap()), [5]);
        assert_eq!(store.append("s", b"six").unwrap(), 6);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn interrupted_trim_finishes_on_recovery() {
        let root = test_dir("trim-crash");
        drop(store_with_segments(&root, 4));
        let dir = root.join("s");
        // Crash after recording the new start, with one of two files deleted.
        write_json_atomic(
            &dir.join("log_start.json"),
            &LogStartFile {
                version: STREAM_FORMAT_VERSION,
                first_sequence: 3,
            },
        )
        .unwrap();
        fs::remove_file(segment_path(&dir, 1)).unwrap();

        let mut store = FileFabricStreamStore::open(&root).unwrap();
        assert_eq!(sequences(&store.read_from("s", 1, 10).unwrap()), [3, 4]);
        assert!(!segment_path(&dir, 2).exists());
        drop(store);

        // A segment missing for any other reason is lost data.
        fs::remove_file(segment_path(&dir, 3)).unwrap();
        let mut store = FileFabricStreamStore::open(&root).unwrap();
        assert_eq!(
            store.stream_info("s").unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        fs::remove_file(segment_path(&dir, 4)).unwrap();
        assert_eq!(
            store.stream_info("s").unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn consumers_of_a_replicated_stream_stop_at_the_committed_sequence() {
        let root = test_dir("committed-consumer");
        let mut store = FileFabricStreamStore::open(&root).unwrap();
        store
            .create_stream("s", FabricStreamConfig::default())
            .unwrap();
        for _ in 0..3 {
            store.append("s", b"payload").unwrap();
        }
        store
            .establish_replication_policy("s", test_policy())
            .unwrap();

        assert!(store.read_consumer("s", "c", 10).unwrap().is_empty());
        assert_eq!(
            store.commit_cursor("s", "c", 1).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        store.commit_through("s", 2).unwrap();
        assert_eq!(
            sequences(&store.read_consumer("s", "c", 10).unwrap()),
            [1, 2]
        );
        store.commit_cursor("s", "c", 2).unwrap();
        assert!(store.commit_cursor("s", "c", 3).is_err());

        assert_eq!(
            store.trim_through("s", 1).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        let _ = fs::remove_dir_all(root);
    }
}
