//! Equal-peak-RSS comparison for the single-threaded Fabric cache kernel.
//!
//! Values come from real Rust incremental compiler object files. The program
//! loads one deterministic, bounded corpus before measuring both policies.
//! Run each policy in a fresh process and report VmHWM, not a configured RSS
//! limit: cache arena limits do not include metadata or allocator overhead.
use nulang::runtime::cache::{CacheAdmissionError, CacheLimits, CacheStore, CacheValueView};
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

const MIN_ARTIFACT_BYTES: u64 = 64 * 1024;
const MAX_ARTIFACT_BYTES: u64 = 2 * 1024 * 1024;
const MAX_CORPUS_FILES: usize = 32;
const MAX_CORPUS_BYTES: usize = 32 * 1024 * 1024;
const SAMPLE_EVERY: u64 = 1;
const VERIFY_EVERY: u64 = 128;

struct Artifact {
    bytes: Vec<u8>,
}

#[derive(Default)]
struct Samples {
    nanos: Vec<u64>,
}

impl Samples {
    fn observe(&mut self, elapsed: std::time::Duration) {
        self.nanos
            .push(elapsed.as_nanos().min(u64::MAX as u128) as u64);
    }

    fn percentiles(&mut self) -> (u64, u64, u64) {
        if self.nanos.is_empty() {
            return (0, 0, 0);
        }
        self.nanos.sort_unstable();
        let at = |percent: usize| {
            let index = (self.nanos.len() * percent).div_ceil(100).saturating_sub(1);
            self.nanos[index.min(self.nanos.len() - 1)]
        };
        (at(50), at(95), at(99))
    }
}

fn collect_object_files(directory: &Path, paths: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let path = entry.path();
        if file_type.is_dir() {
            collect_object_files(&path, paths)?;
        } else if file_type.is_file() && path.extension().is_some_and(|extension| extension == "o")
        {
            let size = entry.metadata()?.len();
            if (MIN_ARTIFACT_BYTES..=MAX_ARTIFACT_BYTES).contains(&size) {
                paths.push(path);
            }
        }
    }
    Ok(())
}

fn load_corpus(directory: &Path) -> io::Result<(Vec<Artifact>, u64, u64)> {
    let mut paths = Vec::new();
    collect_object_files(directory, &mut paths)?;
    paths.sort();

    let mut artifacts = Vec::new();
    let mut bytes_loaded = 0usize;
    let mut fingerprint = 0xcbf29ce484222325u64;
    for path in paths {
        if artifacts.len() == MAX_CORPUS_FILES || bytes_loaded >= MAX_CORPUS_BYTES {
            break;
        }
        let metadata = fs::metadata(&path)?;
        let size = usize::try_from(metadata.len())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "artifact too large"))?;
        if bytes_loaded.saturating_add(size) > MAX_CORPUS_BYTES {
            continue;
        }
        let contents = fs::read(&path)?;
        if contents.len() != size {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "artifact changed while corpus was read",
            ));
        }
        for byte in contents.iter().copied().chain((size as u64).to_le_bytes()) {
            fingerprint ^= u64::from(byte);
            fingerprint = fingerprint.wrapping_mul(0x100000001b3);
        }
        bytes_loaded += size;
        artifacts.push(Artifact { bytes: contents });
    }
    if artifacts.len() < 8 {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "need at least eight .o files between 64 KiB and 2 MiB",
        ));
    }
    Ok((artifacts, bytes_loaded as u64, fingerprint))
}

fn rss_hwm_kib() -> Option<u64> {
    fs::read_to_string("/proc/self/status")
        .ok()?
        .lines()
        .find(|line| line.starts_with("VmHWM:"))?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

fn key_for(id: u64) -> [u8; 32] {
    let mut key = [0u8; 32];
    key[..16].copy_from_slice(b"fabric-equal-rss");
    key[16..24].copy_from_slice(&id.to_le_bytes());
    key[24..].copy_from_slice(b"rustobj1");
    key
}

fn verify_payload(value: Option<CacheValueView<'_>>, expected: &[u8], exact: bool) -> bool {
    match value {
        Some(CacheValueView::Bytes(bytes)) => {
            bytes.len() == expected.len()
                && bytes.first() == expected.first()
                && bytes.last() == expected.last()
                && (!exact || bytes == expected)
        }
        _ => false,
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().collect();
    if args.len() != 5 {
        return Err(
            "usage: fabric_eviction_equal_rss noeviction|s3fifo entries arena_bytes artifact_dir"
                .into(),
        );
    }
    let policy = &args[1];
    let entries: usize = args[2].parse()?;
    let arena_bytes: usize = args[3].parse()?;
    let artifact_dir = Path::new(&args[4]);
    if !(100..=1_000_000).contains(&entries) || arena_bytes == 0 {
        return Err("entries must be 100..=1000000 and arena_bytes must be positive".into());
    }

    let (artifacts, artifact_bytes, artifact_fingerprint) = load_corpus(artifact_dir)?;
    let corpus_hwm_kib = rss_hwm_kib().unwrap_or_default();
    let limits = CacheLimits {
        max_entries: entries,
        max_arena_bytes: arena_bytes,
    };
    let mut cache = match policy.as_str() {
        "noeviction" => CacheStore::with_limits(limits),
        "s3fifo" => CacheStore::with_s3fifo(limits),
        _ => return Err("unknown policy".into()),
    };

    let mut fill_samples = Samples::default();
    let fill = Instant::now();
    for id in 0..entries as u64 {
        let key = key_for(id);
        let payload = &artifacts[id as usize % artifacts.len()].bytes;
        let start = (id % SAMPLE_EVERY == 0).then(Instant::now);
        cache
            .set_bytes(&key, payload, None, 0)
            .unwrap_or_else(|error| panic!("fill admission failed: {error:?}"));
        if let Some(start) = start {
            fill_samples.observe(start.elapsed());
        }
    }
    let fill_seconds = fill.elapsed().as_secs_f64();
    let after_fill = rss_hwm_kib().unwrap_or_default();
    let fill_memory = cache.memory_stats();
    assert_eq!(fill_memory.entries, entries);

    let hot = (entries / 16).max(1);
    let mut get_samples = Samples::default();
    let mut miss_samples = Samples::default();
    let mut write_samples = Samples::default();
    let mut hot_reads = 0u64;
    let mut attempted = 0u64;
    let mut admitted = 0u64;
    let mut rejected = 0u64;
    let mut rejected_entry = 0u64;
    let mut rejected_arena = 0u64;
    let scan = Instant::now();

    for round in 0..4u64 {
        for _ in 0..2 {
            for id in 0..hot as u64 {
                let key = key_for(id);
                let sampled = hot_reads % SAMPLE_EVERY == 0;
                let exact = hot_reads % VERIFY_EVERY == 0;
                let start = sampled.then(Instant::now);
                let value = cache.get(&key, 0);
                if let Some(start) = start {
                    get_samples.observe(start.elapsed());
                }
                assert!(verify_payload(
                    value,
                    &artifacts[id as usize % artifacts.len()].bytes,
                    exact
                ));
                hot_reads += 1;
            }
        }

        for offset in 0..(entries / 2) as u64 {
            let id = entries as u64 + round * (entries / 2) as u64 + offset;
            let key = key_for(id);
            let miss_start = (attempted % SAMPLE_EVERY == 0).then(Instant::now);
            assert!(cache.get(&key, 0).is_none());
            if let Some(start) = miss_start {
                miss_samples.observe(start.elapsed());
            }
            let payload = &artifacts[id as usize % artifacts.len()].bytes;
            let evictions_before = cache.stats().evictions;
            let entries_before = cache.len();
            let write_start = (attempted % SAMPLE_EVERY == 0).then(Instant::now);
            match cache.set_bytes(&key, payload, None, 0) {
                Ok(()) => admitted += 1,
                Err(error) => {
                    rejected += 1;
                    match error {
                        CacheAdmissionError::EntryLimit => rejected_entry += 1,
                        CacheAdmissionError::ArenaLimit => rejected_arena += 1,
                    }
                    assert_eq!(cache.stats().evictions, evictions_before);
                    assert_eq!(cache.len(), entries_before);
                    assert!(!cache.exists(&key, 0));
                }
            }
            if let Some(start) = write_start {
                write_samples.observe(start.elapsed());
            }
            attempted += 1;
        }

        for id in 0..hot as u64 {
            let key = key_for(id);
            let value = cache.get(&key, 0);
            assert!(verify_payload(
                value,
                &artifacts[id as usize % artifacts.len()].bytes,
                hot_reads % VERIFY_EVERY == 0
            ));
            hot_reads += 1;
        }
    }

    let scan_seconds = scan.elapsed().as_secs_f64();
    let after_scan = rss_hwm_kib().unwrap_or_default();
    let final_memory = cache.memory_stats();
    let stats = cache.stats();
    assert_eq!(attempted, admitted + rejected);
    assert_eq!(hot_reads, 12 * hot as u64);
    assert_eq!(final_memory.entries, entries);
    assert!(final_memory.arena_reserved_bytes <= arena_bytes);

    let (fill_p50, fill_p95, fill_p99) = fill_samples.percentiles();
    let (get_p50, get_p95, get_p99) = get_samples.percentiles();
    let (miss_p50, miss_p95, miss_p99) = miss_samples.percentiles();
    let (write_p50, write_p95, write_p99) = write_samples.percentiles();

    println!("policy,entries,arena_limit_bytes,artifact_count,artifact_bytes,artifact_fingerprint,hot_keys,hot_reads,scan_attempts,admitted,rejected,entry_rejected,arena_rejected,evictions,fill_seconds,scan_seconds,corpus_hwm_kib,fill_hwm_kib,final_hwm_kib,arena_extent_bytes,retained_capacity_bytes,fill_write_p50_ns,fill_write_p95_ns,fill_write_p99_ns,hot_get_p50_ns,hot_get_p95_ns,hot_get_p99_ns,miss_get_p50_ns,miss_get_p95_ns,miss_get_p99_ns,scan_write_p50_ns,scan_write_p95_ns,scan_write_p99_ns,cache_hits,cache_misses");
    println!(
        "{policy},{entries},{arena_bytes},{},{artifact_bytes},{artifact_fingerprint:016x},{hot},{hot_reads},{attempted},{admitted},{rejected},{rejected_entry},{rejected_arena},{},{fill_seconds:.6},{scan_seconds:.6},{corpus_hwm_kib},{after_fill},{after_scan},{},{},{fill_p50},{fill_p95},{fill_p99},{get_p50},{get_p95},{get_p99},{miss_p50},{miss_p95},{miss_p99},{write_p50},{write_p95},{write_p99},{},{}",
        artifacts.len(),
        stats.evictions,
        final_memory.arena_reserved_bytes,
        final_memory.retained_capacity_bytes,
        stats.hits,
        stats.misses
    );
    Ok(())
}
