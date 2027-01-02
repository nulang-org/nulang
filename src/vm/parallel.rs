//! Scoped execution for bytecode that only touches isolated scalar registers.

use super::{Frame, Value, VM};
use crate::bytecode::{CodeModule, Constant, Instruction, OpCode, ParallelRegion};
use crate::types::NuResult;
use std::ops::Range;
use std::sync::atomic::{
    AtomicUsize,
    Ordering::{AcqRel, Acquire, Relaxed},
};

/// Read and written registers for the subset of opcodes safe to run in a
/// private scalar frame. Every writer in this subset has one destination.
fn access(
    instruction: Instruction,
    constants: &[Constant],
) -> Option<([Option<u8>; 2], Option<u8>)> {
    use OpCode::*;
    let Instruction {
        opcode,
        op1,
        op2,
        op3,
    } = instruction;
    let info = match opcode {
        Const0 | Const1 | Const2 | ConstM1 => ([None, None], Some(op1)),
        ConstU => {
            match constants.get(instruction.imm16() as usize)? {
                Constant::Int(_)
                | Constant::Float(_)
                | Constant::Bool(_)
                | Constant::Nil
                | Constant::Unit => {}
                _ => return None,
            }
            ([None, None], Some(op3))
        }
        IAdd | ISub | IMul | IDiv | IMod | IPow | Xor | Shl | Shr | BitAnd | BitOr | FAdd
        | FSub | FMul | FDiv | FMod | FPow | ICmpEq | ICmpLt | ICmpGt | ICmpLe | ICmpGe
        | FCmpEq | FCmpLt | FCmpGt | And | Or => ([Some(op1), Some(op2)], Some(op3)),
        Load | Store | Move | Dup | INeg | FNeg | IToF | FToI | Not => {
            ([Some(op1), None], Some(op2))
        }
        IInc | IDec | Drop => ([Some(op1), None], Some(op1)),
        JmpT | JmpF => ([Some(op1), None], None),
        Panic => ([Some(0), None], None),
        Nop | Jmp => ([None, None], None),
        _ => return None,
    };
    Some(info)
}

fn is_scalar(value: Value) -> bool {
    value.is_int() || value.is_float() || value.is_bool() || value.is_nil() || value.is_unit()
}

struct BranchPlan {
    range: Range<usize>,
    destinations: Vec<Option<u8>>,
}

/// Analyze the final instructions rather than trusting metadata or inferred
/// types. A branch only jumps within its slice or to its end, and cannot read
/// a register written by an earlier sibling. Pass only scalar values into
/// worker threads, even when the parent frame contains actor or heap values.
fn prepare(
    module: &CodeModule,
    region: &ParallelRegion,
    parent: &[Value; 256],
) -> Option<(Vec<BranchPlan>, [Value; 256])> {
    let ranges: Vec<_> = region
        .boundaries
        .windows(2)
        .map(|pair| pair[0]..pair[1])
        .collect();
    if ranges.iter().filter(|range| !range.is_empty()).count() < 2 {
        return None;
    }

    let mut plans = Vec::with_capacity(ranges.len());
    let mut previous_writes = [false; 256];
    let mut snapshot = [Value::nil(); 256];
    for range in ranges {
        let code = module.instructions.get(range.clone())?;
        let mut destinations = Vec::with_capacity(code.len());
        let mut writes = [false; 256];
        for (offset, &instruction) in code.iter().enumerate() {
            let pc = range.start + offset;
            let displacement = match instruction.opcode {
                OpCode::Jmp => Some(instruction.simm16()),
                OpCode::JmpT | OpCode::JmpF => Some(instruction.offset16()),
                _ => None,
            };
            if let Some(displacement) = displacement {
                let target = pc.checked_add_signed(displacement as isize)?;
                if target < range.start || target > range.end {
                    return None;
                }
            }
            let (reads, write) = access(instruction, &module.constants)?;
            destinations.push(write);
            for reg in reads.into_iter().flatten().map(usize::from) {
                if previous_writes[reg] || !is_scalar(parent[reg]) {
                    return None;
                }
                snapshot[reg] = parent[reg];
            }
            if let Some(reg) = write.map(usize::from) {
                // In particular, a worker must never run a Drop against a
                // parent-owned pointer or overwrite one in the result merge.
                if !is_scalar(parent[reg]) {
                    return None;
                }
                snapshot[reg] = parent[reg];
                writes[reg] = true;
            }
        }
        for (previous, written) in previous_writes.iter_mut().zip(writes) {
            *previous |= written;
        }
        plans.push(BranchPlan {
            range,
            destinations,
        });
    }
    Some((plans, snapshot))
}

struct BranchRun {
    result: NuResult<()>,
    frame: Frame,
    written: [bool; 256],
    steps: usize,
}

enum BranchOutcome {
    Finished(Box<BranchRun>),
    RetrySequential,
}

fn run_branch(
    module: &CodeModule,
    branch: &BranchPlan,
    snapshot: &[Value; 256],
    budget: usize,
    cancelled: impl Fn() -> bool,
) -> Option<BranchOutcome> {
    let mut vm = VM::new_without_jit();
    // The shared instructions stay borrowed. The worker VM uses the same
    // opcode implementation with a private frame and constant pool.
    let mut local = CodeModule::new(&module.name);
    local.constants = module.constants.clone();
    vm.modules.push(local);
    let mut frame = Frame::new(None, 0);
    frame.pc = branch.range.start;
    frame.regs = *snapshot;
    vm.frames.push(frame);
    vm.current_frame_idx = Some(0);

    let mut written = [false; 256];
    let mut steps = 0;
    let result = loop {
        let pc = vm.frames[0].pc;
        if pc == branch.range.end {
            break Ok(());
        }
        if cancelled() {
            return None;
        }
        if steps == budget {
            return Some(BranchOutcome::RetrySequential);
        }
        steps += 1;
        let instruction = module.instructions[pc];
        let result = vm.execute_instruction(0, instruction);
        if result.is_err() {
            break result;
        }
        if let Some(reg) = branch.destinations[pc - branch.range.start].map(usize::from) {
            if !is_scalar(vm.frames[0].regs[reg]) {
                return Some(BranchOutcome::RetrySequential);
            }
            written[reg] = true;
        }
    };
    Some(BranchOutcome::Finished(Box::new(BranchRun {
        frame: vm.frames.pop().unwrap(),
        result,
        written,
        steps,
    })))
}

/// Two scoped workers, one on the calling thread. Stop starting later work
/// after a failure and let running branches observe the same cutoff. Earlier
/// branches finish, so a later failure cannot hide an earlier one.
fn schedule<T: Send>(
    count: usize,
    run: impl Fn(usize, &AtomicUsize) -> Option<T> + Sync,
    failed: impl Fn(&T) -> bool + Sync,
) -> Option<Vec<(usize, T)>> {
    let next = AtomicUsize::new(0);
    let cutoff = AtomicUsize::new(count);
    let work = || {
        let mut outcomes = Vec::new();
        loop {
            let index = next.fetch_add(1, Relaxed);
            if index >= cutoff.load(Acquire) {
                break;
            }
            if let Some(outcome) = run(index, &cutoff) {
                if failed(&outcome) {
                    cutoff.fetch_min(index, AcqRel);
                }
                outcomes.push((index, outcome));
            }
        }
        outcomes
    };
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name("nulang-par".to_string())
            .spawn_scoped(scope, &work)
            .ok()?;
        let mut outcomes = work();
        outcomes.extend(worker.join().expect("scoped bytecode worker panicked"));
        outcomes.sort_unstable_by_key(|(index, _)| *index);
        Some(outcomes)
    })
}

impl VM {
    pub(super) fn try_parallel_region(&mut self, frame_index: usize) -> Option<NuResult<()>> {
        let frame = &self.frames[frame_index];
        let module = self.modules.get(frame.module_idx)?;
        let pc = frame.pc;
        let candidate = module
            .parallel_regions
            .partition_point(|region| region.start() < pc);
        let (branches, snapshot) = module.parallel_regions[candidate..]
            .iter()
            .take_while(|region| region.start() == pc)
            .find_map(|region| prepare(module, region, &frame.regs))?;

        // step() already counted the first instruction. Workers use the same
        // next limit checkpoint as sequential dispatch. If speculative work
        // would cross it, leave the parent untouched and run bytecode in order.
        let before = self.step_count - 1;
        let limit = Self::step_limit();
        let budget = if limit == usize::MAX {
            usize::MAX
        } else {
            (limit / 64 + 1)
                .saturating_mul(64)
                .saturating_sub(before)
                .saturating_sub(1)
        };
        let outcomes = schedule(
            branches.len(),
            |index, cutoff| {
                run_branch(module, &branches[index], &snapshot, budget, || {
                    index > cutoff.load(Acquire)
                })
            },
            |outcome| match outcome {
                BranchOutcome::Finished(run) => run.result.is_err(),
                BranchOutcome::RetrySequential => true,
            },
        )?;

        let mut total = 0usize;
        let mut prefix = Vec::new();
        for (expected, (index, outcome)) in outcomes.into_iter().enumerate() {
            if expected != index {
                return None;
            }
            let BranchOutcome::Finished(run) = outcome else {
                return None;
            };
            total = total.checked_add(run.steps)?;
            if total > budget {
                return None;
            }
            let failed = run.result.is_err();
            prefix.push(run);
            if failed {
                break;
            }
        }
        if prefix.len() != branches.len() && !prefix.last().is_some_and(|run| run.result.is_err()) {
            return None;
        }

        let frame = &mut self.frames[frame_index];
        self.step_count = before + total;
        for run in prefix {
            for (reg, written) in run.written.into_iter().enumerate() {
                if written {
                    frame.regs[reg] = run.frame.regs[reg];
                }
            }
            frame.pc = run.frame.pc;
            if run.result.is_err() {
                return Some(run.result);
            }
        }
        Some(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::time::{Duration, Instant};

    fn compile(source: &str) -> CodeModule {
        let tokens = crate::lexer::Lexer::new(source).lex().unwrap();
        let ast = crate::parser::Parser::new(tokens).parse_module().unwrap();
        let mut checker = crate::typechecker::TypeChecker::new();
        checker.check_module(&ast).unwrap();
        let hir = crate::hir_lower::lower_module(&ast, &checker.inferred_decl_types);
        let mut mir = crate::mir_lower::lower_module(&hir).unwrap();
        crate::mir_codegen::compile_mir(&mut mir, "par-test").unwrap()
    }

    fn fixture(instructions: Vec<Instruction>, boundaries: Vec<usize>) -> CodeModule {
        let mut module = CodeModule::new("par-test");
        module.instructions = instructions;
        module.parallel_regions.push(ParallelRegion { boundaries });
        module
    }

    #[test]
    fn test_parallel_source_runs_scalar_loops_and_matches_sequential() {
        let module = compile(
            r#"
            fn count(limit: Int) {
                par {
                    { var i = 0; while i < limit { i = i + 1 }; i };
                    { var j = 0; while j < limit { j = j + 2 }; j }
                }
            }
            count(101)
            "#,
        );
        assert_eq!(module.parallel_regions.len(), 1);
        let region = &module.parallel_regions[0];
        let start = region.boundaries[0];
        let end = *region.boundaries.last().unwrap();
        assert!(prepare(&module, region, &[Value::nil(); 256]).is_some());

        let mut sequential = VM::new();
        let mut without_hints = module.clone();
        without_hints.parallel_regions.clear();
        sequential.load_module(without_hints);
        let expected = sequential.run().unwrap();
        assert_eq!(expected.as_int(), Some(102));

        let mut vm = VM::new();
        let mut frame = Frame::new(None, 0);
        frame.pc = module.entry_point.unwrap();
        vm.load_module(module);
        vm.frames.push(frame);
        vm.current_frame_idx = Some(0);
        for _ in 0..100 {
            if vm.frames[vm.current_frame_idx.unwrap()].pc == start {
                break;
            }
            vm.step().unwrap();
        }
        let active = vm.current_frame_idx.unwrap();
        assert_eq!(vm.frames[active].pc, start);
        vm.step().unwrap();
        assert_eq!(
            vm.frames[active].pc, end,
            "one VM step should join the region"
        );
        assert_eq!(vm.resume().unwrap(), expected);
        assert_eq!(vm.step_count, sequential.step_count);
    }

    #[test]
    fn test_parallel_scheduler_cancels_running_and_queued_later_siblings() {
        let both_running = Barrier::new(2);
        let outcomes = schedule(
            3,
            |index, cutoff| match index {
                0 => {
                    both_running.wait();
                    Some(Err("first"))
                }
                1 => {
                    both_running.wait();
                    let deadline = Instant::now() + Duration::from_secs(2);
                    while cutoff.load(Acquire) > index {
                        assert!(
                            Instant::now() < deadline,
                            "running sibling was not cancelled"
                        );
                        std::thread::yield_now();
                    }
                    None
                }
                _ => panic!("a queued sibling started after cancellation"),
            },
            Result::<(), _>::is_err,
        )
        .unwrap();
        assert_eq!(outcomes, vec![(0, Err("first"))]);
    }

    #[test]
    fn test_parallel_later_failure_does_not_cancel_earlier_branch() {
        let both_running = Barrier::new(2);
        let outcomes = schedule(
            2,
            |index, cutoff| {
                both_running.wait();
                if index == 0 {
                    let deadline = Instant::now() + Duration::from_secs(2);
                    while cutoff.load(Acquire) == 2 {
                        assert!(Instant::now() < deadline, "later failure was not published");
                        std::thread::yield_now();
                    }
                    assert!(index < cutoff.load(Acquire));
                }
                Some(Err(index))
            },
            Result::<(), _>::is_err,
        )
        .unwrap();
        assert_eq!(outcomes, vec![(0, Err(0)), (1, Err(1))]);
    }

    #[test]
    fn test_parallel_vm_preserves_failure_and_cancels_loop() {
        let module = fixture(
            vec![
                Instruction::new0(OpCode::Panic),
                Instruction::new0(OpCode::Jmp),
                Instruction::new0(OpCode::Halt),
            ],
            vec![0, 1, 2],
        );
        let mut vm = VM::new();
        vm.load_module(module);
        vm.frames.push(Frame::new(None, 0));
        vm.current_frame_idx = Some(0);
        vm.step_count = 1;
        let result = vm
            .try_parallel_region(0)
            .expect("region should run concurrently");
        assert!(result.unwrap_err().to_string().contains("Panic at PC 0"));
        assert_eq!(vm.frames[0].pc, 1);
        assert_eq!(vm.step_count, 1);
    }

    #[test]
    fn test_parallel_fallback_rejects_effects_dependencies_and_escaping_jumps() {
        let independent = Instruction::new1(OpCode::Const1, 4);
        for second in [
            Instruction::new0(OpCode::Perform),
            Instruction::new2(OpCode::Move, 4, 5),
            Instruction::new2(OpCode::Jmp, 0xff, 0xff),
        ] {
            let module = fixture(vec![independent, second], vec![0, 1, 2]);
            assert!(prepare(&module, &module.parallel_regions[0], &[Value::nil(); 256]).is_none());
        }
    }

    #[test]
    fn test_parallel_effectful_fallback_preserves_output_order() {
        let module =
            compile(r#"par { perform IO.print("first"); perform IO.print("second"); 42 }"#);
        assert_eq!(module.parallel_regions.len(), 1);
        let output = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut vm = VM::new_without_jit();
        vm.set_io_output(Some(output.clone()));
        vm.load_module(module);
        assert_eq!(vm.run().unwrap().as_int(), Some(42));
        assert_eq!(*output.borrow(), vec!["first", "second"]);
    }

    #[test]
    fn test_parallel_step_limit_uses_sequential_instruction_budget() {
        let limit = VM::step_limit();
        if limit == usize::MAX {
            return;
        }
        let failed_step = (limit / 64 + 1) * 64;
        let module = fixture(
            vec![
                Instruction::new1(OpCode::Const1, 4),
                Instruction::new1(OpCode::Const2, 5),
                Instruction::new0(OpCode::Halt),
            ],
            vec![0, 1, 2],
        );
        let mut vm = VM::new_without_jit();
        vm.load_module(module);
        vm.frames.push(Frame::new(None, 0));
        vm.current_frame_idx = Some(0);
        vm.step_count = failed_step - 2;
        vm.step().unwrap();
        assert_eq!(vm.frames[0].pc, 1);
        assert_eq!(vm.frames[0].regs[4].as_int(), Some(1));
        assert!(vm.frames[0].regs[5].is_nil());
        assert!(vm
            .step()
            .unwrap_err()
            .to_string()
            .contains("Step limit exceeded"));
    }

    #[test]
    fn test_parallel_metadata_survives_nbc_round_trip() {
        let module = fixture(
            vec![
                Instruction::new0(OpCode::Nop),
                Instruction::new0(OpCode::Nop),
            ],
            vec![0, 1, 2],
        );
        let nbc = module.to_nbc(None).unwrap();
        let artifact = CodeModule::from_nbc(&nbc).unwrap();
        assert_eq!(artifact.module.parallel_regions, module.parallel_regions);
    }
}
