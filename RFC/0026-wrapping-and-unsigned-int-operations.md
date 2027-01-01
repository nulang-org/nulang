# RFC 0026: Wrapping and Unsigned Operations on a Full-Width Int

- **Status:** Draft
- **Tier:** Experimental (the `Bits` effect module); Stable for the `Int` range change, which belongs to the int64 migration
- **Author:** Nulang maintainers (drafted with Claude)
- **Created:** 2027-01-01
- **Resolved:**
- **Supersedes:** none
- **Superseded by:** none

## Summary

Give Nulang programs a way to run 64-bit unsigned algorithms (hashes,
random generators, checksums) with exact results. This RFC builds on the
int64 migration contract (`docs/INT64_MIGRATION.md`, PRs #1888, #1889 and
#1914 to #1917), which makes `Int` a checked signed 64-bit integer. It adds
one Experimental effect module, `Bits`, whose operations treat an `Int` as
a 64-bit two's-complement word: wrapping add, subtract and multiply, logical
shift right, rotates, unsigned compare and divide, and unsigned decimal and
hex formatting. No new type and no new syntax are proposed.

## Motivation

Eight of the 20 LangBench (hbench) workloads cannot produce their required
checksum in Nulang today, so Nulang cannot be ranked there at all
(LangBench ranks only languages with 20/20 exact parity):

| Workload | 64-bit operations it needs |
| --- | --- |
| 04 mandelbrot, 16 mt_mandelbrot | FNV-1a: xor, wrapping multiply by 1099511628211, unsigned print |
| 05 quicksort | splitmix64 keys, unsigned compare, unsigned print |
| 07 hashmap | splitmix64 `mix64`, wrapping add/multiply, logical shift right |
| 10 dijkstra | splitmix64 edge weights, logical shift right |
| 13 lz77, 15 regex_nfa | splitmix64 input, FNV-1a checksum, unsigned print |
| 19 mt_blake3 | FNV-1a over the chunk hashes, 64-bit chunk counters |

The same operations appear in ordinary programs: content hashing, consistent
hashing for Fabric placement, random generators for simulations, and wire
formats that carry `u64` ids.

Today `Int` stores a 48-bit payload in the tagged value layout
(`src/value_layout.rs`) and wraps at 2^47, so none of these can be written
directly. The workaround, holding each `u64` as two 32-bit halves in two
`Int`s, is legal under LangBench's rules but costs 3 to 10 times more
instructions and makes ports look tuned.

## Design

### 1. Prerequisite: full-width `Int`

`Int` becomes a signed 64-bit integer as specified in
`docs/INT64_MIGRATION.md`: ordinary `+ - *` stay checked (overflow is an
error), values in the 48-bit range stay inline, wider values are boxed in
generic code and unboxed in typed native code. This RFC does not change
that design and cannot land before it.

### 2. The `Bits` effect module (Experimental)

Added to the built-in effect table in `src/stdlib.rs`, implemented in the VM,
the JIT runtime helpers and the native backend, with typed native code
lowering each operation to one or two machine instructions.

| Operation | Type | Meaning (a, b as 64-bit words) |
| --- | --- | --- |
| `Bits.wrapping_add(a, b)` | `(Int, Int) -> Int` | a + b mod 2^64 |
| `Bits.wrapping_sub(a, b)` | `(Int, Int) -> Int` | a - b mod 2^64 |
| `Bits.wrapping_mul(a, b)` | `(Int, Int) -> Int` | a * b mod 2^64 |
| `Bits.shr_u(a, n)` | `(Int, Int) -> Int` | logical shift right, n in 0..63 |
| `Bits.rotl(a, n)`, `Bits.rotr(a, n)` | `(Int, Int) -> Int` | 64-bit rotate, n mod 64 |
| `Bits.rotl32(a, n)`, `Bits.rotr32(a, n)` | `(Int, Int) -> Int` | rotate the low 32 bits, result in 0..2^32-1 |
| `Bits.lt_u(a, b)`, `Bits.le_u(a, b)` | `(Int, Int) -> Bool` | unsigned compare |
| `Bits.div_u(a, b)`, `Bits.rem_u(a, b)` | `(Int, Int) -> Int` | unsigned divide; divide by zero is an error |
| `Bits.to_string_u(a)` | `Int -> String` | unsigned decimal |
| `Bits.to_hex(a, width)` | `(Int, Int) -> String` | lower-case hex, zero-padded to width |
| `Bits.from_u64_literal(s)` | `String -> Int` | parse 0..2^64-1, for constants above 2^63 |

Rules:

- `<<` on `Int` stays checked; `Bits.shl(a, n)` is the wrapping form.
- `&`, `|||` and `^` already act on all 64 bits once `Int` is full width.
- Shift and rotate counts outside the stated range are an error, not masked
  silently, matching the int64 contract's rule on shifts.
- A hex literal above `i64::MAX` (`0xBF58476D1CE4E5B9`) is a compile error
  with a hint to write `Bits.from_u64_literal("0xBF58...")`; literal syntax
  for unsigned constants is left to a later RFC (see Open Questions).

Example, splitmix64 as `07_hashmap` uses it:

```nula
fn mix64(x0: Int) -> Int {
    var x = perform Bits.wrapping_add(x0, perform Bits.from_u64_literal("0x9E3779B97F4A7C15"))
    x = perform Bits.wrapping_mul(x ^ perform Bits.shr_u(x, 30), perform Bits.from_u64_literal("0xBF58476D1CE4E5B9"))
    x = perform Bits.wrapping_mul(x ^ perform Bits.shr_u(x, 27), perform Bits.from_u64_literal("0x94D049BB133111EB"))
    x ^ perform Bits.shr_u(x, 31)
}
```

### 3. Why an effect module

CONTRIBUTING's Core Admission Rule keeps features out of the kernel when a
capability package can carry them. These operations need no new type,
syntax or typing rule; an effect module has the smallest Stable surface and
can be renamed or removed while it is Experimental. They are pure, so the
effect checker should treat `Bits` like `Float.sqrt`: no capability grant.

### 4. Tests

- Kernel tests beside `tests/int64_semantics_kernel.rs` for every operation
  at 0, 1, 2^32, 2^47, 2^63 and 2^64-1 bit patterns.
- VM vs native parity cases in `tests/native_loop_control_flow.rs`.
- The eight LangBench ports above as fixtures in `tests/fixtures/langbench`,
  each checked against `benchmarks/expected.json`'s `RESULT=` line.
- Differential fuzzing (`docs/DIFFERENTIAL_FUZZING.md`) gains `Bits` calls.

## Tier Classification

`Bits` is Experimental: no stability promise, marked experimental in
`CHANGELOG.md`. The `Int` range change is the int64 migration's own Stable
change and keeps its own review.

## Backwards Compatibility

No existing program changes behavior because of `Bits`. Programs that rely on
48-bit wrapping change behavior with the int64 migration, which that work
must version and document.

## Alternatives Considered

- **A `U64` type (and `U8`, `U32`).** Closest to C and the plan doc's first
  idea, but adds a type, literals, conversions, inference rules and a new
  value tag or boxed kind to every backend and the wire format. Still worth
  revisiting for typed arrays of bytes and words.
- **Make `Int` wrap.** Contradicts the int64 contract's checked-arithmetic
  decision and hides overflow bugs in ordinary code.
- **Two 32-bit halves in a `.nula` library.** Works today with no change,
  so it is the interim path for ports; too slow to compete.
- **Operators such as `+%` and `*%` (Zig/Swift style).** Shorter, but new
  syntax needs a Stable-tier RFC; can follow once `Bits` proves the set.

## Open Questions

- Unsigned literal syntax (`0xBF58476D1CE4E5B9u64`, or allowing hex literals
  to denote a bit pattern) versus `Bits.from_u64_literal`.
- Whether `Bits.rotl32` and `Bits.rotr32` belong here or in a later `U32` RFC.
- Naming: `Bits` versus `Int.wrapping_*` methods on the `Int` module.

## Resolution

(Filled in on accept/reject.)
