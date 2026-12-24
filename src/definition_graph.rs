//! Definition-level dependency tracking over source definitions.
//!
//! Answers "after this edit, which definitions could behave differently?" for
//! one source file. It is meant for choosing what to re-check or re-test, so
//! every approximation errs towards reporting more definitions, never fewer.
//!
//! The units are functions, actors and the top-level script (`__main`). A
//! definition's identity is a hash of its tokens, so comments, spacing and
//! blank lines do not change it. It depends on another definition when it
//! mentions that definition's name (or, for actors, one of its behaviour
//! names) anywhere, including inside closures and interpolated strings. A
//! local that happens to share a name adds a spurious edge, which is safe.
//!
//! Source is used rather than MIR because MIR lowers a function used as a
//! value to a plain integer, which cannot be told apart from a literal.
//!
//! Anything that is not one of those units (types, bindings, imports, classes,
//! handlers, `extern` blocks, modules, workflows) can influence definitions
//! without being named, so a change to any of it affects everything, as does a
//! change to a definition that such code mentions. A file
//! with imports or `extern` blocks depends on code this graph cannot see, so
//! nothing in it is ever reported as unaffected.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::Decl;
use crate::content_identity::SemanticId;
use crate::lexer::{Lexer, TokenKind};
use crate::parser::Parser;
use crate::types::NuResult;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Definition {
    identity: SemanticId,
    mentions: BTreeSet<String>,
}

/// The dependency graph of one source file.
#[derive(Debug, Clone)]
pub struct DefinitionGraph {
    definitions: BTreeMap<String, Definition>,
    /// Behaviour name to the actors declaring it.
    behaviours: BTreeMap<String, BTreeSet<String>>,
    /// Identity of everything outside the named definitions.
    shared: SemanticId,
    /// Names that code outside the definitions mentions.
    shared_mentions: BTreeSet<String>,
    has_unseen_code: bool,
}

impl DefinitionGraph {
    /// Build the graph. Source that does not lex and parse is an error.
    pub fn from_source(source: &str) -> NuResult<Self> {
        let tokens = Lexer::new(source).lex()?;
        let mut parser = Parser::new(tokens.clone());
        let module = parser.parse_module()?;

        let mut behaviours: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for decl in &module.decls {
            if let Decl::Actor {
                name,
                behaviors: declared,
                ..
            } = decl
            {
                for behaviour in declared {
                    behaviours
                        .entry(behaviour.name.clone())
                        .or_default()
                        .insert(name.clone());
                }
            }
        }

        let mut bytes: BTreeMap<Option<String>, Vec<u8>> = BTreeMap::new();
        let mut mentions: BTreeMap<Option<String>, BTreeSet<String>> = BTreeMap::new();
        let mut has_unseen_code = false;
        let starts = &parser.item_starts;
        for (position, (start, name)) in starts.iter().enumerate() {
            let end = starts
                .get(position + 1)
                .map_or(tokens.len(), |(next, _)| *next);
            let out = bytes.entry(name.clone()).or_default();
            let mut pending_newline = false;
            let mut wrote = false;
            for token in &tokens[*start..end] {
                match &token.kind {
                    TokenKind::Eof => continue,
                    TokenKind::Newline => {
                        pending_newline = wrote;
                        continue;
                    }
                    TokenKind::Import | TokenKind::Extern => has_unseen_code = true,
                    _ => {}
                }
                if pending_newline {
                    out.extend_from_slice(b"\n\0");
                    pending_newline = false;
                }
                out.extend_from_slice(format!("{:?}", token.kind).as_bytes());
                out.push(0);
                wrote = true;

                let found = mentions.entry(name.clone()).or_default();
                match &token.kind {
                    TokenKind::Ident(word)
                    | TokenKind::UpperIdent(word)
                    | TokenKind::StringLit(word) => {
                        found.insert(word.clone());
                    }
                    TokenKind::FStringLit(text) => found.extend(
                        text.split(|c: char| !c.is_alphanumeric() && c != '_')
                            .filter(|word| !word.is_empty())
                            .map(str::to_string),
                    ),
                    _ => {}
                }
            }
            // Keep two items with the same name distinct from one longer item.
            out.push(1);
        }

        let shared_mentions = mentions.remove(&None).unwrap_or_default();
        let shared = identity(&bytes.remove(&None).unwrap_or_default());
        let definitions = bytes
            .into_iter()
            .filter_map(|(name, bytes)| {
                let name = name?;
                let definition = Definition {
                    identity: identity(&bytes),
                    mentions: mentions.remove(&Some(name.clone())).unwrap_or_default(),
                };
                Some((name, definition))
            })
            .collect();

        Ok(Self {
            definitions,
            behaviours,
            shared,
            shared_mentions,
            has_unseen_code,
        })
    }

    /// The definitions `name` mentions directly.
    pub fn dependencies(&self, name: &str) -> BTreeSet<String> {
        let mut found = self
            .definitions
            .get(name)
            .map(|definition| self.resolve(&definition.mentions))
            .unwrap_or_default();
        found.remove(name);
        found
    }

    fn resolve(&self, mentions: &BTreeSet<String>) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        for word in mentions {
            if self.definitions.contains_key(word) {
                found.insert(word.clone());
            }
            if let Some(actors) = self.behaviours.get(word) {
                found.extend(actors.iter().cloned());
            }
        }
        found
    }

    /// Definitions that could behave differently in `after`: those added,
    /// removed or edited, and everything that depends on one of them in either
    /// version.
    pub fn affected_definitions(&self, after: &Self) -> BTreeSet<String> {
        let names: BTreeSet<&String> = self
            .definitions
            .keys()
            .chain(after.definitions.keys())
            .collect();
        if self.shared != after.shared || self.has_unseen_code || after.has_unseen_code {
            return names.into_iter().cloned().collect();
        }
        let mut reached_from_shared = self.resolve(&self.shared_mentions);
        reached_from_shared.extend(after.resolve(&after.shared_mentions));

        let mut dependents: BTreeMap<String, BTreeSet<&String>> = BTreeMap::new();
        for name in &names {
            for graph in [self, after] {
                for dependency in graph.dependencies(name) {
                    dependents.entry(dependency).or_default().insert(name);
                }
            }
        }

        let mut queue: Vec<&String> = names
            .iter()
            .copied()
            .filter(|name| {
                self.definitions.get(*name).map(|d| d.identity)
                    != after.definitions.get(*name).map(|d| d.identity)
            })
            .collect();
        let mut affected: BTreeSet<String> = queue.iter().map(|name| (*name).clone()).collect();
        while let Some(name) = queue.pop() {
            for dependent in dependents.get(name).into_iter().flatten() {
                if affected.insert((*dependent).clone()) {
                    queue.push(dependent);
                }
            }
        }
        if !affected.is_disjoint(&reached_from_shared) {
            return names.into_iter().cloned().collect();
        }
        affected
    }
}

fn identity(bytes: &[u8]) -> SemanticId {
    SemanticId::from_canonical_bytes(bytes, [])
}
