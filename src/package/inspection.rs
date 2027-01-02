//! Read-only inspection of bytecode bundles and durable snapshots.

use std::path::Path;

use serde_json::json;

use crate::behavior_manifest::BehaviorManifest;
use crate::bytecode::CodeModule;
use crate::content_identity::ArtifactId;
use crate::runtime::ActorSnapshot;
use crate::types::{NuError, NuResult, Span};

pub(super) fn inspect_artifact(args: &[String]) -> NuResult<()> {
    let manifest = match args {
        [inspect, file] if inspect == "inspect" => read_bundle(Path::new(file))?,
        [inspect, candidate, flag, previous] if inspect == "inspect" && flag == "--previous" => {
            return inspect_upgrade(Path::new(previous), Path::new(candidate));
        }
        [inspect, flag, store, id, options @ ..] if inspect == "inspect" && flag == "--store" => {
            let digest = match options {
                [] => None,
                [flag, digest] if flag == "--digest" => Some(digest),
                _ => {
                    return Err(package_error(
                        "expected --digest <byte-digest> after artifact ID",
                    ))
                }
            };
            let id = id.parse::<ArtifactId>().map_err(package_error)?;
            let path = Path::new(store).join(format!("{id}.nbc"));
            let manifest = read_bundle(&path)?;
            if manifest.artifact.artifact_id != id.to_string() {
                return Err(package_error(format!(
                    "artifact ID mismatch at {}: expected {id}, found {}",
                    path.display(),
                    manifest.artifact.artifact_id
                )));
            }
            if let Some(digest) = digest {
                if &manifest.artifact.digest != digest {
                    return Err(package_error(format!(
                        "historical byte digest mismatch at {}: expected {digest}, found {}",
                        path.display(),
                        manifest.artifact.digest
                    )));
                }
            }
            manifest
        }
        _ => {
            return Err(package_error(
                "usage: nula artifact inspect <file.nbc> [--previous <file.nbc>] | nula artifact inspect --store <dir> <artifact-id> [--digest <byte-digest>]",
            ));
        }
    };
    print_json(&manifest)
}

fn inspect_upgrade(previous: &Path, candidate: &Path) -> NuResult<()> {
    let previous = read_bundle(previous)?;
    let candidate = read_bundle(candidate)?;
    let mut migrations = Vec::new();
    let preflight = match candidate.validate_upgrade_from(&previous) {
        Ok(()) => {
            for old in previous
                .actors
                .iter()
                .filter(|actor| actor.persistence.is_durable())
            {
                // Preflight already verified that the durable owner still exists.
                let new = candidate
                    .actors
                    .iter()
                    .find(|actor| actor.name == old.name)
                    .unwrap();
                if new.schema_version > old.schema_version {
                    migrations.push(json!({
                        "actor": old.name,
                        "from": old.schema_version,
                        "to": new.schema_version,
                        "steps": new.migrations.iter()
                            .filter(|step| step.from >= old.schema_version)
                            .collect::<Vec<_>>(),
                    }));
                }
            }
            if migrations.is_empty() {
                "schema_compatible"
            } else {
                "migration_required"
            }
        }
        Err(error) => {
            return print_json(&json!({
                "schema": "nulang.artifact-upgrade-inspection/v0alpha1",
                "previous": previous.artifact,
                "candidate": candidate.artifact,
                "structural_preflight": "blocked",
                "reason": error.to_string(),
            }))
        }
    };
    print_json(&json!({
        "schema": "nulang.artifact-upgrade-inspection/v0alpha1",
        "previous": previous.artifact,
        "candidate": candidate.artifact,
        "structural_preflight": preflight,
        "required_migrations": migrations,
        "migration_identity": "topology-only",
    }))
}

pub(super) fn inspect_durable(args: &[String]) -> NuResult<()> {
    let (snapshot, candidate) = match args {
        [inspect, snapshot] if inspect == "inspect" => (snapshot, None),
        [inspect, snapshot, flag, candidate] if inspect == "inspect" && flag == "--candidate" => {
            (snapshot, Some(Path::new(candidate)))
        }
        _ => {
            return Err(package_error(
                "usage: nula durable inspect <snapshot.json> [--candidate <file.nbc>]",
            ));
        }
    };
    let snapshot = Path::new(snapshot);
    let snapshot: ActorSnapshot =
        serde_json::from_slice(&read(snapshot)?).map_err(|error| invalid_file(snapshot, error))?;
    if snapshot.actor_id == 0 || snapshot.activation_epoch == 0 {
        return Err(package_error(
            "snapshot has an invalid actor ID or activation epoch",
        ));
    }
    let candidate = candidate.map(read_bundle).transpose()?;
    let candidate = candidate.map(|manifest| {
        let actor = manifest.actors.iter().find(|actor| {
            actor.persistence.is_durable()
                && snapshot.schema_name.as_deref() == Some(actor.name.as_str())
        });
        json!({ "artifact": manifest.artifact, "durable_actor": actor })
    });
    let report = json!({
        "schema": "nulang.durable-inspection/v0alpha1",
        "snapshot": {
            "actor_id": snapshot.actor_id,
            "sequence": snapshot.sequence,
            "activation_epoch": snapshot.activation_epoch,
            "schema_name": snapshot.schema_name,
        },
        "candidate": candidate,
        "exact_replay": {
            "status": "blocked",
            "reason": "snapshot_has_no_artifact_pin",
        },
    });
    print_json(&report)
}

fn print_json(value: &impl serde::Serialize) -> NuResult<()> {
    println!(
        "{}",
        serde_json::to_string_pretty(value).map_err(package_error)?
    );
    Ok(())
}

fn read_bundle(artifact: &Path) -> NuResult<BehaviorManifest> {
    let manifest_path = artifact.with_extension("behavior.json");
    let bytes = read(artifact)?;
    let manifest = BehaviorManifest::from_json(&read(&manifest_path)?)
        .map_err(|error| invalid_file(&manifest_path, error))?;
    manifest
        .verify_artifact_bytes(&bytes)
        .map_err(|error| invalid_file(artifact, error))?;
    CodeModule::from_nbc(&bytes).map_err(|error| invalid_file(artifact, error))?;
    Ok(manifest)
}

fn read(path: &Path) -> NuResult<Vec<u8>> {
    std::fs::read(path).map_err(|error| invalid_file(path, error))
}

fn invalid_file(path: &Path, error: impl std::fmt::Display) -> NuError {
    package_error(format!("{}: {error}", path.display()))
}

fn package_error(error: impl std::fmt::Display) -> NuError {
    NuError::PackageError {
        msg: error.to_string(),
        span: Span::default(),
    }
}
