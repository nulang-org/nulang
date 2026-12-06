//! Checked recovery projection over an atomic-only managed journal.
//! Legacy mutation and infallible read paths are deliberately not admitted.
use super::{
    ActorSnapshot, DurableCommit, DurableTailPosition, DurableTransition, EventEntry, JournalEntry,
    ManagedNuDbTransitionJournal, WorkflowEvent,
};
use crate::durable_effect::DurableEffectId;
use crate::durable_effect_persistence::DurableEffectPersistenceRecord;
use std::io;

#[derive(Debug)]
pub struct ManagedNuDbPersistence {
    journal: ManagedNuDbTransitionJournal,
}

impl ManagedNuDbPersistence {
    pub fn new(journal: ManagedNuDbTransitionJournal) -> Self {
        Self { journal }
    }

    pub fn commit_transition(&mut self, tx: DurableTransition) -> io::Result<DurableCommit> {
        self.journal.commit_transition(tx)
    }

    pub fn load_durable_tail_position(
        &self,
        actor: u64,
    ) -> io::Result<Option<DurableTailPosition>> {
        self.journal.verify_actor_history(actor)
    }

    // Audit the complete chain before exposing any projected record.
    // Stream decoded transitions rather than cloning the whole history.
    fn project<T>(
        &self,
        actor: u64,
        mut value: T,
        mut apply: impl FnMut(&mut T, DurableTransition),
    ) -> io::Result<T> {
        let Some(tail) = self.load_durable_tail_position(actor)? else {
            return Ok(value);
        };
        for sequence in 1..=tail.sequence {
            let tx = self
                .journal
                .load_transition(actor, sequence)?
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, "missing audited transition")
                })?;
            apply(&mut value, tx);
        }
        Ok(value)
    }

    pub fn load_snapshot_checked(&self, actor: u64) -> io::Result<Option<ActorSnapshot>> {
        self.project(actor, None, |value, tx| {
            if tx.snapshot.is_some() {
                *value = tx.snapshot;
            }
        })
    }

    pub fn read_journal_checked(&self, actor: u64) -> io::Result<Vec<JournalEntry>> {
        self.project(actor, Vec::new(), |value, tx| value.extend(tx.command))
    }

    pub fn read_workflow_events_checked(&self, actor: u64) -> io::Result<Vec<WorkflowEvent>> {
        self.project(actor, Vec::new(), |value, tx| {
            value.extend(tx.workflow_events)
        })
    }

    pub fn read_events_checked(&self, actor: u64) -> io::Result<Vec<EventEntry>> {
        self.project(actor, Vec::new(), |value, tx| {
            value.extend(tx.domain_events)
        })
    }

    pub fn load_durable_effect(
        &self,
        actor: u64,
        effect: DurableEffectId,
    ) -> io::Result<Option<DurableEffectPersistenceRecord>> {
        self.project(actor, None, |value, tx| {
            for record in tx.durable_effects {
                if record.effect().spec().id == effect {
                    *value = Some(record);
                }
            }
        })
    }

    pub fn latest_sequence_checked(&self, actor: u64) -> io::Result<u64> {
        Ok(self
            .load_durable_tail_position(actor)?
            .map_or(0, |tail| tail.sequence))
    }
}
