//! Native SSA lowering for pairs that stay within a compiled function.

use std::collections::HashSet;

use cranelift::prelude::*;

use crate::float_pair::Operation;
use crate::mir::{self, LocalId, RValue, Stmt, Terminator};
use crate::type_metadata::{KnownType, TypeMetadata};
use crate::value_layout::CANONICAL_NAN_BITS;

pub(super) fn builtin(op: &RValue) -> Option<(Operation, &[LocalId])> {
    match op {
        RValue::Perform {
            effect,
            op,
            args,
            resolved_handler: None,
        } if args.len() == 2 => Some((Operation::from_effect(effect, op)?, args)),
        _ => None,
    }
}

/// Prove that pair locals have no boxed users or incoming boxed definitions.
/// Copies, including loop-carried assignments, use the same representation.
/// A function that needs a pair at an ABI or heap boundary keeps boxed pairs.
pub(super) fn unboxed_locals(func: &mir::Function) -> HashSet<u32> {
    if !func.handler_tables.is_empty() {
        return HashSet::new();
    }
    let mut pairs = HashSet::new();

    let statements = || func.blocks.iter().flat_map(|block| &block.stmts);
    for stmt in statements() {
        if let Stmt::Assign { dst, op } = stmt {
            if let Some((operation, args)) = builtin(op) {
                if operation.returns_pair() {
                    pairs.insert(*dst);
                }
                if operation != Operation::Pack {
                    pairs.extend(args);
                }
            }
        }
    }
    if pairs.is_empty() {
        return HashSet::new();
    }

    loop {
        let before = pairs.len();
        for stmt in statements() {
            if let Stmt::Assign {
                dst,
                op: RValue::Load(src),
            } = stmt
            {
                if pairs.contains(dst) || pairs.contains(src) {
                    pairs.insert(*dst);
                    pairs.insert(*src);
                }
            }
        }
        if pairs.len() == before {
            break;
        }
    }

    let boxed = |id: &LocalId| !pairs.contains(id);
    let compatible = |stmt: &Stmt| match stmt {
        Stmt::Assign { dst, op } => {
            if let Some((operation, args)) = builtin(op) {
                pairs.contains(dst) == operation.returns_pair()
                    && args
                        .iter()
                        .all(|id| boxed(id) == (operation == Operation::Pack))
            } else if let RValue::Load(src) = op {
                boxed(dst) == boxed(src)
            } else {
                boxed(dst) && super::codegen::stmt_rvalue_uses(op).iter().all(boxed)
            }
        }
        Stmt::StoreFieldNamed { obj, src, .. } => boxed(obj) && boxed(src),
        Stmt::ArrayStore { arr, idx, src } => boxed(arr) && boxed(idx) && boxed(src),
        Stmt::StateSet { src, .. } => boxed(src),
        Stmt::Emit { args, .. } => args.iter().all(boxed),
        Stmt::EnterHandle { .. } | Stmt::PopHandler | Stmt::ParallelMarker { .. } => true,
    };
    if !func.params.iter().chain(&func.captures).all(boxed)
        || !statements().all(compatible)
        || !func.blocks.iter().all(|block| match &block.terminator {
            Terminator::Return(Some(id)) | Terminator::Resume(id) => boxed(id),
            Terminator::Branch { cond, .. } => boxed(cond),
            _ => true,
        })
    {
        return HashSet::new();
    }

    pairs
        .into_iter()
        .map(|id| mir::FunctionBuilder::LOCAL_BASE + id.0)
        .collect()
}

/// A native mask always yields an Int. Preserve generic comparisons for any
/// variable that can also receive a boxed value from another definition.
pub(super) fn mark_known_masks(func: &mir::Function, types: &mut TypeMetadata) {
    let mut masks = HashSet::new();
    let mut other_defs: HashSet<_> = func.params.iter().chain(&func.captures).copied().collect();
    for stmt in func.blocks.iter().flat_map(|block| &block.stmts) {
        if let Stmt::Assign { dst, op } = stmt {
            if matches!(builtin(op), Some((Operation::GreaterMask, _))) {
                masks.insert(*dst);
            } else {
                other_defs.insert(*dst);
            }
        }
    }
    for id in masks.difference(&other_defs) {
        types.set_type(
            (mir::FunctionBuilder::LOCAL_BASE + id.0) as usize,
            KnownType::Int,
        );
    }
}

/// Match Value::as_float's zero fallback without calling out of native code.
/// The only NaN that can be a boxed Float is the canonical representation.
pub(super) fn unbox_float_or(builder: &mut FunctionBuilder, bits: Value, fallback: f64) -> Value {
    let magnitude = builder.ins().band_imm(bits, i64::MAX);
    let finite_or_inf = builder.ins().icmp_imm(
        IntCC::UnsignedLessThanOrEqual,
        magnitude,
        f64::INFINITY.to_bits() as i64,
    );
    let canonical_nan = builder
        .ins()
        .icmp_imm(IntCC::Equal, bits, CANONICAL_NAN_BITS as i64);
    let is_float = builder.ins().bor(finite_or_inf, canonical_nan);
    let fallback = builder.ins().iconst(types::I64, fallback.to_bits() as i64);
    let value = builder.ins().select(is_float, bits, fallback);
    builder.ins().bitcast(types::F64, MemFlags::new(), value)
}

pub(super) fn emit(
    builder: &mut FunctionBuilder,
    operation: Operation,
    a: Value,
    b: Value,
) -> Value {
    match operation {
        Operation::Pack => {
            let a = unbox_float_or(builder, a, 0.0);
            let b = unbox_float_or(builder, b, 0.0);
            let pair = builder.ins().splat(types::F64X2, a);
            builder.ins().insertlane(pair, b, 1)
        }
        Operation::Add => builder.ins().fadd(a, b),
        Operation::Subtract => builder.ins().fsub(a, b),
        Operation::Multiply => builder.ins().fmul(a, b),
        Operation::GreaterMask => {
            let mask = builder.ins().fcmp(FloatCC::GreaterThan, a, b);
            let bits = builder.ins().vhigh_bits(types::I32, mask);
            let widened = builder.ins().uextend(types::I64, bits);
            crate::cranelift_utils::emit_tag_int(builder, widened)
        }
    }
}
