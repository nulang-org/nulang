//! Nulang source formatter — `nulang fmt <file>`.
//!
//! Parses a `.nula` file and pretty-prints it with canonical formatting.

use crate::ast::{BinOp, Decl, Expr, Literal, Pattern, StateModel};
use crate::authority::AuthorityGrant;
use crate::lexer::{Token, TokenKind};
use crate::types::Type;
use crate::types::{Capability, EffectRow};
use std::collections::HashMap;
use std::path::Path;

use crate::types::{NuError, NuResult, Span};

/// Format a Nulang source string and return the formatted output.
/// Returns an error if any construct is not yet supported by the formatter
/// (rather than silently dropping or corrupting it).
pub fn format_source(source: &str) -> Result<String, String> {
    if source.starts_with("#!") {
        return Err("cannot safely format source shebang yet; file was not modified".to_string());
    }
    let mut lexer = crate::lexer::Lexer::new(source);
    let tokens = lexer.lex().map_err(|e| e.to_string())?;
    if contains_comments_not_represented_by_ast(source, &tokens) {
        return Err("cannot safely format source comments yet; file was not modified".to_string());
    }
    // Inline interpolation is lexed by a separate parser. The outer tokens
    // do not retain its trivia or binding-span provenance, and a single part
    // may be collapsed to an ordinary expression. Refuse before parsing,
    // rather than lose comments or reinterpret literal braces.
    if tokens.iter().any(|token| match &token.kind {
        TokenKind::FStringLit(text) => text.contains('{'),
        TokenKind::StringLit(text) => text.contains("#{"),
        _ => false,
    }) {
        return Err(
            "cannot safely format interpolated strings yet; file was not modified".to_string(),
        );
    }
    let mut formatter = FormatState::new(&tokens);
    let mut parser = crate::parser::Parser::new(tokens);
    let (ast, metadata) = parser
        .parse_module_with_source_metadata()
        .map_err(|e| e.to_string())?;
    if metadata.has_visibility {
        return Err(
            "cannot safely format public declarations yet; file was not modified".to_string(),
        );
    }
    if metadata.has_annotations {
        return Err(
            "cannot safely format declaration annotations yet; file was not modified".to_string(),
        );
    }
    if metadata.has_contracts {
        return Err(
            "cannot safely format function contracts yet; file was not modified".to_string(),
        );
    }
    if metadata.has_unpreserved_parameter_capability {
        return Err(
            "cannot safely format parameter capabilities missing from the syntax tree; file was not modified"
                .to_string(),
        );
    }
    if metadata.has_dynamic_ask_timeout {
        return Err(
            "cannot safely format nonliteral ask timeouts yet; file was not modified".to_string(),
        );
    }
    // A top-level mutable declaration may be lowered into an immutable
    // expression. Named modules retain their mutable declarations and spans.
    if metadata
        .mutable_module_bindings
        .into_iter()
        .any(|span| !has_retained_mutable_module_binding(&ast.decls, span))
    {
        return Err(
            "cannot safely format module-level mutable bindings yet; file was not modified"
                .to_string(),
        );
    }
    let mut out = String::new();
    let mut first = true;
    for decl in &ast.decls {
        if !first {
            out.push('\n');
        }
        first = false;
        fmt_decl(&mut out, decl, 0, &mut formatter);
    }
    if formatter.unsupported {
        return Err("file contains syntax or metadata the formatter cannot safely preserve; file was not modified".to_string());
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    validate_formatted_output(&ast, &out)?;
    Ok(out)
}

/// Reject output that does not reparse or changes the checked declaration
/// outline. This is a conservative backstop, not full AST equivalence:
/// spans, inference-variable IDs and intentional canonical rewrites cannot
/// be compared using raw AstModule equality.
fn validate_formatted_output(original: &crate::ast::AstModule, output: &str) -> Result<(), String> {
    let mut lexer = crate::lexer::Lexer::new(output);
    let tokens = lexer
        .lex()
        .map_err(|e| format!("formatted output does not lex: {e}; file was not modified"))?;
    let reparsed = crate::parser::Parser::new(tokens)
        .parse_module()
        .map_err(|e| format!("formatted output does not parse: {e}; file was not modified"))?;
    if original.name != reparsed.name || !same_decl_outline(&original.decls, &reparsed.decls) {
        return Err(
            "formatted output changes declaration structure or metadata; file was not modified"
                .to_string(),
        );
    }
    Ok(())
}

fn decl_name(decl: &Decl) -> &str {
    match decl {
        Decl::Function { name, .. }
        | Decl::Actor { name, .. }
        | Decl::StateMachine { name, .. }
        | Decl::TypeAlias { name, .. }
        | Decl::RecordType { name, .. }
        | Decl::VariantType { name, .. }
        | Decl::EffectDecl { name, .. }
        | Decl::Module { name, .. }
        | Decl::Workflow { name, .. }
        | Decl::Agent { name, .. }
        | Decl::Database { name, .. }
        | Decl::CrdtDecl { name, .. }
        | Decl::NamedHandler { name, .. }
        | Decl::Class { name, .. }
        | Decl::LetBinding { name, .. }
        | Decl::Signal { name, .. }
        | Decl::Given { name, .. } => name,
        Decl::Import { path, .. } => path,
        Decl::Extern { library, .. } => library,
        Decl::Impl { class_name, .. } => class_name,
    }
}

fn same_decl_outline(before: &[Decl], after: &[Decl]) -> bool {
    before.len() == after.len()
        && before.iter().zip(after).all(|(a, b)| {
            if std::mem::discriminant(a) != std::mem::discriminant(b)
                || decl_name(a) != decl_name(b)
            {
                return false;
            }
            match (a, b) {
                (
                    Decl::Module {
                        exports: ea,
                        decls: da,
                        ..
                    },
                    Decl::Module {
                        exports: eb,
                        decls: db,
                        ..
                    },
                ) => ea == eb && same_decl_outline(da, db),
                (
                    Decl::TypeAlias {
                        type_params: pa,
                        body: ba,
                        opaque: oa,
                        public: va,
                        ..
                    },
                    Decl::TypeAlias {
                        type_params: pb,
                        body: bb,
                        opaque: ob,
                        public: vb,
                        ..
                    },
                ) => pa == pb && ba == bb && oa == ob && va == vb,
                (Decl::EffectDecl { ops: a, .. }, Decl::EffectDecl { ops: b, .. }) => a == b,
                (
                    Decl::Class {
                        type_params: pa,
                        type_param_constraints: ca,
                        super_classes: sa,
                        methods: ma,
                        ..
                    },
                    Decl::Class {
                        type_params: pb,
                        type_param_constraints: cb,
                        super_classes: sb,
                        methods: mb,
                        ..
                    },
                ) => {
                    // Only the parameter names and related classes, not fresh
                    // TypeVar IDs, are stable across parses.
                    pa == pb
                        && sa == sb
                        && ca.len() == cb.len()
                        && ca
                            .iter()
                            .zip(cb)
                            .all(|((na, _, a), (nb, _, b))| na == nb && a == b)
                        && ma.len() == mb.len()
                        && ma.iter().zip(mb).all(|(a, b)| {
                            a.name == b.name
                                && a.params == b.params
                                && a.return_type == b.return_type
                                && a.default_body.is_some() == b.default_body.is_some()
                        })
                }
                (Decl::Database { tables: a, .. }, Decl::Database { tables: b, .. }) => {
                    a.len() == b.len()
                        && a.iter().zip(b).all(|(a, b)| {
                            a.name == b.name
                                && a.columns.len() == b.columns.len()
                                && a.columns.iter().zip(&b.columns).all(|(a, b)| {
                                    a.name == b.name
                                        && a.col_type == b.col_type
                                        && a.modifiers == b.modifiers
                                })
                        })
                }
                _ => true,
            }
        })
}

// Keep source-token provenance alongside the fail-closed flag. The parser's
// non-explicit Let nodes also represent desugarings such as until, with, and
// spawn link/monitor; a statement position alone does not make these source
// statement bindings. Match the original keyword, name, and delimiter span.
struct FormatState {
    unsupported: bool,
    bindings: HashMap<(u32, u32), (String, bool)>,
}

impl FormatState {
    fn new(tokens: &[Token]) -> Self {
        let mut bindings = HashMap::new();
        for (i, token) in tokens.iter().enumerate() {
            let mutable = match token.kind {
                TokenKind::Let => false,
                TokenKind::Var => true,
                _ => continue,
            };
            let mut tail = tokens[i + 1..].iter().peekable();
            // Mirror parse_prefix: newline(s) may follow let/var, and let may
            // optionally consume rec before the identifier.
            while tail
                .peek()
                .is_some_and(|t| matches!(t.kind, TokenKind::Newline))
            {
                tail.next();
            }
            if !mutable
                && tail
                    .peek()
                    .is_some_and(|t| matches!(t.kind, TokenKind::Rec))
            {
                tail.next();
            }
            let name = match tail.next().map(|t| &t.kind) {
                Some(TokenKind::Ident(name) | TokenKind::UpperIdent(name)) => name.as_str(),
                Some(TokenKind::Ask) => "ask",
                _ => continue,
            };
            if let Some(delimiter) = tail
                .next()
                .filter(|t| matches!(t.kind, TokenKind::Colon | TokenKind::Assign))
            {
                bindings.insert(
                    (delimiter.span.start, delimiter.span.end),
                    (name.to_owned(), mutable),
                );
            }
        }
        Self {
            unsupported: false,
            bindings,
        }
    }

    fn is_source_binding(&self, span: Span, name: &str, mutable: bool) -> bool {
        // parse_module deliberately wraps pending source module bindings
        // around main/script bodies with the default span; all other ordinary
        // named source lets retain the colon/assignment delimiter span.
        span == Span::default()
            || self.bindings.get(&(span.start, span.end)).is_some_and(
                |(source_name, source_mutable)| source_name == name && *source_mutable == mutable,
            )
    }
}

fn has_retained_mutable_module_binding(decls: &[Decl], source_span: Span) -> bool {
    decls.iter().any(|decl| match decl {
        Decl::Module { decls, .. } => has_retained_mutable_module_binding(decls, source_span),
        Decl::LetBinding {
            mutable: true,
            span,
            ..
        } => *span == source_span,
        _ => false,
    })
}

/// Whether the lexer omitted comments between tokens. A string containing `//`
/// is a single token, so its contents are never mistaken for a comment.
/// Doc comments are lexed explicitly but are also not printed by the formatter.
fn contains_comments_not_represented_by_ast(source: &str, tokens: &[Token]) -> bool {
    let mut previous_end = 0_usize;
    for token in tokens {
        if matches!(&token.kind, TokenKind::DocComment(_)) {
            return true;
        }
        let start = token.span.start as usize;
        let end = token.span.end as usize;
        if start > previous_end {
            let Some(gap) = source.get(previous_end..start) else {
                return true;
            };
            if gap.contains("//") || gap.contains("/*") {
                return true;
            }
        }
        previous_end = previous_end.max(end);
    }
    source
        .get(previous_end..)
        .is_none_or(|gap| gap.contains("//") || gap.contains("/*"))
}

/// Recursively format all `.nula` files under `dir`.
///
/// When `check_only` is true files are never modified; an error is returned
/// on the first file that *would* be reformatted instead.
pub fn format_directory(dir: &Path, check_only: bool) -> NuResult<()> {
    walk_format(dir, check_only)
}

fn walk_format(dir: &Path, check_only: bool) -> NuResult<()> {
    let entries = std::fs::read_dir(dir).map_err(|e| {
        NuError::vm_error(
            format!("Cannot read directory '{}': {}", dir.display(), e),
            Span::default(),
        )
    })?;
    for entry in entries {
        let entry = entry.map_err(|e| {
            NuError::vm_error(
                format!("Cannot read entry in '{}': {}", dir.display(), e),
                Span::default(),
            )
        })?;
        let path = entry.path();
        if path.is_dir() {
            walk_format(&path, check_only)?;
        } else if path.extension().map_or(false, |ext| ext == "nula") {
            let source = std::fs::read_to_string(&path).map_err(|e| {
                NuError::vm_error(
                    format!("Cannot read '{}': {}", path.display(), e),
                    Span::default(),
                )
            })?;
            match format_source(&source) {
                Ok(formatted) => {
                    if formatted != source {
                        if check_only {
                            return Err(NuError::parse_error(
                                format!("Would reformat {}", path.display()),
                                Span::default(),
                            ));
                        }
                        std::fs::write(&path, formatted.as_bytes()).map_err(|e| {
                            NuError::vm_error(
                                format!("Cannot write '{}': {}", path.display(), e),
                                Span::default(),
                            )
                        })?;
                        println!("Formatted {}", path.display());
                    }
                }
                Err(e) => {
                    return Err(NuError::parse_error(
                        format!("{}: {}", path.display(), e),
                        Span::default(),
                    ));
                }
            }
        }
    }
    Ok(())
}

fn fmt_decl(out: &mut String, decl: &Decl, indent: usize, had_unhandled: &mut FormatState) {
    let sp = " ".repeat(indent);
    match decl {
        Decl::Function {
            name,
            type_params,
            type_param_constraints,
            params,
            default_values,
            using_params,
            ret_type,
            error_type,
            effect,
            cap,
            requires,
            ensures,
            annotations,
            public,
            body,
            span,
            ..
        } => {
            // Never emit only part of a declaration. These fields affect
            // dispatch, contracts, visibility, effects or authority.
            if !type_params.is_empty()
                || !type_param_constraints.is_empty()
                || !using_params.is_empty()
                || error_type.is_some()
                || cap.is_some()
                || !requires.is_empty()
                || !ensures.is_empty()
                || !annotations.is_empty()
                || *public
                || params.iter().any(|p| p.cap.is_some())
            {
                had_unhandled.unsupported = true;
                return;
            }
            // Top-level script expressions are represented by the parser as a
            // synthetic zero-span __main function. Do not leak that compiler
            // representation back into formatted source.
            if name == "__main" && span.start == 0 && span.end == 0 {
                fmt_block_body(out, body, indent, had_unhandled);
                out.push('\n');
                return;
            }
            out.push_str(&format!("{}fn {}(", sp, name));
            for (i, p) in params.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&p.name);
                if let Some(t) = &p.ty {
                    out.push_str(&format!(": {}", fmt_type(t, had_unhandled)));
                }
                if let Some(Some(default)) = default_values.get(i) {
                    out.push_str(" = ");
                    fmt_expr(out, default, indent, had_unhandled);
                }
            }
            out.push(')');
            if let Some(r) = ret_type {
                out.push_str(&format!(" -> {}", fmt_type(r, had_unhandled)));
            }
            if let Some(e) = effect {
                out.push_str(&format!(" ! {}", fmt_effect_row(e, had_unhandled)));
            }
            out.push_str(" {\n");
            fmt_block_body(out, body, indent + 4, had_unhandled);
            out.push_str(&format!("\n{}}}\n", sp));
        }
        Decl::VariantType {
            name,
            type_params,
            variants,
            public,
            ..
        } => {
            if *public || !type_params.is_empty() {
                had_unhandled.unsupported = true;
                return;
            }
            out.push_str(&format!("{}type {}", sp, name));
            if !type_params.is_empty() {
                out.push_str(&format!("[{}]", type_params.join(", ")));
            }
            out.push_str(" = ");
            for (i, (vn, vp)) in variants.iter().enumerate() {
                if i > 0 {
                    out.push_str(" | ");
                }
                out.push_str(vn);
                if let Some(p) = vp {
                    out.push_str(&format!("({})", fmt_type(p, had_unhandled)));
                }
            }
            out.push('\n');
        }
        Decl::TypeAlias {
            name,
            type_params,
            body,
            opaque,
            public,
            ..
        } => {
            if *public || *opaque || !type_params.is_empty() {
                had_unhandled.unsupported = true;
                return;
            }
            out.push_str(&format!("{}type alias {}", sp, name));
            if !type_params.is_empty() {
                out.push_str(&format!("[{}]", type_params.join(", ")));
            }
            out.push_str(&format!(" = {}\n", fmt_type(body, had_unhandled)));
        }
        Decl::Actor {
            name,
            type_params,
            persistent,
            behaviors,
            state_fields,
            init,
            backend,
            initializer,
            version,
            events,
            apply_handlers,
            migrations,
            is_organization,
            virtual_,
            key_params,
            implements,
            ..
        } => {
            if !type_params.is_empty()
                || *persistent
                || !init.is_empty()
                || backend.is_some()
                || initializer.is_some()
                || *version != 1
                || !events.is_empty()
                || !apply_handlers.is_empty()
                || !migrations.is_empty()
                || *is_organization
                || *virtual_
                || !key_params.is_empty()
                || implements.is_some()
                || state_fields
                    .iter()
                    .any(|(_, model, _, _)| *model != StateModel::Local)
                || behaviors.iter().any(|b| {
                    b.effect.is_some()
                        || b.cap != Capability::Ref
                        || b.ret_type.is_some()
                        || b.params.iter().any(|p| p.cap.is_some())
                })
            {
                had_unhandled.unsupported = true;
                return;
            }
            out.push_str(&format!("{}actor {} {{\n", sp, name));
            for (fnm, _, fty, fdef) in state_fields {
                out.push_str(&format!(
                    "{}    state {}: {}",
                    sp,
                    fnm,
                    fmt_type(fty, had_unhandled)
                ));
                out.push_str(" = ");
                fmt_expr(out, fdef, indent + 4, had_unhandled);
                out.push('\n');
            }
            if !state_fields.is_empty() && !behaviors.is_empty() {
                out.push('\n');
            }
            for (i, b) in behaviors.iter().enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                out.push_str(&format!("{}    behavior {}(", sp, b.name));
                for (j, p) in b.params.iter().enumerate() {
                    if j > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&p.name);
                    if let Some(t) = &p.ty {
                        out.push_str(&format!(": {}", fmt_type(t, had_unhandled)));
                    }
                }
                out.push_str(") {\n");
                fmt_block_body(out, &b.body, indent + 8, had_unhandled);
                out.push_str(&format!("\n{}    }}\n", sp));
            }
            out.push_str(&format!("{}}}\n", sp));
        }
        Decl::EffectDecl { name, ops, .. } => {
            out.push_str(&format!("{}effect {} {{\n", sp, name));
            for (op, arg_tys, ret_ty) in ops.iter() {
                out.push_str(&format!("{}    {}: ", sp, op));
                if arg_tys.is_empty() {
                    out.push_str("-> ");
                } else {
                    // Delimit the argument list, including a single tuple or
                    // function-valued argument. An inner tuple is not the list.
                    out.push_str("(");
                    for (j, t) in arg_tys.iter().enumerate() {
                        if j > 0 {
                            out.push_str(", ");
                        }
                        out.push_str(&fmt_type(t, had_unhandled));
                    }
                    out.push_str(") -> ");
                }
                out.push_str(&fmt_type(ret_ty, had_unhandled));
                out.push('\n');
            }
            out.push_str(&format!("{}}}\n", sp));
        }
        Decl::Module {
            name,
            exports,
            decls,
            ..
        } => {
            out.push_str(&format!("{}module {} {{\n", sp, name));
            if !exports.is_empty() {
                out.push_str(&format!("{}    export {}\n", sp, exports.join(", ")));
            }
            for d in decls {
                fmt_decl(out, d, indent + 4, had_unhandled);
            }
            out.push_str(&format!("{}}}\n", sp));
        }
        Decl::Import { path, items, .. } => {
            if items.is_empty() {
                out.push_str(&format!("{}import {}\n", sp, path));
            } else {
                out.push_str(&format!("{}import {}.{{{}}}\n", sp, path, items.join(", ")));
            }
        }
        Decl::Extern { library, funcs, .. } => {
            out.push_str(&format!("{}extern ", sp));
            push_string_literal(out, library);
            out.push_str(" {\n");
            for f in funcs {
                out.push_str(&format!("{}    fn {}(", sp, f.name));
                for (j, (pn, pt)) in f.params.iter().enumerate() {
                    if j > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&format!("{}: {}", pn, fmt_type(pt, had_unhandled)));
                }
                out.push_str(&format!(") -> {}\n", fmt_type(&f.ret, had_unhandled)));
            }
            out.push_str(&format!("{}}}\n", sp));
        }
        Decl::Workflow {
            name,
            input,
            items,
            compensate,
            ..
        } => {
            if input.is_some() {
                // parse_workflow currently has no input-parameter production.
                had_unhandled.unsupported = true;
                return;
            }
            out.push_str(&format!("{}workflow {} {{\n", sp, name));
            for item in items {
                match item {
                    crate::ast::WorkflowItem::Step(step) => {
                        fmt_workflow_step(out, step, indent + 4, had_unhandled);
                    }
                    crate::ast::WorkflowItem::Parallel(steps) => {
                        out.push_str(&format!("{}    parallel {{\n", sp));
                        for step in steps {
                            fmt_workflow_step(out, step, indent + 8, had_unhandled);
                        }
                        out.push_str(&format!("{}    }}\n", sp));
                    }
                }
            }
            if let Some(c) = compensate {
                out.push_str(&format!("{}    compensate ", sp));
                fmt_workflow_expr(out, c, indent + 4, had_unhandled);
                out.push('\n');
            }
            out.push_str(&format!("{}}}\n", sp));
        }
        Decl::Agent {
            name,
            model,
            system_prompt,
            tools,
            memory,
            semantic_memory,
            procedural_memory,
            pricing,
            fallback,
            retry,
            ..
        } => {
            out.push_str(&format!("{}agent {} = {{\n", sp, name));
            out.push_str(&format!("{}    model: ", sp));
            push_string_literal(out, model);
            out.push_str(",\n");
            if let Some(sp_) = system_prompt {
                out.push_str(&format!("{}    system_prompt: ", sp));
                push_string_literal(out, sp_);
                out.push_str(",\n");
            }
            if !tools.is_empty() {
                out.push_str(&format!("{}    tools: [{}],\n", sp, tools.join(", ")));
            }
            if let Some(m) = memory {
                out.push_str(&format!(
                    "{}    memory: {{ max_turns: {} }},\n",
                    sp, m.max_turns
                ));
            }
            if let Some(sm) = semantic_memory {
                out.push_str(&format!(
                    "{}    semantic_memory: {{ dimensions: {} }},\n",
                    sp, sm.dimensions
                ));
            }
            if let Some(pm) = procedural_memory {
                out.push_str(&format!("{}    procedural_memory: {{ namespace: ", sp));
                push_string_literal(out, &pm.namespace);
                out.push_str(" },\n");
            }
            if let Some(p) = pricing {
                out.push_str(&format!("{}    pricing: {{ input: ", sp));
                fmt_literal(out, &Literal::Float(p.input), had_unhandled);
                out.push_str(", output: ");
                fmt_literal(out, &Literal::Float(p.output), had_unhandled);
                out.push_str(" },\n");
            }
            if !fallback.is_empty() {
                out.push_str(&format!("{}    fallback: [", sp));
                for (i, f) in fallback.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    out.push_str("{ model: ");
                    push_string_literal(out, &f.model);
                    out.push_str(&format!(", on: [{}]", f.on.join(", ")));
                    if let Some(mt) = f.max_tokens {
                        out.push_str(&format!(", max_tokens: {}", mt));
                    }
                    out.push_str(" }");
                }
                out.push_str("],\n");
            }
            if let Some(r) = retry {
                out.push_str(&format!(
                    "{}    retry: {{ max_attempts: {}, backoff: ",
                    sp, r.max_attempts
                ));
                match &r.backoff {
                    crate::ast::AgentBackoff::Exponential {
                        initial_ms,
                        factor,
                        max_ms,
                    } => {
                        out.push_str(&format!(
                            "Exponential {{ initial_ms: {}, factor: ",
                            initial_ms
                        ));
                        fmt_literal(out, &Literal::Float(*factor), had_unhandled);
                        out.push_str(&format!(", max_ms: {} }}", max_ms));
                    }
                    crate::ast::AgentBackoff::Fixed { delay_ms } => {
                        out.push_str(&format!("Fixed {{ delay_ms: {} }}", delay_ms));
                    }
                }
                out.push_str(" },\n");
            }
            out.push_str(&format!("{}}}\n", sp));
        }
        Decl::Database { name, tables, .. } => {
            out.push_str(&format!("{}database {} {{\n", sp, name));
            for table in tables {
                out.push_str(&format!("{}    {} {{\n", sp, table.name));
                for col in &table.columns {
                    out.push_str(&format!(
                        "{}        {}: {}",
                        sp,
                        col.name,
                        fmt_type(&col.col_type, had_unhandled)
                    ));
                    if !col.modifiers.is_empty() {
                        out.push_str(&format!(" {}", col.modifiers.join(" ")));
                    }
                    // The parser permits modifier lists to span newlines.
                    // A comma explicitly terminates this column.
                    out.push_str(",\n");
                }
                out.push_str(&format!("{}    }}\n", sp));
            }
            out.push_str(&format!("{}}}\n", sp));
        }
        Decl::CrdtDecl { name, fields, .. } => {
            out.push_str(&format!("{}crdt {} {{\n", sp, name));
            for (fname, cty, fty, default) in fields {
                out.push_str(&format!(
                    "{}    {} {}: {} = ",
                    sp,
                    cty.keyword(),
                    fname,
                    fmt_type(fty, had_unhandled)
                ));
                fmt_expr(out, default, indent + 4, had_unhandled);
                out.push('\n');
            }
            out.push_str(&format!("{}}}\n", sp));
        }
        Decl::NamedHandler { name, handlers, .. } => {
            out.push_str(&format!("{}handler {} = {{\n", sp, name));
            for h in handlers {
                out.push_str(&format!("{}    | {}.{}(", sp, h.effect_name, h.op_name));
                for (j, p) in h.params.iter().enumerate() {
                    if j > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(p);
                }
                out.push(')');
                if h.resume {
                    out.push_str(" resume");
                }
                out.push_str(" => ");
                fmt_expr(out, &h.body, indent + 4, had_unhandled);
                out.push('\n');
            }
            out.push_str(&format!("{}}}\n", sp));
        }
        Decl::Class {
            name,
            type_params,
            type_param_constraints,
            super_classes,
            methods,
            ..
        } => {
            out.push_str(&format!("{}class {}", sp, name));
            if !type_params.is_empty() {
                out.push('[');
                for (i, param) in type_params.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(param);
                    if let Some((_, _, constraints)) = type_param_constraints
                        .iter()
                        .find(|(name, _, _)| name == param)
                    {
                        out.push_str(": ");
                        out.push_str(&constraints.join(" + "));
                    }
                }
                out.push(']');
            }
            if !super_classes.is_empty() {
                out.push_str(&format!(" : {}", super_classes.join(" + ")));
            }
            out.push_str(" {\n");
            for m in methods {
                out.push_str(&format!("{}    fn {}(", sp, m.name));
                for (j, (pn, pt)) in m.params.iter().enumerate() {
                    if j > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(pn);
                    // Untyped params are stored as Unit (the parser's sentinel);
                    // only emit an annotation for an explicitly-written type.
                    if !is_omittable_type(pt) {
                        out.push_str(&format!(": {}", fmt_type(pt, had_unhandled)));
                    }
                }
                out.push_str(")");
                // Untyped methods default to a Unit return; only emit -> when explicit.
                if !is_omittable_type(&m.return_type) {
                    out.push_str(&format!(" -> {}", fmt_type(&m.return_type, had_unhandled)));
                }
                if let Some(db) = &m.default_body {
                    out.push_str(" = ");
                    fmt_expr(out, db, indent + 8, had_unhandled);
                }
                out.push('\n');
            }
            out.push_str(&format!("{}}}\n", sp));
        }
        Decl::Impl {
            class_name,
            type_params,
            for_type,
            methods,
            ..
        } => {
            out.push_str(&format!("{}impl {}", sp, class_name));
            if !type_params.is_empty() {
                out.push_str(&format!("[{}]", type_params.join(", ")));
            }
            out.push_str(&format!(" {} {{\n", fmt_type(for_type, had_unhandled)));
            for m in methods {
                out.push_str(&format!("{}    fn {}(", sp, m.name));
                for (j, (pn, pt)) in m.params.iter().enumerate() {
                    if j > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(pn);
                    if !is_omittable_type(pt) {
                        out.push_str(&format!(": {}", fmt_type(pt, had_unhandled)));
                    }
                }
                out.push_str(")");
                if !is_omittable_type(&m.return_type) {
                    out.push_str(&format!(" -> {}", fmt_type(&m.return_type, had_unhandled)));
                }
                out.push_str(" = ");
                fmt_expr(out, &m.body, indent + 4, had_unhandled);
                out.push('\n');
            }
            out.push_str(&format!("{}}}\n", sp));
        }
        Decl::LetBinding {
            name,
            type_ann,
            value,
            mutable,
            ..
        } => {
            if *mutable {
                // Module-level mutable declarations currently parse as
                // `let var name = ...`; bare `var` is expression-position
                // syntax. Preserve declaration scope until a later syntax RFC
                // deliberately unifies the two forms.
                out.push_str(&format!("{}let var ", sp));
            } else {
                out.push_str(&format!("{}let ", sp));
            }
            out.push_str(name);
            if let Some(t) = type_ann {
                out.push_str(&format!(": {}", fmt_type(t, had_unhandled)));
            }
            out.push_str(" = ");
            fmt_expr(out, value, indent, had_unhandled);
            out.push('\n');
        }
        Decl::Signal { name, ty, init, .. } => {
            out.push_str(&format!("{}signal {}", sp, name));
            out.push_str(&format!(": {}", fmt_type(ty, had_unhandled)));
            out.push_str(" = ");
            fmt_expr(out, init, indent, had_unhandled);
            out.push('\n');
        }
        Decl::Given {
            name, ty, value, ..
        } => {
            out.push_str(&format!("{}given {}", sp, name));
            if let Some(t) = ty {
                out.push_str(&format!(": {}", fmt_type(t, had_unhandled)));
            }
            out.push_str(" = ");
            fmt_expr(out, value, indent, had_unhandled);
            out.push('\n');
        }
        Decl::StateMachine {
            name,
            states,
            events,
            entry_hooks,
            exit_hooks,
            ..
        } => {
            out.push_str(&format!("{}state_machine {} {{\n", sp, name));
            for st in states {
                out.push_str(&format!("{}    state {}\n", sp, st));
            }
            if !events.is_empty() {
                out.push('\n');
            }
            for ev in events {
                out.push_str(&format!("{}    event {}(", sp, ev.name));
                fmt_params(out, &ev.params, had_unhandled);
                out.push_str(&format!("): {}\n", ev.target));
            }
            if !entry_hooks.is_empty() || !exit_hooks.is_empty() {
                out.push('\n');
            }
            for (state, body) in entry_hooks {
                out.push_str(&format!("{}    on_entry {} ", sp, state));
                fmt_expr(out, body, indent + 4, had_unhandled);
                out.push('\n');
            }
            for (state, body) in exit_hooks {
                out.push_str(&format!("{}    on_exit {} ", sp, state));
                fmt_expr(out, body, indent + 4, had_unhandled);
                out.push('\n');
            }
            out.push_str(&format!("{}}}\n", sp));
        }
        Decl::RecordType {
            name,
            type_params,
            fields,
            derives,
            public,
            ..
        } => {
            if *public || !type_params.is_empty() || !derives.is_empty() {
                had_unhandled.unsupported = true;
                return;
            }
            out.push_str(&format!("{}type {}", sp, name));
            if !type_params.is_empty() {
                out.push_str(&format!("[{}]", type_params.join(", ")));
            }
            out.push_str(" = {\n");
            for (fname, fty) in fields {
                out.push_str(&format!(
                    "{}    {}: {},\n",
                    sp,
                    fname,
                    fmt_type(fty, had_unhandled)
                ));
            }
            out.push_str(&format!("{}}}", sp));
            if *public {
                out.push_str(" // public");
            }
            out.push('\n');
        }
    }
}

fn fmt_expr(out: &mut String, expr: &Expr, indent: usize, had_unhandled: &mut FormatState) {
    fmt_expr_in_context(out, expr, indent, had_unhandled, false);
}

// A non-atomic operand may otherwise absorb or be absorbed by the surrounding
// operator. Group it conservatively rather than duplicate the Pratt parser's
// precedence/associativity table. Parentheses are transparent in its AST.
// Postfix chains and delimited data literals are already self-contained; their
// own operand positions are formatted through this same helper.
fn fmt_operand(out: &mut String, expr: &Expr, indent: usize, had_unhandled: &mut FormatState) {
    let group = !matches!(
        expr,
        Expr::Literal(..)
            | Expr::Var(..)
            | Expr::SelfRef(..)
            | Expr::App { .. }
            | Expr::FieldAccess { .. }
            | Expr::Index { .. }
            | Expr::Tuple(..)
            | Expr::Array(..)
            | Expr::Record(..)
            | Expr::RecordUpdate { .. }
    );
    if group {
        out.push('(');
    }
    fmt_expr(out, expr, indent, had_unhandled);
    if group {
        out.push(')');
    }
}

// The conditional parser treats a leading brace as an explicit block rather
// than applying ordinary record/update expression disambiguation. Preserve
// non-block branch values even when a compound expression (e.g. field access
// on a record literal) begins with a brace in the emitted spelling.
fn fmt_if_branch(
    out: &mut String,
    expr: &Expr,
    indent: usize,
    had_unhandled: &mut FormatState,
    following_else: bool,
) {
    let start = out.len();
    let is_block = matches!(expr, Expr::Block { .. });
    if following_else && !is_block {
        fmt_operand(out, expr, indent, had_unhandled);
    } else {
        fmt_expr(out, expr, indent, had_unhandled);
    }
    if !is_block && out[start..].starts_with('{') {
        out.insert(start, '(');
        out.push(')');
    }
}

// Only block statement positions may flatten the parser's continuation
// representation. A value/operand must never acquire sibling statements.
fn fmt_statement(out: &mut String, expr: &Expr, indent: usize, had_unhandled: &mut FormatState) {
    fmt_expr_in_context(out, expr, indent, had_unhandled, true);
}

fn fmt_expr_in_context(
    out: &mut String,
    expr: &Expr,
    indent: usize,
    had_unhandled: &mut FormatState,
    statement: bool,
) {
    let sp = " ".repeat(indent);
    match expr {
        Expr::FString(parts, _) => {
            out.push_str("f\"");
            for part in parts {
                match part {
                    Expr::Literal(Literal::String(s), _) => push_escaped_string_content(out, s),
                    e => {
                        out.push_str("{");
                        fmt_expr(out, e, indent, had_unhandled);
                        out.push('}');
                    }
                }
            }
            out.push('"');
        }
        Expr::Literal(lit, _) => fmt_literal(out, lit, had_unhandled),
        Expr::Var(name, _) => out.push_str(name),
        Expr::SelfRef(_) => out.push_str("self"),
        Expr::Let {
            name,
            ty,
            value,
            body,
            mutable,
            let_in,
            span,
        } => {
            // Never flatten a parser-generated expression-scoped binding
            // into sibling statements (or capture following source siblings).
            // Require both statement context and verified source provenance.
            // A named module binding lowered into an expression cannot be
            // written as 'let _': the expression parser treats it as a discard.
            if (!*mutable && name == "_")
                || (!*let_in
                    && (!statement || !had_unhandled.is_source_binding(*span, name, *mutable)))
            {
                had_unhandled.unsupported = true;
                return;
            }
            if *mutable {
                out.push_str(&format!("var {}", name));
            } else {
                out.push_str(&format!("let {}", name));
            }
            if let Some(ty) = ty {
                out.push_str(&format!(": {}", fmt_type(ty, had_unhandled)));
            }
            out.push_str(" = ");
            fmt_expr(out, value, indent, had_unhandled);

            if *let_in {
                // Preserve explicitly expression-scoped `let ... in ...`.
                out.push_str(" in\n");
                fmt_expr(out, body, indent, had_unhandled);
            } else {
                // Statement bindings are represented as nested Let nodes by the
                // parser. Flatten the synthetic body back into straightforward
                // sequential source instead of introducing `in { ... }`.
                let empty_body = matches!(
                    body.as_ref(),
                    Expr::Block { exprs, span }
                        if exprs.is_empty() && span.start == 0 && span.end == 0
                ) || matches!(
                    body.as_ref(),
                    Expr::Literal(Literal::Unit, span)
                        if span.start == 0 && span.end == 0
                );
                if !empty_body {
                    fmt_after_statement(out, |out| match body.as_ref() {
                        Expr::Block { span, .. } if *span == Span::default() => {
                            fmt_block_body(out, body, indent, had_unhandled);
                        }
                        other => {
                            out.push_str(&sp);
                            fmt_statement(out, other, indent, had_unhandled);
                        }
                    });
                }
            }
        }
        Expr::If {
            cond,
            then_branch,
            else_branch,
            ..
        } => {
            out.push_str("if ");
            fmt_expr(out, cond, indent, had_unhandled);
            out.push_str(" then ");
            // An undelimited inner conditional can consume our else. Group
            // complex expression branches when another else follows; a
            // source block already provides its own boundary.
            fmt_if_branch(
                out,
                then_branch,
                indent,
                had_unhandled,
                else_branch.is_some(),
            );
            if let Some(e) = else_branch {
                out.push_str(" else ");
                fmt_if_branch(out, e, indent, had_unhandled, false);
            }
        }
        Expr::App { func, args, .. } => {
            fmt_operand(out, func, indent, had_unhandled);
            out.push('(');
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                fmt_expr(out, a, indent, had_unhandled);
            }
            out.push(')');
        }
        Expr::Lambda {
            params,
            ret_type,
            body,
            effect,
            ..
        } => {
            // The source lambda grammar has no effect annotation position.
            // Refuse synthetic metadata rather than silently drop it.
            if effect.is_some() {
                had_unhandled.unsupported = true;
                return;
            }
            out.push_str("fn(");
            fmt_params(out, params, had_unhandled);
            out.push(')');
            if let Some(ty) = ret_type {
                let text = fmt_type(ty, had_unhandled);
                // In lambda syntax, an arrow immediately followed by a brace
                // introduces the body, not a return annotation. Group record
                // types to keep that delimiter unambiguous.
                if matches!(ty, Type::Record(_)) {
                    out.push_str(&format!(" -> ({text})"));
                } else {
                    out.push_str(&format!(" -> {text}"));
                }
            }
            // Preserve a block as a block and an expression as an expression;
            // do not introduce a second scope around an existing body.
            out.push(' ');
            fmt_expr(out, body, indent, had_unhandled);
        }
        Expr::Binary {
            op, left, right, ..
        } => {
            // Prefix operators bind more tightly than comparisons. Leave
            // a unary left operand ungrouped so an 'if' condition can start
            // with the operator instead of the rejected leading '('.
            if *op == BinOp::Assign && matches!(left.as_ref(), Expr::Var(..)) {
                // An ungrouped variable assignment parses as Expr::Assign,
                // which validates mutability differently from this binary node.
                out.push('(');
                fmt_expr(out, left, indent, had_unhandled);
                out.push(')');
            } else if matches!(left.as_ref(), Expr::Unary { .. })
                && matches!(
                    op,
                    BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
                )
            {
                fmt_expr(out, left, indent, had_unhandled);
            } else {
                fmt_operand(out, left, indent, had_unhandled);
            }
            out.push_str(&format!(" {} ", op_sym(*op)));
            // Assignment is the lowest, right-associative operator. Its RHS
            // already consumes the complete operand; keep common x = y + z
            // readable without unneeded outer parentheses.
            if *op == BinOp::Assign {
                fmt_expr(out, right, indent, had_unhandled);
            } else {
                fmt_operand(out, right, indent, had_unhandled);
            }
        }
        Expr::Match {
            scrutinee, arms, ..
        } => {
            out.push_str("match ");
            fmt_expr(out, scrutinee, indent, had_unhandled);
            out.push_str(" {\n");
            for (pat, guard, body) in arms {
                out.push_str(&format!("{}    | ", sp));
                fmt_pat(out, pat, had_unhandled);
                if let Some(g) = guard {
                    out.push_str(" if ");
                    fmt_expr(out, g, indent + 4, had_unhandled);
                }
                out.push_str(" => ");
                fmt_expr(out, body, indent + 4, had_unhandled);
                out.push('\n');
            }
            out.push_str(&format!("{}}}", sp));
        }
        Expr::Resume { value, .. } => {
            out.push_str("resume(");
            fmt_expr(out, value, indent, had_unhandled);
            out.push(')');
        }
        Expr::Block { exprs, .. } | Expr::Par { exprs, .. } => {
            if matches!(expr, Expr::Par { .. }) {
                out.push_str("par ");
            }
            out.push_str("{\n");
            if !exprs.is_empty() {
                fmt_statements(out, exprs, indent + 4, had_unhandled);
                out.push('\n');
            }
            out.push_str(&format!("{}}}", sp));
        }
        Expr::Perform {
            effect, op, args, ..
        } => {
            out.push_str(&format!("perform {}.{}(", effect, op));
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                fmt_expr(out, a, indent, had_unhandled);
            }
            out.push(')');
        }
        Expr::GrainRef {
            grain_type, key, ..
        } => {
            out.push_str("Grain(");
            push_string_literal(out, grain_type);
            out.push_str(", ");
            fmt_expr(out, key, indent, had_unhandled);
            out.push(')');
        }
        Expr::Pipe { left, right, .. } => {
            fmt_operand(out, left, indent, had_unhandled);
            out.push_str(" |> ");
            fmt_operand(out, right, indent, had_unhandled);
        }
        Expr::FieldAccess { expr, field, .. } => {
            fmt_operand(out, expr, indent, had_unhandled);
            out.push_str(&format!(".{}", field));
        }
        Expr::Tuple(elems, _) => {
            out.push('(');
            for (i, e) in elems.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                fmt_expr(out, e, indent, had_unhandled);
            }
            if elems.len() == 1 {
                out.push(',');
            }
            out.push(')');
        }
        Expr::Record(fields, _) => {
            out.push_str("{ ");
            for (i, (nm, val)) in fields.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&format!("{}: ", nm));
                fmt_expr(out, val, indent, had_unhandled);
            }
            out.push_str(" }");
        }
        Expr::RecordUpdate { base, fields, .. } => {
            out.push_str("{ ");
            fmt_operand(out, base, indent, had_unhandled);
            out.push_str(" .. ");
            for (i, (nm, val)) in fields.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&format!("{} = ", nm));
                fmt_expr(out, val, indent, had_unhandled);
            }
            out.push_str(" }");
        }
        Expr::Consume { expr, .. } => {
            out.push_str("consume ");
            fmt_expr(out, expr, indent, had_unhandled);
        }
        Expr::Recover { body, .. } => {
            out.push_str("recover ");
            fmt_expr(out, body, indent, had_unhandled);
        }
        Expr::Return(value, _) => {
            out.push_str("return");
            if let Some(v) = value {
                out.push(' ');
                fmt_expr(out, v, indent, had_unhandled);
            }
        }
        Expr::Break(value, _) => {
            out.push_str("break");
            if let Some(value) = value {
                out.push(' ');
                fmt_expr(out, value, indent, had_unhandled);
            }
        }
        Expr::Array(elems, _) => {
            out.push('[');
            for (i, e) in elems.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                fmt_expr(out, e, indent, had_unhandled);
            }
            out.push(']');
        }
        Expr::Index { arr, idx, .. } => {
            fmt_operand(out, arr, indent, had_unhandled);
            out.push('[');
            fmt_expr(out, idx, indent, had_unhandled);
            out.push(']');
        }
        Expr::Unary { op, expr, .. } => {
            match op {
                crate::ast::UnOp::Ref(cap) => {
                    // `&iso x` — the capability keyword must be separated
                    // from the operand, or `&isox` re-parses as ref-cap `&` of
                    // the identifier `isox`.
                    out.push_str(&format!("&{} ", cap));
                }
                other => out.push_str(&op_sym_unary(*other)),
            }
            fmt_operand(out, expr, indent, had_unhandled);
        }
        Expr::Assign { target, value, .. } => {
            fmt_operand(out, target, indent, had_unhandled);
            out.push_str(" = ");
            fmt_expr(out, value, indent, had_unhandled);
        }
        Expr::While { cond, body, .. } => {
            out.push_str("while ");
            fmt_expr(out, cond, indent, had_unhandled);
            // The parser accepts a body expression, not only a block.
            // Preserve the existing scope instead of inventing a block.
            out.push(' ');
            fmt_expr(out, body, indent, had_unhandled);
        }
        Expr::For {
            var,
            iterable,
            body,
            ..
        } => {
            out.push_str(&format!("for {} in ", var));
            fmt_expr(out, iterable, indent, had_unhandled);
            // The parser accepts a body expression, not only a block.
            // Preserve the existing scope instead of inventing a block.
            out.push(' ');
            fmt_expr(out, body, indent, had_unhandled);
        }
        Expr::LetRec {
            name,
            params,
            value,
            body,
            ..
        } => {
            out.push_str(&format!("let rec {}(", name));
            fmt_params(out, params, had_unhandled);
            out.push_str(") = ");
            fmt_expr(out, value, indent, had_unhandled);
            // parse_let_rec_named requires an explicit 'in' even in a block.
            // Do not flatten this body into following sibling statements.
            out.push_str(" in\n");
            fmt_expr(out, body, indent, had_unhandled);
        }
        Expr::Send {
            actor,
            behavior,
            args,
            remote,
            ..
        } => {
            if *remote {
                // The operator form has no explicit remote marker, so preserve
                // distributed semantics with the keyword spelling.
                out.push_str("send remote ");
                fmt_expr(out, actor, indent, had_unhandled);
                out.push_str(&format!(" {}(", behavior));
            } else {
                // Canonical local send: visually preserves the actor boundary
                // while avoiding a second ordinary keyword-call spelling.
                // The postfix send operator binds before prefix/binary
                // expressions, so delimit any non-atomic receiver.
                let group = !matches!(actor.as_ref(), Expr::Var(..) | Expr::SelfRef(..));
                if group {
                    out.push('(');
                }
                fmt_expr(out, actor, indent, had_unhandled);
                if group {
                    out.push(')');
                }
                out.push_str(&format!(" ! {}(", behavior));
            }
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                fmt_expr(out, a, indent, had_unhandled);
            }
            out.push(')');
        }
        Expr::Ask {
            actor,
            behavior,
            args,
            remote,
            timeout_ms,
            ..
        } => {
            out.push_str("ask ");
            if *remote {
                out.push_str("remote ");
            }
            fmt_expr(out, actor, indent, had_unhandled);
            out.push_str(&format!(" {}(", behavior));
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                fmt_expr(out, a, indent, had_unhandled);
            }
            out.push(')');
            if let Some(ms) = timeout_ms {
                out.push_str(&format!(" timeout {}", ms));
            }
        }
        Expr::Spawn {
            actor_type,
            init,
            positional_args,
            register_as,
            target_node,
            capabilities,
            ..
        } => {
            out.push_str("spawn");
            if let Some(node) = target_node {
                out.push('@');
                fmt_expr(out, node, indent, had_unhandled);
            }
            out.push(' ');
            fmt_expr(out, actor_type, indent, had_unhandled);
            // The parser distinguishes positional arguments from named
            // state initialization. HIR lowering reads init, not assignments
            // passed as positional arguments; never convert between the forms.
            if let Some(pos) = positional_args {
                if !init.is_empty() {
                    had_unhandled.unsupported = true;
                    return;
                }
                out.push('(');
                for (i, arg) in pos.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    fmt_expr(out, arg, indent, had_unhandled);
                }
                out.push(')');
            } else if init.is_empty() {
                out.push_str(" {}");
            } else {
                out.push_str(" {\n");
                for (name, value) in init {
                    out.push_str(&format!("{}    {} = ", sp, name));
                    fmt_expr(out, value, indent + 4, had_unhandled);
                    out.push_str(";\n");
                }
                out.push_str(&format!("{}}}", sp));
            }
            if !capabilities.is_empty() {
                out.push_str(" with [");
                for (i, cap) in capabilities.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    match cap.parse::<AuthorityGrant>() {
                        Ok(grant) => out.push_str(&grant.to_source_syntax()),
                        Err(_) => {
                            // Parsed source should never carry malformed authority
                            // metadata. Refuse to format rather than emit source that
                            // silently changes or drops authority.
                            had_unhandled.unsupported = true;
                        }
                    }
                }
                out.push(']');
            }
            if let Some(reg) = register_as {
                out.push_str(" as ");
                push_string_literal(out, reg);
            }
        }
        Expr::Handle { body, handlers, .. } => {
            out.push_str("handle ");
            // A prefix expression (notably spawn) can consume the handler's
            // "with" delimiter as its own syntax. Retain the body boundary.
            fmt_operand(out, body, indent, had_unhandled);
            out.push_str(" with {\n");
            for h in handlers {
                out.push_str(&format!("{}    | {}.{}(", sp, h.effect_name, h.op_name));
                for (j, p) in h.params.iter().enumerate() {
                    if j > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(p);
                }
                out.push(')');
                if h.resume {
                    out.push_str(" resume");
                }
                out.push_str(" => ");
                fmt_expr(out, &h.body, indent + 4, had_unhandled);
                out.push('\n');
            }
            out.push_str(&format!("{}}}", sp));
        }
        Expr::Receive { arms, after, .. } => {
            out.push_str("receive {\n");
            for (bname, pats, guard, body) in arms {
                out.push_str(&format!("{}    | {}(", sp, bname));
                for (j, p) in pats.iter().enumerate() {
                    if j > 0 {
                        out.push_str(", ");
                    }
                    fmt_pat(out, p, had_unhandled);
                }
                out.push(')');
                if let Some(g) = guard {
                    out.push_str(" if ");
                    fmt_expr(out, g, indent + 4, had_unhandled);
                }
                out.push_str(" => ");
                fmt_expr(out, body, indent + 4, had_unhandled);
                out.push('\n');
            }
            out.push_str(&format!("{}}}", sp));
            if let Some((ms, tb)) = after {
                out.push_str(" after ");
                fmt_expr(out, ms, indent, had_unhandled);
                out.push_str(" => ");
                fmt_expr(out, tb, indent, had_unhandled);
            }
        }
        Expr::Emit { event, args, .. } => {
            out.push_str(&format!("emit {}(", event));
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                fmt_expr(out, a, indent, had_unhandled);
            }
            out.push(')');
        }
        Expr::Migrate { actor, node, .. } => {
            out.push_str("migrate ");
            fmt_expr(out, actor, indent, had_unhandled);
            out.push_str(" to ");
            fmt_expr(out, node, indent, had_unhandled);
        }
        Expr::CapAnnotate { expr, cap, .. } => {
            out.push('(');
            fmt_operand(out, expr, indent, had_unhandled);
            out.push_str(&format!(" :cap {cap})"));
        }
        Expr::TypeAnnotate { expr, ty, .. } => {
            out.push('(');
            fmt_operand(out, expr, indent, had_unhandled);
            out.push_str(&format!(": {})", fmt_type(ty, had_unhandled)));
        }
        Expr::Defer {
            expr, error_only, ..
        } => {
            if *error_only {
                out.push_str("errdefer ");
            } else {
                out.push_str("defer ");
            }
            fmt_expr(out, expr, indent, had_unhandled);
        }
        Expr::Hide { names, body, .. } => {
            out.push_str("hide ");
            out.push_str(&names.join(", "));
            out.push(' ');
            fmt_expr(out, body, indent, had_unhandled);
        }
        Expr::Seal { names, body, .. } => {
            out.push_str("seal except ");
            out.push_str(&names.join(", "));
            out.push(' ');
            fmt_expr(out, body, indent, had_unhandled);
        }
        Expr::Panic(msg, _) => {
            out.push_str("panic(");
            push_string_literal(out, msg);
            out.push(')');
        }
    }
}

fn fmt_literal(out: &mut String, lit: &Literal, had_unhandled: &mut FormatState) {
    match lit {
        Literal::Int(n) => out.push_str(&n.to_string()),
        Literal::Float(f) => {
            if !f.is_finite() {
                had_unhandled.unsupported = true;
                return;
            }
            // Debug representation round-trips f64 and retains a decimal
            // point or exponent for integral-valued floats.
            out.push_str(&format!("{f:?}"));
        }
        Literal::String(s) => push_string_literal(out, s),
        Literal::Bool(b) => out.push_str(&b.to_string()),
        Literal::Nil => out.push_str("nil"),
        Literal::Unit => out.push_str("unit"),
    }
}

fn fmt_pat(out: &mut String, pat: &Pattern, had_unhandled: &mut FormatState) {
    match pat {
        Pattern::Wild => out.push('_'),
        Pattern::Var(name) => out.push_str(name),
        Pattern::Lit(lit) => fmt_literal(out, lit, had_unhandled),
        Pattern::Variant(name, Some(inner)) => {
            out.push_str(&format!("{}(", name));
            fmt_pat(out, inner, had_unhandled);
            out.push(')');
        }
        Pattern::Variant(name, None) => out.push_str(name),
        Pattern::Tuple(elems) => {
            out.push('(');
            for (i, p) in elems.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                fmt_pat(out, p, had_unhandled);
            }
            out.push(')');
        }
        Pattern::Record(fields) => {
            out.push('{');
            for (i, (name, pat)) in fields.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(name);
                out.push_str(": ");
                fmt_pat(out, pat, had_unhandled);
            }
            out.push('}');
        }
        Pattern::Alias(name, inner) => {
            out.push_str(name);
            out.push_str(" @ ");
            fmt_pat(out, inner, had_unhandled);
        }
    }
}

// Workflow braces delimit a single expression in the grammar, unlike an
// ordinary block expression. Do not unwrap an explicit nested block.
fn fmt_workflow_expr(
    out: &mut String,
    expr: &Expr,
    indent: usize,
    had_unhandled: &mut FormatState,
) {
    let sp = " ".repeat(indent);
    out.push_str("{\n");
    out.push_str(&" ".repeat(indent + 4));
    fmt_expr(out, expr, indent + 4, had_unhandled);
    out.push_str(&format!("\n{}}}", sp));
}

fn fmt_workflow_step(
    out: &mut String,
    step: &crate::ast::WorkflowStep,
    indent: usize,
    had_unhandled: &mut FormatState,
) {
    out.push_str(&format!("{}step {} ", " ".repeat(indent), step.name));
    fmt_workflow_expr(out, &step.body, indent, had_unhandled);
    if let Some(compensate) = &step.compensate {
        // Compensation follows the step body delimiter, not inside it.
        out.push_str(" compensate ");
        fmt_workflow_expr(out, compensate, indent, had_unhandled);
    }
    out.push('\n');
}

// Lambdas, recursive bindings and state-machine events share the parser's parameter grammar.
// Preserve both annotations; type rendering also propagates unsupported metadata.
fn fmt_params(out: &mut String, params: &[crate::ast::Param], had_unhandled: &mut FormatState) {
    for (i, param) in params.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        if let Some(cap) = param.cap {
            out.push_str(&format!("{cap} "));
        }
        out.push_str(&param.name);
        if let Some(ty) = &param.ty {
            out.push_str(&format!(": {}", fmt_type(ty, had_unhandled)));
        }
    }
}

// The Pratt parser skips newlines before postfix and infix operators.
// These characters can start a standalone expression as well as extend
// the preceding one. Keep a hard separator before such a statement.
fn fmt_after_statement(out: &mut String, render: impl FnOnce(&mut String)) {
    let boundary = out.len();
    out.push('\n');
    render(out);
    if out[boundary + 1..]
        .trim_start()
        .starts_with(['(', '[', '!', '-', '*', '&'])
    {
        out.insert(boundary, ';');
    }
}

fn fmt_statements(
    out: &mut String,
    exprs: &[Expr],
    indent: usize,
    had_unhandled: &mut FormatState,
) {
    let sp = " ".repeat(indent);
    for (i, expr) in exprs.iter().enumerate() {
        let mut render = |out: &mut String| {
            out.push_str(&sp);
            fmt_statement(out, expr, indent, had_unhandled);
        };
        if i == 0 {
            render(out);
        } else {
            fmt_after_statement(out, render);
        }
    }
}

/// Format a function/behavior body, unwrapping blocks to avoid double braces.
fn fmt_block_body(out: &mut String, body: &Expr, indent: usize, had_unhandled: &mut FormatState) {
    if let Expr::Block { exprs, .. } = body {
        fmt_statements(out, exprs, indent, had_unhandled);
    } else {
        out.push_str(&" ".repeat(indent));
        fmt_statement(out, body, indent, had_unhandled);
    }
}

fn op_sym(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Mod => "%",
        BinOp::Pow => "**",
        BinOp::Eq => "==",
        BinOp::Ne => "!=",
        BinOp::Lt => "<",
        BinOp::Gt => ">",
        BinOp::Le => "<=",
        BinOp::Ge => ">=",
        BinOp::And => "and",
        BinOp::Or => "or",
        BinOp::BitAnd => "&",
        BinOp::BitOr => "|||",
        BinOp::BitXor => "^",
        BinOp::Shl => "<<",
        BinOp::Shr => ">>",
        BinOp::Assign => "=",
        BinOp::Range => "..",
        BinOp::Pipe => "|>",
    }
}

fn push_escaped_string_content(out: &mut String, value: &str) {
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            c if c.is_control() => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
}

fn push_string_literal(out: &mut String, value: &str) {
    out.push('"');
    push_escaped_string_content(out, value);
    out.push('"');
}

// Type::Display is for diagnostics: it omits function effect/capability
// metadata and cannot distinguish nested arrow/reference associativity.
// Emit the source-representable subset explicitly, failing closed otherwise.
fn fmt_type(ty: &Type, had_unhandled: &mut FormatState) -> String {
    match ty {
        Type::Primitive(_) => ty.to_string(),
        Type::Tuple(types) if types.len() != 1 => {
            let types = types
                .iter()
                .map(|ty| fmt_type(ty, had_unhandled))
                .collect::<Vec<_>>();
            format!("({})", types.join(", "))
        }
        Type::Record(fields)
            if fields
                .iter()
                .all(|(name, _)| name != crate::types::RECORD_ROW_TAIL_FIELD) =>
        {
            let fields = fields
                .iter()
                .map(|(name, ty)| format!("{name}: {}", fmt_type(ty, had_unhandled)))
                .collect::<Vec<_>>();
            format!("{{ {} }}", fields.join(", "))
        }
        Type::Array(inner) => format!("[{}]", fmt_type(inner, had_unhandled)),
        Type::Reference { cap, inner } => format!("&{cap} {}", fmt_type(inner, had_unhandled)),
        Type::Function {
            param,
            ret,
            effect,
            cap,
        } => {
            // Parenthesize a function type itself so it remains atomic in
            // nested arrows, reference types, or declaration signatures.
            let mut text = format!(
                "({} -> {}",
                fmt_type(param, had_unhandled),
                fmt_type(ret, had_unhandled)
            );
            if !matches!(effect, EffectRow::Closed(effects) if effects.is_empty()) {
                text.push_str(&format!(" ! {}", fmt_effect_row(effect, had_unhandled)));
            }
            if *cap != Capability::Ref {
                text.push_str(&format!(": {cap}"));
            }
            text.push(')');
            text
        }
        Type::Nominal { name, .. } => name.clone(),
        Type::App { constructor, args }
            if !args.is_empty()
                && matches!(
                    constructor.as_ref(),
                    Type::Primitive(_) | Type::Nominal { .. }
                ) =>
        {
            let constructor = fmt_type(constructor, had_unhandled);
            let args = args
                .iter()
                .map(|ty| fmt_type(ty, had_unhandled))
                .collect::<Vec<_>>();
            format!("{constructor}[{}]", args.join(", "))
        }
        // Inference variables, expanded variants, schemes, and other
        // internal-only types lack sufficient original source information.
        _ => {
            had_unhandled.unsupported = true;
            String::new()
        }
    }
}

fn fmt_effect_row(effect: &EffectRow, had_unhandled: &mut FormatState) -> String {
    match effect {
        EffectRow::Closed(_) => effect.to_string(),
        // The parser stores a fresh region, not the source row variable name.
        EffectRow::Open(..) => {
            had_unhandled.unsupported = true;
            String::new()
        }
    }
}

/// Only omitted class/impl annotations use the parser's Unit sentinel.
/// An explicit Type::Var is not omission: fmt_type refuses unrecoverable
/// type-parameter names rather than silently removing the annotation.
fn is_omittable_type(ty: &Type) -> bool {
    matches!(ty, Type::Primitive(crate::types::PrimitiveType::Unit))
}

fn op_sym_unary(op: crate::ast::UnOp) -> String {
    match op {
        crate::ast::UnOp::Neg => "-".to_string(),
        crate::ast::UnOp::Not => "!".to_string(),
        crate::ast::UnOp::Deref => "*".to_string(),
        crate::ast::UnOp::Ref(cap) => format!("&{}", cap),
    }
}

#[cfg(test)]
mod tests {
    use super::format_source;

    /// Formatting must be idempotent: formatting the formatted output is a
    /// no-op (returns the same text), so repeated `fmt` runs converge.
    fn assert_idempotent(src: &str) {
        let once = format_source(src).unwrap_or_else(|e| panic!("first format: {e}"));
        let twice = format_source(&once).unwrap_or_else(|e| panic!("reformat: {e}"));
        assert_eq!(
            once, twice,
            "formatting must be idempotent\n--- once ---\n{once}\n--- twice ---\n{twice}"
        );
    }

    #[test]
    fn test_fmt_effect_decl() {
        let src = r#"effect MyEffect {
    op: Int -> Bool
    op2: (Int, String) -> Bool
}"#;
        let out = format_source(src).expect("effect decl formats");
        assert!(out.contains("effect MyEffect {"), "got: {out}");
        assert!(out.contains("op: (Int) -> Bool"), "got: {out}");
        assert!(out.contains("op2: (Int, String) -> Bool"), "got: {out}");
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_import() {
        let out = format_source("import Foo::Bar").expect("import formats");
        assert!(out.contains("import Foo::Bar"), "got: {out}");
    }

    #[test]
    fn test_fmt_cap_ref_constructors() {
        // `&cap` must format with the capability keyword AND a space before
        // the operand: the old `op_sym_unary` printed "ref" for every Ref op
        // (destroying the capability), and a missing space made `&iso x`
        // re-parse as ref-cap `&` of the identifier `isox`.
        let src = r#"fn main() {
    let x = 5
    let r = &iso x
    let s = &val x
    *r + *s
}
"#;
        let out = format_source(src).expect("cap refs format");
        assert!(out.contains("&iso x"), "iso constructor lost: {out}");
        assert!(out.contains("&val x"), "val constructor lost: {out}");
        assert!(
            !out.contains("ref x"),
            "old 'ref' emission still present: {out}"
        );
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_class_and_impl() {
        let src = r#"class Eq[T] {
    fn eq(self, other) -> Bool
}
impl Eq Int {
    fn eq(self, other) = self == other
}"#;
        let out = format_source(src).expect("class/impl formats");
        assert!(out.contains("class Eq["), "got: {out}");
        assert!(out.contains("impl Eq Int"), "got: {out}");
        assert!(
            out.contains("fn eq(self, other) = self == other"),
            "got: {out}"
        );
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_agent() {
        let src = r#"agent MyAgent = {
    model: "gpt-4o",
    system_prompt: "You are helpful.",
    tools: [add, subtract],
    memory: { max_turns: 100 }
}"#;
        let out = format_source(src).expect("agent formats");
        assert!(out.contains("agent MyAgent = {"), "got: {out}");
        assert!(out.contains("model: \"gpt-4o\""), "got: {out}");
        assert!(out.contains("tools: [add, subtract]"), "got: {out}");
        assert!(out.contains("memory: { max_turns: 100 }"), "got: {out}");
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_workflow() {
        let src = "workflow PurchaseOrder { step validate { 1 } }";
        let out = format_source(src).expect("workflow formats");
        assert!(out.contains("workflow PurchaseOrder {"), "got: {out}");
        assert!(out.contains("step validate"), "got: {out}");
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_state_machine() {
        let src = r#"state_machine Tcp {
    state Closed
    state Connecting
    event connect(address): Connecting
    on_entry Connecting { 1 }
}"#;
        let out = format_source(src).expect("state_machine formats");
        assert!(out.contains("state_machine Tcp {"), "got: {out}");
        assert!(out.contains("state Closed"), "got: {out}");
        assert!(
            out.contains("event connect(address): Connecting"),
            "got: {out}"
        );
        assert!(out.contains("on_entry Connecting {"), "got: {out}");
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_extern() {
        let src = r#"extern "libm.so.6" {
    fn sqrt(x: Float) -> Float
}"#;
        let out = format_source(src).expect("extern formats");
        assert!(out.contains("extern \"libm.so.6\" {"), "got: {out}");
        assert!(out.contains("fn sqrt(x: Float) -> Float"), "got: {out}");
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_extern_refuses_erased_parameter_capabilities() {
        let mut accepted = Vec::new();
        for source in [
            r#"extern "example_native_library" { fn f(iso value: Int) -> Int }"#,
            "extern { fn f(val value: Int) -> Int }",
        ] {
            let _ = review_function(source);
            if let Ok(formatted) = format_source(source) {
                accepted.push((source, formatted));
            }
        }
        assert!(
            accepted.is_empty(),
            "lost extern parameter capabilities: {accepted:?}"
        );
    }

    #[test]
    fn test_fmt_crdt() {
        let src = "crdt C { gcounter hits: Int = 0 }";
        let out = format_source(src).expect("crdt formats");
        assert!(out.contains("crdt C {"), "got: {out}");
        assert!(out.contains("gcounter hits: Int = 0"), "got: {out}");
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_spawn_authority_roundtrips_all_grant_kinds() {
        let src = r#"
actor Worker { behavior ping() { 1 } }
fn main() {
    spawn Worker() with [
        Net::TcpOut("api.example.com:443"),
        Fs::Read("/tmp/in put"),
        Fs::Write("C:\\tmp\\\"out\""),
        Env::Read("HOME"),
        Secret::Read("stripe\nkey"),
        Vendor::Use("scope:alpha")
    ]
}"#;
        let out = format_source(src).expect("authority grants format");
        assert!(
            out.contains("Net::TcpOut(\"api.example.com:443\")"),
            "got: {out}"
        );
        assert!(out.contains("Fs::Read(\"/tmp/in put\")"), "got: {out}");
        assert!(out.contains("Env::Read(\"HOME\")"), "got: {out}");
        assert!(out.contains("Vendor::Use(\"scope:alpha\")"), "got: {out}");
        let tokens = crate::lexer::Lexer::new(&out)
            .lex()
            .expect("formatted source lexes");
        crate::parser::Parser::new(tokens)
            .parse_module()
            .expect("formatted authority source reparses");
        assert_eq!(format_source(&out).expect("second format succeeds"), out);
    }

    #[test]
    fn test_fmt_spawn_handle_receive() {
        let src = r#"
fn main() {
    let a = spawn Greeter();
    receive { | Msg(x) if x > 0 => x }
    emit Event(1)
}"#;
        let out = format_source(src).expect("spawn/receive/emit formats");
        assert!(out.contains("spawn Greeter()"), "got: {out}");
        assert!(out.contains("receive {"), "got: {out}");
        assert!(out.contains("emit Event(1)"), "got: {out}");
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_string_literals_escape_and_roundtrip() {
        let src = r#"fn main() { "a\nb\tc\"d\\e" }"#;
        let out = format_source(src).expect("escaped string formats");
        assert!(
            out.contains(r#""a\nb\tc\"d\\e""#),
            "formatter must re-escape decoded string data: {out}"
        );
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_module_mutable_binding_refuses_lossy_lowering() {
        for src in [
            "let var counter: Int = 0\n",
            "let var counter: Int = 0\ncounter",
            "let var counter: Int = 0\nfn main() { counter }",
            "let\nrec\nvar counter: Int = 0\n",
        ] {
            let _ = review_function(src);
            let error = format_source(src)
                .expect_err("module-level mutable bindings must be refused before lowering");
            assert!(error.contains("module-level mutable bindings"), "{error}");
        }
    }

    #[test]
    fn test_fmt_mutable_binding_in_named_module_preserves_declaration() {
        for src in [
            "module Counter { let var count: Int = 0 }",
            "module Outer { module Counter { let rec var count: Int = 0 } }",
        ] {
            let formatted = format_source(src).expect("named modules retain mutable declarations");
            assert!(formatted.contains("let var count: Int = 0"), "{formatted}");
            assert_idempotent(src);
        }
    }

    #[test]
    fn test_fmt_module_mutable_binding_requires_matching_source_provenance() {
        for src in [
            "module Counter { pub let var count: Int = 0 }",
            "module Counter { @tool() let var count: Int = 0 }",
            "module Counter { let var count: Int = 0 }\nlet var count: Int = 1\n",
        ] {
            let tokens = crate::lexer::Lexer::new(src).lex().expect("source lexes");
            crate::parser::Parser::new(tokens)
                .parse_module()
                .expect("source parses");
            assert!(format_source(src).is_err(), "{src}");
        }
    }

    #[test]
    fn test_fmt_rejects_immutable_binding_visibility_loss() {
        let src = "module Counter { pub let count: Int = 0 }";
        let _ = review_function(src);
        assert!(format_source(src).is_err(), "{src}");
    }

    #[test]
    fn test_fmt_rejects_immutable_binding_annotation_loss() {
        let src = "module Counter { @tool() let count: Int = 0 }";
        let _ = review_function(src);
        assert!(format_source(src).is_err(), "{src}");
    }

    #[test]
    fn test_fmt_var_preserves_mutability_and_type_annotation() {
        let src = r#"
fn main() {
    var count: Int = 0
    count = count + 1
    count
}"#;
        let out = format_source(src).expect("mutable binding formats");
        assert!(out.contains("var count: Int = 0"), "got: {out}");
        assert!(
            !out.contains("let count: Int = 0"),
            "mutability lost: {out}"
        );
        assert!(
            out.contains("var count: Int = 0\n    count = count + 1"),
            "statement-form var should stay sequential: {out}"
        );
        assert!(
            !out.contains("var count: Int = 0 in"),
            "synthetic in leaked: {out}"
        );
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_explicit_let_in_remains_expression_scoped() {
        let src = r#"
fn main() {
    let x = 1 in x + 1
}"#;
        let out = format_source(src).expect("let-in formats");
        assert!(out.contains("let x = 1 in"), "explicit let-in lost: {out}");
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_send_uses_bang_locally_and_preserves_remote() {
        let src = r#"
actor Worker {
    behavior ping(x: Int) { x }
}
fn main() {
    let w = spawn Worker()
    send w ping(1)
    send remote w ping(2)
}"#;
        let out = format_source(src).expect("send formats");
        assert!(
            out.contains("w ! ping(1)"),
            "local send not canonicalized: {out}"
        );
        assert!(
            out.contains("send remote w ping(2)"),
            "remote send semantics lost: {out}"
        );
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_ask_preserves_remote_and_timeout() {
        let src = r#"
actor Worker {
    behavior get() { 1 }
}
fn main() {
    let w = spawn Worker()
    ask remote w get() timeout 2500
}"#;
        let out = format_source(src).expect("ask formats");
        assert!(
            out.contains("ask remote w get() timeout 2500"),
            "remote ask transport metadata lost: {out}"
        );
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_rejects_generic_signatures_without_source_type_names() {
        let src = "fn identity[T](value: T) -> T = value";
        // Type::Var no longer carries the name "T", so current AST-based
        // formatting must refuse rather than emit an incorrect signature.
        assert!(format_source(src).is_err());
    }

    #[test]
    fn test_fmt_preserves_default_parameter_values() {
        let src = "fn answer(value: Int = 42) -> Int = value";
        let formatted = format_source(src).expect("defaults format");
        assert!(formatted.contains("value: Int = 42"), "{formatted}");
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_rejects_regular_comments_instead_of_deleting_them() {
        let src = "fn main() { // this comment must not disappear\n 42\n}";
        assert!(format_source(src).is_err());
    }

    #[test]
    fn test_fmt_rejects_doc_comments_instead_of_deleting_them() {
        let src = "/// public API docs\nfn answer() = 42";
        assert!(format_source(src).is_err());
    }

    #[test]
    fn test_fmt_does_not_confuse_url_literals_with_comments() {
        let src = "fn url() = \"https://example.com/path\"";
        let formatted = format_source(src).expect("URL in string literal is not a comment");
        assert!(
            formatted.contains("https://example.com/path"),
            "{formatted}"
        );
    }

    #[test]
    fn test_fmt_public_declarations_reject_erased_visibility() {
        let mut accepted = Vec::new();
        for src in [
            "pub given count: Int = 0",
            "pub module Counter { let count: Int = 0 }",
            "pub actor Counter { behavior count() { 0 } }",
            "module Counter { pub\n given count: Int = 0 }",
            "pub given count: Int = 0\nfn page() { <p>pub</p> }",
        ] {
            let tokens = crate::lexer::Lexer::new(src).lex().expect("source lexes");
            crate::parser::Parser::new(tokens)
                .parse_module()
                .expect("public declaration parses");
            if let Ok(formatted) = format_source(src) {
                accepted.push((src, formatted));
            }
        }
        assert!(accepted.is_empty(), "lost visibility: {accepted:?}");
    }

    #[test]
    fn test_fmt_public_declarations_distinguish_literal_text() {
        let src = r#"fn label() = "pub"
fn page() { <section><p>pub</p></section> }"#;
        let formatted = format_source(src).expect("literal text is not visibility");
        assert!(formatted.contains(r#"text("pub")"#), "{formatted}");
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_rejects_capability_consumed_before_parameter_fallback() {
        let mut accepted = Vec::new();
        for source in [
            "class C { fn m(iso self: Int) -> Unit }",
            "impl C Int { fn m(iso self: Int) -> Unit = unit }",
            "fn f(iso Value: Int) = Value",
            "fn f(iso ask: Int) = 0",
        ] {
            let _ = review_function(source);
            if let Ok(formatted) = format_source(source) {
                accepted.push((source, formatted));
            }
        }
        assert!(
            accepted.is_empty(),
            "lost parameter capabilities: {accepted:?}"
        );
    }

    #[test]
    fn test_fmt_full_review_rejects_erased_method_capabilities() {
        for source in [
            "class C { fn m(iso value: Int) -> Unit }",
            "impl C Int { fn m(iso value: Int) -> Unit = unit }",
        ] {
            let _ = review_function(source);
            assert!(
                format_source(source).is_err(),
                "lost method capability: {source}"
            );
        }
    }

    #[test]
    fn test_fmt_full_review_rejects_erased_dynamic_ask_timeout() {
        for source in [
            "fn poll(worker, delay) = ask remote worker ping() timeout delay",
            "fn poll(worker, delay) = ask worker ping() timeout delay()",
        ] {
            let _ = review_function(source);
            assert!(
                format_source(source).is_err(),
                "lost dynamic ask timeout: {source}"
            );
        }
    }

    #[test]
    fn test_fmt_full_review_rejects_lowered_module_underscore_binding() {
        use crate::ast::{Decl, Expr};
        let source = "let _: Int = 7\nfn main() = _";
        let Decl::Function { body, .. } = review_function(source) else {
            panic!("expected lowered main");
        };
        assert!(matches!(body, Expr::Let { name, .. } if name == "_"));
        assert!(
            format_source(source).is_err(),
            "lowered underscore would become a discard"
        );
    }

    #[test]
    fn test_fmt_full_review_preserves_binary_assignment() {
        use crate::ast::{BinOp, Decl, Expr};
        let source = "fn f(x: Int) { (x) = 2 }";
        let verify = |text| {
            let Decl::Function {
                body: Expr::Block { exprs, .. },
                ..
            } = review_function(text)
            else {
                panic!("expected a function block: {text}");
            };
            assert!(
                matches!(exprs.as_slice(),
                [Expr::Binary { op: BinOp::Assign, left, .. }]
                    if matches!(left.as_ref(), Expr::Var(name, _) if name == "x")),
                "assignment parse shape changed: {text}"
            );
        };
        verify(source);
        verify(&format_source(source).expect("grouped variable assignment formats"));
        assert_idempotent(source);
    }

    #[test]
    fn test_fmt_full_review_preserves_receive_after_clause() {
        use crate::ast::{Expr, Literal};
        let source = "fn f(value = receive { | message(n) => n } after 100 => { 0 }) = value";
        let verify = |text| {
            let Expr::Receive {
                arms,
                after: Some((delay, body)),
                ..
            } = review_default_expr(text)
            else {
                panic!("expected a receive with timeout: {text}");
            };
            assert_eq!(arms[0].0, "message");
            assert!(matches!(
                delay.as_ref(),
                Expr::Literal(Literal::Int(100), _)
            ));
            assert!(matches!(body.as_ref(), Expr::Block { exprs, .. }
                if matches!(exprs.as_slice(), [Expr::Literal(Literal::Int(0), _)])));
        };
        verify(source);
        let formatted = format_source(source).expect("receive with timeout formats");
        verify(&formatted);
        assert_idempotent(source);
    }

    #[test]
    fn test_fmt_declaration_metadata_rejects_erased_actor_annotations() {
        for src in [
            "@tool() actor Counter { behavior count() { 0 } }",
            "module Counter { @tool() given count: Int = 0 }",
            "@tool() actor Counter { behavior page() { <p>pub</p> } }",
        ] {
            let _ = review_function(src);
            assert!(
                format_source(src).is_err(),
                "lost declaration annotation: {src}"
            );
        }
    }

    #[test]
    fn test_fmt_declaration_metadata_in_html_formats() {
        let mut errors = Vec::new();
        for (src, text) in [
            (
                r#"fn page() { <p title="label">pub</p> }"#,
                r#"text("pub")"#,
            ),
            ("fn page() { <p><b>word</b>pub</p> }", r#"text("pub")"#),
            (
                "fn page(value) { <p>{value}ensures</p> }",
                r#"text("ensures")"#,
            ),
            ("fn page() { <p pub>requires</p> }", r#"text("requires")"#),
            ("fn page() { <p>let var</p> }", r#"text("var")"#),
        ] {
            let _ = review_function(src);
            match format_source(src) {
                Ok(formatted) => {
                    assert!(formatted.contains(text), "{formatted}");
                    assert_idempotent(src);
                }
                Err(error) => errors.push((src, error)),
            }
        }
        assert!(
            errors.is_empty(),
            "HTML metadata text was refused: {errors:?}"
        );
    }

    #[test]
    fn test_fmt_rejects_function_visibility_loss() {
        assert!(format_source("pub fn answer() = 42").is_err());
    }

    #[test]
    fn test_fmt_rejects_actor_persistence_loss() {
        let src = "persistent actor Counter { state count: Int = 0 }";
        assert!(format_source(src).is_err());
    }

    #[test]
    fn test_fmt_rejects_public_and_opaque_type_metadata_loss() {
        assert!(format_source("pub type PublicName = Int").is_err());
        assert!(format_source("opaque type TokenId = Int").is_err());
        assert!(format_source("pub type Point = { x: Int, y: Int }").is_err());
        assert!(format_source("pub type Choice = Left | Right").is_err());
    }

    #[test]
    fn test_fmt_rejects_generic_type_variables_without_source_names() {
        assert!(format_source("type Pair[T] = { first: T, second: T }").is_err());
        assert!(format_source("type Maybe[T] = None | Some(T)").is_err());
    }

    fn review_function(src: &str) -> crate::ast::Decl {
        let tokens = crate::lexer::Lexer::new(src).lex().expect("source lexes");
        let module = crate::parser::Parser::new(tokens)
            .parse_module()
            .expect("source parses");
        assert_eq!(module.decls.len(), 1);
        module.decls.into_iter().next().unwrap()
    }

    #[test]
    fn test_fmt_review_blocker_tuple_after_explicit_separator() {
        use crate::ast::{Decl, Expr};
        let src = "fn main(f) { f; (1, 2) }";
        let check = |text: &str| {
            let Decl::Function {
                body: Expr::Block { exprs, .. },
                ..
            } = review_function(text)
            else {
                panic!("expected function block: {text}");
            };
            assert!(
                matches!(exprs.as_slice(), [Expr::Var(name, _), Expr::Tuple(items, _)]
                    if name == "f" && items.len() == 2),
                "the function reference and tuple must remain separate: {exprs:?}"
            );
        };
        check(src);
        check(&format_source(src).expect("separated block expressions format"));
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_blocker_main_contract_with_pending_module_let() {
        let src = "let x = 1\nfn main() requires true ensures true { x }";
        let _ = review_function(src);
        let formatted = format_source(src);
        assert!(
            formatted.is_err(),
            "main contracts must not be silently dropped: {formatted:?}"
        );
    }

    #[test]
    fn test_fmt_review_blocker_array_after_statement_binding() {
        use crate::ast::{Decl, Expr};
        let src = "fn main() { let x = 1; [x] }";
        let check = |text: &str| {
            let Decl::Function {
                body: Expr::Block { exprs, .. },
                ..
            } = review_function(text)
            else {
                panic!("expected function block: {text}");
            };
            assert!(
                matches!(exprs.as_slice(), [Expr::Let { body, .. }]
                    if matches!(body.as_ref(), Expr::Array(items, _) if items.len() == 1)),
                "the array must remain the binding's continuation: {exprs:?}"
            );
        };
        check(src);
        check(&format_source(src).expect("separated binding and array format"));
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_blocker_contract_keywords_inside_literal() {
        let src = r#"fn message() = "requires ensures""#;
        let formatted = format_source(src).expect("contract words in a string are permitted");
        assert!(formatted.contains(r#""requires ensures""#));
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_contract_words_in_html_text_are_preserved() {
        for src in [
            "fn page() { <p>requires ensures</p> }",
            "fn page() { <article><p>requires</p><p>ensures</p></article> }",
        ] {
            let _ = review_function(src);
            let formatted = format_source(src).expect("HTML text is not a function contract");
            assert!(formatted.contains(r#"text("requires")"#), "{formatted}");
            assert!(formatted.contains(r#"text("ensures")"#), "{formatted}");
            assert_idempotent(src);
        }
    }

    #[test]
    fn test_fmt_contract_loss_is_refused_even_with_html_text() {
        let src = "let x = 1\nfn main() requires true { <p>requires ensures</p> }";
        let _ = review_function(src);
        assert!(format_source(src)
            .expect_err("a contract still cannot be preserved")
            .contains("function contracts"));
    }

    #[test]
    fn test_fmt_review_conditional_send_receiver() {
        use crate::ast::{Decl, Expr};
        let src = "fn dispatch(flag, a, b) { send (if flag then a else b) ping() }";
        let check = |text: &str| {
            let Decl::Function {
                body: Expr::Block { exprs, .. },
                ..
            } = review_function(text)
            else {
                panic!("expected function block: {text}");
            };
            assert!(
                matches!(exprs.as_slice(), [Expr::Send { actor, behavior, remote: false, .. }]
                    if behavior == "ping" && matches!(actor.as_ref(), Expr::If { cond, then_branch, else_branch: Some(other), .. }
                        if matches!(cond.as_ref(), Expr::Var(n, _) if n == "flag")
                            && matches!(then_branch.as_ref(), Expr::Var(n, _) if n == "a")
                            && matches!(other.as_ref(), Expr::Var(n, _) if n == "b"))),
                "send must retain conditional receiver: {exprs:?}"
            );
        };
        check(src);
        check(&format_source(src).expect("conditional send formats"));
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_linked_spawn_scope() {
        for modifier in ["link", "monitor"] {
            for src in [
                format!("fn main() {{ let worker = spawn {modifier} Worker()\n worker }}"),
                format!("fn main() {{ spawn {modifier} Worker()\n 42 }}"),
            ] {
                let _ = review_function(&src);
                assert!(
                    format_source(&src).is_err(),
                    "must fail closed on desugared spawn until source form is preserved: {src}"
                );
            }
        }
    }

    #[test]
    fn test_fmt_review_explicit_continuation_block() {
        use crate::ast::{Decl, Expr};
        let src = "fn main() { let x = 1\n { let y = 2\n y }\n }";
        let check = |text: &str| {
            let Decl::Function {
                body: Expr::Block { exprs, .. },
                ..
            } = review_function(text)
            else {
                panic!("expected function block: {text}");
            };
            assert!(
                matches!(exprs.as_slice(), [Expr::Let { body, .. }]
                    if matches!(body.as_ref(), Expr::Block { span, exprs, .. }
                        if *span != crate::types::Span::default() && matches!(exprs.as_slice(), [Expr::Let { name, .. }] if name == "y"))),
                "must preserve explicitly scoped continuation block: {exprs:?}"
            );
        };
        check(src);
        check(&format_source(src).expect("explicit block formats"));
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_float_defaults_keep_literal_type() {
        use crate::ast::{Decl, Expr, Literal};
        for (literal, expected) in [
            ("1.0", 1.0_f64),
            ("0.0", 0.0),
            ("1e100", 1e100),
            ("1e-100", 1e-100),
        ] {
            let src = format!("fn answer(value: Float = {literal}) -> Float = value");
            let out = format_source(&src).expect("float default formats");
            for text in [&src, &out] {
                let Decl::Function { default_values, .. } = review_function(text) else {
                    panic!("expected function: {text}");
                };
                assert!(
                    matches!(default_values.as_slice(), [Some(Expr::Literal(Literal::Float(value), _))]
                        if value.to_bits() == expected.to_bits()),
                    "must preserve float default type/value: {text}"
                );
            }
            assert_idempotent(&src);
        }
    }

    #[test]
    fn test_fmt_review_shebang_never_removed() {
        let src = "#!/usr/bin/env nulang\nfn main() = 42\n";
        let _ = review_function(src);
        assert!(
            format_source(src).is_err(),
            "must fail closed rather than erase interpreter directive"
        );
    }

    #[test]
    fn test_fmt_review_until_statement_scope() {
        use crate::ast::{Decl, Expr};
        let src = "fn main(__until_poll: Int) { until true => 0\n __until_poll }";
        let Decl::Function {
            body: Expr::Block { exprs, .. },
            ..
        } = review_function(src)
        else {
            panic!("expected function block");
        };
        assert!(
            matches!(exprs.as_slice(),
            [Expr::Let { name, let_in: false, .. }, Expr::Var(outer, _)]
                if name == "__until_poll" && outer == "__until_poll"),
            "generated poll binding must not capture the following sibling: {exprs:?}"
        );
        assert!(
            format_source(src).is_err(),
            "must fail closed on expression-scoped generated until binding"
        );
    }

    #[test]
    fn test_fmt_review_with_statement_scope() {
        use crate::ast::{Decl, Expr};
        let src = "fn main(x: Int) { with { x <- Ok(1) } { x }\n x }";
        let Decl::Function {
            body: Expr::Block { exprs, .. },
            ..
        } = review_function(src)
        else {
            panic!("expected function block");
        };
        assert!(
            matches!(exprs.as_slice(),
            [Expr::Let { name, let_in: false, .. }, Expr::Var(outer, _)]
                if name == "x" && outer == "x"),
            "generated error-chain binding must not capture the following sibling: {exprs:?}"
        );
        assert!(
            format_source(src).is_err(),
            "must fail closed on expression-scoped generated with binding"
        );
    }

    #[test]
    fn test_fmt_review_source_binding_provenance() {
        // Names alone are not provenance: legitimate user bindings with the
        // same spelling as parser-generated temporary names remain supported.
        let src = "fn main() { let\n __until_poll: Int = 42\n var __spawn_ref = 1\n __until_poll }";
        let out = format_source(src).expect("source let and var format");
        assert!(out.contains("let __until_poll: Int = 42"), "{out}");
        assert!(out.contains("var __spawn_ref = 1"), "{out}");
        assert_idempotent(src);
    }

    // Compare AST shape rather than text idempotence: formatting twice can
    // otherwise stabilize an already corrupted precedence/associativity tree.
    fn review_expression_shape(expr: &crate::ast::Expr) -> String {
        use crate::ast::{Expr, Literal};
        match expr {
            Expr::Literal(Literal::Int(n), _) => format!("Int({n})"),
            Expr::Var(n, _) => format!("Var({n})"),
            Expr::Binary {
                op, left, right, ..
            } => format!(
                "{op:?}({}, {})",
                review_expression_shape(left),
                review_expression_shape(right)
            ),
            Expr::Unary { op, expr, .. } => format!("{op:?}({})", review_expression_shape(expr)),
            Expr::Pipe { left, right, .. } => format!(
                "Pipe({}, {})",
                review_expression_shape(left),
                review_expression_shape(right)
            ),
            Expr::App { func, args, .. } => format!(
                "App({}, {:?})",
                review_expression_shape(func),
                args.iter().map(review_expression_shape).collect::<Vec<_>>()
            ),
            Expr::FieldAccess { expr, field, .. } => {
                format!("Field({}, {field})", review_expression_shape(expr))
            }
            Expr::Index { arr, idx, .. } => format!(
                "Index({}, {})",
                review_expression_shape(arr),
                review_expression_shape(idx)
            ),
            Expr::Record(fields, _) => format!(
                "Record({:?})",
                fields
                    .iter()
                    .map(|(name, value)| (name.as_str(), review_expression_shape(value)))
                    .collect::<Vec<_>>()
            ),
            Expr::RecordUpdate { base, fields, .. } => format!(
                "RecordUpdate({}, {:?})",
                review_expression_shape(base),
                fields
                    .iter()
                    .map(|(name, value)| (name.as_str(), review_expression_shape(value)))
                    .collect::<Vec<_>>()
            ),
            Expr::Tuple(elems, _) => format!(
                "Tuple({:?})",
                elems
                    .iter()
                    .map(review_expression_shape)
                    .collect::<Vec<_>>()
            ),
            other => panic!("unexpected default test expression: {other:?}"),
        }
    }

    fn review_default_shape(src: &str) -> String {
        use crate::ast::Decl;
        let Decl::Function { default_values, .. } = review_function(src) else {
            panic!("expected function default: {src}");
        };
        let [Some(expr)] = default_values.as_slice() else {
            panic!("expected one default: {src}");
        };
        review_expression_shape(expr)
    }

    fn assert_review_default_roundtrip(expressions: &[&str]) {
        for expression in expressions {
            let src = format!("fn answer(value: Int = {expression}) -> Int = value");
            let before = review_default_shape(&src);
            let out = format_source(&src).expect("default expression formats");
            assert_eq!(
                review_default_shape(&out),
                before,
                "default AST changed: {src}\n{out}"
            );
            assert_idempotent(&src);
        }
    }

    #[test]
    fn test_fmt_review_default_binary_precedence() {
        assert_review_default_roundtrip(&[
            "(1 + 2) * 3",
            "10 - (4 - 2)",
            "(2 ** 3) ** 2",
            "2 ** (3 ** 2)",
            "a |> (f |> g)",
        ]);
    }

    #[test]
    fn test_fmt_review_default_unary_postfix_grouping() {
        assert_review_default_roundtrip(&[
            "-(1 + 2)",
            "(-2) ** 3",
            "(f + g)(1)",
            "(a + b).field",
            "(a + b)[0]",
        ]);
    }

    #[test]
    fn test_fmt_review_default_bitwise_spelling() {
        assert_review_default_roundtrip(&["1 ||| 2"]);
    }

    #[test]
    fn test_fmt_review_default_singleton_tuple() {
        assert_review_default_roundtrip(&["(1,)"]);
    }

    #[test]
    fn test_fmt_review_interpolation_comments() {
        for src in [
            r#"fn main() = f"prefix {1 /* keep */}""#,
            r#"fn main() = f"{1 /* keep */}""#,
            r##"fn main() = "#{1 /* keep */}""##,
        ] {
            let _ = review_function(src);
            assert!(
                format_source(src).is_err(),
                "must fail closed rather than discard nested interpolation trivia: {src}"
            );
        }
    }

    #[test]
    fn test_fmt_review_interpolation_literal_braces() {
        let src = r#"fn main() = "literal {x} and #{1}""#;
        let _ = review_function(src);
        assert!(
            format_source(src).is_err(),
            "must fail closed rather than reinterpret literal braces as interpolation"
        );
    }

    #[test]
    fn test_fmt_review_non_interpolated_strings() {
        for src in [
            r#"fn main() = "literal {x}""#,
            r#"fn main() = f"plain text""#,
        ] {
            assert_idempotent(src);
        }
    }

    fn review_default_expr(src: &str) -> crate::ast::Expr {
        use crate::ast::Decl;
        let Decl::Function {
            mut default_values, ..
        } = review_function(src)
        else {
            panic!("expected function default: {src}");
        };
        assert_eq!(default_values.len(), 1);
        default_values.pop().unwrap().expect("default value")
    }

    #[test]
    fn test_fmt_review_typed_lambda_default() {
        use crate::ast::Expr;
        for src in [
            "fn answer(value = fn(iso x: Int) -> Int { x }) = value",
            "fn answer(value = fn(x: Int) -> Int x) = value",
        ] {
            let signature = |text: &str| {
                let Expr::Lambda {
                    params,
                    ret_type,
                    body,
                    effect,
                    ..
                } = review_default_expr(text)
                else {
                    panic!("expected lambda default: {text}");
                };
                let block = match body.as_ref() {
                    Expr::Block { exprs, .. } if matches!(exprs.as_slice(), [Expr::Var(name, _)] if name == "x") => {
                        true
                    }
                    Expr::Var(name, _) if name == "x" => false,
                    other => panic!("lambda body changed: {other:?}"),
                };
                (params, ret_type, effect, block)
            };
            let before = signature(src);
            assert!(before.0[0].ty.is_some() && before.1.is_some());
            let out = format_source(src).expect("typed lambda formats");
            assert_eq!(
                signature(&out),
                before,
                "lambda signature/body changed: {out}"
            );
            assert_idempotent(src);
        }
    }

    #[test]
    fn test_fmt_review_lambda_record_return_annotation() {
        use crate::ast::{Expr, Literal};
        use crate::types::Type;
        let src = "fn answer(value = fn() -> ({ x: Int }) { x: 1 }) = value";
        let check = |text: &str| {
            let Expr::Lambda { ret_type, body, .. } = review_default_expr(text) else {
                panic!("expected lambda default: {text}");
            };
            assert_eq!(
                ret_type,
                Some(Type::Record(vec![("x".to_string(), Type::int())])),
                "record return annotation was lost: {text}"
            );
            let Expr::Record(fields, _) = body.as_ref() else {
                panic!("lambda record body changed: {body:?}");
            };
            assert!(matches!(fields.as_slice(),
                [(name, Expr::Literal(Literal::Int(1), _))] if name == "x"));
        };
        check(src);
        let out = format_source(src).expect("record-typed lambda formats");
        check(&out);
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_typed_recursive_default() {
        use crate::ast::Expr;
        use crate::types::{PrimitiveType, Type};
        let src = "fn answer(value = (let rec f(x: Int) = x in f(1))) = value";
        let signature = |text: &str| {
            let Expr::LetRec {
                name,
                params,
                value,
                body,
                ..
            } = review_default_expr(text)
            else {
                panic!("expected recursive default: {text}");
            };
            assert_eq!(name, "f");
            assert_eq!(review_expression_shape(&value), "Var(x)");
            assert_eq!(review_expression_shape(&body), "App(Var(f), [\"Int(1)\"])");
            params
        };
        let before = signature(src);
        assert_eq!(before[0].ty, Some(Type::Primitive(PrimitiveType::Int)));
        let out = format_source(src).expect("recursive default formats");
        assert_eq!(
            signature(&out),
            before,
            "recursive parameter type changed: {out}"
        );
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_capable_recursive_default() {
        use crate::ast::Expr;
        use crate::types::Capability;
        let src = "fn answer(value = (let rec f(iso x: Int, val y) = x in f(1, 2))) = value";
        let signature = |text: &str| {
            let Expr::LetRec { params, .. } = review_default_expr(text) else {
                panic!("expected recursive default: {text}");
            };
            params
        };
        let before = signature(src);
        assert_eq!(before[0].cap, Some(Capability::Iso));
        assert_eq!(before[1].cap, Some(Capability::Val));
        let out = format_source(src).expect("recursive default formats");
        assert_eq!(
            signature(&out),
            before,
            "recursive parameter capability changed: {out}"
        );
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_recursive_binding_scope() {
        use crate::ast::{Decl, Expr};
        for src in [
            "fn main(f) { let rec f(x) = x in f(1)\n f }",
            "fn main(f) { let rec f(x) = x in { f(1) }\n f }",
        ] {
            let signature = |text: &str| {
                let Decl::Function {
                    body: Expr::Block { exprs, .. },
                    ..
                } = review_function(text)
                else {
                    panic!("expected function block: {text}");
                };
                let [Expr::LetRec {
                    name, value, body, ..
                }, Expr::Var(outer, _)] = exprs.as_slice()
                else {
                    panic!("recursive expression must not capture following sibling: {exprs:?}");
                };
                assert_eq!(name, "f");
                assert_eq!(outer, "f");
                assert_eq!(review_expression_shape(value), "Var(x)");
                let (block, inner) = match body.as_ref() {
                    Expr::Block { exprs, .. } => {
                        assert_eq!(exprs.len(), 1);
                        (true, &exprs[0])
                    }
                    expr => (false, expr),
                };
                assert_eq!(review_expression_shape(inner), "App(Var(f), [\"Int(1)\"])");
                block
            };
            let before = signature(src);
            let out = format_source(src).expect("recursive binding formats");
            assert_eq!(
                signature(&out),
                before,
                "recursive body scope changed: {out}"
            );
            assert_idempotent(src);
        }
    }

    #[test]
    fn test_fmt_review_break_payload_in_while_default() {
        use crate::ast::{Expr, Literal};
        for (src, expected) in [
            (
                "fn answer(value = while true { break 99 }) = value",
                Some(99),
            ),
            ("fn answer(value = while true { break }) = value", None),
        ] {
            let check = |text: &str| {
                let Expr::While { body, .. } = review_default_expr(text) else {
                    panic!("expected while default: {text}");
                };
                let Expr::Block { exprs, .. } = body.as_ref() else {
                    panic!("expected while block: {text}");
                };
                let [Expr::Break(value, _)] = exprs.as_slice() else {
                    panic!("expected break: {text}");
                };
                let actual = match value.as_deref() {
                    Some(Expr::Literal(Literal::Int(n), _)) => Some(*n),
                    None => None,
                    other => panic!("unexpected break payload: {other:?}"),
                };
                assert_eq!(actual, expected, "break payload changed: {text}");
            };
            check(src);
            check(&format_source(src).expect("while default formats"));
            assert_idempotent(src);
        }
    }

    #[test]
    fn test_fmt_review_break_payload_in_for_default() {
        use crate::ast::Expr;
        let src = "fn answer(value = for i in [1, 2] { break (i + 7) }) = value";
        let check = |text: &str| {
            let Expr::For { body, .. } = review_default_expr(text) else {
                panic!("expected for default: {text}");
            };
            let Expr::Block { exprs, .. } = body.as_ref() else {
                panic!("expected for block: {text}");
            };
            let [Expr::Break(Some(value), _)] = exprs.as_slice() else {
                panic!("break payload lost: {text}");
            };
            assert_eq!(review_expression_shape(value), "Add(Var(i), Int(7))");
        };
        check(src);
        check(&format_source(src).expect("for default formats"));
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_loop_expression_body_scope() {
        use crate::ast::Expr;
        for src in [
            "fn answer(value = while true 42) = value",
            "fn answer(value = for i in [1] i) = value",
            "fn answer(value = while true { 42 }) = value",
            "fn answer(value = for i in [1] { i }) = value",
        ] {
            let signature = |text: &str| {
                let body = match review_default_expr(text) {
                    Expr::While { body, .. } | Expr::For { body, .. } => body,
                    other => panic!("expected loop: {other:?}"),
                };
                match body.as_ref() {
                    Expr::Block { exprs, .. } => {
                        assert_eq!(exprs.len(), 1);
                        (true, review_expression_shape(&exprs[0]))
                    }
                    other => (false, review_expression_shape(other)),
                }
            };
            let before = signature(src);
            let out = format_source(src).expect("loop default formats");
            assert_eq!(signature(&out), before, "loop body scope changed: {out}");
            assert_idempotent(src);
        }
    }

    #[test]
    fn test_fmt_review_spawn_named_init_preserves_constructor_form() {
        use crate::ast::Expr;
        for src in [
            "fn answer(value = spawn Worker { x = 1; y = 2 } as \"worker\") = value",
            "fn answer(value = spawn Worker {} as \"worker\") = value",
            "fn answer(value = spawn Worker(1, 2) as \"worker\") = value",
            "fn answer(value = spawn Worker() as \"worker\") = value",
        ] {
            let signature = |text: &str| {
                let Expr::Spawn {
                    actor_type,
                    init,
                    positional_args,
                    register_as,
                    ..
                } = review_default_expr(text)
                else {
                    panic!("expected spawn default: {text}");
                };
                assert_eq!(review_expression_shape(&actor_type), "Var(Worker)");
                assert_eq!(register_as.as_deref(), Some("worker"));
                let init = init
                    .into_iter()
                    .map(|(name, value)| (name, review_expression_shape(&value)))
                    .collect::<Vec<_>>();
                let positional = positional_args
                    .map(|args| args.iter().map(review_expression_shape).collect::<Vec<_>>());
                (init, positional)
            };
            let before = signature(src);
            let out = format_source(src).expect("spawn default formats");
            assert_eq!(
                signature(&out),
                before,
                "spawn constructor arguments changed: {out}"
            );
            assert_idempotent(src);
        }
    }

    #[test]
    fn test_fmt_review_grain_ref_decoded_string_preserved() {
        use crate::ast::Expr;
        let src = r#"fn answer(value = Grain("Worker\\path\"quoted\"", 42)) = value"#;
        let signature = |text: &str| {
            let Expr::GrainRef {
                grain_type, key, ..
            } = review_default_expr(text)
            else {
                panic!("expected Grain reference: {text}");
            };
            assert_eq!(review_expression_shape(&key), "Int(42)");
            grain_type
        };
        let before = signature(src);
        assert_eq!(before, "Worker\\path\"quoted\"");
        let out = format_source(src).expect("Grain reference formats");
        assert_eq!(signature(&out), before, "Grain type string changed: {out}");
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_unary_left_of_comparison_in_if() {
        for (condition, expected) in [
            ("-x < 0", "Lt(Neg(Var(x)), Int(0))"),
            ("!flag == other", "Eq(Not(Var(flag)), Var(other))"),
            (
                "-(x ** 2) >= -limit",
                "Ge(Neg(Pow(Var(x), Int(2))), Neg(Var(limit)))",
            ),
        ] {
            let src = format!("fn answer(value = if {condition} then 1 else 0) = value");
            let shape = |source: &str| {
                let crate::ast::Expr::If { cond, .. } = review_default_expr(source) else {
                    panic!("expected a conditional: {source}");
                };
                review_expression_shape(&cond)
            };
            assert_eq!(shape(&src), expected);
            let formatted = format_source(&src).expect("unary comparison condition formats");
            assert_eq!(shape(&formatted), expected, "{formatted}");
            assert_idempotent(&src);
        }

        // Power and bitwise AND bind at or above the prefix binding power.
        // Ungrouping their left operands would move the operator inside '-'.
        for expression in ["(-x) ** 2", "(-x) & 1"] {
            let src = format!("fn answer(value = {expression}) = value");
            let formatted = format_source(&src).expect("grouped unary operand formats");
            assert_eq!(review_default_shape(&formatted), review_default_shape(&src));
            assert_idempotent(&src);
        }
    }

    #[test]
    fn test_fmt_review_nested_if_else_owner() {
        use crate::ast::{Expr, Literal};
        let src = "fn answer(value = if a then (if b then 1) else 2) = value";
        let check = |text: &str| {
            let Expr::If {
                cond,
                then_branch,
                else_branch: Some(other),
                ..
            } = review_default_expr(text)
            else {
                panic!("outer if lost its else: {text}");
            };
            assert_eq!(review_expression_shape(&cond), "Var(a)");
            assert!(matches!(then_branch.as_ref(),
                Expr::If { cond, then_branch, else_branch: None, .. }
                    if matches!(cond.as_ref(), Expr::Var(name, _) if name == "b")
                        && matches!(then_branch.as_ref(), Expr::Literal(Literal::Int(1), _))));
            assert_eq!(review_expression_shape(&other), "Int(2)");
        };
        check(src);
        check(&format_source(src).expect("nested conditional formats"));
        assert_idempotent(src);
    }

    fn assert_review_if_branch_shapes(
        expression: &str,
        expected_then: &str,
        expected_else: Option<&str>,
    ) {
        use crate::ast::Expr;
        let src = format!("fn answer(value = {expression}) = value");
        let check = |text: &str| {
            let Expr::If {
                cond,
                then_branch,
                else_branch,
                ..
            } = review_default_expr(text)
            else {
                panic!("expected conditional default: {text}");
            };
            assert_eq!(review_expression_shape(&cond), "Var(flag)");
            assert_eq!(
                review_expression_shape(&then_branch),
                expected_then,
                "then branch changed: {text}"
            );
            assert_eq!(
                else_branch
                    .as_deref()
                    .map(review_expression_shape)
                    .as_deref(),
                expected_else,
                "else branch changed: {text}"
            );
        };
        check(&src);
        let out = format_source(&src).expect("record-valued conditional formats");
        check(&out);
        assert_idempotent(&src);
    }

    #[test]
    fn test_fmt_review_record_conditional_branches() {
        assert_review_if_branch_shapes(
            "if flag then ({ x: Int }) else ({ x: Int })",
            r#"Record([("x", "Var(Int)")])"#,
            Some(r#"Record([("x", "Var(Int)")])"#),
        );
    }

    #[test]
    fn test_fmt_review_record_conditional_without_else() {
        assert_review_if_branch_shapes(
            "if flag then ({ x: 1 })",
            r#"Record([("x", "Int(1)")])"#,
            None,
        );
    }

    #[test]
    fn test_fmt_review_record_update_conditional_branches() {
        assert_review_if_branch_shapes(
            "if flag then ({ r .. x = 1 }) else ({ r .. x = 2 })",
            r#"RecordUpdate(Var(r), [("x", "Int(1)")])"#,
            Some(r#"RecordUpdate(Var(r), [("x", "Int(2)")])"#),
        );
    }

    #[test]
    fn test_fmt_review_record_postfix_conditional_branches() {
        assert_review_if_branch_shapes(
            "if flag then (({ x: 1 }).x) else (({ y: 2 }).y)",
            r#"Field(Record([("x", "Int(1)")]), x)"#,
            Some(r#"Field(Record([("y", "Int(2)")]), y)"#),
        );
    }

    #[test]
    fn test_fmt_review_handle_spawn_body_delimiter() {
        use crate::ast::Expr;
        let src = "fn answer(value = handle (spawn Worker()) with { | IO.print(x) => x }) = value";
        let check = |text: &str| {
            let Expr::Handle { body, handlers, .. } = review_default_expr(text) else {
                panic!("expected handler expression: {text}");
            };
            assert!(
                matches!(body.as_ref(), Expr::Spawn { capabilities, .. } if capabilities.is_empty())
            );
            assert_eq!(handlers.len(), 1);
            assert_eq!(handlers[0].effect_name, "IO");
            assert_eq!(handlers[0].op_name, "print");
            assert_eq!(handlers[0].params, vec!["x"]);
            assert_eq!(review_expression_shape(&handlers[0].body), "Var(x)");
        };
        check(src);
        check(&format_source(src).expect("handler formats"));
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_state_machine_event_parameter_annotations() {
        use crate::ast::Decl;
        use crate::types::{Capability, Type};
        let src =
            "state_machine Job { state Ready\n event tick(iso n: Int, val s: String): Ready }";
        let signature = |text: &str| {
            let Decl::StateMachine { events, .. } = review_function(text) else {
                panic!("expected state machine: {text}");
            };
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].name, "tick");
            assert_eq!(events[0].target, "Ready");
            events[0].params.clone()
        };
        let before = signature(src);
        assert_eq!(before[0].ty, Some(Type::int()));
        assert_eq!(before[0].cap, Some(Capability::Iso));
        assert_eq!(before[1].ty, Some(Type::string()));
        assert_eq!(before[1].cap, Some(Capability::Val));
        let out = format_source(src).expect("state machine formats");
        assert_eq!(
            signature(&out),
            before,
            "state-machine signature changed: {out}"
        );
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_state_machine_hook_scope() {
        use crate::ast::{Decl, Expr};
        let src = "state_machine Job { state Ready\n on_entry Ready 1\n on_exit Ready { 2 } }";
        let check = |text: &str| {
            let Decl::StateMachine {
                entry_hooks,
                exit_hooks,
                ..
            } = review_function(text)
            else {
                panic!("expected state machine: {text}");
            };
            assert_eq!(entry_hooks.len(), 1);
            assert_eq!(exit_hooks.len(), 1);
            assert_eq!(entry_hooks[0].0, "Ready");
            assert_eq!(exit_hooks[0].0, "Ready");
            assert_eq!(review_expression_shape(&entry_hooks[0].1), "Int(1)");
            assert!(matches!(&exit_hooks[0].1, Expr::Block { exprs, .. }
                if exprs.len()==1 && review_expression_shape(&exprs[0])=="Int(2)"));
        };
        check(src);
        check(&format_source(src).expect("state machine formats"));
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_workflow_compensation_scope() {
        use crate::ast::{Decl, WorkflowItem};
        let src = "workflow W { step a { 1 } compensate { 2 } parallel { step b { 3 } compensate { 4 } } compensate { 5 } }";
        let check = |text: &str| {
            let Decl::Workflow {
                items, compensate, ..
            } = review_function(text)
            else {
                panic!("expected workflow: {text}");
            };
            let [WorkflowItem::Step(a), WorkflowItem::Parallel(steps)] = items.as_slice() else {
                panic!("unexpected workflow structure: {items:?}");
            };
            assert_eq!(a.name, "a");
            assert_eq!(review_expression_shape(&a.body), "Int(1)");
            assert_eq!(
                review_expression_shape(a.compensate.as_ref().expect("step compensation")),
                "Int(2)"
            );
            assert_eq!(steps.len(), 1);
            assert_eq!(steps[0].name, "b");
            assert_eq!(review_expression_shape(&steps[0].body), "Int(3)");
            assert_eq!(
                review_expression_shape(
                    steps[0]
                        .compensate
                        .as_ref()
                        .expect("parallel step compensation")
                ),
                "Int(4)"
            );
            assert_eq!(
                review_expression_shape(compensate.as_ref().expect("workflow compensation")),
                "Int(5)"
            );
        };
        check(src);
        check(&format_source(src).expect("workflow formats"));
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_workflow_nested_block_scope() {
        use crate::ast::{Decl, Expr, WorkflowItem};
        let src = "workflow W { step a { { 1; 2 } } }";
        let check = |text: &str| {
            let Decl::Workflow { items, .. } = review_function(text) else {
                panic!("expected workflow: {text}");
            };
            let [WorkflowItem::Step(a)] = items.as_slice() else {
                panic!("expected one step");
            };
            assert!(
                matches!(&a.body, Expr::Block { exprs, .. }
                if exprs.iter().map(review_expression_shape).collect::<Vec<_>>() == vec!["Int(1)", "Int(2)"]),
                "explicit nested workflow block changed: {text}"
            );
        };
        check(src);
        check(&format_source(src).expect("workflow formats"));
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_agent_escaped_configuration_strings() {
        use crate::ast::Decl;
        let src = r#"agent Helper = {
            model: "primary\\name",
            system_prompt: "say \"hello\"\nnext",
            procedural_memory: { namespace: "team\\space" },
            fallback: [{ model: "other\"name", on: [Timeout], max_tokens: 32 }]
        }"#;
        let signature = |text: &str| {
            let Decl::Agent {
                model,
                system_prompt,
                procedural_memory,
                fallback,
                ..
            } = review_function(text)
            else {
                panic!("expected agent: {text}");
            };
            (model, system_prompt, procedural_memory, fallback)
        };
        let before = signature(src);
        assert_eq!(before.0, "primary\\name");
        assert_eq!(before.1.as_deref(), Some("say \"hello\"\nnext"));
        let out = format_source(src).expect("agent formats");
        assert_eq!(
            signature(&out),
            before,
            "agent configuration changed: {out}"
        );
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_agent_integral_float_configuration() {
        use crate::ast::Decl;
        let src = r#"agent Helper = {
            model: "m",
            pricing: { input: 0.0, output: 1.0 },
            retry: { max_attempts: 3, backoff: Exponential { initial_ms: 200, factor: 2.0, max_ms: 3000 } }
        }"#;
        let signature = |text: &str| {
            let Decl::Agent { pricing, retry, .. } = review_function(text) else {
                panic!("expected agent: {text}");
            };
            (pricing, retry)
        };
        let before = signature(src);
        assert!(before.0.is_some() && before.1.is_some());
        let out = format_source(src).expect("agent formats");
        assert_eq!(
            signature(&out),
            before,
            "agent float configuration changed: {out}"
        );
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_class_constraints() {
        use crate::ast::Decl;
        let src = "class C[T: Eq + Ord, U: Eq, V] { fn f() -> Int }";
        let signature = |text: &str| {
            let Decl::Class {
                type_params,
                type_param_constraints,
                ..
            } = review_function(text)
            else {
                panic!("expected class: {text}");
            };
            // Fresh TypeVar IDs differ across parser runs; compare the named
            // parameters and their ordered constraint lists.
            (
                type_params,
                type_param_constraints
                    .into_iter()
                    .map(|(name, _, constraints)| (name, constraints))
                    .collect::<Vec<_>>(),
            )
        };
        let before = signature(src);
        assert_eq!(before.0, vec!["T", "U", "V"]);
        assert_eq!(before.1[0].0, "T");
        assert_eq!(before.1[0].1, vec!["Eq", "Ord"]);
        assert_eq!(before.1[1].1, vec!["Eq"]);
        let out = format_source(src).expect("constrained class formats");
        assert_eq!(signature(&out), before, "class constraints changed: {out}");
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_class_superclasses() {
        use crate::ast::Decl;
        let src = "class C[T]: Eq + Ord { fn f() -> Int }";
        let signature = |text: &str| {
            let Decl::Class { super_classes, .. } = review_function(text) else {
                panic!("expected class: {text}");
            };
            super_classes
        };
        let before = signature(src);
        assert_eq!(before, vec!["Eq", "Ord"]);
        let out = format_source(src).expect("class with superclasses formats");
        assert_eq!(signature(&out), before, "superclasses changed: {out}");
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_unrecoverable_generic_method_annotations_refused() {
        use crate::ast::Decl;
        use crate::types::Type;
        let src = "class C[T] { fn f(x: T) -> T }";
        let Decl::Class { methods, .. } = review_function(src) else {
            panic!("expected class");
        };
        assert!(matches!(methods[0].params[0].1, Type::Var(_)));
        assert!(matches!(methods[0].return_type, Type::Var(_)));
        assert!(
            format_source(src).is_err(),
            "must not silently remove explicit generic method annotations"
        );
    }

    #[test]
    fn test_fmt_review_alias_declaration_identity() {
        use crate::ast::Decl;
        use crate::types::Type;
        for src in ["type alias R = { x: Int }", "type alias R = Int"] {
            let signature = |text: &str| {
                let Decl::TypeAlias { name, body, .. } = review_function(text) else {
                    panic!("expected type alias, not record or variant declaration: {text}");
                };
                assert_eq!(name, "R");
                body
            };
            let before = signature(src);
            assert!(matches!(before, Type::Record(_) | Type::Primitive(_)));
            let out = format_source(src).expect("alias formats");
            assert_eq!(signature(&out), before, "alias body changed: {out}");
            assert_idempotent(src);
        }
    }

    #[test]
    fn test_fmt_review_effect_tuple_argument_arity() {
        use crate::ast::Decl;
        use crate::types::Type;
        let src = "effect E { tuple_op: ((Int, String)) -> Int\n single: Int -> Int\n multi: (Int, String) -> Int\n zero: -> Int }";
        let signature = |text: &str| {
            let Decl::EffectDecl { ops, .. } = review_function(text) else {
                panic!("expected effect declaration: {text}");
            };
            ops
        };
        let before = signature(src);
        assert_eq!(
            before[0].1,
            vec![Type::Tuple(vec![Type::int(), Type::string()])]
        );
        assert_eq!(before[1].1, vec![Type::int()]);
        assert_eq!(before[2].1, vec![Type::int(), Type::string()]);
        assert!(before[3].1.is_empty());
        let out = format_source(src).expect("effect declaration formats");
        assert_eq!(
            signature(&out),
            before,
            "effect operation arity/types changed: {out}"
        );
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_database_column_boundaries() {
        use crate::ast::Decl;
        // The current parser does not consume the database's outer brace.
        // Pin its currently accepted form without changing grammar in this PR.
        let src = "database D { T { id: Int primary_key, name: String unique not_null, value: Int } U { n: Int, s: String }";
        let signature = |text: &str| {
            let Decl::Database { tables, .. } = review_function(text) else {
                panic!("expected database: {text}");
            };
            tables
                .into_iter()
                .map(|table| {
                    (
                        table.name,
                        table
                            .columns
                            .into_iter()
                            .map(|col| (col.name, col.col_type, col.modifiers))
                            .collect::<Vec<_>>(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let before = signature(src);
        assert_eq!(before[0].1[0].2, vec!["primary_key"]);
        assert_eq!(before[0].1[1].2, vec!["unique", "not_null"]);
        // Exercise the emitter independently so that the existing parser
        // defect does not mask a column-boundary regression.
        let decl = review_function(src);
        let tokens = crate::lexer::Lexer::new(src).lex().expect("source lexes");
        let mut state = super::FormatState::new(&tokens);
        let mut out = String::new();
        super::fmt_decl(&mut out, &decl, 0, &mut state);
        assert!(!state.unsupported);
        assert!(out.contains("id: Int primary_key,"));
        assert!(out.contains("name: String unique not_null,"));
        // Omit only the outer brace for the parser's currently accepted form.
        let accepted = out.trim_end().strip_suffix('}').expect("outer brace");
        assert_eq!(signature(accepted), before);
        // Never return a result that the current parser rejects.
        assert!(format_source(src).is_err());
    }

    #[test]
    fn test_fmt_review_reparse_backstop() {
        let parse = |src: &str| {
            let tokens = crate::lexer::Lexer::new(src).lex().expect("source lexes");
            crate::parser::Parser::new(tokens)
                .parse_module()
                .expect("source parses")
        };
        let original = parse("type alias R = { x: Int }");
        assert!(super::validate_formatted_output(&original, "type alias R = { x: Int }\n").is_ok());
        assert!(super::validate_formatted_output(&original, "type R = { x: Int }\n").is_err());
        assert!(super::validate_formatted_output(&original, "type alias R = { x: Int").is_err());
        let original = parse("module A { type alias R = Int }");
        assert!(
            super::validate_formatted_output(&original, "module A { type alias S = Int }").is_err()
        );
        let original = parse("effect E { op: ((Int, String)) -> Int }");
        assert!(super::validate_formatted_output(
            &original,
            "effect E { op: (Int, String) -> Int }"
        )
        .is_err());
        let original = parse("class C[T: Eq] { fn f() -> Int }");
        assert!(
            super::validate_formatted_output(&original, "class C[T] { fn f() -> Int }").is_err()
        );
        let original = parse("database D { T { id: Int unique, name: String }");
        assert!(super::validate_formatted_output(
            &original,
            "database D { T { id: Int unique, name: String }"
        )
        .is_ok());
        assert!(super::validate_formatted_output(
            &original,
            "database D { T { id: Int, name: String }"
        )
        .is_err());
    }

    #[test]
    fn test_fmt_review_type_annotation_operand() {
        use crate::ast::Expr;
        use crate::types::{PrimitiveType, Type};
        let src = "fn answer(value: Int = ((1 + 2): Int)) -> Int = value";
        let check = |text: &str| {
            let Expr::TypeAnnotate { expr, ty, .. } = review_default_expr(text) else {
                panic!("annotation must remain on the complete receiver: {text}");
            };
            assert_eq!(ty, Type::Primitive(PrimitiveType::Int));
            assert_eq!(review_expression_shape(&expr), "Add(Int(1), Int(2))");
        };
        check(src);
        check(&format_source(src).expect("annotation formats"));
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_capability_annotation_operand() {
        use crate::ast::Expr;
        use crate::types::Capability;
        let src = "fn answer(value = ((a + b):cap iso)) = value";
        let check = |text: &str| {
            let Expr::CapAnnotate { expr, cap, .. } = review_default_expr(text) else {
                panic!("capability annotation must remain on the complete receiver: {text}");
            };
            assert_eq!(cap, Capability::Iso);
            assert_eq!(review_expression_shape(&expr), "Add(Var(a), Var(b))");
        };
        check(src);
        check(&format_source(src).expect("capability annotation formats"));
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_match_literal_patterns() {
        use crate::ast::{Decl, Expr, Literal, Pattern};
        let src = "fn main(x) { match x { | 1.0 => 1 | nil => 2 | unit => 3 | _ => 4 } }";
        let check = |text: &str| {
            let Decl::Function {
                body: Expr::Block { exprs, .. },
                ..
            } = review_function(text)
            else {
                panic!("expected function block");
            };
            let [Expr::Match { arms, .. }] = exprs.as_slice() else {
                panic!("expected match: {text}");
            };
            assert_eq!(
                arms.iter()
                    .map(|(pat, _, _)| pat.clone())
                    .collect::<Vec<_>>(),
                vec![
                    Pattern::Lit(Literal::Float(1.0)),
                    Pattern::Lit(Literal::Nil),
                    Pattern::Lit(Literal::Unit),
                    Pattern::Wild
                ],
                "literal pattern corrupted: {text}"
            );
        };
        check(src);
        check(&format_source(src).expect("literal patterns format"));
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_receive_nested_literal_patterns() {
        use crate::ast::{Decl, Expr, Literal, Pattern};
        let src = "fn main() { receive { | Msg(Some((1.0, nil, unit))) => 42 } }";
        let check = |text: &str| {
            let Decl::Function {
                body: Expr::Block { exprs, .. },
                ..
            } = review_function(text)
            else {
                panic!("expected function block");
            };
            let [Expr::Receive { arms, .. }] = exprs.as_slice() else {
                panic!("expected receive: {text}");
            };
            assert_eq!(
                arms[0].1,
                vec![Pattern::Variant(
                    "Some".to_string(),
                    Some(Box::new(Pattern::Tuple(vec![
                        Pattern::Lit(Literal::Float(1.0)),
                        Pattern::Lit(Literal::Nil),
                        Pattern::Lit(Literal::Unit)
                    ])))
                )],
                "receive pattern corrupted: {text}"
            );
        };
        check(src);
        check(&format_source(src).expect("receive patterns format"));
        assert_idempotent(src);
    }

    #[test]
    fn test_fmt_review_function_type_metadata() {
        use crate::ast::Decl;
        for src in [
            "fn main(f: (Int -> Int) -> Int ! {IO}: iso) { f }",
            "fn main(f: &ref (Int -> Int)) { f }",
            "fn main(f: Int -> (Int -> Int ! {IO}: val): iso) { f }",
        ] {
            let signature = |text: &str| {
                let Decl::Function { params, .. } = review_function(text) else {
                    panic!("expected function");
                };
                params
            };
            let before = signature(src);
            let out = format_source(src).expect("function type formats");
            assert_eq!(
                signature(&out),
                before,
                "higher-order type metadata changed: {out}"
            );
            assert_idempotent(src);
        }
    }

    #[test]
    fn test_fmt_review_open_effect_row_refusal() {
        for src in [
            "fn main(f: Int -> Int ! {IO, |r}) { f }",
            "fn main() ! {IO, |r} { 42 }",
        ] {
            let _ = review_function(src);
            assert!(
                format_source(src).is_err(),
                "unrecoverable open effect row must be refused: {src}"
            );
        }
    }
}
