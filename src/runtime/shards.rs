//! Startup placement and shared, immutable numeric snapshots for CLI shards.

use super::{heap::TypeTag as HeapTypeTag, Runtime};
use crate::bytecode::Constant;
use crate::vm::{resolve_value_string, ActorVmCallbacks, Value};
use parking_lot::RwLock;
use std::collections::{hash_map::Entry, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier};

#[derive(Default)]
pub(crate) struct ShardGroup {
    pub(super) actors: RwLock<HashMap<String, u64>>,
    arrays: RwLock<HashMap<String, Arc<[f64]>>>,
    sent: AtomicBool,
}

impl Runtime {
    pub(super) fn note_cross_shard_send(&self) {
        if let Some(group) = &self.shard_group {
            group.sent.store(true, Ordering::Relaxed);
        }
    }

    /// Run one scheduler thread per shard until the whole group is idle.
    /// A scheduler can drain its local queue before another worker replies.
    /// A completed round with a cross-shard send always gets a further round.
    pub fn run_shard_group(&mut self, peers: Vec<Runtime>, pin: bool) -> std::io::Result<()> {
        if peers.is_empty() {
            self.run_scheduler();
            return Ok(());
        }

        let group = self.shard_group.as_ref().expect("shard group");
        assert_eq!(peers.len() + 1, usize::from(self.shard_count));
        assert!(peers.iter().all(|peer| {
            peer.shard_group
                .as_ref()
                .is_some_and(|other| Arc::ptr_eq(group, other))
        }));

        let barrier = Barrier::new(peers.len() + 1);
        let failed = AtomicBool::new(false);
        let ready = RwLock::new(false);
        let mut start = ready.write();
        std::thread::scope(|scope| {
            let started = peers.into_iter().try_for_each(|mut peer| {
                let barrier = &barrier;
                let failed = &failed;
                let ready = &ready;
                std::thread::Builder::new()
                    .spawn_scoped(scope, move || {
                        if *ready.read() {
                            peer.run_shard_rounds(barrier, failed, pin);
                        }
                    })
                    .map(|_| ())
            });
            // A failed thread launch must release the workers already started
            // before any worker can enter the fixed-size rendezvous.
            *start = started.is_ok();
            drop(start);
            started?;
            self.run_shard_rounds(&barrier, &failed, pin);
            Ok(())
        })
    }

    fn run_shard_rounds(&mut self, barrier: &Barrier, failed: &AtomicBool, pin: bool) {
        if pin {
            let _ = super::pin_current_thread_to_cpu(self.shard_idx as usize);
        }
        let group = self.shard_group.as_ref().expect("shard group").clone();
        loop {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.run_scheduler();
            }));
            if result.is_err() {
                failed.store(true, Ordering::Relaxed);
            }
            barrier.wait();
            let repeat = group.sent.load(Ordering::Relaxed) && !failed.load(Ordering::Relaxed);
            if barrier.wait().is_leader() {
                group.sent.store(false, Ordering::Relaxed);
            }
            barrier.wait();
            if let Err(panic) = result {
                std::panic::resume_unwind(panic);
            }
            if !repeat {
                break;
            }
        }
    }
}

/// Place a named plain actor during bootstrap, before peers move to their threads.
pub(crate) fn start_named_actor(
    root: &mut Runtime,
    peers: &mut [Runtime],
    module: &crate::bytecode::CodeModule,
    constants: &[Constant],
    args: &[Value],
) -> Option<Value> {
    let index = usize::try_from(args.first()?.as_int()?).ok()?;
    let actor_type = resolve_value_string(constants, *args.get(1)?);
    let name = resolve_value_string(constants, *args.get(2)?);
    if name.is_empty() || root.current_actor.is_some() {
        return None;
    }
    let meta = module
        .actor_metadata
        .iter()
        .find(|meta| meta.name == actor_type)?;
    if meta.persistent
        || meta.role().ok()? != crate::primitives::ActorRole::Plain
        || !matches!(meta.backend, crate::ast::ActorBackendKind::Native)
    {
        return None;
    }
    let behavior = *meta.behavior_indices.first()?;
    let group = root.shard_group.clone()?;
    let runtime = match index {
        0 => root,
        _ => peers.get_mut(index - 1)?,
    };
    if usize::from(runtime.shard_idx) != index
        || !runtime
            .shard_group
            .as_ref()
            .is_some_and(|other| Arc::ptr_eq(&group, other))
    {
        return None;
    }
    let mut names = group.actors.write();
    let Entry::Vacant(entry) = names.entry(name) else {
        return None;
    };
    let actor = super::spawn::spawn_from_module_with_authority(
        runtime,
        module,
        behavior,
        Vec::new(),
        &crate::authority::AuthorityManifest::new(),
    )
    .ok()?;
    entry.insert(actor.as_actor_id()?);
    Some(actor)
}

#[cfg(feature = "native-codegen")]
pub(crate) fn effect_context(rt: &Runtime) -> Option<(Arc<ShardGroup>, u16, u16)> {
    Some((rt.shard_group.clone()?, rt.shard_idx, rt.shard_count))
}

pub(crate) fn effect(
    callbacks: &mut dyn ActorVmCallbacks,
    group: &ShardGroup,
    shard: u16,
    count: u16,
    op: Option<&str>,
    constants: &[Constant],
    args: &[Value],
) -> Option<Value> {
    let name = || {
        args.first()
            .map(|value| resolve_value_string(constants, *value))
    };

    match op? {
        "start" => Some(Value::nil()),
        "current" => Some(Value::int(i64::from(shard))),
        "count" => Some(Value::int(i64::from(count))),
        "lookup" => {
            let actor = group.actors.read().get(&name()?).copied();
            Some(actor.map_or_else(Value::nil, Value::actor_ref))
        }
        "put_floats" => {
            let name = name()?;
            let array = args.get(1)?.as_ptr()?;
            let len = callbacks.array_len(array)?;
            // SAFETY: array_len checked the live local array's kind and payload
            // size. No other shard can access its mutable slots.
            let slots = unsafe { std::slice::from_raw_parts(array.cast::<Value>(), len) };
            let floats = slots
                .iter()
                .map(Value::as_float)
                .collect::<Option<Vec<_>>>()?;
            match group.arrays.write().entry(name) {
                Entry::Vacant(entry) => {
                    entry.insert(floats.into());
                    Some(Value::bool(true))
                }
                Entry::Occupied(_) => Some(Value::bool(false)),
            }
        }
        "get_floats" => {
            let floats = group.arrays.read().get(&name()?).cloned();
            let Some(floats) = floats else {
                return Some(Value::nil());
            };
            let bytes = floats.len().checked_mul(std::mem::size_of::<Value>())?;
            let (array, value) = callbacks.alloc_value(bytes, HeapTypeTag::Array)?;
            for (i, float) in floats.iter().enumerate() {
                // SAFETY: the new array has room for every initialized Value
                // slot, and each stored float is an inline value.
                unsafe { array.cast::<Value>().add(i).write(Value::float(*float)) };
            }
            Some(value)
        }
        _ => None,
    }
}
