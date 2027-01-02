//! Deterministic fault replay and trace shrinking against real Runtime nodes.

mod receipt_model;

use super::cluster_dst::DeterministicCluster;
use super::{
    spawn, DurableTailPosition, DurableTransition, MemoryStore, PersistenceStore,
    DURABLE_TRANSITION_VERSION,
};
use crate::dst::shrink::{minimize_failing_trace, MinimizationStatus};
use crate::durable_effect::{DurableEffectId, DurableEffectRecord, DurableEffectSpec};
use crate::durable_effect_runtime::{
    DurableEffectCoordinator, DurableEffectDispatchDecision, DurableEffectRuntimeError,
};
use crate::primitives::{DeliverySemantics, EffectBoundary};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Fault {
    Advance(u64),
    CrashNodeOne,
    RestartNodeOne,
}

#[derive(Deserialize, Serialize)]
struct ReceiptCrashTrace {
    seed: u64,
    faults: [Fault; 5],
}

#[test]
fn test_crash_before_receipt_commit() {
    const REPLAY_ENV: &str = "NULANG_DST_RECEIPT_TRACE";
    const TEST: &str = "runtime::cluster_dst_trace_tests::test_crash_before_receipt_commit";
    let trace = match std::env::var(REPLAY_ENV) {
        Ok(replay) => serde_json::from_str(&replay).expect("invalid receipt crash trace JSON"),
        Err(std::env::VarError::NotPresent) => ReceiptCrashTrace {
            seed: 0x5eed,
            faults: [
                Fault::Advance(2),
                Fault::CrashNodeOne,
                Fault::Advance(4),
                Fault::RestartNodeOne,
                Fault::Advance(1),
            ],
        },
        Err(error) => panic!("could not read {REPLAY_ENV}: {error}"),
    };

    // Cargo and nextest include captured stderr on failure. Log the inputs
    // before running so even an unexpected panic has a copyable reproducer.
    let json = serde_json::to_string(&trace).expect("serialize receipt crash trace");
    eprintln!("DST receipt crash trace: {json}");
    eprintln!(
        "Replay: {REPLAY_ENV}='{json}' cargo test --locked --no-default-features --lib {TEST} -- --exact --nocapture"
    );
    replay_receipt_crash(&trace);
}

fn replay_receipt_crash(trace: &ReceiptCrashTrace) {
    const ACTOR_ID: u64 = 42;
    const REQUEST: &[u8] = b"order=42";
    let [Fault::Advance(before_crash), Fault::CrashNodeOne, Fault::Advance(down), Fault::RestartNodeOne, Fault::Advance(after_restart)] =
        trace.faults
    else {
        panic!("expected advance, crash, advance, restart, advance");
    };

    let mut cluster = DeterministicCluster::new(&[addr(9561), addr(9562)], trace.seed);
    let owner = cluster.node_mut(1);
    assert_eq!(
        spawn::spawn_actor_with_id(
            owner,
            ACTOR_ID,
            Box::new(Vec::new),
            Default::default(),
            true,
            None
        ),
        ACTOR_ID
    );
    owner.checkpoint_actor(ACTOR_ID);
    let original_epoch = owner.actors[&ACTOR_ID].activation_epoch;
    cluster.run_rounds(before_crash);

    let operation_id = DurableEffectId::derive(ACTOR_ID, "order:42:payment", 0, "Payment.charge");
    let spec = DurableEffectSpec::new(
        operation_id,
        "Payment.charge",
        EffectBoundary::External,
        DeliverySemantics::EffectivelyOnceWithDeduplication,
    );
    let mut provider_receipts = BTreeMap::new();
    let mut call_provider = |id: DurableEffectId| {
        provider_receipts
            .entry(id.idempotency_key())
            .or_insert_with(|| b"provider-approved".to_vec())
            .clone()
    };
    let owner = cluster.node_mut(1);
    let mut first =
        DurableEffectCoordinator::new(owner.persistence.as_mut(), ACTOR_ID, original_epoch);
    assert_eq!(
        first.begin(spec.clone(), REQUEST).unwrap(),
        DurableEffectDispatchDecision::DispatchWithDeduplication { operation_id }
    );
    let provider_response = call_provider(operation_id);
    assert!(
        owner
            .persistence
            .load_durable_effect(ACTOR_ID, operation_id)
            .unwrap()
            .is_some_and(|record| matches!(record.effect(), DurableEffectRecord::Prepared { .. })),
        "the provider responded while only the prepared intent was durable"
    );

    // The provider replied, but the activation dies before complete().
    // Model stable storage by keeping only the store across the reboot.
    let store = std::mem::replace(&mut owner.persistence, Box::new(MemoryStore::new()));
    cluster.crash_node(1);
    cluster.run_rounds(down);
    cluster.restart_node(1);

    let current_epoch = original_epoch + 1;
    let owner = cluster.node_mut(1);
    assert!(!owner.actors.contains_key(&ACTOR_ID));
    owner.persistence = store;
    claim_receipt_actor(owner.persistence.as_mut(), ACTOR_ID, current_epoch).unwrap();
    assert_eq!(owner.recover_actor(ACTOR_ID), Some(ACTOR_ID));
    assert_eq!(owner.actors[&ACTOR_ID].activation_epoch, current_epoch);
    cluster.run_rounds(after_restart);
    assert_eq!(cluster.limit_hits, 0);

    let owner = cluster.node_mut(1);
    let sequence = owner.persistence.latest_sequence(ACTOR_ID);
    let mut stale =
        DurableEffectCoordinator::new(owner.persistence.as_mut(), ACTOR_ID, original_epoch);
    assert!(
        matches!(
            stale.begin(spec.clone(), REQUEST),
            Err(DurableEffectRuntimeError::Storage(error)) if error.kind() == ErrorKind::PermissionDenied
        ),
        "stale activation must not redispatch the prepared effect"
    );
    assert!(
        matches!(
            stale.complete(operation_id, REQUEST, b"late-stale-response".to_vec()),
            Err(DurableEffectRuntimeError::Storage(error)) if error.kind() == ErrorKind::PermissionDenied
        ),
        "stale activation must not commit a terminal receipt"
    );
    assert_eq!(owner.persistence.latest_sequence(ACTOR_ID), sequence);

    let mut current =
        DurableEffectCoordinator::new(owner.persistence.as_mut(), ACTOR_ID, current_epoch);
    let DurableEffectDispatchDecision::DispatchWithDeduplication {
        operation_id: retry_id,
    } = current.begin(spec.clone(), REQUEST).unwrap()
    else {
        panic!("effect must remain prepared until the recovered owner commits a receipt");
    };
    assert_eq!(retry_id, operation_id, "retry must reuse the provider key");
    let retry_response = call_provider(retry_id);
    assert_eq!(
        provider_receipts.len(),
        1,
        "provider applies the effect once"
    );
    assert_eq!(retry_response, provider_response);
    assert_eq!(
        current
            .complete(retry_id, REQUEST, retry_response.clone())
            .unwrap(),
        retry_response
    );

    let mut replay =
        DurableEffectCoordinator::new(owner.persistence.as_mut(), ACTOR_ID, current_epoch);
    assert_eq!(
        replay.begin(spec, REQUEST).unwrap(),
        DurableEffectDispatchDecision::ReplayRecordedResult(retry_response)
    );
    assert_eq!(
        owner
            .persistence
            .load_durable_tail_position(ACTOR_ID)
            .unwrap(),
        Some(DurableTailPosition {
            activation_epoch: current_epoch,
            sequence: sequence + 1
        })
    );
}

fn claim_receipt_actor(
    store: &mut dyn PersistenceStore,
    actor_id: u64,
    epoch: u64,
) -> std::io::Result<()> {
    // The test plays the placement layer. Commit the new owner and its
    // checkpoint atomically so recover_actor can restore the claimed epoch.
    let previous = store.latest_sequence(actor_id);
    let mut snapshot = store
        .load_snapshot(actor_id)
        .ok_or_else(|| std::io::Error::new(ErrorKind::NotFound, "actor checkpoint missing"))?;
    snapshot.sequence = previous + 1;
    snapshot.activation_epoch = epoch;
    store
        .commit_transition(DurableTransition {
            version: DURABLE_TRANSITION_VERSION,
            actor_id,
            activation_epoch: epoch,
            sequence: snapshot.sequence,
            expected_previous_sequence: previous,
            command: None,
            snapshot: Some(snapshot),
            workflow_events: vec![],
            domain_events: vec![],
            durable_effects: vec![],
            outbox: vec![],
        })
        .map(|_| ())
}

fn addr(port: u16) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
}

/// Replays *each* candidate from a fresh multi-node Runtime, rather than
/// reusing mutated state or evaluating a synthetic state-machine model.
/// Invalid command sequences are not considered matching failure signatures.
/// The clock gap is a deliberate test predicate for the shrinker.
fn reproduces_crashed_node_clock_gap(ops: &[Fault]) -> bool {
    let mut cluster = DeterministicCluster::new(&[addr(9561), addr(9562)], 0x5eed);
    let mut crashed = false;

    for &op in ops {
        match op {
            Fault::Advance(rounds) => cluster.run_rounds(rounds),
            Fault::CrashNodeOne => {
                if crashed {
                    return false;
                }
                cluster.crash_node(1);
                crashed = true;
            }
            Fault::RestartNodeOne => {
                if !crashed {
                    return false;
                }
                cluster.restart_node(1);
                crashed = false;
            }
        }
    }

    // In this harness, a crashed node is not pumped, so the surviving
    // node's virtual clock advances beyond the stopped node's clock.
    let survivor = cluster.node(0).virtual_clock.as_ref().unwrap().elapsed();
    let stopped = cluster.node(1).virtual_clock.as_ref().unwrap().elapsed();
    crashed && survivor > stopped && cluster.limit_hits == 0
}

#[test]
fn shrink_replays_real_runtime_faults_to_one_minimal_trace() {
    let original = [
        Fault::Advance(2),
        Fault::CrashNodeOne,
        Fault::Advance(4),
        Fault::RestartNodeOne,
        Fault::Advance(1),
        Fault::CrashNodeOne,
        Fault::Advance(3),
    ];

    assert!(reproduces_crashed_node_clock_gap(&original));
    let reduced = minimize_failing_trace(&original, 200, reproduces_crashed_node_clock_gap);
    assert_eq!(reduced.status, MinimizationStatus::OneMinimal);
    assert_eq!(reduced.trace.len(), 2);
    assert!(matches!(reduced.trace[0], Fault::CrashNodeOne));
    assert!(matches!(reduced.trace[1], Fault::Advance(rounds) if rounds > 0));
    assert!(reproduces_crashed_node_clock_gap(&reduced.trace));

    // The same reduced trace is replayable without depending on the
    // original run's mutable state.
    let repeated = minimize_failing_trace(&original, 200, reproduces_crashed_node_clock_gap);
    assert_eq!(reduced, repeated);
}

#[test]
fn invalid_fault_sequences_do_not_count_as_reproduced_failures() {
    assert!(!reproduces_crashed_node_clock_gap(&[
        Fault::RestartNodeOne,
        Fault::Advance(2)
    ]));
    assert!(!reproduces_crashed_node_clock_gap(&[
        Fault::Advance(2),
        Fault::CrashNodeOne,
        Fault::RestartNodeOne,
    ]));
}
