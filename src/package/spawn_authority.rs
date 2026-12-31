use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::authority::AuthorityManifest;
use crate::behavior_manifest::BehaviorManifest;
use crate::bytecode::{CodeModule, OpCode};
use crate::types::{NuError, NuResult, Span};

type SpawnGrants = BTreeMap<String, Vec<AuthorityManifest>>;

pub(super) fn run(args: &[String]) -> NuResult<()> {
    let [previous, incoming] = args else {
        return Err(package_error(
            "usage: nulang nula check-spawn-authority <previous.nbc> <incoming.nbc>",
        ));
    };
    let (previous_package, previous_grants) = load(Path::new(previous))?;
    let (incoming_package, incoming_grants) = load(Path::new(incoming))?;
    if previous_package != incoming_package {
        return Err(package_error(format!(
            "cannot compare different packages: {previous_package} and {incoming_package}"
        )));
    }

    let mut expansions = BTreeSet::new();
    for (actor, incoming_sets) in incoming_grants {
        let previous_sets = previous_grants.get(&actor);
        for grants in incoming_sets {
            let covered = previous_sets
                .into_iter()
                .flatten()
                .any(|previous| grants.is_subset_of(previous));
            if !covered {
                expansions.insert(format!(
                    "{}: [{}]",
                    actor.escape_debug(),
                    grants.canonical_tokens().join(", ").escape_debug()
                ));
            }
        }
    }
    if !expansions.is_empty() {
        return Err(package_error(format!(
            "expanded explicit spawn authority in {incoming_package}:\n  {}",
            expansions.into_iter().collect::<Vec<_>>().join("\n  ")
        )));
    }
    println!("No explicit spawn authority expanded in {incoming_package}.");
    Ok(())
}

fn load(path: &Path) -> NuResult<(String, SpawnGrants)> {
    let sidecar_path = path.with_extension("behavior.json");
    let sidecar = std::fs::read(&sidecar_path).map_err(|error| {
        package_error(format!("cannot read {}: {error}", sidecar_path.display()))
    })?;
    let manifest = BehaviorManifest::from_json(&sidecar)
        .map_err(|error| package_error(format!("{}: {error}", sidecar_path.display())))?;
    let bytes = std::fs::read(path)
        .map_err(|error| package_error(format!("cannot read {}: {error}", path.display())))?;
    manifest
        .verify_artifact_bytes(&bytes)
        .map_err(|error| package_error(format!("{}: {error}", path.display())))?;
    let artifact = CodeModule::from_nbc(&bytes)
        .map_err(|error| package_error(format!("{}: {error}", path.display())))?;
    let module = artifact.module;
    let mut sets: SpawnGrants = BTreeMap::new();
    let mut seen_offsets = BTreeSet::new();
    for (offset, grants) in &module.spawn_capability_grants {
        let bad_site = || {
            package_error(format!(
                "{}: invalid spawn authority site at instruction {offset}",
                path.display()
            ))
        };
        let instruction = module
            .instructions
            .get(*offset)
            .filter(|instruction| instruction.opcode == OpCode::Spawn)
            .ok_or_else(bad_site)?;
        if !seen_offsets.insert(*offset) {
            return Err(bad_site());
        }
        let behavior = usize::from(instruction.imm16());
        let mut owners = module
            .actor_metadata
            .iter()
            .filter(|actor| actor.behavior_indices.contains(&behavior));
        let owner = owners.next().ok_or_else(bad_site)?;
        if behavior >= module.behaviors.len() || owners.next().is_some() {
            return Err(bad_site());
        }
        let grants = AuthorityManifest::from_tokens(grants.iter().map(String::as_str))
            .map_err(|error| package_error(format!("{}: {error}", path.display())))?;
        if !grants.is_empty() {
            sets.entry(owner.name.clone()).or_default().push(grants);
        }
    }
    Ok((manifest.package.name, sets))
}

fn package_error(msg: impl Into<String>) -> NuError {
    NuError::PackageError {
        msg: msg.into(),
        span: Span::default(),
    }
}
