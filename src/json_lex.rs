//! Bounded lexical operations for byte-oriented JSON readers.

/// Pack a byte cursor together with the next non-whitespace byte. UTF-8
/// cannot contain 255, so that byte represents end of input.
#[inline]
pub(crate) fn next_token(bytes: &[u8], start: usize) -> i64 {
    let max_cursor = usize::try_from((1u64 << 39) - 1).unwrap_or(usize::MAX);
    let mut pos = start;
    let mut byte = bytes.get(start).copied().unwrap_or(255);
    if is_space(byte) {
        pos += skip_space(&bytes[start..]);
        byte = bytes.get(pos).copied().unwrap_or(255);
    }
    if pos > max_cursor {
        return -1;
    }
    ((pos as i64) << 8) | i64::from(byte)
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n')
}

fn skip_space(bytes: &[u8]) -> usize {
    let mut offset = 0;
    #[cfg(target_arch = "x86_64")]
    while let Some(block) = bytes.get(offset..offset + 16) {
        // SAFETY: x86-64 provides SSE2 and block holds 16 bytes.
        let mask = unsafe { space_mask(block) };
        if mask != u16::MAX {
            return offset + mask.trailing_ones() as usize;
        }
        offset += 16;
    }
    offset
        + bytes[offset..]
            .iter()
            .take_while(|&&byte| is_space(byte))
            .count()
}

/// Pack the number of source bytes consumed above 23 bits of decoded byte
/// count. A backslash and its following byte contribute one byte, matching
/// the byte-counting benchmark. Return zero for an invalid start or a span
/// too wide to pack.
pub(crate) fn quoted_span(bytes: &[u8], start: usize) -> i64 {
    let Some(quoted) = bytes
        .get(start..)
        .filter(|tail| tail.first() == Some(&b'"'))
    else {
        return 0;
    };
    let mut rest = &quoted[1..];
    let mut decoded = 0;
    loop {
        let ordinary = string_text_len(rest);
        decoded += ordinary;
        rest = &rest[ordinary..];
        match rest.first() {
            Some(b'"') => {
                rest = &rest[1..];
                break;
            }
            Some(b'\\') => {
                rest = &rest[rest.len().min(2)..];
                decoded += 1;
            }
            _ => break,
        }
    }
    let consumed = quoted.len() - rest.len();
    if consumed >= 1 << 24 || decoded >= 1 << 23 {
        return 0;
    }
    ((consumed as i64) << 23) | decoded as i64
}

fn string_text_len(bytes: &[u8]) -> usize {
    let mut offset = 0;
    #[cfg(target_arch = "x86_64")]
    while let Some(block) = bytes.get(offset..offset + 16) {
        // SAFETY: x86-64 provides SSE2 and block holds 16 bytes.
        let mask = unsafe { quote_or_escape_mask(block) };
        if mask != 0 {
            return offset + mask.trailing_zeros() as usize;
        }
        offset += 16;
    }
    offset
        + bytes[offset..]
            .iter()
            .take_while(|&&byte| byte != b'"' && byte != b'\\')
            .count()
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sse2")]
unsafe fn space_mask(block: &[u8]) -> u16 {
    use std::arch::x86_64::*;
    let bytes = unsafe { _mm_loadu_si128(block.as_ptr().cast()) };
    let space = _mm_cmpeq_epi8(bytes, _mm_set1_epi8(b' ' as i8));
    let tab = _mm_cmpeq_epi8(bytes, _mm_set1_epi8(b'\t' as i8));
    let cr = _mm_cmpeq_epi8(bytes, _mm_set1_epi8(b'\r' as i8));
    let lf = _mm_cmpeq_epi8(bytes, _mm_set1_epi8(b'\n' as i8));
    _mm_movemask_epi8(_mm_or_si128(_mm_or_si128(space, tab), _mm_or_si128(cr, lf))) as u16
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sse2")]
unsafe fn quote_or_escape_mask(block: &[u8]) -> u16 {
    use std::arch::x86_64::*;
    let bytes = unsafe { _mm_loadu_si128(block.as_ptr().cast()) };
    let quote = _mm_cmpeq_epi8(bytes, _mm_set1_epi8(b'"' as i8));
    let escape = _mm_cmpeq_epi8(bytes, _mm_set1_epi8(b'\\' as i8));
    _mm_movemask_epi8(_mm_or_si128(quote, escape)) as u16
}

/// Parse up to eight integer digits and optional fractional hundredths.
/// The low eight bits hold the consumed length, bit eight signals a decimal,
/// and the remaining bits contain its signed value. Zero requests the
/// caller's general parser for longer integers or unsupported starts.
pub(crate) fn fixed_number(bytes: &[u8], start: usize) -> i64 {
    let Some(tail) = bytes.get(start..) else {
        return 0;
    };
    let negative = tail.first() == Some(&b'-');
    let digits = &tail[usize::from(negative)..];
    let packed = crate::string_bytes::digit_chunk(digits, 8);
    let count = (packed & 15) as usize;
    if count == 0 || (count == 8 && digits.get(count).is_some_and(u8::is_ascii_digit)) {
        return 0;
    }
    let mut value = packed >> 4;
    let mut length = count + usize::from(negative);
    let decimal = digits.get(count) == Some(&b'.');
    if decimal {
        length += 1;
        value *= 100;
        let mut scale = 10;
        while let Some(digit) = tail.get(length).filter(|byte| byte.is_ascii_digit()) {
            value += i64::from(digit - b'0') * scale;
            scale /= 10;
            length += 1;
            // Leave unusually long fractions to the general parser.
            if length == 256 {
                return 0;
            }
        }
    }
    if negative {
        value = -value;
    }
    (value << 9) | (i64::from(decimal) << 8) | length as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_spaces_and_preserves_non_json_whitespace() {
        for count in 0..=80 {
            let mut text: Vec<_> = b" \t\r\n".iter().copied().cycle().take(count).collect();
            assert_eq!(next_token(&text, 0), ((count as i64) << 8) | 255);
            text.extend_from_slice(b"\x0b}");
            assert_eq!(next_token(&text, 0), ((count as i64) << 8) | 11);
        }
    }

    #[test]
    fn quoted_spans_cross_vector_edges_and_handle_truncated_escapes() {
        for prefix in 0..=40 {
            let text = format!("\"{}\\\"é\"!", "a".repeat(prefix));
            assert_eq!(
                quoted_span(text.as_bytes(), 0),
                (((text.len() - 1) as i64) << 23) | (prefix + 3) as i64
            );
        }
        assert_eq!(quoted_span(b"\"abcd\\", 0), (6 << 23) | 5);
        assert_eq!(quoted_span(b"null", 0), 0);
    }

    #[test]
    fn fixed_numbers_preserve_sign_scale_and_fallback() {
        for (text, value, decimal, length) in [
            ("42]", 42, false, 2),
            ("-42", -42, false, 3),
            ("12.3,", 1230, true, 4),
            ("-12.34567,", -1234, true, 9),
            ("99999999.99", 9999999999, true, 11),
            ("0.01", 1, true, 4),
        ] {
            let result = fixed_number(text.as_bytes(), 0);
            assert_eq!(
                (result >> 9, result & 256 != 0, result & 255),
                (value, decimal, length)
            );
        }
        assert_eq!(fixed_number(b"123456789", 0), 0);
        assert_eq!(fixed_number(b"-", 0), 0);
        assert_eq!(
            fixed_number(format!("1.{}", "0".repeat(256)).as_bytes(), 0),
            0
        );
    }
}
