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
    all_floats(slots).then_some(ptr)
}

fn all_floats(slots: &[Value]) -> bool {
    #[cfg(target_arch = "x86_64")]
    if slots.len() >= 32 && std::is_x86_feature_detected!("avx512f") {
        // SAFETY: this CPU and OS support AVX-512F. The SIMD loop reads
        // complete chunks of the supplied slice.
        return unsafe { wide::all_floats(slots) };
    }
    slots.iter().all(|value| value.as_float().is_some())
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
    apply(update);
    Value::bool(true)
}

fn apply(update: FloatUpdate) {
    let mut start = 0;
    #[cfg(target_arch = "x86_64")]
    if update.len >= 32 && std::is_x86_feature_detected!("avx512f") {
        // SAFETY: prepare verified both ranges, and feature detection
        // established that this host can execute the wide kernel.
        start = unsafe { wide::update(&update) };
    }
    for i in start..update.len {
        // SAFETY: prepare verified both live ranges and their float values.
        // Read both inputs before writing, including when the ranges alias.
        unsafe {
            let term = (*update.src.add(i)).as_float().unwrap() * update.scale;
            let old = (*update.dst.add(i)).as_float().unwrap();
            update
                .dst
                .add(i)
                .write(Value::from_bits(crate::value_layout::float_bits(
                    old + term,
                )));
        }
    }
}

/// Use the checked wide kernel when the host supports it. Native code can
/// fall back to its inline two-lane implementation on other hosts.
#[cfg(feature = "native-codegen")]
pub(crate) fn try_wide(callbacks: &dyn ActorVmCallbacks, args: &[Value]) -> Option<Value> {
    if !cfg!(target_arch = "x86_64") {
        return None;
    }
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx512f") {
        return Some(match prepare(callbacks, args) {
            Some(update) => {
                apply(update);
                Value::bool(true)
            }
            None => Value::bool(false),
        });
    }
    None
}

struct MatrixUpdate {
    dst: *mut Value,
    left: *const Value,
    right: *const Value,
    rows: usize,
    inner: usize,
    cols: usize,
}

/// Accumulate a row-major matrix product into a distinct destination.
/// Tiling preserves the reduction order of each output element.
pub(crate) fn matmul_add(callbacks: &dyn ActorVmCallbacks, args: &[Value]) -> Value {
    fn prepare(callbacks: &dyn ActorVmCallbacks, args: &[Value]) -> Option<MatrixUpdate> {
        let [dst, left, right, rows, inner, cols, ..] = *args else {
            return None;
        };
        let rows = usize::try_from(rows.as_int()?).ok()?;
        let inner = usize::try_from(inner.as_int()?).ok()?;
        let cols = usize::try_from(cols.as_int()?).ok()?;
        let dst_count = rows.checked_mul(cols)?;
        let left_count = rows.checked_mul(inner)?;
        let right_count = inner.checked_mul(cols)?;
        let zero = Value::int(0);
        let dst = checked_span(callbacks, dst, zero, dst_count, true)?;
        let left = checked_span(callbacks, left, zero, left_count, false)?;
        let right = checked_span(callbacks, right, zero, right_count, false)?;
        let dst_span = span(dst, dst_count)?;
        for (input, count) in [(left, left_count), (right, right_count)] {
            let input = span(input, count)?;
            if !dst_span.is_empty()
                && !input.is_empty()
                && dst_span.start < input.end
                && input.start < dst_span.end
            {
                return None;
            }
        }
        Some(MatrixUpdate {
            dst,
            left,
            right,
            rows,
            inner,
            cols,
        })
    }

    let Some(update) = prepare(callbacks, args) else {
        return Value::bool(false);
    };
    apply_matrix(&update);
    Value::bool(true)
}

fn span(ptr: *const Value, len: usize) -> Option<std::ops::Range<usize>> {
    let start = ptr as usize;
    Some(start..start.checked_add(len.checked_mul(std::mem::size_of::<Value>())?)?)
}

fn apply_matrix(update: &MatrixUpdate) {
    if update.rows == 0 || update.inner == 0 || update.cols == 0 {
        return;
    }
    let (tiled_rows, tiled_cols) = matrix_tiles(update);
    for i in 0..update.rows {
        let first_col = if i < tiled_rows { tiled_cols } else { 0 };
        if first_col == update.cols {
            continue;
        }
        for k in 0..update.inner {
            // SAFETY: matmul_add validated the spans and kept their
            // allocations alive for the whole update.
            unsafe {
                let a = f64::from_bits((*update.left.add(i * update.inner + k)).as_raw());
                for j in first_col..update.cols {
                    let b = f64::from_bits((*update.right.add(k * update.cols + j)).as_raw());
                    let cell = update.dst.add(i * update.cols + j);
                    let c = f64::from_bits((*cell).as_raw());
                    let result = crate::value_layout::float_bits(c + a * b);
                    cell.write(Value::from_bits(result));
                }
            }
        }
    }
}

fn matrix_tiles(update: &MatrixUpdate) -> (usize, usize) {
    #[cfg(target_arch = "x86_64")]
    if update.rows >= 4 && update.cols >= 32 && std::is_x86_feature_detected!("avx512f") {
        // SAFETY: the CPU supports AVX-512F and the prepared ranges are valid.
        return unsafe { wide::matmul(update) };
    }
    let _ = update;
    (0, 0)
}

#[cfg(target_arch = "x86_64")]
mod wide {
    use super::{FloatUpdate, MatrixUpdate, Value};
    use crate::value_layout::CANONICAL_NAN_BITS;
    use std::arch::x86_64::*;

    #[target_feature(enable = "avx512f")]
    pub(super) unsafe fn all_floats(slots: &[Value]) -> bool {
        let magnitude_mask = _mm512_set1_epi64(i64::MAX);
        let infinity = _mm512_set1_epi64(f64::INFINITY.to_bits() as i64);
        let canonical_nan = _mm512_set1_epi64(CANONICAL_NAN_BITS as i64);
        let chunks = slots.chunks_exact(8);
        let remainder = chunks.remainder();
        for chunk in chunks {
            let bits = unsafe { _mm512_loadu_si512(chunk.as_ptr().cast()) };
            let magnitude = _mm512_and_si512(bits, magnitude_mask);
            let nan = _mm512_cmpgt_epi64_mask(magnitude, infinity);
            let canonical = _mm512_cmpeq_epi64_mask(bits, canonical_nan);
            if nan & !canonical != 0 {
                return false;
            }
        }
        remainder.iter().all(|value| value.as_float().is_some())
    }

    #[target_feature(enable = "avx512f")]
    pub(super) unsafe fn update(update: &FloatUpdate) -> usize {
        let scale = _mm512_set1_pd(update.scale);
        let canonical_nan = _mm512_castsi512_pd(_mm512_set1_epi64(CANONICAL_NAN_BITS as i64));
        let wide_len = update.len & !7;
        for i in (0..wide_len).step_by(8) {
            // Read both validated ranges before writing, including exact aliasing.
            unsafe {
                let src = _mm512_loadu_pd(update.src.add(i).cast());
                let dst = update.dst.add(i).cast::<f64>();
                let old = _mm512_loadu_pd(dst);
                let sum = _mm512_add_pd(old, _mm512_mul_pd(src, scale));
                let nan = _mm512_cmp_pd_mask::<_CMP_UNORD_Q>(sum, sum);
                let boxed = _mm512_mask_mov_pd(sum, nan, canonical_nan);
                _mm512_storeu_pd(dst, boxed);
            }
        }
        wide_len
    }

    #[target_feature(enable = "avx512f")]
    pub(super) unsafe fn matmul(matrix: &MatrixUpdate) -> (usize, usize) {
        const ROWS: usize = 4;
        const COLS: usize = 32;
        const LANES: usize = 8;
        const VECTORS: usize = COLS / LANES;
        let rows = matrix.rows / ROWS * ROWS;
        let cols = matrix.cols / COLS * COLS;
        let mut panel = vec![0.0_f64; matrix.inner * COLS];
        let canonical_nan = _mm512_castsi512_pd(_mm512_set1_epi64(CANONICAL_NAN_BITS as i64));

        // Pack each right-hand panel once and reuse it across output rows.
        // Complete tiles hold their accumulators in registers across k.
        unsafe {
            for j in (0..cols).step_by(COLS) {
                for k in 0..matrix.inner {
                    std::ptr::copy_nonoverlapping(
                        matrix.right.add(k * matrix.cols + j).cast::<f64>(),
                        panel.as_mut_ptr().add(k * COLS),
                        COLS,
                    );
                }
                for i in (0..rows).step_by(ROWS) {
                    let dest: [*mut f64; ROWS] = std::array::from_fn(|row| {
                        matrix.dst.add((i + row) * matrix.cols + j).cast()
                    });
                    let left: [*const f64; ROWS] =
                        std::array::from_fn(|row| matrix.left.add((i + row) * matrix.inner).cast());
                    let mut tile: [[__m512d; VECTORS]; ROWS] = std::array::from_fn(|row| {
                        std::array::from_fn(|vec| _mm512_loadu_pd(dest[row].add(vec * LANES)))
                    });
                    for k in 0..matrix.inner {
                        let b = panel.as_ptr().add(k * COLS);
                        let rhs: [__m512d; VECTORS] =
                            std::array::from_fn(|vec| _mm512_loadu_pd(b.add(vec * LANES)));
                        for row in 0..ROWS {
                            let a = _mm512_set1_pd(*left[row].add(k));
                            for v in 0..VECTORS {
                                tile[row][v] =
                                    _mm512_add_pd(tile[row][v], _mm512_mul_pd(a, rhs[v]));
                            }
                        }
                    }
                    for row in 0..ROWS {
                        for v in 0..VECTORS {
                            let sum = tile[row][v];
                            let nan = _mm512_cmp_pd_mask::<_CMP_UNORD_Q>(sum, sum);
                            let boxed = _mm512_mask_mov_pd(sum, nan, canonical_nan);
                            _mm512_storeu_pd(dest[row].add(v * LANES), boxed);
                        }
                    }
                }
            }
        }
        (rows, cols)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value_layout::CANONICAL_NAN_BITS;

    #[test]
    fn float_span_validation_and_update_cover_multiple_vectors_and_tail() {
        let mut source = vec![Value::float(3.0); 65];
        source[63] = Value::nil();
        assert!(!all_floats(&source));
        source[63] = Value::float(f64::INFINITY);
        assert!(all_floats(&source));

        let mut dest = vec![Value::float(-1.0); 65];
        dest[63] = Value::float(f64::NEG_INFINITY);
        apply(FloatUpdate {
            src: source.as_ptr(),
            dst: dest.as_mut_ptr(),
            len: dest.len(),
            scale: 2.0,
        });
        assert_eq!(dest[0].as_float(), Some(5.0));
        assert_eq!(dest[63].as_raw(), CANONICAL_NAN_BITS);
        assert_eq!(dest[64].as_float(), Some(5.0));
        assert!(all_floats(&dest));
    }

    #[test]
    fn tiled_matrix_update_matches_ordered_scalar_with_row_and_column_tails() {
        let (rows, inner, cols) = (5, 7, 35);
        let left: Vec<_> = (0..rows * inner)
            .map(|i| Value::float(i as f64 * 0.25 - 2.0))
            .collect();
        let right: Vec<_> = (0..inner * cols)
            .map(|i| Value::float(i as f64 * 0.125 - 3.0))
            .collect();
        let mut dest = vec![Value::float(0.5); rows * cols];
        apply_matrix(&MatrixUpdate {
            dst: dest.as_mut_ptr(),
            left: left.as_ptr(),
            right: right.as_ptr(),
            rows,
            inner,
            cols,
        });
        for i in 0..rows {
            for j in 0..cols {
                let expected = (0..inner).fold(0.5, |c, k| {
                    let a = left[i * inner + k].as_float().unwrap();
                    let b = right[k * cols + j].as_float().unwrap();
                    c + a * b
                });
                assert_eq!(dest[i * cols + j].as_float(), Some(expected));
            }
        }
    }
}
