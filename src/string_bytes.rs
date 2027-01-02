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

/// Pack the value above the low four bits, which hold the digit count.
pub(crate) fn ascii_digit_chunk(
    constants: &[Constant],
    text: Value,
    start: Value,
    limit: Value,
) -> Value {
    let read = || {
        let start = usize::try_from(start.as_int()?).ok()?;
        let limit = usize::try_from(limit.as_int()?).ok()?;
        if limit > 8 {
            return None;
        }
        with_bytes(constants, text, |bytes| {
            bytes.get(start..).map(|tail| digit_chunk(tail, limit))
        })
        .flatten()
    };
    Value::int(read().unwrap_or(0))
}

pub(crate) fn digit_chunk(tail: &[u8], limit: usize) -> i64 {
    #[cfg(target_arch = "x86_64")]
    if tail.len() >= 8 && std::is_x86_feature_detected!("ssse3") {
        // SAFETY: detection guarantees SSSE3 and eight bytes are readable.
        return unsafe { digit_chunk_simd(tail, limit) };
    }
    digit_chunk_scalar(tail, limit)
}

fn digit_chunk_scalar(tail: &[u8], limit: usize) -> i64 {
    let mut count = 0;
    let mut number = 0;
    for &byte in tail.iter().take(limit) {
        let digit = byte.wrapping_sub(b'0');
        if digit > 9 {
            break;
        }
        number = number * 10 + i64::from(digit);
        count += 1;
    }
    (number << 4) | count
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "ssse3")]
unsafe fn digit_chunk_simd(tail: &[u8], limit: usize) -> i64 {
    use std::arch::x86_64::*;

    let bytes = unsafe { _mm_loadl_epi64(tail.as_ptr().cast()) };
    let digits = _mm_sub_epi8(bytes, _mm_set1_epi8(b'0' as i8));
    let nine = _mm_set1_epi8(9);
    let valid = _mm_cmpeq_epi8(_mm_min_epu8(digits, nine), digits);
    let mask = _mm_movemask_epi8(valid) as u8;
    let count = (mask.trailing_ones() as usize).min(limit);
    if count == 0 {
        return 0;
    }
    // Move the recognized prefix to the right end of the low eight bytes.
    // Pair digits, then pair two-digit values into four-digit values.
    let shift = _mm_cvtsi32_si128(((8 - count) * 8) as i32);
    let aligned = _mm_sll_epi64(digits, shift);
    let pairs = _mm_maddubs_epi16(aligned, _mm_set1_epi16(0x010a));
    let groups = _mm_madd_epi16(pairs, _mm_set1_epi32(0x0001_0064));
    let lo = i64::from(_mm_cvtsi128_si32(groups));
    let hi = i64::from(_mm_cvtsi128_si32(_mm_srli_si128::<4>(groups)));
    ((lo * 10_000 + hi) << 4) | count as i64
}

#[inline]
pub(crate) fn scan_at(
    constants: &[Constant],
    text: Value,
    start: Value,
    fallback: i64,
    scan: impl FnOnce(&[u8], usize) -> i64,
) -> Value {
    let result = start
        .as_int()
        .and_then(|offset| usize::try_from(offset).ok())
        .and_then(|offset| with_bytes(constants, text, |bytes| scan(bytes, offset)));
    Value::int(result.unwrap_or(fallback))
}

pub(crate) fn perform(constants: &[Constant], op: Option<&str>, args: &[Value]) -> Option<Value> {
    match (op?, args) {
        ("byte_at", [text, index, ..]) => Some(byte_at(constants, *text, *index)),
        ("find_either_byte", [text, start, a, b, ..]) => {
            Some(find_either_byte(constants, *text, *start, *a, *b))
        }
        ("ascii_digit_chunk", [text, start, limit, ..]) => {
            Some(ascii_digit_chunk(constants, *text, *start, *limit))
        }
        ("json_next_token", [text, start, ..]) => Some(scan_at(
            constants,
            *text,
            *start,
            -1,
            crate::json_lex::next_token,
        )),
        ("json_quoted_span", [text, start, ..]) => Some(scan_at(
            constants,
            *text,
            *start,
            0,
            crate::json_lex::quoted_span,
        )),
        ("json_fixed_number", [text, start, ..]) => Some(scan_at(
            constants,
            *text,
            *start,
            0,
            crate::json_lex::fixed_number,
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digit_chunks_match_scalar_for_short_tails_and_all_byte_values() {
        for byte in 0..=255 {
            for index in 0..10 {
                let mut input = *b"9876543201";
                input[index] = byte;
                for end in 0..=input.len() {
                    for limit in 0..=8 {
                        let tail = &input[..end];
                        assert_eq!(digit_chunk(tail, limit), digit_chunk_scalar(tail, limit));
                    }
                }
            }
        }
    }
}
