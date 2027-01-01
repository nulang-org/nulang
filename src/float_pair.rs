//! Two-lane floating-point primitives and their portable boxed implementation.

use crate::runtime::heap::{ActorHeap, TypeTag};
use crate::value_layout::float_bits;
use crate::vm::{ActorVmCallbacks, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Operation {
    Pack,
    Add,
    Subtract,
    Multiply,
    GreaterMask,
}

impl Operation {
    pub(crate) fn from_effect(effect: &str, op: &str) -> Option<Self> {
        if effect != "Float" {
            return None;
        }
        match op {
            "pair" => Some(Self::Pack),
            "pair_add" => Some(Self::Add),
            "pair_sub" => Some(Self::Subtract),
            "pair_mul" => Some(Self::Multiply),
            "pair_gt_mask" => Some(Self::GreaterMask),
            _ => None,
        }
    }

    #[cfg(feature = "native-codegen")]
    pub(crate) fn returns_pair(self) -> bool {
        self != Self::GreaterMask
    }
}

fn pair_values(value: Value) -> Option<[f64; 2]> {
    let ptr = value.as_ptr()?;
    if ptr.is_null() {
        return None;
    }
    // SAFETY: a heap Value names a live allocation. Check the tag and
    // payload length before reading its two boxed float fields.
    unsafe {
        let header = &*ActorHeap::header_of(ptr);
        if header.type_tag != TypeTag::Tuple || header.payload_size != size_of::<[Value; 2]>() {
            return None;
        }
        let [first, second] = ptr.cast::<[Value; 2]>().read();
        Some([first.as_float()?, second.as_float()?])
    }
}

pub(crate) fn perform(
    callbacks: &mut dyn ActorVmCallbacks,
    effect: &str,
    op: Option<&str>,
    args: &[Value],
) -> Option<Value> {
    let operation = Operation::from_effect(effect, op?)?;
    Some(evaluate(callbacks, operation, args).unwrap_or_else(Value::nil))
}

fn evaluate(
    callbacks: &mut dyn ActorVmCallbacks,
    operation: Operation,
    args: &[Value],
) -> Option<Value> {
    let [a, b, ..] = *args else {
        return None;
    };
    let lanes = if operation == Operation::Pack {
        [a.as_float().unwrap_or(0.0), b.as_float().unwrap_or(0.0)]
    } else {
        let a = pair_values(a)?;
        let b = pair_values(b)?;
        match operation {
            Operation::Pack => unreachable!(),
            Operation::Add => [a[0] + b[0], a[1] + b[1]],
            Operation::Subtract => [a[0] - b[0], a[1] - b[1]],
            Operation::Multiply => [a[0] * b[0], a[1] * b[1]],
            Operation::GreaterMask => {
                return Some(Value::int(
                    i64::from(a[0] > b[0]) | (i64::from(a[1] > b[1]) << 1),
                ));
            }
        }
    };
    let (ptr, result) = callbacks.alloc_value(size_of::<[Value; 2]>(), TypeTag::Tuple)?;
    let fields = lanes.map(|lane| Value::float(f64::from_bits(float_bits(lane))));
    // SAFETY: the callback allocated a fresh tuple with room for both fields.
    // Float values are inline and require no reference-counting barrier.
    unsafe { ptr.cast::<[Value; 2]>().write(fields) };
    Some(result)
}
