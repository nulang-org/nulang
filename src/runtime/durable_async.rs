//! Opt-in durable inference adapter for interpreted, non-suspending actor turns.

use std::collections::HashMap;
use std::io;

use crate::authority::AuthorityGrant;
use crate::bytecode::{CodeModule, Constant};
use crate::durable_effect_runtime::DurableEffectCoordinator;
use crate::types::{NuError, NuResult, Span};
use crate::vm::{PerformAsyncResult, Value};

use super::{actor::ActorBackend, workflow, PersistedValue, Runtime};

pub(super) const OPT_IN: &str = "Inference::durable_ask";

pub(super) type DurableInferenceProvider = Box<dyn Fn(&str, &str) -> io::Result<String> + Send>;

#[derive(Debug)]
pub(super) struct DurableAsyncTurn {
    command_sequence: u64,
    occurrences: HashMap<[u8; 32], u32>,
}

impl DurableAsyncTurn {
    pub(super) fn new(command_sequence: u64) -> Self {
        Self {
            command_sequence,
            occurrences: HashMap::new(),
        }
    }
}

pub(super) fn enabled(rt: &Runtime, actor_id: u64) -> bool {
    rt.actors
        .get(&actor_id)
        .is_some_and(|actor| actor.persistent && actor.capabilities.contains(OPT_IN))
}

pub(super) fn dispatch_error(message: impl ToString) -> NuError {
    NuError::runtime_error(message.to_string(), Span::default())
}

pub(super) fn admit_command(
    rt: &mut Runtime,
    actor_id: u64,
    behavior_id: u16,
    payload: Vec<PersistedValue>,
) -> io::Result<u64> {
    let actor = &rt.actors[&actor_id];
    if actor.is_workflow
        || actor.is_agent
        || matches!(&actor.backend, ActorBackend::WasmComponent { .. })
        || !rt.has_bytecode_handler(actor_id, behavior_id.into())
    {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "durable inference requires an ordinary persistent bytecode actor",
        ));
    }
    // Recovery reads the provider opt-in and authority from the safe
    // snapshot. Persist changes before admitting work under those grants.
    if rt
        .persistence
        .load_snapshot(actor_id)
        .is_none_or(|snapshot| {
            snapshot.authority_tokens != actor.capabilities
                || snapshot.activation_epoch != actor.activation_epoch
        })
    {
        workflow::try_checkpoint_actor(rt, actor_id)?;
    }
    workflow::commit_actor_command(rt, actor_id, behavior_id, payload)
}

pub(super) fn dispatch(
    rt: &mut Runtime,
    actor_id: u64,
    turn: Option<&mut DurableAsyncTurn>,
    effect_op: &str,
    module: &CodeModule,
    pc: usize,
    args: &[Value],
) -> NuResult<PerformAsyncResult> {
    let turn = turn
        .ok_or_else(|| dispatch_error("durable inference requires an admitted mailbox command"))?;
    if effect_op != "Inference.ask" {
        return Err(dispatch_error(
            "only Inference.ask is supported in a durable inference turn",
        ));
    }
    let provider = rt
        .durable_inference_provider
        .as_ref()
        .ok_or_else(|| dispatch_error("no durable inference provider is installed"))?;
    let value = args.first().copied().unwrap_or_else(Value::nil);
    let request = match value.as_string_id() {
        Some(id) => match module.constants.get(id as usize) {
            Some(Constant::String(request)) => Some(request.clone()),
            _ => None,
        },
        None => value
            .as_ptr()
            .and_then(|ptr| rt.resolve_live_heap_string(ptr)),
    }
    .ok_or_else(|| dispatch_error("durable inference requires a string request"))?;

    let actor = &rt.actors[&actor_id];
    let grant = AuthorityGrant::Other {
        namespace: "Inference".into(),
        operation: "ask".into(),
        argument: None,
    };
    let site = module
        .effect_site_at(pc)
        .ok_or_else(|| dispatch_error("missing durable inference site metadata"))?;
    let occurrence = turn.occurrences.entry(site.id).or_default();
    let next_occurrence = occurrence
        .checked_add(1)
        .ok_or_else(|| dispatch_error("durable inference occurrence overflow"))?;
    let execution_key = format!("mailbox:{}", turn.command_sequence);
    let mut coordinator =
        DurableEffectCoordinator::new(rt.persistence.as_mut(), actor_id, actor.activation_epoch);
    let receipt = coordinator
        .execute_compiled_async_with_deduplication(
            actor,
            &grant,
            module,
            pc,
            &execution_key,
            *occurrence,
            request.as_bytes(),
            |operation_id, _| provider(operation_id, &request).map(String::into_bytes),
        )
        .map_err(dispatch_error)?;
    *occurrence = next_occurrence;
    let receipt = String::from_utf8(receipt).map_err(dispatch_error)?;
    Ok(PerformAsyncResult::Ready(Some(receipt)))
}
