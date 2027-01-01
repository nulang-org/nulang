//! Integer semantics shared by every execution backend.
//!
//! The bytecode VM, JIT helpers, native backend, WASM host and Core VM all call
//! these functions, so an operation that cannot produce an `Int` faults
//! identically everywhere instead of wrapping or yielding `nil` at type `Int`.
//!
//! `Int` is specified as 64-bit but the value encoding holds 48. Until the
//! encoding widens, results outside that range are faults, never wrapped.

use crate::value_layout::{int48_in_range, INT48_MAX, INT48_MIN};

pub type IntResult = Result<i64, String>;

pub fn overflow_message(op: &str, a: i64, b: i64) -> String {
    format!(
        "integer overflow: `{op}` on {a} and {b} exceeds the 48-bit range \
         [{INT48_MIN}, {INT48_MAX}] supported by the VM encoding \
         (spec: Int is i64; wider encoding is a known limitation)"
    )
}

pub fn index_message(idx: i64, len: i64) -> String {
    format!("index out of bounds: index {idx}, length {len}")
}

#[inline]
fn ranged(op: &str, a: i64, b: i64, result: Option<i64>) -> IntResult {
    match result {
        Some(n) if int48_in_range(n) => Ok(n),
        _ => Err(overflow_message(op, a, b)),
    }
}

#[inline]
pub fn add(a: i64, b: i64) -> IntResult {
    ranged("+", a, b, a.checked_add(b))
}

#[inline]
pub fn sub(a: i64, b: i64) -> IntResult {
    ranged("-", a, b, a.checked_sub(b))
}

#[inline]
pub fn mul(a: i64, b: i64) -> IntResult {
    ranged("*", a, b, a.checked_mul(b))
}

#[inline]
pub fn div(a: i64, b: i64) -> IntResult {
    if b == 0 {
        return Err(format!("division by zero: {a} / 0"));
    }
    ranged("/", a, b, a.checked_div(b))
}

#[inline]
pub fn rem(a: i64, b: i64) -> IntResult {
    if b == 0 {
        return Err(format!("division by zero: {a} % 0"));
    }
    ranged("%", a, b, a.checked_rem(b))
}

/// Integer power. `0 ** 0` is 1; a negative exponent has no `Int` result.
pub fn pow(a: i64, b: i64) -> IntResult {
    if b < 0 {
        return Err(format!("negative exponent: {a} ** {b} is not an Int"));
    }
    let mut result = 1i64;
    let mut base = Some(a);
    let mut exp = b;
    while exp > 0 {
        if exp & 1 != 0 {
            result = ranged("**", a, b, base.and_then(|x| result.checked_mul(x)))?;
        }
        exp >>= 1;
        if exp > 0 {
            base = base.and_then(|x| x.checked_mul(x));
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_inside_the_range_are_exact() {
        assert_eq!(add(INT48_MAX, 0), Ok(INT48_MAX));
        assert_eq!(sub(INT48_MIN, 0), Ok(INT48_MIN));
        assert_eq!(mul(1 << 23, 1 << 23), Ok(1 << 46));
        assert_eq!(div(-7, 2), Ok(-3));
        assert_eq!(rem(-7, 2), Ok(-1));
        assert_eq!(pow(2, 46), Ok(1 << 46));
        assert_eq!(pow(0, 0), Ok(1));
        assert_eq!(pow(1, i64::MAX), Ok(1));
        assert_eq!(pow(-1, 3), Ok(-1));
    }

    #[test]
    fn unrepresentable_results_fault() {
        assert!(add(INT48_MAX, 1).is_err());
        assert!(sub(INT48_MIN, 1).is_err());
        assert!(mul(INT48_MAX, INT48_MAX).is_err());
        assert!(div(INT48_MIN, -1).is_err());
        assert!(div(1, 0).is_err());
        assert!(rem(1, 0).is_err());
        assert!(pow(2, 47).is_err());
        assert!(pow(10, 100).is_err());
        assert!(pow(2, -1).is_err());
    }
}
