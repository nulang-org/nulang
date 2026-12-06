//! Append-only write-ahead log for the NuDB tablet prototype.
//!
//! The format is intentionally small and self-validating:
//!
//! ```text
//! file := wal_header record*
//! wal_header := "NUDBWAL3" base_sequence:u64 tablet_id:u64 ownership_epoch:u64 header_blake3:[u8; 32]
//! bound_header := "NUDBWAL4" base_sequence:u64 tablet_id:u64 ownership_epoch:u64 sealed_manifest_blake3:[u8; 32] header_blake3:[u8; 32]
//! managed_header := "NUDBWAL5" base_sequence:u64 tablet_id:u64 ownership_epoch:u64 sealed_manifest_blake3:[u8; 32] registry_identity:[u8; 32] header_blake3:[u8; 32]
//! WAL5 requires both a matching registry and an enrollment sidecar; WAL3/WAL4 remain readable by their existing paths.
//! record := frame_header payload:[u8; payload_len] payload_blake3:[u8; 32]
//! frame_header := "NREC" frame_version:u16 payload_len:u32 header_blake3:[u8; 32]
//! ```
//!
//! Payloads are versioned JSON today so the correctness contract can evolve
//! independently of a future compact binary codec. Both framing metadata and
//! payload bytes are checksummed before deserialization. An incomplete final
//! frame is treated as a crash tail and truncated back to the last complete
//! record, while a complete-but-corrupt frame fails closed.

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::tablet::{
    transaction_digest, MemoryTablet, TabletDescriptor, TabletId, TabletMutation, TabletWrite,
    TransactionIdentity,
};

const WAL_MAGIC: &[u8; 8] = b"NUDBWAL3";
const BOUND_WAL_MAGIC: &[u8; 8] = b"NUDBWAL4";
const BOUND_HEADER_BYTES: usize = 96;
const MANAGED_WAL_MAGIC: &[u8; 8] = b"NUDBWAL5";
const MANAGED_HEADER_BYTES: usize = 128;

fn bound_header(binding: SealBinding, registry: Option<[u8; 32]>) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(if registry.is_some() {
        MANAGED_HEADER_BYTES
    } else {
        BOUND_HEADER_BYTES
    });
    bytes.extend_from_slice(&binding.prefix());
    if let Some(id) = registry {
        bytes[..8].copy_from_slice(MANAGED_WAL_MAGIC);
        bytes.extend_from_slice(&id);
    }
    let digest = blake3::hash(&bytes);
    bytes.extend_from_slice(digest.as_bytes());
    bytes
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SealBinding {
    pub(super) sequence: u64,
    pub(super) tablet_id: TabletId,
    pub(super) epoch: u64,
    pub(super) digest: [u8; 32],
}
impl SealBinding {
    fn prefix(&self) -> [u8; 64] {
        let mut bytes = [0; 64];
        bytes[..8].copy_from_slice(BOUND_WAL_MAGIC);
        bytes[8..16].copy_from_slice(&self.sequence.to_le_bytes());
        bytes[16..24].copy_from_slice(&self.tablet_id.get().to_le_bytes());
        bytes[24..32].copy_from_slice(&self.epoch.to_le_bytes());
        bytes[32..].copy_from_slice(&self.digest);
        bytes
    }
}
const WAL_HEADER_PREFIX_BYTES: usize = 8 + 8 + 8 + 8;
const WAL_HEADER_BYTES: usize = WAL_HEADER_PREFIX_BYTES + 32;
const WAL_FRAME_MAGIC: &[u8; 4] = b"NREC";
const WAL_FRAME_VERSION: u16 = 1;
const WAL_RECORD_VERSION: u16 = 1;
const IDENTIFIED_WAL_RECORD_VERSION: u16 = 2;
const WAL_FRAME_PREFIX_BYTES: usize = 4 + 2 + 4;
const WAL_FRAME_HEADER_BYTES: usize = WAL_FRAME_PREFIX_BYTES + 32;
const MAX_WAL_RECORD_BYTES: usize = 64 * 1024 * 1024;
pub(crate) const MAX_GROUP_COMMIT_RECORDS: usize = 64;
pub(crate) const MAX_GROUP_COMMIT_BYTES: usize = 8 * 1024 * 1024;

// Lower bound on encoded bytes; catches huge inputs before cloning or hashing.
// The serializer separately enforces the exact aggregate encoded frame budget.
pub(crate) fn group_input_bytes<'a>(groups: impl Iterator<Item = &'a [TabletMutation]>) -> usize {
    groups.flatten().fold(0usize, |total, mutation| {
        let value_len = match mutation {
            TabletMutation::Put { value, .. } => value.len(),
            TabletMutation::Delete { .. } => 0,
        };
        total
            .saturating_add(1)
            .saturating_add(mutation.key().len())
            .saturating_add(value_len)
    })
}

struct BoundedPayload {
    bytes: Vec<u8>,
    limit: usize,
    exceeded: bool,
}

impl Write for BoundedPayload {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.limit.saturating_sub(self.bytes.len()) {
            self.exceeded = true;
            return Err(io::Error::other("group payload limit exceeded"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppendFailPoint {
    AfterHeader,
    AfterPayload,
    AfterChecksum,
    AfterSync,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct DiskWalRecord {
    version: u16,
    tablet_id: u64,
    ownership_epoch: u64,
    sequence: u64,
    expected_previous_sequence: u64,
    mutations: Vec<TabletMutation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identity: Option<TransactionIdentity>,
}

/// One validated record recovered from or appended to a tablet WAL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalRecord {
    tablet_id: TabletId,
    ownership_epoch: u64,
    sequence: u64,
    expected_previous_sequence: u64,
    mutations: Vec<TabletMutation>,
    identity: Option<TransactionIdentity>,
}

impl WalRecord {
    fn from_write(write: &TabletWrite) -> Self {
        Self {
            tablet_id: write.tablet_id(),
            ownership_epoch: write.ownership_epoch(),
            sequence: write.sequence(),
            expected_previous_sequence: write.expected_previous_sequence(),
            mutations: write.mutations().to_vec(),
            identity: write.identity(),
        }
    }

    fn from_disk(disk: DiskWalRecord, offset: u64) -> Result<Self, WalError> {
        if !matches!(
            (disk.version, disk.identity),
            (WAL_RECORD_VERSION, None) | (IDENTIFIED_WAL_RECORD_VERSION, Some(_))
        ) {
            return Err(WalError::UnsupportedRecordVersion {
                offset,
                version: disk.version,
            });
        }
        let tablet_id = TabletId::new(disk.tablet_id).map_err(|_| WalError::InvalidRecord {
            offset,
            reason: "tablet id must be non-zero".to_string(),
        })?;
        if disk.ownership_epoch == 0 {
            return Err(WalError::InvalidRecord {
                offset,
                reason: "ownership epoch must be non-zero".to_string(),
            });
        }

        if let Some(identity) = disk.identity {
            if transaction_digest(&disk.mutations) != identity.digest {
                return Err(WalError::InvalidRecord {
                    offset,
                    reason: "transaction digest mismatch".into(),
                });
            }
        }
        Ok(Self {
            tablet_id,
            ownership_epoch: disk.ownership_epoch,
            sequence: disk.sequence,
            expected_previous_sequence: disk.expected_previous_sequence,
            mutations: disk.mutations,
            identity: disk.identity,
        })
    }

    fn to_disk(&self) -> DiskWalRecord {
        DiskWalRecord {
            version: if self.identity.is_some() {
                IDENTIFIED_WAL_RECORD_VERSION
            } else {
                WAL_RECORD_VERSION
            },
            tablet_id: self.tablet_id.get(),
            ownership_epoch: self.ownership_epoch,
            sequence: self.sequence,
            expected_previous_sequence: self.expected_previous_sequence,
            mutations: self.mutations.clone(),
            identity: self.identity,
        }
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
}

// Explicit unlock on final logical ownership release. On Unix flock is
// attached to the open file description, which a forked child may briefly
// retain until exec even when the parent closes its descriptor. Arc keeps
// this guard alive across replacement; intermediate handle drops never unlock.
#[derive(Debug)]
struct WriterLock(File);

impl Drop for WriterLock {
    fn drop(&mut self) {
        // Drop cannot report I/O errors. Closing the descriptor is still
        // the fallback; never unlink the persistent lock sidecar.
        let _ = self.0.unlock();
    }
}

/// File-backed, per-tablet append-only WAL.
///
/// A nonblocking advisory lock on a persistent `.lock` sidecar admits at most
/// one cooperating writer per canonical local WAL path. The lock is held until
/// this handle is dropped, including across WAL replacement during checkpoint
/// reclamation. Never delete the sidecar while a writer may still be alive.
/// This is not a distributed lease and does not claim correctness on untested
/// network filesystems or in directories writable by untrusted processes.
///
/// A WAL starts at tablet sequence 1 and requires each new record to name the
/// current tail as its predecessor. Ownership epochs may advance over time,
/// but all records in one WAL must belong to the same tablet id.
#[derive(Debug)]
pub struct FileWal {
    path: PathBuf,
    file: File,
    // Never removed while writers may exist. This lock survives WAL rename/reclaim.
    writer_lock: Arc<WriterLock>,
    records: Vec<WalRecord>,
    record_end_offsets: Vec<u64>,
    base_sequence: u64,
    seal_binding: Option<SealBinding>,
    managed_registry: Option<[u8; 32]>,
    tablet_id: Option<TabletId>,
    latest_ownership_epoch: Option<u64>,
    poisoned: bool,
    #[cfg(test)]
    append_failpoint: Option<AppendFailPoint>,
}

impl FileWal {
    /// Open a canonical lowercase .wal path in a trusted local directory.
    /// Noncanonical legacy paths require verified offline migration.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, WalError> {
        Self::open_with_mode(path.as_ref(), false, None, false, None)
    }

    #[cfg(unix)]
    pub(super) fn open_existing(path: &Path, binding: SealBinding) -> Result<Self, WalError> {
        Self::open_with_mode(path, true, Some(binding), false, None)
    }

    #[cfg(unix)]
    pub(super) fn open_existing_bound(
        path: &Path,
        binding: SealBinding,
        registry: [u8; 32],
    ) -> Result<Self, WalError> {
        Self::open_with_mode(path, true, Some(binding), true, Some(registry))
    }

    fn open_with_mode(
        requested_path: &Path,
        require_existing: bool,
        binding: Option<SealBinding>,
        require_bound: bool,
        registry: Option<[u8; 32]>,
    ) -> Result<Self, WalError> {
        // WAL, checkpoint and lock/temp sidecars occupy disjoint namespaces.
        // Both WAL3 and WAL4 admission must reject aliases before mutation.
        if requested_path.extension() != Some(std::ffi::OsStr::new("wal")) {
            return Err(WalError::InvalidWalExtension);
        }
        let parent = requested_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        if !require_existing {
            fs::create_dir_all(parent)?;
        }

        // Canonicalize the parent so lexical aliases share a lock, while
        // refusing symlink/hardlink aliases to the WAL or its lock file.
        let file_name = requested_path.file_name().ok_or(WalError::AliasedWalPath)?;
        let path = fs::canonicalize(parent)?.join(file_name);
        reject_path_aliases(&path)?;
        let lock_path = writer_lock_path(&path);
        reject_path_aliases(&lock_path)?;

        // Acquire before WAL creation/recovery. Never unlink the sidecar:
        // unlinking allows a competing process to lock a different inode.
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&lock_path)?;
        lock.try_lock().map_err(|error| match error {
            std::fs::TryLockError::WouldBlock => WalError::WriterLocked,
            std::fs::TryLockError::Error(error) => WalError::from(error),
        })?;
        let lock = Arc::new(WriterLock(lock));
        // Enrollment is checked while holding the stable lock, before
        // opening or repairing the WAL. The lock inode is never replaced.
        #[cfg(unix)]
        Self::verify_enrollment(&lock.0, &path, registry)?;
        #[cfg(not(unix))]
        if registry.is_some() || lock.0.metadata()?.len() != 0 {
            return Err(WalError::ManagedEnrollmentMismatch);
        }

        if require_existing {
            let metadata = fs::symlink_metadata(&path)?;
            if !metadata.is_file() || metadata.len() < WAL_HEADER_BYTES as u64 {
                return Err(WalError::InvalidHeader);
            }
        }
        Self::open_locked(path, lock, binding, require_bound, registry)
    }

    fn open_locked(
        path: PathBuf,
        writer_lock: Arc<WriterLock>,
        binding: Option<SealBinding>,
        require_bound: bool,
        registry: Option<[u8; 32]>,
    ) -> Result<Self, WalError> {
        // The caller already holds the stable sidecar lock. This path is also
        // used after WAL reclamation, so it must not try to lock a second time.
        let file_existed = path.exists();
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)?;

        if file.metadata()?.len() == 0 {
            let header = encode_wal_header(0, None, None);
            file.write_all(&header)?;
            file.sync_data()?;
            if !file_existed {
                sync_parent_directory(&path)?;
            }
        }

        file.seek(SeekFrom::Start(0))?;
        let mut wal_header = [0_u8; WAL_HEADER_BYTES];
        if read_up_to(&mut file, &mut wal_header)? != WAL_HEADER_BYTES {
            return Err(WalError::InvalidHeader);
        }
        let mut managed_registry = None;
        let (base_sequence, mut tablet_id, mut latest_ownership_epoch, seal_binding, header_len) =
            if &wal_header[..8] == MANAGED_WAL_MAGIC || &wal_header[..8] == BOUND_WAL_MAGIC {
                let expected = binding.ok_or(WalError::SealBindingMismatch)?;
                let managed = &wal_header[..8] == MANAGED_WAL_MAGIC;
                let identity = if managed {
                    Some(registry.ok_or(WalError::ManagedEnrollmentMismatch)?)
                } else {
                    None
                };
                let expected_header = bound_header(expected, identity);
                let mut actual = wal_header.to_vec();
                actual.resize(expected_header.len(), 0);
                if read_up_to(&mut file, &mut actual[WAL_HEADER_BYTES..])?
                    != expected_header.len() - WAL_HEADER_BYTES
                {
                    return Err(WalError::InvalidHeader);
                }
                let split = actual.len() - 32;
                if blake3::hash(&actual[..split]).as_bytes() != &actual[split..] {
                    return Err(WalError::WalHeaderChecksumMismatch);
                }
                if expected.sequence == 0 || expected.epoch == 0 || actual != expected_header {
                    return Err(WalError::SealBindingMismatch);
                }
                managed_registry = identity;
                (
                    expected.sequence,
                    Some(expected.tablet_id),
                    Some(expected.epoch),
                    Some(expected),
                    actual.len(),
                )
            } else {
                if require_bound {
                    return Err(WalError::SealBindingMismatch);
                }
                let (base, id, epoch) = decode_wal_header(&wal_header)?;
                (base, id, epoch, None, WAL_HEADER_BYTES)
            };

        file.seek(SeekFrom::Start(header_len as u64))?;

        let mut records = Vec::new();
        let mut record_end_offsets = Vec::new();
        let mut last_sequence = base_sequence;
        let mut seen_ids = std::collections::BTreeSet::new();

        loop {
            let record_start = file.stream_position()?;
            let mut header = [0_u8; WAL_FRAME_HEADER_BYTES];
            let header_read = read_up_to(&mut file, &mut header)?;
            if header_read == 0 {
                break;
            }
            if header_read != header.len() {
                truncate_crash_tail(&mut file, record_start)?;
                break;
            }

            let payload_len = decode_frame_header(&header, record_start)?;

            let mut payload = vec![0_u8; payload_len];
            if read_up_to(&mut file, &mut payload)? != payload_len {
                truncate_crash_tail(&mut file, record_start)?;
                break;
            }

            let mut stored_checksum = [0_u8; 32];
            if read_up_to(&mut file, &mut stored_checksum)? != stored_checksum.len() {
                truncate_crash_tail(&mut file, record_start)?;
                break;
            }

            let actual_checksum = *blake3::hash(&payload).as_bytes();
            if stored_checksum != actual_checksum {
                return Err(WalError::ChecksumMismatch {
                    offset: record_start,
                });
            }

            let disk: DiskWalRecord =
                serde_json::from_slice(&payload).map_err(|error| WalError::InvalidRecord {
                    offset: record_start,
                    reason: error.to_string(),
                })?;
            let record = WalRecord::from_disk(disk, record_start)?;
            validate_record_chain(
                &record,
                tablet_id,
                latest_ownership_epoch,
                last_sequence,
                record_start,
            )?;

            if let Some(identity) = record.identity {
                if !seen_ids.insert(identity.id) {
                    return Err(WalError::InvalidRecord {
                        offset: record_start,
                        reason: "duplicate transaction ID in WAL".into(),
                    });
                }
            }
            tablet_id = Some(record.tablet_id);
            latest_ownership_epoch = Some(record.ownership_epoch);
            last_sequence = record.sequence;
            records.push(record);
            record_end_offsets.push(file.stream_position()?);
        }

        file.seek(SeekFrom::End(0))?;

        Ok(Self {
            path,
            file,
            writer_lock,
            records,
            record_end_offsets,
            base_sequence,
            seal_binding,
            managed_registry,
            tablet_id,
            latest_ownership_epoch,
            poisoned: false,
            #[cfg(test)]
            append_failpoint: None,
        })
    }

    pub(crate) fn is_poisoned(&self) -> bool {
        self.poisoned
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn records(&self) -> &[WalRecord] {
        &self.records
    }

    pub(super) fn is_seal_bound(&self) -> bool {
        self.seal_binding.is_some()
    }

    #[cfg(unix)]
    pub(super) fn matches_seal(&self, binding: SealBinding) -> bool {
        self.seal_binding == Some(binding)
    }

    #[cfg(unix)]
    fn enrollment_bytes(registry: [u8; 32]) -> [u8; 72] {
        let mut bytes = [0; 72];
        bytes[..8].copy_from_slice(b"NUDBENR1");
        bytes[8..40].copy_from_slice(&registry);
        let digest = blake3::hash(&bytes[..40]);
        bytes[40..].copy_from_slice(digest.as_bytes());
        bytes
    }

    #[cfg(unix)]
    fn verify_enrollment(
        lock: &File,
        path: &Path,
        registry: Option<[u8; 32]>,
    ) -> Result<(), WalError> {
        use std::os::unix::fs::FileExt;
        match registry {
            None if lock.metadata()?.len() == 0 => Ok(()),
            Some(id) if lock.metadata()?.len() == 72 => {
                let mut bytes = [0; 72];
                lock.read_exact_at(&mut bytes, 0)?;
                if bytes != Self::enrollment_bytes(id) {
                    return Err(WalError::ManagedEnrollmentMismatch);
                }
                // Recover a fully written marker even after ambiguous sync.
                lock.sync_all()?;
                sync_parent_directory(path)?;
                Ok(())
            }
            _ => Err(WalError::ManagedEnrollmentMismatch),
        }
    }

    /// Repair only a recognized enrollment marker, under the stable writer
    /// lock, using the exact WAL5 header as independent evidence. The caller
    /// must have stopped all users of this WAL (including processes that
    /// might hold an unlinked lock inode). Never repair or replay WAL frames.
    #[cfg(unix)]
    pub(super) fn repair_enrollment(
        requested_path: &Path,
        binding: SealBinding,
        registry: [u8; 32],
    ) -> Result<(), WalError> {
        use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
        if requested_path.extension() != Some(std::ffi::OsStr::new("wal")) {
            return Err(WalError::InvalidWalExtension);
        }
        let parent = requested_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let path = fs::canonicalize(parent)?
            .join(requested_path.file_name().ok_or(WalError::AliasedWalPath)?);
        let lock_path = writer_lock_path(&path);
        let validate_header = || -> Result<File, WalError> {
            reject_path_aliases(&path)?;
            if !fs::symlink_metadata(&path)?.is_file() {
                return Err(WalError::AliasedWalPath);
            }
            let mut file = File::open(&path)?;
            let mut actual = [0; MANAGED_HEADER_BYTES];
            file.read_exact(&mut actual)?;
            if actual.as_slice() != bound_header(binding, Some(registry)) {
                return Err(WalError::ManagedEnrollmentMismatch);
            }
            match fs::symlink_metadata(super::checkpoint::checkpoint_path_for_wal(&path)) {
                Ok(_) => return Err(WalError::ManagedEnrollmentMismatch),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
            Ok(file)
        };
        // Reject incorrect registry/seal even before creating a missing lock.
        validate_header()?;
        reject_path_aliases(&lock_path)?;
        let lock = match fs::symlink_metadata(&lock_path) {
            Ok(meta) if meta.is_file() => {
                OpenOptions::new().read(true).write(true).open(&lock_path)?
            }
            Ok(_) => return Err(WalError::AliasedWalPath),
            Err(error) if error.kind() == io::ErrorKind::NotFound => OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&lock_path)?,
            Err(error) => return Err(error.into()),
        };
        lock.try_lock().map_err(|error| match error {
            std::fs::TryLockError::WouldBlock => WalError::WriterLocked,
            std::fs::TryLockError::Error(error) => WalError::from(error),
        })?;
        let lock = WriterLock(lock);
        reject_path_aliases(&lock_path)?;
        let named = fs::metadata(&lock_path)?;
        let held = lock.0.metadata()?;
        if named.dev() != held.dev() || named.ino() != held.ino() {
            return Err(WalError::AliasedWalPath);
        }
        let wal = validate_header()?;
        let expected = Self::enrollment_bytes(registry);
        let len = held.len();
        if len > expected.len() as u64 {
            return Err(WalError::ManagedEnrollmentMismatch);
        }
        let mut actual = [0; 72];
        lock.0.read_exact_at(&mut actual[..len as usize], 0)?;
        let actual = &actual[..len as usize];
        // Accept empty/partial expected writes or recognized full markers
        // with a damaged checksum. Never overwrite arbitrary data or a
        // valid conflicting enrollment, even with the correct WAL5 header.
        let repairable = expected.starts_with(actual)
            || (len == 72
                && &actual[..8] == b"NUDBENR1"
                && blake3::hash(&actual[..40]).as_bytes() != &actual[40..]);
        if !repairable {
            return Err(WalError::ManagedEnrollmentMismatch);
        }
        wal.sync_all()?;
        #[cfg(test)]
        super::interruption::hit(
            super::interruption::StorageInterruptionPoint::EnrollmentBeforeWrite,
        )?;
        lock.0.write_all_at(&expected, 0)?;
        #[cfg(test)]
        super::interruption::hit(
            super::interruption::StorageInterruptionPoint::EnrollmentAfterWrite,
        )?;
        lock.0.sync_all()?;
        sync_parent_directory(&path)?;
        Ok(())
    }

    /// Persist enrollment on the stable writer-lock inode after registry
    /// registration, while still holding exclusive ownership. Partial
    /// nonempty markers fail closed; never truncate or remove this sidecar.
    #[cfg(unix)]
    pub(super) fn enroll_registry(&mut self, registry: [u8; 32]) -> Result<(), WalError> {
        use std::os::unix::fs::FileExt;
        if self.poisoned || !self.is_seal_bound() {
            return Err(WalError::ManagedEnrollmentMismatch);
        }
        self.sync_for_registry()?;
        let lock = &self.writer_lock.0;
        if lock.metadata()?.len() != 0 {
            Self::verify_enrollment(lock, &self.path, Some(registry))?;
        } else {
            #[cfg(test)]
            super::interruption::hit(
                super::interruption::StorageInterruptionPoint::EnrollmentBeforeWrite,
            )?;
            lock.write_all_at(&Self::enrollment_bytes(registry), 0)?;
            #[cfg(test)]
            super::interruption::hit(
                super::interruption::StorageInterruptionPoint::EnrollmentAfterWrite,
            )?;
            lock.sync_all()?;
            sync_parent_directory(&self.path)?;
        }
        if self.managed_registry == Some(registry) {
            return Ok(());
        }
        if self.managed_registry.is_some() {
            return Err(WalError::ManagedEnrollmentMismatch);
        }
        let binding = self.seal_binding.ok_or(WalError::SealBindingMismatch)?;
        self.replace_bound(binding, Some(registry), true)
    }

    #[cfg(unix)]
    pub(super) fn portable_headers(&self) -> Result<(Vec<u8>, Vec<u8>, u64), WalError> {
        let binding = self.seal_binding.ok_or(WalError::SealBindingMismatch)?;
        let source = bound_header(binding, self.managed_registry);
        let portable = bound_header(binding, None);
        let len = self
            .record_end_offsets
            .last()
            .copied()
            .unwrap_or(source.len() as u64);
        Ok((source, portable, len))
    }

    /// Re-establish the durability of a recovered WAL's canonical name before
    /// dropping its old registry reference after an interrupted rotation.
    #[cfg(unix)]
    pub(super) fn sync_for_registry(&self) -> Result<(), WalError> {
        if self.poisoned || !self.is_seal_bound() {
            return Err(WalError::SealBindingMismatch);
        }
        reject_path_aliases(&self.path)?;
        use std::os::unix::fs::MetadataExt;
        let named = fs::metadata(&self.path)?;
        let opened = self.file.metadata()?;
        if named.dev() != opened.dev() || named.ino() != opened.ino() {
            return Err(WalError::AliasedWalPath);
        }
        #[cfg(test)]
        super::interruption::hit(
            super::interruption::StorageInterruptionPoint::RegistryBeforeWalSync,
        )?;
        self.file.sync_all()?;
        sync_parent_directory(&self.path)?;
        Ok(())
    }

    pub fn base_sequence(&self) -> u64 {
        self.base_sequence
    }

    pub fn last_sequence(&self) -> u64 {
        self.records
            .last()
            .map(WalRecord::sequence)
            .unwrap_or(self.base_sequence)
    }

    /// Absolute file offset immediately after the indexed record.
    pub fn record_end_offset(&self, index: usize) -> Option<u64> {
        self.record_end_offsets.get(index).copied()
    }

    /// Rebuild the single-node MVCC tablet from the durable WAL prefix.
    ///
    /// Historical ownership epochs are retained as log metadata but are not
    /// compared with the descriptor's current owner epoch during replay.
    /// Tablet identity, sequence order, and key-range membership remain
    /// fail-closed.
    pub fn recover_memory_tablet(
        &self,
        descriptor: TabletDescriptor,
    ) -> Result<MemoryTablet, WalError> {
        if let Some(existing) = self.tablet_id {
            if existing != descriptor.id() {
                return Err(WalError::TabletMismatch {
                    expected: descriptor.id(),
                    presented: existing,
                });
            }
        }
        if let Some(durable_epoch) = self.latest_ownership_epoch {
            if descriptor.ownership_epoch() < durable_epoch {
                return Err(WalError::StaleOwnershipEpoch {
                    durable: durable_epoch,
                    presented: descriptor.ownership_epoch(),
                });
            }
        }

        if self.base_sequence != 0 {
            return Err(WalError::CheckpointRequired {
                base_sequence: self.base_sequence,
            });
        }

        let mut tablet = MemoryTablet::new(descriptor);
        for record in &self.records {
            tablet
                .replay_committed(
                    record.sequence,
                    record.expected_previous_sequence,
                    record.mutations.clone(),
                    record.identity,
                )
                .map_err(|error| WalError::ReplayRejected {
                    sequence: record.sequence,
                    reason: error.to_string(),
                })?;
        }
        Ok(tablet)
    }

    /// Replay records newer than an already restored checkpoint.
    pub fn replay_after_checkpoint(&self, tablet: &mut MemoryTablet) -> Result<(), WalError> {
        if tablet.current_sequence() < self.base_sequence {
            return Err(WalError::CheckpointTooOld {
                checkpoint: tablet.current_sequence(),
                wal_base: self.base_sequence,
            });
        }
        if tablet.current_sequence() > self.last_sequence() {
            return Err(WalError::CheckpointAheadOfWal {
                checkpoint: tablet.current_sequence(),
                wal_tail: self.last_sequence(),
            });
        }
        if let Some(existing) = self.tablet_id {
            if existing != tablet.descriptor().id() {
                return Err(WalError::TabletMismatch {
                    expected: tablet.descriptor().id(),
                    presented: existing,
                });
            }
        }
        if let Some(durable_epoch) = self.latest_ownership_epoch {
            if tablet.descriptor().ownership_epoch() < durable_epoch {
                return Err(WalError::StaleOwnershipEpoch {
                    durable: durable_epoch,
                    presented: tablet.descriptor().ownership_epoch(),
                });
            }
        }

        let checkpoint_sequence = tablet.current_sequence();
        // Validate overlapping retained MVCC history independently of receipt
        // identity. Pruning may remove versions at/below the floor, retaining
        // only the latest live anchor per key; a final delete removes it.
        let floor = tablet.oldest_retained_snapshot();
        let mut anchors = std::collections::BTreeMap::new();
        let mut matched_versions = 0;
        for record in self
            .records
            .iter()
            .take_while(|r| r.sequence <= checkpoint_sequence)
        {
            let mut final_values = std::collections::BTreeMap::new();
            for mutation in &record.mutations {
                let key = mutation.key();
                if !tablet.descriptor().range().contains(key) {
                    return Err(WalError::ReplayRejected {
                        sequence: record.sequence,
                        reason: "checkpoint overlap contains out-of-range WAL mutation".into(),
                    });
                }
                let value = match mutation {
                    TabletMutation::Put { value, .. } => Some(value.as_slice()),
                    TabletMutation::Delete { .. } => None,
                };
                final_values.insert(key, value);
            }
            for (key, value) in final_values {
                if record.sequence <= floor {
                    anchors.insert(key, (record.sequence, value));
                } else {
                    if tablet.exact_version_at(key, record.sequence) != Some(value) {
                        return Err(WalError::ReplayRejected {
                            sequence: record.sequence,
                            reason: "checkpoint MVCC version does not match WAL".into(),
                        });
                    }
                    matched_versions += 1;
                }
            }
        }
        for (key, (sequence, value)) in anchors {
            let expected = value.map(|value| (sequence, Some(value)));
            if tablet.floor_anchor(key, floor) != expected {
                return Err(WalError::ReplayRejected {
                    sequence,
                    reason: "checkpoint retention anchor does not match WAL".into(),
                });
            }
            matched_versions += usize::from(value.is_some());
        }
        if matched_versions != tablet.version_count_after(self.base_sequence) {
            return Err(WalError::ReplayRejected {
                sequence: checkpoint_sequence,
                reason: "checkpoint has unmatched MVCC versions".into(),
            });
        }
        // Check every overlapping receipt against the independently checksummed
        // WAL record, and reject extra checkpoint receipts in that interval.
        let mut overlap_receipts = 0;
        for record in self
            .records
            .iter()
            .take_while(|r| r.sequence <= checkpoint_sequence)
        {
            if let Some(identity) = record.identity {
                let receipt = tablet.transaction_receipt(identity.id);
                if !receipt.is_some_and(|r| {
                    r.sequence() == record.sequence && r.digest() == identity.digest
                }) {
                    return Err(WalError::ReplayRejected {
                        sequence: record.sequence,
                        reason: "checkpoint receipt does not match WAL".into(),
                    });
                }
                overlap_receipts += 1;
            }
        }
        if overlap_receipts != tablet.receipt_count_after(self.base_sequence) {
            return Err(WalError::ReplayRejected {
                sequence: checkpoint_sequence,
                reason: "checkpoint has unmatched receipts".into(),
            });
        }
        for record in self
            .records
            .iter()
            .filter(|record| record.sequence > checkpoint_sequence)
        {
            tablet
                .replay_committed(
                    record.sequence,
                    record.expected_previous_sequence,
                    record.mutations.clone(),
                    record.identity,
                )
                .map_err(|error| WalError::ReplayRejected {
                    sequence: record.sequence,
                    reason: error.to_string(),
                })?;
        }
        Ok(())
    }

    /// Atomically replace the WAL with an empty log whose durable predecessor
    /// is `base_sequence`. Initial reclamation is intentionally tail-only:
    /// checkpoints are taken at the current committed sequence, so no retained
    /// post-checkpoint records need to be copied during the rewrite.
    pub fn reclaim_through(&mut self, base_sequence: u64) -> Result<(), WalError> {
        if self.is_seal_bound() {
            return Err(WalError::SealBindingMismatch);
        }
        if self.poisoned {
            return Err(WalError::Poisoned);
        }
        let current = self.last_sequence();
        if base_sequence != current {
            return Err(WalError::InvalidReclaimSequence {
                current,
                requested: base_sequence,
            });
        }

        // Reclamation can replace the canonical WAL path while `self.file`
        // still references the old inode. From the first fallible mutation
        // onward, any error therefore requires reopening the WAL before another
        // append is allowed. A successful reopen below replaces `self` and
        // clears the poison state.
        self.poisoned = true;

        let temp = reclaim_temp_path(&self.path);
        let mut replacement = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&temp)?;
        let header = encode_wal_header(base_sequence, self.tablet_id, self.latest_ownership_epoch);
        replacement.write_all(&header)?;
        #[cfg(test)]
        super::interruption::hit(
            super::interruption::StorageInterruptionPoint::WalReclaimAfterReplacementWrite,
        )?;

        replacement.sync_data()?;
        #[cfg(test)]
        super::interruption::hit(
            super::interruption::StorageInterruptionPoint::WalReclaimAfterReplacementSync,
        )?;
        drop(replacement);

        fs::rename(&temp, &self.path)?;
        #[cfg(any(test, feature = "fault-injection"))]
        super::interruption::hit(
            super::interruption::StorageInterruptionPoint::WalReclaimAfterRename,
        )?;

        sync_parent_directory(&self.path)?;
        #[cfg(test)]
        super::interruption::hit(
            super::interruption::StorageInterruptionPoint::WalReclaimAfterDirectorySync,
        )?;

        *self = Self::open_locked(
            self.path.clone(),
            Arc::clone(&self.writer_lock),
            None,
            false,
            None,
        )?;
        Ok(())
    }

    /// Replace a complete or already bound WAL with an empty bound successor. Caller holds
    /// the matching manifest lock and has verified and synced its contents.
    #[cfg(unix)]
    pub(super) fn reclaim_to_binding(&mut self, binding: SealBinding) -> Result<(), WalError> {
        if self.poisoned {
            return Err(WalError::Poisoned);
        }
        if binding.sequence <= self.base_sequence
            || (!self.is_seal_bound() && self.base_sequence != 0)
            || binding.sequence == 0
            || binding.sequence != self.last_sequence()
            || self.tablet_id != Some(binding.tablet_id)
            || self
                .latest_ownership_epoch
                .is_none_or(|epoch| epoch > binding.epoch)
        {
            return Err(WalError::SealBindingMismatch);
        }

        self.replace_bound(binding, self.managed_registry, false)
    }

    /// Replace only a managed WAL's seal identity at the same base sequence.
    /// The caller has verified full retained-state equivalence and reserved
    /// both bindings in the authoritative registry.
    #[cfg(unix)]
    pub(super) fn rebind_compacted(&mut self, binding: SealBinding) -> Result<(), WalError> {
        if self.poisoned {
            return Err(WalError::Poisoned);
        }
        let old = self.seal_binding.ok_or(WalError::SealBindingMismatch)?;
        let registry = self
            .managed_registry
            .ok_or(WalError::ManagedEnrollmentMismatch)?;
        if old.sequence != binding.sequence
            || old.tablet_id != binding.tablet_id
            || old.epoch != binding.epoch
            || old.digest == binding.digest
            || self.base_sequence != binding.sequence
        {
            return Err(WalError::SealBindingMismatch);
        }
        self.replace_bound(binding, Some(registry), true)
    }

    /// Atomically replace the bound header, optionally copying the exact
    /// acknowledged tail for enrollment migration. No reserialization.
    #[cfg(unix)]
    fn replace_bound(
        &mut self,
        binding: SealBinding,
        registry: Option<[u8; 32]>,
        keep_tail: bool,
    ) -> Result<(), WalError> {
        use std::os::unix::fs::OpenOptionsExt;
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let old_header = self
            .seal_binding
            .map(|b| bound_header(b, self.managed_registry));
        let old_header_len = old_header.as_ref().map_or(0, |h| h.len() as u64);
        let new_header_len = bound_header(binding, registry).len() as u64;
        let old_len = self
            .record_end_offsets
            .last()
            .copied()
            .unwrap_or(old_header.as_ref().map_or(0, |h| h.len() as u64));
        let old_sequence = self.last_sequence();
        let old_records = self.records.len();
        self.poisoned = true;
        // Exclusive staging creation; abandoned stages are never adopted.
        // Do not truncate a preexisting path or follow a staging symlink.
        struct Stage(Option<PathBuf>);
        impl Drop for Stage {
            fn drop(&mut self) {
                if let Some(path) = &self.0 {
                    let _ = fs::remove_file(path);
                }
            }
        }
        let parent = self.path.parent().ok_or(WalError::AliasedWalPath)?;
        let mut staged = None;
        for _ in 0..64 {
            let path = parent.join(format!(
                ".nudb-bound-{}-{}.tmp",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
            {
                Ok(file) => {
                    staged = Some((Stage(Some(path)), file));
                    break;
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.into()),
            }
        }
        let (mut stage, mut replacement) = staged.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::AlreadyExists,
                "bound WAL staging collision limit",
            )
        })?;
        replacement.write_all(&bound_header(binding, registry))?;
        if keep_tail {
            let header = old_header.ok_or(WalError::SealBindingMismatch)?;
            let mut input = File::open(&self.path)?;
            let mut actual = vec![0; header.len()];
            input.read_exact(&mut actual)?;
            if actual != header || input.metadata()?.len() != old_len {
                return Err(WalError::SealBindingMismatch);
            }
            let tail = old_len
                .checked_sub(header.len() as u64)
                .ok_or(WalError::InvalidHeader)?;
            if io::copy(&mut (&mut input).take(tail), &mut replacement)? != tail
                || input.read(&mut [0; 1])? != 0
            {
                return Err(WalError::InvalidHeader);
            }
        }
        #[cfg(test)]
        super::interruption::hit(
            super::interruption::StorageInterruptionPoint::WalReclaimAfterReplacementWrite,
        )?;
        replacement.sync_all()?;
        #[cfg(test)]
        super::interruption::hit(
            super::interruption::StorageInterruptionPoint::WalReclaimAfterReplacementSync,
        )?;
        // Validate the staged migration against every acknowledged record
        // before replacing the live name, not just sequence/count equality.
        if keep_tail {
            let staged = Self::open_locked(
                stage.0.as_ref().expect("staged bound WAL").clone(),
                Arc::clone(&self.writer_lock),
                Some(binding),
                true,
                registry,
            )?;
            if staged.records != self.records
                || staged.file.metadata()?.len() != old_len - old_header_len + new_header_len
            {
                return Err(WalError::SealBindingMismatch);
            }
        }
        drop(replacement);
        fs::rename(stage.0.as_ref().expect("staged bound WAL"), &self.path)?;
        stage.0 = None;
        #[cfg(any(test, feature = "fault-injection"))]
        super::interruption::hit(
            super::interruption::StorageInterruptionPoint::WalReclaimAfterRename,
        )?;
        sync_parent_directory(&self.path)?;
        #[cfg(test)]
        super::interruption::hit(
            super::interruption::StorageInterruptionPoint::WalReclaimAfterDirectorySync,
        )?;
        // Retain the original stable writer lock across the inode replacement.
        let reopened = Self::open_locked(
            self.path.clone(),
            Arc::clone(&self.writer_lock),
            Some(binding),
            true,
            registry,
        )?;
        if reopened.seal_binding != Some(binding)
            || reopened.managed_registry != registry
            || (keep_tail
                && (reopened.last_sequence() != old_sequence
                    || reopened.records.len() != old_records
                    || reopened.records != self.records))
            || (!keep_tail && !reopened.records.is_empty())
        {
            return Err(WalError::SealBindingMismatch);
        }
        *self = reopened;
        Ok(())
    }

    /// Durably append one prepared tablet write.
    ///
    /// The in-memory tail advances only after the complete record and checksum
    /// have been written and `sync_data` succeeds. If an I/O failure leaves a
    /// partial physical append, reopening the WAL truncates that crash tail.
    pub fn append_write(&mut self, write: &TabletWrite) -> Result<(), WalError> {
        if self.poisoned {
            return Err(WalError::Poisoned);
        }

        let record = WalRecord::from_write(write);
        let last_sequence = self.last_sequence();

        if record.expected_previous_sequence != last_sequence {
            return Err(WalError::SequenceMismatch {
                committed: last_sequence,
                expected_previous: record.expected_previous_sequence,
            });
        }
        let expected_sequence = last_sequence
            .checked_add(1)
            .ok_or(WalError::SequenceOverflow)?;
        if record.sequence != expected_sequence {
            return Err(WalError::InvalidRecord {
                offset: self.file.stream_position()?,
                reason: format!(
                    "sequence {} does not follow predecessor {}",
                    record.sequence, last_sequence
                ),
            });
        }
        if let Some(existing) = self.tablet_id {
            if record.tablet_id != existing {
                return Err(WalError::TabletMismatch {
                    expected: existing,
                    presented: record.tablet_id,
                });
            }
        }
        if let Some(durable_epoch) = self.latest_ownership_epoch {
            if record.ownership_epoch < durable_epoch {
                return Err(WalError::StaleOwnershipEpoch {
                    durable: durable_epoch,
                    presented: record.ownership_epoch,
                });
            }
        }

        let payload =
            serde_json::to_vec(&record.to_disk()).map_err(|error| WalError::Serialization {
                message: error.to_string(),
            })?;
        if payload.len() > MAX_WAL_RECORD_BYTES {
            return Err(WalError::RecordTooLarge {
                offset: self.file.stream_position()?,
                length: payload.len(),
            });
        }

        let payload_len = u32::try_from(payload.len()).map_err(|_| WalError::RecordTooLarge {
            offset: self.file.stream_position().unwrap_or(0),
            length: payload.len(),
        })?;
        let checksum = blake3::hash(&payload);
        let header = encode_frame_header(payload_len);

        // Seeking does not mutate the file. Once the first frame byte may have
        // been emitted, every early return leaves this handle poisoned. The
        // only safe way to continue is to reopen, which validates/truncates the
        // physical tail before accepting another append.
        self.file.seek(SeekFrom::End(0))?;
        self.poisoned = true;

        self.file.write_all(&header)?;
        #[cfg(test)]
        {
            self.maybe_fail_append_for_test(AppendFailPoint::AfterHeader)?;
            super::interruption::hit(
                super::interruption::StorageInterruptionPoint::WalAfterHeader,
            )?;
        }

        self.file.write_all(&payload)?;
        #[cfg(test)]
        {
            self.maybe_fail_append_for_test(AppendFailPoint::AfterPayload)?;
            super::interruption::hit(
                super::interruption::StorageInterruptionPoint::WalAfterPayload,
            )?;
        }

        self.file.write_all(checksum.as_bytes())?;
        #[cfg(test)]
        {
            self.maybe_fail_append_for_test(AppendFailPoint::AfterChecksum)?;
            super::interruption::hit(
                super::interruption::StorageInterruptionPoint::WalAfterChecksum,
            )?;
        }

        self.file.sync_data()?;
        #[cfg(test)]
        self.maybe_fail_append_for_test(AppendFailPoint::AfterSync)?;
        #[cfg(any(test, feature = "fault-injection"))]
        super::interruption::hit(super::interruption::StorageInterruptionPoint::WalAfterSync)?;

        let end = self.file.stream_position()?;
        self.tablet_id = Some(record.tablet_id);
        self.latest_ownership_epoch = Some(record.ownership_epoch);
        self.records.push(record);
        self.record_end_offsets.push(end);
        self.poisoned = false;
        Ok(())
    }

    /// Append a bounded group of ordered transactions with one durability sync.
    ///
    /// All records are validated and serialized before touching the WAL. On a
    /// successful sync, every record becomes visible in the local WAL index.
    /// On I/O failure the handle stays poisoned: an intact prefix (including
    /// possibly the whole group) may survive, so clients must reopen and
    /// reconcile by durable transaction ID before retrying.
    ///
    /// A group is NOT an atomic multi-transaction unit after a crash. Each
    /// member is individually checksummed and replayable.
    pub fn append_batch(&mut self, writes: &[TabletWrite]) -> Result<(), WalError> {
        if self.poisoned {
            return Err(WalError::Poisoned);
        }
        if writes.is_empty() {
            return Ok(());
        }
        if writes.len() > MAX_GROUP_COMMIT_RECORDS {
            return Err(WalError::BatchTooLarge {
                records: writes.len(),
                bytes: 0,
            });
        }

        let raw_bytes = group_input_bytes(writes.iter().map(TabletWrite::mutations));
        if raw_bytes > MAX_GROUP_COMMIT_BYTES {
            return Err(WalError::BatchTooLarge {
                records: writes.len(),
                bytes: raw_bytes,
            });
        }
        let mut next_sequence = self.last_sequence();
        let mut next_tablet = self.tablet_id;
        let mut next_epoch = self.latest_ownership_epoch;
        let mut staged = Vec::with_capacity(writes.len());
        let mut batch_bytes = 0_usize;

        for write in writes {
            let record = WalRecord::from_write(write);
            validate_record_chain(
                &record,
                next_tablet,
                next_epoch,
                next_sequence,
                self.file.stream_position()?,
            )?;

            let overhead = WAL_FRAME_HEADER_BYTES + 32;
            let remaining = MAX_GROUP_COMMIT_BYTES - batch_bytes;
            if remaining < overhead {
                return Err(WalError::BatchTooLarge {
                    records: writes.len(),
                    bytes: batch_bytes + overhead,
                });
            }
            let mut payload = BoundedPayload {
                bytes: Vec::new(),
                limit: remaining - overhead,
                exceeded: false,
            };
            if let Err(error) = serde_json::to_writer(&mut payload, &record.to_disk()) {
                if payload.exceeded {
                    return Err(WalError::BatchTooLarge {
                        records: writes.len(),
                        bytes: MAX_GROUP_COMMIT_BYTES + 1,
                    });
                }
                return Err(WalError::Serialization {
                    message: error.to_string(),
                });
            }
            let payload = payload.bytes;
            let frame_len = overhead + payload.len();
            batch_bytes += frame_len;
            let record_offset = self.file.stream_position()?;
            let payload_len =
                u32::try_from(payload.len()).map_err(|_| WalError::RecordTooLarge {
                    offset: record_offset,
                    length: payload.len(),
                })?;
            let checksum = blake3::hash(&payload);
            let mut frame = Vec::with_capacity(frame_len);
            frame.extend_from_slice(&encode_frame_header(payload_len));
            frame.extend_from_slice(&payload);
            frame.extend_from_slice(checksum.as_bytes());

            next_sequence = record.sequence;
            next_tablet = Some(record.tablet_id);
            next_epoch = Some(record.ownership_epoch);
            staged.push((record, frame));
        }

        // From the first possible file mutation onward, any error requires
        // closing/reopening this writer and reconciling transaction receipts.
        self.file.seek(SeekFrom::End(0))?;
        self.poisoned = true;
        let mut offsets = Vec::with_capacity(staged.len());
        for (index, (_, frame)) in staged.iter().enumerate() {
            #[cfg(test)]
            if index == 1 {
                // Interrupt inside the second frame, not just between frames.
                self.file.write_all(&frame[..WAL_FRAME_HEADER_BYTES])?;
                super::interruption::hit(
                    super::interruption::StorageInterruptionPoint::WalGroupAfterSecondHeader,
                )?;
                self.file.write_all(&frame[WAL_FRAME_HEADER_BYTES..])?;
            } else {
                self.file.write_all(frame)?;
            }
            #[cfg(not(test))]
            {
                let _ = index;
                self.file.write_all(frame)?;
            }
            offsets.push(self.file.stream_position()?);
            #[cfg(test)]
            if offsets.len() == 1 {
                super::interruption::hit(
                    super::interruption::StorageInterruptionPoint::WalGroupAfterFirstFrame,
                )?;
            }
        }
        #[cfg(test)]
        super::interruption::hit(
            super::interruption::StorageInterruptionPoint::WalGroupBeforeSync,
        )?;
        self.file.sync_data()?;
        #[cfg(test)]
        super::interruption::hit(super::interruption::StorageInterruptionPoint::WalGroupAfterSync)?;

        self.records
            .extend(staged.into_iter().map(|(record, _)| record));
        self.record_end_offsets.extend(offsets);
        self.tablet_id = next_tablet;
        self.latest_ownership_epoch = next_epoch;
        self.poisoned = false;
        Ok(())
    }

    #[cfg(test)]
    fn set_append_failpoint_for_test(&mut self, point: AppendFailPoint) {
        self.append_failpoint = Some(point);
    }

    #[cfg(test)]
    fn maybe_fail_append_for_test(&mut self, point: AppendFailPoint) -> io::Result<()> {
        if self.append_failpoint == Some(point) {
            self.append_failpoint = None;
            return Err(io::Error::other(format!(
                "injected NuDB WAL append failure at {point:?}"
            )));
        }
        Ok(())
    }
}

fn encode_wal_header(
    base_sequence: u64,
    tablet_id: Option<TabletId>,
    ownership_epoch: Option<u64>,
) -> [u8; WAL_HEADER_BYTES] {
    let mut header = [0_u8; WAL_HEADER_BYTES];
    header[..8].copy_from_slice(WAL_MAGIC);
    header[8..16].copy_from_slice(&base_sequence.to_le_bytes());
    header[16..24].copy_from_slice(&tablet_id.map(TabletId::get).unwrap_or(0).to_le_bytes());
    header[24..32].copy_from_slice(&ownership_epoch.unwrap_or(0).to_le_bytes());
    let checksum = blake3::hash(&header[..WAL_HEADER_PREFIX_BYTES]);
    header[WAL_HEADER_PREFIX_BYTES..].copy_from_slice(checksum.as_bytes());
    header
}

fn decode_wal_header(
    header: &[u8; WAL_HEADER_BYTES],
) -> Result<(u64, Option<TabletId>, Option<u64>), WalError> {
    if &header[..8] != WAL_MAGIC {
        return Err(WalError::InvalidHeader);
    }
    let expected = blake3::hash(&header[..WAL_HEADER_PREFIX_BYTES]);
    if &header[WAL_HEADER_PREFIX_BYTES..] != expected.as_bytes() {
        return Err(WalError::WalHeaderChecksumMismatch);
    }

    let base_sequence = u64::from_le_bytes(header[8..16].try_into().unwrap());
    let tablet_raw = u64::from_le_bytes(header[16..24].try_into().unwrap());
    let epoch_raw = u64::from_le_bytes(header[24..32].try_into().unwrap());
    let tablet_id = if tablet_raw == 0 {
        None
    } else {
        Some(TabletId::new(tablet_raw).map_err(|_| WalError::InvalidHeader)?)
    };
    let ownership_epoch = if epoch_raw == 0 {
        None
    } else {
        Some(epoch_raw)
    };
    if base_sequence > 0 && (tablet_id.is_none() || ownership_epoch.is_none()) {
        return Err(WalError::InvalidHeader);
    }
    Ok((base_sequence, tablet_id, ownership_epoch))
}

fn encode_frame_header(payload_len: u32) -> [u8; WAL_FRAME_HEADER_BYTES] {
    let mut header = [0_u8; WAL_FRAME_HEADER_BYTES];
    header[..4].copy_from_slice(WAL_FRAME_MAGIC);
    header[4..6].copy_from_slice(&WAL_FRAME_VERSION.to_le_bytes());
    header[6..10].copy_from_slice(&payload_len.to_le_bytes());
    let checksum = blake3::hash(&header[..WAL_FRAME_PREFIX_BYTES]);
    header[WAL_FRAME_PREFIX_BYTES..].copy_from_slice(checksum.as_bytes());
    header
}

fn decode_frame_header(
    header: &[u8; WAL_FRAME_HEADER_BYTES],
    offset: u64,
) -> Result<usize, WalError> {
    if &header[..4] != WAL_FRAME_MAGIC {
        return Err(WalError::InvalidFrameHeader {
            offset,
            reason: "record magic mismatch".to_string(),
        });
    }

    let version = u16::from_le_bytes([header[4], header[5]]);
    if version != WAL_FRAME_VERSION {
        return Err(WalError::UnsupportedFrameVersion { offset, version });
    }

    let expected_checksum = blake3::hash(&header[..WAL_FRAME_PREFIX_BYTES]);
    if &header[WAL_FRAME_PREFIX_BYTES..] != expected_checksum.as_bytes() {
        return Err(WalError::HeaderChecksumMismatch { offset });
    }

    let payload_len = u32::from_le_bytes([header[6], header[7], header[8], header[9]]) as usize;
    if payload_len > MAX_WAL_RECORD_BYTES {
        return Err(WalError::RecordTooLarge {
            offset,
            length: payload_len,
        });
    }

    Ok(payload_len)
}

fn validate_record_chain(
    record: &WalRecord,
    expected_tablet: Option<TabletId>,
    latest_ownership_epoch: Option<u64>,
    last_sequence: u64,
    offset: u64,
) -> Result<(), WalError> {
    if let Some(expected) = expected_tablet {
        if record.tablet_id != expected {
            return Err(WalError::TabletMismatch {
                expected,
                presented: record.tablet_id,
            });
        }
    }

    if let Some(durable_epoch) = latest_ownership_epoch {
        if record.ownership_epoch < durable_epoch {
            return Err(WalError::StaleOwnershipEpoch {
                durable: durable_epoch,
                presented: record.ownership_epoch,
            });
        }
    }

    if record.expected_previous_sequence != last_sequence {
        return Err(WalError::SequenceMismatch {
            committed: last_sequence,
            expected_previous: record.expected_previous_sequence,
        });
    }

    let expected_sequence = last_sequence
        .checked_add(1)
        .ok_or(WalError::SequenceOverflow)?;
    if record.sequence != expected_sequence {
        return Err(WalError::InvalidRecord {
            offset,
            reason: format!(
                "sequence {} does not follow predecessor {}",
                record.sequence, last_sequence
            ),
        });
    }

    Ok(())
}

fn writer_lock_path(path: &Path) -> PathBuf {
    let mut lock = path.as_os_str().to_os_string();
    lock.push(".lock");
    PathBuf::from(lock)
}

/// WAL paths are stable local-file identities: hardlinks and WAL-path symlinks
/// could bypass a sidecar lock by opening the same inode through another name.
/// The directory must be controlled by the database operator. This is not a
/// distributed lock and does not provide safety on unverified network mounts.
fn reject_path_aliases(path: &Path) -> Result<(), WalError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(WalError::AliasedWalPath);
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if metadata.nlink() > 1 {
                    return Err(WalError::AliasedWalPath);
                }
            }
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn reclaim_temp_path(path: &Path) -> PathBuf {
    let mut temp = path.as_os_str().to_os_string();
    temp.push(".reclaim.tmp");
    PathBuf::from(temp)
}

fn sync_parent_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        File::open(parent)?.sync_all()?;
    }

    #[cfg(not(unix))]
    let _ = path;

    Ok(())
}

fn truncate_crash_tail(file: &mut File, valid_end: u64) -> Result<(), WalError> {
    file.set_len(valid_end)?;
    file.sync_data()?;
    file.seek(SeekFrom::Start(valid_end))?;
    Ok(())
}

fn read_up_to(file: &mut File, buffer: &mut [u8]) -> io::Result<usize> {
    let mut total = 0;
    while total < buffer.len() {
        match file.read(&mut buffer[total..])? {
            0 => break,
            count => total += count,
        }
    }
    Ok(total)
}

/// WAL validation or I/O failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WalError {
    Io {
        kind: io::ErrorKind,
        message: String,
    },
    InvalidHeader,
    SealBindingMismatch,
    WriterLocked,
    AliasedWalPath,
    InvalidWalExtension,
    ManagedEnrollmentMismatch,
    WalHeaderChecksumMismatch,
    InvalidFrameHeader {
        offset: u64,
        reason: String,
    },
    UnsupportedFrameVersion {
        offset: u64,
        version: u16,
    },
    HeaderChecksumMismatch {
        offset: u64,
    },
    UnsupportedRecordVersion {
        offset: u64,
        version: u16,
    },
    InvalidRecord {
        offset: u64,
        reason: String,
    },
    RecordTooLarge {
        offset: u64,
        length: usize,
    },
    BatchTooLarge {
        records: usize,
        bytes: usize,
    },
    ChecksumMismatch {
        offset: u64,
    },
    TabletMismatch {
        expected: TabletId,
        presented: TabletId,
    },
    StaleOwnershipEpoch {
        durable: u64,
        presented: u64,
    },
    SequenceMismatch {
        committed: u64,
        expected_previous: u64,
    },
    SequenceOverflow,
    ReplayRejected {
        sequence: u64,
        reason: String,
    },
    CheckpointRequired {
        base_sequence: u64,
    },
    CheckpointTooOld {
        checkpoint: u64,
        wal_base: u64,
    },
    CheckpointAheadOfWal {
        checkpoint: u64,
        wal_tail: u64,
    },
    InvalidReclaimSequence {
        current: u64,
        requested: u64,
    },
    Serialization {
        message: String,
    },
    Poisoned,
}

impl From<io::Error> for WalError {
    fn from(error: io::Error) -> Self {
        Self::Io {
            kind: error.kind(),
            message: error.to_string(),
        }
    }
}

impl fmt::Display for WalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { message, .. } => write!(f, "WAL I/O error: {message}"),
            Self::InvalidHeader => f.write_str("invalid NuDB WAL header"),
            Self::SealBindingMismatch => f.write_str("bound WAL requires matching sealed manifest; legacy reclamation is disabled"),
            Self::ManagedEnrollmentMismatch => f.write_str("WAL managed enrollment missing, corrupt or requires its registered registry"),
            Self::InvalidWalExtension => f.write_str("NuDB WAL path must end in .wal; noncanonical legacy paths require offline migration"),
            Self::WriterLocked => f.write_str("NuDB WAL already has an exclusive writer"),
            Self::AliasedWalPath => {
                f.write_str("NuDB WAL or lock path must not be a symlink or hardlink")
            }
            Self::WalHeaderChecksumMismatch => f.write_str("NuDB WAL header checksum mismatch"),
            Self::InvalidFrameHeader { offset, reason } => {
                write!(
                    f,
                    "invalid WAL frame header at byte offset {offset}: {reason}"
                )
            }
            Self::UnsupportedFrameVersion { offset, version } => write!(
                f,
                "unsupported WAL frame version {version} at byte offset {offset}"
            ),
            Self::HeaderChecksumMismatch { offset } => {
                write!(
                    f,
                    "WAL frame header checksum mismatch at byte offset {offset}"
                )
            }
            Self::UnsupportedRecordVersion { offset, version } => write!(
                f,
                "unsupported WAL record version {version} at byte offset {offset}"
            ),
            Self::InvalidRecord { offset, reason } => {
                write!(f, "invalid WAL record at byte offset {offset}: {reason}")
            }
            Self::RecordTooLarge { offset, length } => write!(
                f,
                "WAL record at byte offset {offset} is too large ({length} bytes)"
            ),
            Self::BatchTooLarge { records, bytes } => write!(f, "WAL group commit exceeds bounded limit ({records} records, at least {bytes} bytes)"),
            Self::ChecksumMismatch { offset } => {
                write!(f, "WAL checksum mismatch at byte offset {offset}")
            }
            Self::TabletMismatch {
                expected,
                presented,
            } => write!(
                f,
                "WAL tablet mismatch: expected {}, got {}",
                expected.get(),
                presented.get()
            ),
            Self::StaleOwnershipEpoch { durable, presented } => write!(
                f,
                "WAL ownership epoch {presented} is stale; durable epoch is {durable}"
            ),
            Self::SequenceMismatch {
                committed,
                expected_previous,
            } => write!(
                f,
                "WAL predecessor {expected_previous} does not match committed sequence {committed}"
            ),
            Self::SequenceOverflow => f.write_str("WAL sequence overflow"),
            Self::ReplayRejected { sequence, reason } => {
                write!(f, "WAL replay rejected sequence {sequence}: {reason}")
            }
            Self::CheckpointRequired { base_sequence } => write!(
                f,
                "WAL starts at checkpoint base sequence {base_sequence}; a checkpoint is required"
            ),
            Self::CheckpointTooOld {
                checkpoint,
                wal_base,
            } => write!(
                f,
                "checkpoint sequence {checkpoint} is older than WAL base sequence {wal_base}"
            ),
            Self::CheckpointAheadOfWal {
                checkpoint,
                wal_tail,
            } => write!(
                f,
                "checkpoint sequence {checkpoint} is ahead of durable WAL tail {wal_tail}"
            ),
            Self::InvalidReclaimSequence { current, requested } => write!(
                f,
                "cannot reclaim WAL through sequence {requested}; current tail is {current}"
            ),
            Self::Serialization { message } => {
                write!(f, "WAL serialization error: {message}")
            }
            Self::Poisoned => f.write_str(
                "NuDB WAL handle is poisoned after an ambiguous storage mutation; reopen before retrying",
            ),
        }
    }
}

impl std::error::Error for WalError {}

#[cfg(test)]
mod hardening_tests {
    use super::*;
    use std::fs;
    use std::io::{Seek, SeekFrom, Write};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_WAL: AtomicU64 = AtomicU64::new(1);

    fn temp_wal(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "nulang_nudb_wal_hardening_{name}_{}_{}.wal",
            std::process::id(),
            NEXT_WAL.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn descriptor() -> TabletDescriptor {
        TabletDescriptor::new(
            TabletId::new(91).unwrap(),
            super::super::tablet::KeyRange::new(b"a".to_vec(), Some(b"z".to_vec())).unwrap(),
            1,
        )
        .unwrap()
    }

    fn write(previous: u64, key: &[u8]) -> TabletWrite {
        TabletWrite::prepare(
            &descriptor(),
            1,
            previous,
            previous,
            vec![TabletMutation::Put {
                key: key.to_vec(),
                value: b"value".to_vec(),
            }],
        )
        .unwrap()
    }

    // On Unix, dup (like a fork before exec) retains the same open file
    // description. Closing the owner's descriptor alone does not release flock.
    #[cfg(unix)]
    #[test]
    fn final_writer_drop_releases_lock_with_inherited_descriptor() {
        let path = temp_wal("inherited_descriptor");
        let mut wal = FileWal::open(&path).unwrap();
        let inherited = wal.writer_lock.0.try_clone().unwrap();
        wal.append_write(&write(0, b"k")).unwrap();
        wal.reclaim_through(1).unwrap();
        assert_eq!(FileWal::open(&path).unwrap_err(), WalError::WriterLocked);
        drop(wal);

        // No retry or sleep: the logical owner has gone even though the
        // simulated child still has the old descriptor open.
        let mut reopened = FileWal::open(&path).unwrap();
        assert_eq!(reopened.last_sequence(), 1);
        drop(inherited);
        assert_eq!(FileWal::open(&path).unwrap_err(), WalError::WriterLocked);
        reopened.append_write(&write(1, b"k2")).unwrap();
        drop(reopened);
        let reopened = FileWal::open(&path).unwrap();
        assert_eq!(reopened.last_sequence(), 2);
        drop(reopened);
        fs::remove_file(&path).unwrap();
        fs::remove_file(writer_lock_path(&path)).unwrap();
    }

    #[test]
    fn corrupted_record_header_is_not_treated_as_a_torn_tail() {
        let path = temp_wal("header_corruption");
        let _ = fs::remove_file(&path);

        {
            let mut wal = FileWal::open(&path).unwrap();
            wal.append_write(&write(0, b"k")).unwrap();
        }

        {
            let mut file = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
                .unwrap();
            // WAL header (64) + record magic (4) + frame version (2) => payload length.
            file.seek(SeekFrom::Start(70)).unwrap();
            let mut length = [0_u8; 4];
            std::io::Read::read_exact(&mut file, &mut length).unwrap();
            length[0] ^= 0x40;
            file.seek(SeekFrom::Start(70)).unwrap();
            file.write_all(&length).unwrap();
            file.sync_all().unwrap();
        }

        assert!(matches!(
            FileWal::open(&path).unwrap_err(),
            WalError::HeaderChecksumMismatch { .. }
        ));

        let _ = fs::remove_file(path);
    }

    #[test]
    fn partial_frame_failures_poison_live_wal_and_reopen_truncates_tail() {
        for failpoint in [AppendFailPoint::AfterHeader, AppendFailPoint::AfterPayload] {
            let path = temp_wal("partial_poison");
            let _ = fs::remove_file(&path);

            let mut wal = FileWal::open(&path).unwrap();
            wal.append_write(&write(0, b"k1")).unwrap();
            wal.set_append_failpoint_for_test(failpoint);

            assert!(matches!(
                wal.append_write(&write(1, b"k2")),
                Err(WalError::Io { .. })
            ));
            assert_eq!(
                wal.append_write(&write(1, b"k3")).unwrap_err(),
                WalError::Poisoned
            );

            drop(wal);

            let mut reopened = FileWal::open(&path).unwrap();
            assert_eq!(reopened.last_sequence(), 1);
            reopened.append_write(&write(1, b"k4")).unwrap();
            assert_eq!(reopened.last_sequence(), 2);

            let _ = fs::remove_file(path);
        }
    }

    #[test]
    fn complete_frame_error_before_sync_still_poisons_live_wal() {
        let path = temp_wal("before_sync");
        let _ = fs::remove_file(&path);

        let mut wal = FileWal::open(&path).unwrap();
        wal.set_append_failpoint_for_test(AppendFailPoint::AfterChecksum);

        assert!(matches!(
            wal.append_write(&write(0, b"k")),
            Err(WalError::Io { .. })
        ));
        assert_eq!(
            wal.append_write(&write(0, b"retry")).unwrap_err(),
            WalError::Poisoned
        );

        drop(wal);

        // A complete frame can be visible on reopen even though no durability
        // acknowledgement was returned. Recovery, not an in-process retry,
        // resolves that ambiguous outcome.
        let reopened = FileWal::open(&path).unwrap();
        assert_eq!(reopened.last_sequence(), 1);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn injected_error_after_sync_is_ambiguous_but_live_handle_stays_poisoned() {
        let path = temp_wal("after_sync");
        let _ = fs::remove_file(&path);

        let mut wal = FileWal::open(&path).unwrap();
        wal.set_append_failpoint_for_test(AppendFailPoint::AfterSync);

        assert!(matches!(
            wal.append_write(&write(0, b"k")),
            Err(WalError::Io { .. })
        ));
        assert_eq!(
            wal.append_write(&write(0, b"retry")).unwrap_err(),
            WalError::Poisoned
        );

        drop(wal);

        // The injected failure happens after sync_data: reopening resolves the
        // ambiguous outcome by recovering the durable record.
        let reopened = FileWal::open(&path).unwrap();
        assert_eq!(reopened.last_sequence(), 1);
        assert_eq!(reopened.records().len(), 1);

        let _ = fs::remove_file(path);
    }
}
