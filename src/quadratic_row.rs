//! Row-wise escape-time iteration for z <- z² + c.

use crate::runtime::heap::ActorHeap;
use crate::value_layout::INT48_MAX;
use crate::vm::{ActorVmCallbacks, Value};

struct Row {
    width: usize,
    origin: f64,
    spacing: f64,
    imaginary: f64,
    radius_squared: f64,
    limit: i64,
}

pub(crate) fn perform(callbacks: &mut dyn ActorVmCallbacks, args: &[Value]) -> Value {
    let mut run = || -> Option<Value> {
        let [dst, offset, width, origin, spacing, imaginary, radius_squared, limit, ..] = *args
        else {
            return None;
        };
        let width = usize::try_from(width.as_int()?).ok()?;
        let offset = usize::try_from(offset.as_int()?).ok()?;
        let limit = limit.as_int()?;
        if limit < 0 || (width as i64).checked_mul(limit)? > INT48_MAX {
            return None;
        }
        let row = Row {
            width,
            origin: origin.as_float()?,
            spacing: spacing.as_float()?,
            imaginary: imaginary.as_float()?,
            radius_squared: radius_squared.as_float()?,
            limit,
        };
        let dst = dst.as_ptr().filter(|ptr| !ptr.is_null())?;
        let end = offset.checked_add(width.div_ceil(8))?;
        if end > callbacks.array_len(dst)? {
            return None;
        }
        // SAFETY: array_len checked the live array. Restrict mutation to the
        // current actor and reject slots that would need reference barriers.
        let owner = unsafe { (*ActorHeap::header_of(dst)).actor_id };
        if owner != callbacks.current_actor_id().unwrap_or(0) {
            return None;
        }
        let dst = unsafe { dst.cast::<Value>().add(offset) };
        let output = unsafe { std::slice::from_raw_parts_mut(dst, end - offset) };
        if !output.iter().all(|value| value.as_int().is_some()) {
            return None;
        }
        let stats = crate::vm::new_filled_array(callbacks, &[Value::int(2), Value::int(0)]);
        let stats_ptr = stats.as_ptr()?;
        let (inside, iterations) = render(&row, output);
        // SAFETY: new_filled_array supplied two fresh, inline Int slots.
        unsafe {
            stats_ptr
                .cast::<[Value; 2]>()
                .write([Value::int(inside), Value::int(iterations)]);
        }
        Some(stats)
    };
    run().unwrap_or_else(Value::nil)
}

fn render(row: &Row, output: &mut [Value]) -> (i64, i64) {
    #[cfg(target_arch = "x86_64")]
    if row.width >= 16 && std::is_x86_feature_detected!("avx512f") {
        // SAFETY: AVX-512 is available and output has ceil(width / 8) slots.
        return unsafe { wide::render(row, output) };
    }
    scalar(row, 0, output)
}

fn scalar(row: &Row, start: usize, output: &mut [Value]) -> (i64, i64) {
    let mut inside = 0;
    let mut iterations = 0;
    for (group, byte) in output.iter_mut().enumerate() {
        let first = start + group * 8;
        let mut mask = 0;
        for (lane, x) in (first..row.width.min(first + 8)).enumerate() {
            let real = x as f64 * row.spacing + row.origin;
            let (mut zr, mut zi) = (0.0, 0.0);
            let mut iter = 0;
            while iter < row.limit {
                let rr = zr * zr;
                let ii = zi * zi;
                if rr + ii > row.radius_squared {
                    break;
                }
                zi = (2.0 * zr) * zi + row.imaginary;
                zr = (rr - ii) + real;
                iter += 1;
            }
            iterations += iter;
            if iter == row.limit {
                mask |= 128 >> lane;
                inside += 1;
            }
        }
        *byte = Value::int(mask);
    }
    (inside, iterations)
}

#[cfg(target_arch = "x86_64")]
mod wide {
    use super::{scalar, Row, Value};
    use std::arch::x86_64::*;

    struct Orbit {
        real: __m512d,
        zr: __m512d,
        zi: __m512d,
        active: __mmask8,
        counts: __m512i,
    }

    impl Orbit {
        #[inline]
        #[target_feature(enable = "avx512f")]
        fn new(real: __m512d, limit: i64) -> Self {
            Self {
                real,
                zr: _mm512_setzero_pd(),
                zi: _mm512_setzero_pd(),
                active: u8::MAX,
                counts: _mm512_set1_epi64(limit),
            }
        }

        #[inline]
        #[target_feature(enable = "avx512f")]
        fn step(&mut self, imaginary: __m512d, radius: __m512d, iter: i64) {
            let rr = _mm512_mul_pd(self.zr, self.zr);
            let ii = _mm512_mul_pd(self.zi, self.zi);
            let magnitude = _mm512_add_pd(rr, ii);
            let escaped = self.active & _mm512_cmp_pd_mask::<_CMP_GT_OQ>(magnitude, radius);
            self.counts = _mm512_mask_set1_epi64(self.counts, escaped, iter);
            self.active &= !escaped;
            let twice = _mm512_add_pd(self.zr, self.zr);
            self.zi = _mm512_add_pd(_mm512_mul_pd(twice, self.zi), imaginary);
            self.zr = _mm512_add_pd(_mm512_sub_pd(rr, ii), self.real);
        }
    }

    #[target_feature(enable = "avx512f")]
    pub(super) fn render(row: &Row, output: &mut [Value]) -> (i64, i64) {
        let offsets = _mm512_setr_pd(0., 1., 2., 3., 4., 5., 6., 7.);
        let spacing = _mm512_set1_pd(row.spacing);
        let origin = _mm512_set1_pd(row.origin);
        let radius = _mm512_set1_pd(row.radius_squared);
        let imaginary = _mm512_set1_pd(row.imaginary);
        let (mut inside, mut iterations) = (0, 0);
        let groups = row.width / 16;
        for (i, bytes) in output[..groups * 2].chunks_exact_mut(2).enumerate() {
            let start = (i * 16) as f64;
            let real0 = _mm512_add_pd(
                _mm512_mul_pd(_mm512_add_pd(_mm512_set1_pd(start), offsets), spacing),
                origin,
            );
            let real1 = _mm512_add_pd(
                _mm512_mul_pd(_mm512_add_pd(_mm512_set1_pd(start + 8.0), offsets), spacing),
                origin,
            );
            let mut lo = Orbit::new(real0, row.limit);
            let mut hi = Orbit::new(real1, row.limit);
            for iter in 0..row.limit {
                lo.step(imaginary, radius, iter);
                hi.step(imaginary, radius, iter);
                if lo.active | hi.active == 0 {
                    break;
                }
            }
            inside += i64::from(lo.active.count_ones() + hi.active.count_ones());
            iterations += _mm512_reduce_add_epi64(_mm512_add_epi64(lo.counts, hi.counts));
            bytes[0] = Value::int(lo.active.reverse_bits().into());
            bytes[1] = Value::int(hi.active.reverse_bits().into());
        }
        let (tail_inside, tail_iterations) = scalar(row, groups * 16, &mut output[groups * 2..]);
        (inside + tail_inside, iterations + tail_iterations)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_rows_match_reference_bytes_and_first_escape_counts() {
        for width in [0, 1, 7, 8, 15, 16, 19, 32, 153] {
            for (imaginary, limit) in [(0.0, 0), (-0.8, 28), (0.13, 256)] {
                let row = Row {
                    width,
                    origin: -2.5,
                    spacing: 0.032,
                    imaginary,
                    radius_squared: 4.0,
                    limit,
                };
                let mut expected = vec![Value::int(0); width.div_ceil(8)];
                let mut actual = expected.clone();
                assert_eq!(render(&row, &mut actual), scalar(&row, 0, &mut expected));
                assert!(actual
                    .iter()
                    .zip(&expected)
                    .all(|(a, b)| a.as_raw() == b.as_raw()));
            }
        }
    }
}
