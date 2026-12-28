# RFC 0032: Progressive Syntax and Developer Experience

- **Status:** Draft
- **Tier:** Experimental formatter tooling in Phase 0; future Stable/Frozen changes require separate acceptance
- **Author:** David Porkka (AI-assisted)
- **Created:** 2026-09-21
- **Depends on:** stabilization gate #231
- **Resolved:** Not yet resolved (Draft)
- **Language-version at effect:** Not applicable to Phase 0
- **Supersedes:** none
- **Superseded by:** none

## Summary

Nulang should retain its current semantic power—HM inference, algebraic
effects, reference capabilities, actors, durability, supervision, distribution,
and portable execution—while making the ordinary source language substantially
smaller and easier to read.

The central rule is **progressive disclosure**:

> If the compiler can infer a mechanism safely, ordinary code should not have
> to spell that mechanism. Explicit syntax remains available where it changes
> semantics, documents a public boundary, or gives the programmer meaningful
> control.

This RFC separates syntax convergence from semantic change. Phase 0 is safe
during the active stabilization gate: make the formatter the canonical spelling,
preserve all semantic metadata when formatting, and align documentation and
examples. Later phases require their own implementation review and, where Stable
syntax changes, the normal deprecation contract.

## Motivation

The language has accumulated multiple spellings and several places where
implementation detail leaks into routine application code:

- local actor sends parse as both `send a msg()` and `a ! msg()`;
- actor construction has distinct named-field brace and positional-call forms;
  the formatter must preserve that distinction;
- mutable bindings are `var`, but formatter paths have emitted non-language
  spellings such as `let mut`;
- `perform` is currently required for both genuinely external effects and
  operations that are conceptually pure conversions or collection helpers;
- `!` carries unrelated meanings across actor sends, error types, effect rows,
  and unary negation;
- capability vocabulary exposes the full Pony-inspired lattice even when the
  compiler can infer a safe capability;
- historical `catch`/`fail` syntax overlaps with `Result`, `?`, algebraic
  effects, and actor supervision;
- workflow/agent orchestration has language-level syntax despite actors + effects
  being the more durable semantic substrate.

The problem is not insufficient expressiveness. It is **surface-area entropy**.

## Design

### Design principles

#### 1. One canonical spelling

The parser may accept compatibility syntax during migrations, but `nulang fmt`
MUST emit one canonical spelling for every safely representable AST construct.
If the AST or token provenance cannot preserve source semantics or trivia, the
formatter MUST refuse without changing the file. Documentation and examples MUST
teach the supported spelling first.

Alternative spellings are compatibility affordances, not co-equal language
design.

#### 2. Preserve semantic distinctions that matter

Syntax should remain visibly different when operations have materially different
semantics.

Examples:

- ordinary function call: `f(x)`;
- local asynchronous actor send: `worker ! run(x)`;
- synchronous actor request/reply: `ask worker value()`;
- explicitly forced distributed delivery: `send remote worker run(x)` /
  `ask remote worker value() timeout 1000`.

The formatter MUST never erase transport, timeout, authority, ownership,
durability, or error semantics.

#### 3. Infer ceremony; expose control

Effect rows, capabilities, and generic types should be inferred by default.

Explicit forms remain useful for:

- public API contracts;
- security/authority boundaries;
- generic higher-order code;
- FFI/WIT boundaries;
- durable/replay-sensitive operations;
- cases where more than one safe semantic choice exists.

#### 4. Runtime primitive does not imply language effect

A VM intrinsic may be implemented through the same host dispatch machinery as an
effect without being conceptually effectful.

Pure operations such as integer/string conversion, string length, and collection
length should ultimately have ordinary pure APIs. External observation or
mutation—filesystem, network, time, process execution, secrets, inference,
storage—remains effectful.

#### 5. Actors remain explicit

Nulang should not make actor messaging look like an ordinary method call.
Latency, ordering, isolation, failure, and distribution make the actor boundary
semantically important.

The concise `!` spelling is therefore a feature, not noise.

## Canonical source policy

Phase 0 adopts the formatter as the executable canonical-source contract for
its supported subset. It is not a complete source-trivia or AST-equivalence
implementation: comments, interpolated strings, unrecoverable type variable
names and unsupported metadata cause whole-file refusal. Function contracts
are refused even if parser lowering drops them. Contract keywords are accepted
as HTML text only when the parser's element span proves they belong to a plain
tag's text before a child tag or interpolation. A reparse and partial
declaration-outline comparison is an additional backstop, not an equivalence
proof.

### Bindings

Canonical local bindings:

```nulang
let immutable = 1
var mutable = 0
```

The current parser accepts historical top-level `let var` input, but
can discard mutability when it lowers those bindings into the main body.
The formatter refuses those files when lowering erases mutability and never
exposes the synthetic `__main` wrapper. Named modules retain their mutable
declarations and can format as `let var` when no unsupported modifiers would
be lost. The pending-let parser correction requires separate qualification
and explicit acceptance before integration.

Do not emit Rust-style `let mut`.

### Conditionals

Until a later syntax RFC changes Stable grammar, canonical formatting remains:

```nulang
if condition then value else other
```

Blocks are permitted as branch expressions, but `then` is still required. Docs
should not present unsupported forms as canonical.

### Pattern matching

Canonical:

```nulang
match value {
    | Some(x) => x
    | None => 0
}
```

### Actor construction

Canonical:

```nulang
let worker = spawn Worker()
let configured = spawn Worker { retries = 3 }
```

Parentheses represent positional constructor arguments; braces represent named
state-field overrides. Assignments in parentheses are not named initializers.
The formatter preserves these AST distinctions. Unification, if proposed, is
a later grammar change.

### Actor messaging

Canonical local send:

```nulang
worker ! run(job)
```

Explicit remote send remains keyword-based because the transport choice is part
of the semantics:

```nulang
send remote worker run(job)
```

Request/reply remains:

```nulang
let state = ask worker state()
let remote = ask remote worker state() timeout 1000
```

### Strings

The already-implemented f-string form is the preferred interpolation spelling:

```nulang
f"Worker {id} processed {count} items"
```

Legacy `#{...}` interpolation remains accepted for compatibility. Currently the
formatter refuses interpolated strings instead of risking loss of embedded
expressions or trivia. Convergence on f-strings is a later capability.

## Later phases

The following are design targets, not Phase-0 parser changes.

### Phase 1 — error model convergence

Complete RFC 0015:

- expected failure: `Result[T, E]`;
- propagation: `?`;
- optionality: `Option[T]`;
- actor/runtime faults: supervision;
- remove `catch` and `fail` after the deprecation window;
- stop using `nil` as an error sentinel in public stdlib APIs.

Canonical recoverable failure uses the type directly:

```nulang
fn load(id: Id) -> Result[User, LoadError]
```

RFC 0015 deprecates both historical typed-error shorthands (`T ! E` and
`throws E`). This leaves `! {Effects}` with one signature-level meaning:
the algebraic-effect row.

### Phase 2 — pure primitive cleanup

Reclassify conceptually pure built-ins away from algebraic effects and expose
ordinary APIs, ideally method-call syntax where type-directed resolution is
unambiguous:

```nulang
name.len()
id.to_string()
items.len()
```

This must not weaken effect checking for external operations.

### Phase 3 — effect syntax simplification

Evaluate making effect operations use ordinary call syntax while retaining
compiler-owned effect inference:

```nulang
IO.print("hello")
Http.get(url)
```

instead of requiring `perform` at every call site.

Explicit `perform` may remain available for user-defined handler-heavy code if
it provides genuine readability or disambiguation value.

Public boundaries should use a readable explicit effect contract (working name
`uses`) while private/internal functions infer rows:

```nulang
pub fn serve() uses Net, Storage {
    ...
}
```

Exact syntax requires a follow-up Stable-tier RFC.

### Phase 4 — capability progressive disclosure

Keep the full capability lattice in the type system, but investigate a smaller
beginner-facing vocabulary plus inference.

Possible intent-level surface:

- `read` — immutable borrowed/readable;
- `mut` — mutable local access;
- `own` — unique/transferable ownership.

The compiler maps these intents to the strongest valid underlying capability and
continues to expose exact `iso/trn/ref/val/box/tag/lineariso` controls for
systems code.

This is not permission to weaken sendability or linear-consumption checks.

Phase 4 also owns the remaining `&` notation audit. Today `&` participates
in borrowing/reference syntax while `&`/related spellings also serve bitwise
operations. Any simplification must preserve explicit ownership boundaries but
should prefer one obvious spelling per semantic role rather than relying only
on parser context.

### Phase 5 — shrink permanent keyword surface

Continue the RFC 0010 direction:

- prefer actors + libraries over permanent `agent` orchestration syntax;
- prefer actors + durable libraries over a growing workflow mini-language;
- move transient domain vocabulary out of the Frozen/Stable keyword set;
- keep language keywords for concepts expected to remain meaningful for decades.

## Tooling requirements

Before any later phase becomes Stable:

1. parser compatibility fixtures for old and new spelling;
2. formatter migration to the new canonical output;
3. formatter idempotence;
4. parse(format(parse(source))) semantic equivalence tests;
5. documentation snippets executed in CI;
6. LSP completion/hover updated in the same change;
7. `nulang migrate` support for source-breaking rewrites;
8. a deprecation period appropriate to the affected stability tier.

## Phase-0 acceptance criteria

- [ ] local mutable bindings format back to valid `var` syntax, and unsafe
  module-level spellings are refused;
- [ ] local sends format canonically as `!`;
- [ ] explicit remote sends retain `remote`;
- [ ] asks retain both `remote` and literal timeout metadata;
- [ ] formatter output reparses and is idempotent;
- [ ] syntax docs describe formatter output as canonical;
- [ ] examples distinguish positional call-like spawn from named-field braces;
- [ ] no parser/runtime/effect/capability semantics change from formatting;
  separately qualify any pending parser correction before integrating it.

## Non-goals

Phase 0 does **not**:

- remove any Stable syntax;
- add new keywords;
- change effect inference;
- change capability safety;
- alter actor scheduling or delivery;
- alter persistence, replay, bytecode, or wire formats;
- bypass stabilization gate #231.

The purpose of Phase 0 is to stop syntax drift and make later simplification
deliberate rather than incremental.

## Tier Classification

Phase 0 modifies Experimental formatter tooling, documentation and regression
coverage. It removes no Frozen or Stable syntax, so no deprecation interval or
new language version is proposed for this phase. The pending-let parser
correction must be qualified and accepted separately from the formatter
candidate. Phases 1–5 remain proposals: any Stable removal needs the
governance deprecation process and any Frozen change requires a separate
accepted RFC and language-version decision. Gate #231 continues to apply.

## Backwards Compatibility

Formatting does not intentionally change the accepted grammar, transport,
effects, authority, or scope. Compatibility spellings remain parseable.
Unsupported source is refused without changing the file. In particular, the
formatter does not rewrite interpolated strings, comments, or unavailable
generic type names. Existing positional constructor expressions are not
converted to named-field initializers. No mandatory migration is introduced
in Phase 0; future grammar changes require a separately reviewed migration
path. The existing database parser defect belongs to #630.

## Alternatives Considered

- Accept every AST and discard unavailable source metadata: rejected because
  it could silently change program meaning.
- Unify syntax immediately in the parser: rejected during #231 because it
  would couple formatter correctness to new grammar semantics.
- Do nothing until a trivia-preserving formatter exists: rejected because
  narrow fail-closed improvements can reduce current loss without expanding
  the accepted language.

## Open Questions

- Which supported source subset should be covered first by a stronger AST
  equivalence oracle?
- Which token provenance representation can preserve comments and embedded
  interpolation safely while maintaining formatter idempotence?
- Which compatibility spellings should be documented or proposed for
  deprecation after #630 and #231?

## Resolution

Pending steward review. This RFC is Draft; no accepted syntax change or
language-version effect is recorded.
