//! Checked row updates shared by bytecode and the native SIMD lowering.

use crate::vm::{ActorVmCallbacks, Value};

pub(crate) struct FloatUpdate {
    pub(crate) dst: *mut Value,
    pub(crate) src: *const Value,
    pub(crate) len: usize,
    pub(crate) scale: f64,
}

fn checked_span(
    callbacks: &dyn ActorVmCallbacks,
    array: Value,
    start: Value,
    len: usize,
    writable: bool,
) -> Option<*mut Value> {
    let array = array.as_ptr()?;
    if array.is_null() {
        return None;
    }
    let start = usize::try_from(start.as_int()?).ok()?;
    if start.checked_add(len)? > callbacks.array_len(array)? {
        return None;
    }
    if writable {
        // SAFETY: array_len resolved this live allocation. A float update
        // may read foreign data but it may only write to its own heap.
        let owner = unsafe { (*crate::runtime::heap::ActorHeap::header_of(array)).actor_id };
        if owner != callbacks.current_actor_id().unwrap_or(0) {
            return None;
        }
    }
    // SAFETY: array_len verified the allocation and the range is within it.
    let ptr = unsafe { array.cast::<Value>().add(start) };
    let slots = unsafe { std::slice::from_raw_parts(ptr, len) };
    // An invalid range must leave even the earlier values unchanged. The
    // reduction also gives the host compiler a loop with no early exits.
    slots
        .iter()
        .fold(true, |valid, value| valid & value.as_float().is_some())
        .then_some(ptr)
}

pub(crate) fn prepare(callbacks: &dyn ActorVmCallbacks, args: &[Value]) -> Option<FloatUpdate> {
    let [dst, dst_start, src, src_start, scale, len, ..] = *args else {
        return None;
    };
    let scale = scale.as_float()?;
    let len = usize::try_from(len.as_int()?).ok()?;
    let dst = checked_span(callbacks, dst, dst_start, len, true)?;
    let src = checked_span(callbacks, src, src_start, len, false)?;
    // Exact aliasing is safe. Partial overlap would make the result depend
    // on how many lanes the backend processes at once.
    if dst != src && (dst as usize).abs_diff(src as usize) < len * std::mem::size_of::<Value>() {
        return None;
    }
    Some(FloatUpdate {
        dst,
        src,
        len,
        scale,
    })
}

pub(crate) fn add_scaled(callbacks: &dyn ActorVmCallbacks, args: &[Value]) -> Value {
    let Some(update) = prepare(callbacks, args) else {
        return Value::bool(false);
    };
    for i in 0..update.len {
        // SAFETY: prepare verified both live ranges and their float values.
        // Read both inputs before writing, including when the ranges alias.
        unsafe {
            let term = (*update.src.add(i)).as_float().unwrap() * update.scale;
            let old = (*update.dst.add(i)).as_float().unwrap();
            update.dst.add(i).write(Value::float(old + term));
        }
    }
    Value::bool(true)
}
