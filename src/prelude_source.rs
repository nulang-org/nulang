//! Embedded prelude source — compiled into the binary so the language
//! runtime can prepend it to every user module without file I/O.

use crate::ast::Decl;
use crate::lexer::Lexer;
use crate::parser::Parser;
use crate::types::{set_source_map_with_file, NuResult};
use std::sync::OnceLock;

/// The Nulang prelude, providing `Option[T]` and `Result[Ok, Err]` in
/// every module without explicit imports.
pub const PRELUDE_SOURCE: &str = include_str!("prelude.nula");

/// Clone the embedded prelude's parsed declarations for a fresh frontend run.
pub fn variant_declarations() -> NuResult<Vec<Decl>> {
    static DECLARATIONS: OnceLock<NuResult<Vec<Decl>>> = OnceLock::new();
    let declarations = DECLARATIONS.get_or_init(|| {
        let mut lexer = Lexer::new(PRELUDE_SOURCE);
        set_source_map_with_file(PRELUDE_SOURCE, Some("<prelude>"));
        let ast = Parser::new(lexer.lex()?).parse_module()?;
        Ok(ast
            .decls
            .into_iter()
            .filter(|decl| matches!(decl, Decl::VariantType { .. }))
            .collect())
    });
    if declarations.is_err() {
        set_source_map_with_file(PRELUDE_SOURCE, Some("<prelude>"));
    }
    declarations.clone()
}
