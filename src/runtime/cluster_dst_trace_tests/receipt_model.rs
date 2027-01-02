//! Bounded exploration of one prepared effect, two epochs, and one receipt
//! attempt per epoch. Each trace starts with a fresh production MemoryStore.

use super::{
    claim_receipt_actor, DurableEffectCoordinator, DurableEffectDispatchDecision, DurableEffectId,
    DurableEffectRecord, DurableEffectRuntimeError, DurableEffectSpec, DurableTailPosition,
    ErrorKind, MemoryStore, PersistenceStore,
};
use crate::primitives::{DeliverySemantics, EffectBoundary};
use crate::runtime::ActorSnapshot;
use serde::Serialize;
use std::collections::VecDeque;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    ClaimSecondEpoch,
    CompleteFirstEpoch,
    CompleteSecondEpoch,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Proved,
    Unknown,
    Counterexample,
}

#[derive(Serialize)]
struct Report {
    status: Status,
    exhaustive: bool,
    max_depth: usize,
    explored_traces: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    trace: Option<Vec<Action>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    violation: Option<String>,
}

fn explore(max_depth: usize, check: impl Fn(&[Action]) -> Result<(), String>) -> Report {
    use Action::*;
    let mut frontier = VecDeque::from([Vec::new()]);
    let mut report = Report {
        status: Status::Proved,
        exhaustive: true,
        max_depth,
        explored_traces: 0,
        trace: None,
        violation: None,
    };
    while let Some(trace) = frontier.pop_front() {
        report.explored_traces += 1;
        if let Err(violation) = check(&trace) {
            report.status = Status::Counterexample;
            report.exhaustive = false;
            report.trace = Some(trace);
            report.violation = Some(violation);
            return report;
        }
        for action in [ClaimSecondEpoch, CompleteFirstEpoch, CompleteSecondEpoch] {
            if trace.contains(&action)
                || (action == CompleteSecondEpoch && !trace.contains(&ClaimSecondEpoch))
            {
                continue;
            }
            if trace.len() == max_depth {
                report.status = Status::Unknown;
                report.exhaustive = false;
                continue;
            }
            let mut next = trace.clone();
            next.push(action);
            frontier.push_back(next);
        }
    }
    report
}

fn check_trace(trace: &[Action]) -> Result<(), String> {
    const ACTOR: u64 = 42;
    const REQUEST: &[u8] = b"order=42";
    let mut store = MemoryStore::new();
    store
        .save_snapshot(ActorSnapshot {
            actor_id: ACTOR,
            ..ActorSnapshot::default()
        })
        .map_err(|error| error.to_string())?;
    let id = DurableEffectId::derive(ACTOR, "order:42:payment", 0, "Payment.charge");
    let spec = DurableEffectSpec::new(
        id,
        "Payment.charge",
        EffectBoundary::External,
        DeliverySemantics::EffectivelyOnceWithDeduplication,
    );
    let dispatch = DurableEffectCoordinator::new(&mut store, ACTOR, 1)
        .begin(spec, REQUEST)
        .map_err(|error| error.to_string())?;
    if dispatch != (DurableEffectDispatchDecision::DispatchWithDeduplication { operation_id: id }) {
        return Err(format!("unexpected initial dispatch: {dispatch:?}"));
    }
    let mut epoch = 1;
    let mut sequence = 1;
    let mut receipt = None;
    for action in trace {
        match action {
            Action::ClaimSecondEpoch => {
                claim_receipt_actor(&mut store, ACTOR, 2).map_err(|error| error.to_string())?;
                epoch = 2;
                sequence += 1;
            }
            Action::CompleteFirstEpoch | Action::CompleteSecondEpoch => {
                let (writer, response) = match action {
                    Action::CompleteFirstEpoch => (1, b"first".as_slice()),
                    _ => (2, b"second".as_slice()),
                };
                let result = DurableEffectCoordinator::new(&mut store, ACTOR, writer).complete(
                    id,
                    REQUEST,
                    response.to_vec(),
                );
                if let Some(recorded) = receipt {
                    if !matches!(&result, Ok(bytes) if bytes.as_slice() == recorded) {
                        return Err(format!(
                            "duplicate completion must replay the receipt: {result:?}"
                        ));
                    }
                } else if writer == epoch {
                    if !matches!(&result, Ok(bytes) if bytes.as_slice() == response) {
                        return Err(format!("current owner could not commit: {result:?}"));
                    }
                    receipt = Some(response);
                    sequence += 1;
                } else if !matches!(&result, Err(DurableEffectRuntimeError::Storage(error))
                    if error.kind() == ErrorKind::PermissionDenied)
                {
                    return Err(format!("stale owner was not fenced out: {result:?}"));
                }
            }
        }
        let tail = store
            .load_durable_tail_position(ACTOR)
            .map_err(|error| error.to_string())?;
        if tail
            != Some(DurableTailPosition {
                activation_epoch: epoch,
                sequence,
            })
        {
            return Err(format!(
                "unexpected durable tail: {tail:?}, expected epoch {epoch} sequence {sequence}"
            ));
        }
        let effect = store
            .load_durable_effect(ACTOR, id)
            .map_err(|error| error.to_string())?;
        let effect = effect.as_ref().map(|record| record.effect());
        match (receipt, effect) {
            (None, Some(DurableEffectRecord::Prepared { .. })) => {}
            (Some(expected), Some(DurableEffectRecord::Completed { result, .. }))
                if expected == result.as_slice() => {}
            _ => {
                return Err(format!(
                    "durable receipt differs from expected result: {receipt:?}"
                ))
            }
        }
    }
    Ok(())
}

#[test]
fn test_receipt_epoch_model() {
    let report = explore(3, check_trace);
    let json = serde_json::to_string(&report).unwrap();
    eprintln!("{json}");
    assert_eq!(report.status, Status::Proved, "{json}");
    assert!(report.exhaustive);
    assert_eq!(report.explored_traces, 9);
}

#[test]
fn test_receipt_epoch_model_reports_bounds_and_shortest_witness() {
    let truncated = explore(1, check_trace);
    assert_eq!(truncated.status, Status::Unknown);
    assert!(!truncated.exhaustive);
    let broken = explore(3, |trace| {
        if trace.ends_with(&[Action::ClaimSecondEpoch, Action::CompleteFirstEpoch]) {
            Err("example invariant failure".into())
        } else {
            Ok(())
        }
    });
    assert_eq!(broken.status, Status::Counterexample);
    assert_eq!(broken.trace.unwrap().len(), 2);
}
