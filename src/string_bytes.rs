//! Bounded byte operations over interned strings and actor-heap strings.

use crate::bytecode::Constant;
use crate::runtime::heap::{ActorHeap, TypeTag};
use crate::vm::Value;

fn with_bytes<T>(constants: &[Constant], value: Value, read: impl FnOnce(&[u8]) -> T) -> Option<T> {
    if let Some(id) = value.as_string_id() {
        let Constant::String(text) = constants.get(id as usize)? else {
            return None;
        };
        return Some(read(text.as_bytes()));
    }
    let ptr = value.as_ptr().filter(|ptr| !ptr.is_null())?;
    // SAFETY: a heap Value names a live allocation. String objects contain
    // initialized UTF-8 followed by a terminator, counted in payload_size.
    // The read callback cannot keep a borrow into the heap.
    unsafe {
        let header = &*ActorHeap::header_of(ptr);
        if header.type_tag != TypeTag::String {
            return None;
        }
        let len = header.payload_size.checked_sub(1)?;
        Some(read(std::slice::from_raw_parts(ptr, len)))
    }
}

pub(crate) fn byte_at(constants: &[Constant], text: Value, index: Value) -> Value {
    let byte = index
        .as_int()
        .and_then(|index| usize::try_from(index).ok())
        .and_then(|index| with_bytes(constants, text, |bytes| bytes.get(index).copied()).flatten());
    Value::int(byte.map_or(-1, i64::from))
}

pub(crate) fn find_either_byte(
    constants: &[Constant],
    text: Value,
    start: Value,
    a: Value,
    b: Value,
) -> Value {
    let find = || {
        let start = usize::try_from(start.as_int()?).ok()?;
        let a = u8::try_from(a.as_int()?).ok()?;
        let b = u8::try_from(b.as_int()?).ok()?;
        with_bytes(constants, text, |bytes| {
            // memchr selects a SIMD implementation on supported hosts and
            // handles all bytes at the end of the slice without an overread.
            memchr::memchr2(a, b, bytes.get(start..)?).map(|offset| start + offset)
        })
        .flatten()
    };
    Value::int(find().map_or(-1, |index| index as i64))
}

pub(crate) fn perform(constants: &[Constant], op: Option<&str>, args: &[Value]) -> Option<Value> {
    match (op?, args) {
        ("byte_at", [text, index, ..]) => Some(byte_at(constants, *text, *index)),
        ("find_either_byte", [text, start, a, b, ..]) => {
            Some(find_either_byte(constants, *text, *start, *a, *b))
        }
        _ => None,
    }
}
