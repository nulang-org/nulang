//! End-to-end Nulang Fabric throughput and latency harness.
//!
//! Run with: `cargo bench --bench fabric_bench`
//!
//! Set `FABRIC_BENCH_DIR` to choose the filesystem used by the durable-stream
//! cases; fsync cost dominates them, so the default temp directory is only
//! meaningful when it is backed by the disk you care about.
//!
//! These cases call the embedded `Runtime` API directly. There is no socket or
//! client protocol in the timed path, so the numbers are not directly
//! comparable with a networked broker's.

use std::hint::black_box;
use std::path::PathBuf;
use std::time::Instant;

use nulang::runtime::{Actor, FabricStreamConfig, Runtime};
use nulang::vm::Value;

const PAYLOAD_BYTES: usize = 128;

fn noop(_actor: &mut Actor, _args: &[Value]) {}

fn report(name: &str, ops: usize, started: Instant) {
    let secs = started.elapsed().as_secs_f64();
    println!(
        "{name:<44} {ops:>9} ops {:>13.0} ops/s {:>11.2} us/op",
        ops as f64 / secs,
        secs * 1e6 / ops as f64
    );
}

fn subscriber(rt: &mut Runtime, pattern: &str) -> u64 {
    let actor = rt.spawn_actor(Box::new(Vec::new));
    rt.actors
        .get_mut(&actor)
        .expect("spawned actor")
        .register_behavior("handle", noop);
    rt.fabric_subscribe(pattern, actor, "handle")
        .expect("subscribe");
    actor
}

/// Publish plus handler execution, one matching subscriber among `total`.
fn publish_deliver(total: usize, messages: usize) {
    let mut rt = Runtime::new();
    let target = subscriber(&mut rt, "bench.hit");
    for i in 1..total {
        rt.fabric_subscribe(&format!("bench.miss.{i}"), target, "handle")
            .expect("subscribe");
    }
    let payload = [Value::int(7)];
    let started = Instant::now();
    let mut sent = 0;
    while sent < messages {
        let batch = 1_000.min(messages - sent);
        for _ in 0..batch {
            let r = rt
                .fabric_publish_report("bench.hit", &payload)
                .expect("publish");
            assert_eq!(r.admitted, 1);
        }
        rt.run_scheduler();
        sent += batch;
    }
    report(
        &format!("publish+deliver, {total} subscriptions"),
        messages,
        started,
    );
}

/// One matching wildcard among `total` wildcard subscriptions.
fn publish_wildcard(total: usize, messages: usize) {
    let mut rt = Runtime::new();
    let target = subscriber(&mut rt, "bench.*");
    for i in 1..total {
        rt.fabric_subscribe(&format!("miss.{i}.*"), target, "handle")
            .expect("subscribe");
    }
    let payload = [Value::int(7)];
    let started = Instant::now();
    for i in 0..messages {
        rt.fabric_publish_report("bench.hit", &payload)
            .expect("publish");
        if i % 1_000 == 999 {
            rt.run_scheduler();
        }
    }
    rt.run_scheduler();
    report(
        &format!("publish+deliver, {total} wildcard subs"),
        messages,
        started,
    );
}

fn publish_fanout(subscribers: usize, messages: usize) {
    let mut rt = Runtime::new();
    for _ in 0..subscribers {
        subscriber(&mut rt, "bench.fan");
    }
    let payload = [Value::int(7)];
    let started = Instant::now();
    for i in 0..messages {
        let r = rt
            .fabric_publish_report("bench.fan", &payload)
            .expect("publish");
        assert_eq!(r.admitted, subscribers);
        if i % 100 == 99 {
            rt.run_scheduler();
        }
    }
    rt.run_scheduler();
    report(
        &format!("fan-out deliveries, {subscribers} subscribers"),
        messages * subscribers,
        started,
    );
}

fn stream_dir(label: &str) -> PathBuf {
    let base = std::env::var_os("FABRIC_BENCH_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!(
        "nulang-fabric-bench-{}-{label}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn stream_cases(records: usize) {
    let payload = [0xAB_u8; PAYLOAD_BYTES];
    let dir = stream_dir("stream");
    let mut rt = Runtime::new();
    rt.fabric_stream_open(&dir).expect("open");
    rt.fabric_stream_create("s", FabricStreamConfig::default())
        .expect("create");

    let started = Instant::now();
    for _ in 0..records {
        rt.fabric_stream_append("s", &payload).expect("append");
    }
    report("stream append, fsync per record", records, started);

    rt.fabric_stream_create("b", FabricStreamConfig::default())
        .expect("create");
    for batch_size in [16_usize, 256] {
        let batch = vec![payload; batch_size];
        let batches = records / 16;
        let started = Instant::now();
        for _ in 0..batches {
            rt.fabric_stream_append_batch("b", &batch).expect("append");
        }
        report(
            &format!("stream append, batches of {batch_size}"),
            batches * batch_size,
            started,
        );
    }

    // Grow the log without timing so the read cases see a multi-segment stream.
    let grown = records * 10;
    for _ in records..grown {
        rt.fabric_stream_append("s", &payload).expect("append");
    }

    let started = Instant::now();
    let reads = 500;
    for _ in 0..reads {
        let got = rt
            .fabric_stream_read("s", grown as u64 - 9, 10)
            .expect("read");
        assert_eq!(black_box(got).len(), 10);
    }
    report(&format!("read 10 at tail of {grown}"), reads, started);

    let started = Instant::now();
    let mut consumed = 0;
    loop {
        let batch = rt
            .fabric_stream_read_consumer("s", "c", 100)
            .expect("read consumer");
        let Some(last) = batch.last() else { break };
        consumed += batch.len();
        rt.fabric_stream_commit_cursor("s", "c", last.sequence)
            .expect("commit");
    }
    assert_eq!(consumed, grown);
    report(
        &format!("consume {grown} in pages of 100 + commit"),
        consumed,
        started,
    );

    let commits = 500;
    let started = Instant::now();
    for i in 0..commits {
        rt.fabric_stream_commit_cursor("s", "per-msg", i as u64 + 1)
            .expect("commit");
    }
    report("cursor commit (one per message)", commits, started);

    drop(rt);
    let started = Instant::now();
    let mut rt = Runtime::new();
    rt.fabric_stream_open(&dir).expect("reopen");
    let info = rt.fabric_stream_info("s").expect("info");
    assert_eq!(info.next_sequence, grown as u64 + 1);
    report(&format!("cold recovery of {grown} records"), 1, started);

    let _ = std::fs::remove_dir_all(&dir);
}

fn main() {
    println!("payload: {PAYLOAD_BYTES} bytes (streams), 1 int (pub/sub)");
    publish_deliver(1, 1_000_000);
    publish_deliver(100, 1_000_000);
    publish_deliver(10_000, 20_000);
    publish_wildcard(1, 1_000_000);
    publish_wildcard(10_000, 200_000);
    publish_fanout(100, 5_000);
    stream_cases(2_000);
}
