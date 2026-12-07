//! Derives the reviewed ingestion pins from the locked plan.
//!
//! `ingest` reads a manifest a reviewer wrote by hand, pinning a digest, a filename, and
//! a provenance URL per artifact. Producing that file by hand is the loop's remaining
//! gap: a conda, PyPI, and Cargo lock together name several hundred packages, and
//! transcribing several hundred digests is both tedious and the one place a wrong digest
//! slips through review.
//!
//! This use case emits the records from the plan the project already locked, so the
//! digest in the file is the digest of the bytes the plan verified. Nothing is fetched
//! here and nothing is trusted here: an artifact is emitted only if the plan pins a
//! digest and a provenance URL for it. Assembling those records into a manifest, and
//! checking that manifest against the contract `ingest` reads, belongs to the adapter
//! that owns that contract, not to this layer.
//!
//! Seeds and runtimes are deliberately excluded. They belong to the profile's
//! `platform-tools` block and are provisioned by `seed-manifest` and `bootstrap.sh`, not
//! imported as reviewed originals; emitting them here would publish the same bytes twice
//! under two different reviews.

use super::{IngestPin, IngestPinsOutcome, IngestPinsRequest};
use crate::application::ports::{PlanStore, UseCaseResult, WorkspaceSelection};
use crate::configuration::ConfigurationError;
use isolock_core::Registry;
use isolock_plan::profile::{Artifact, ArtifactKind};
use std::collections::BTreeSet;

/// The registry an artifact is reviewed under, or `None` when it is not importable.
///
/// The plan's `ArtifactKind` is a materialization concept (a wheel becomes a wheelhouse);
/// the manifest's `registry` is a provenance concept. The mapping lives here, in one
/// place, so the generator cannot invent a registry its consumer would refuse.
///
/// `None` means the artifact is not an importable original. A seed or runtime is
/// provisioned from `platform-tools` and has its own derived review (`seed-pins`), so it
/// is skipped with a note rather than treated as an error: every real profile seeds at
/// least one tool, and failing on that would make the command unusable on the profiles
/// it exists to serve.
fn registry_for(artifact: &Artifact) -> Option<Registry> {
    match artifact.kind {
        ArtifactKind::Conda => Some(Registry::Conda),
        ArtifactKind::Wheel => Some(Registry::Pypi),
        ArtifactKind::Cargo => Some(Registry::Cargo),
        ArtifactKind::Javascript => Some(Registry::Npm),
        ArtifactKind::Seed | ArtifactKind::Runtime => None,
    }
}

/// Whether a planned artifact names everything an ingestion record needs.
///
/// A planned artifact without a provenance URL is a local or derived input, and `ingest`
/// has no way to import it: it would be recorded with a `source` that names nothing.
fn representable(artifact: &Artifact) -> bool {
    !artifact.filename.is_empty() && !artifact.source.is_empty() && !artifact.version.is_empty()
}

/// Derives the ingestion pins for the selected profile and platform.
///
/// # Errors
/// Returns a [`ConfigurationError`] when no plan is locked for the selection, the plan
/// holds no artifact for the requested `--registry`, a git pin carries no resolved
/// commit, or two planned artifacts share one reviewed identity.
pub fn derive_manifest<S: PlanStore>(
    store: &S,
    settings: &crate::configuration::Settings,
    selection: &WorkspaceSelection,
    request: &IngestPinsRequest,
) -> UseCaseResult<IngestPinsOutcome> {
    let profile = selection.require_profile()?;
    let platform = selection.require_platform()?;
    let graph = super::plan::locked_graph(store, settings, profile, platform)?;
    let manifest = super::plan::selected(&graph, profile)?;

    let mut pins = Vec::new();
    let mut skipped = Vec::new();
    let mut seen = BTreeSet::new();
    for artifact in &manifest.artifacts {
        let Some(registry) = registry_for(artifact) else {
            skipped.push(artifact.name.clone());
            continue;
        };
        if !representable(artifact) {
            skipped.push(artifact.name.clone());
            continue;
        }
        if request.registry.is_some_and(|wanted| wanted != registry) {
            continue;
        }
        // Two planned artifacts that name the same identity would be rejected by ingest
        // as a duplicate, so the collision is reported here with both names.
        let identity = format!(
            "{}:{}=={}",
            registry.as_str(),
            artifact.name,
            artifact.version
        );
        if !seen.insert(identity.clone()) {
            return Err(ConfigurationError::new(format!(
                "the plan pins two artifacts as {identity}; ingest accepts one record per identity"
            )));
        }
        pins.push(pin(artifact, registry)?);
    }
    if pins.is_empty() {
        return Err(ConfigurationError::new(match request.registry {
            Some(registry) => format!(
                "the locked plan holds no {} artifact to pin",
                registry.as_str()
            ),
            None => "the locked plan holds no importable artifact to pin".to_owned(),
        }));
    }

    Ok(IngestPinsOutcome {
        profile: profile.into(),
        platform: platform.into(),
        skipped,
        pins,
    })
}

/// The reviewed pin for one planned artifact.
/// The URL `ingest` downloads a planned artifact from.
///
/// A Cargo registry artifact's planned `source` is the registry *identity* — for crates.io
/// literally `registry+https://github.com/rust-lang/crates.io-index`. That is the right
/// value for the plan: transport there retrieves bytes by digest and never this URL, which
/// is what `lockfiles.rs` says when it records it. It is the wrong value for an ingestion
/// pin, because `ingest` downloads that pin's `source` verbatim and its own contract
/// requires a public `https://` URL — so deriving the manifest from a Rust plan failed on
/// the first crate, every time, for the whole profile.
///
/// A crates.io artifact is addressed by name and version in one canonical shape, so the
/// download URL is a function of fields the plan already pinned; nothing is resolved and
/// nothing is guessed. Any other registry keeps its planned source, which is already a
/// download URL and already passes the contract.
fn download_source(artifact: &Artifact, registry: Registry) -> String {
    const CRATES_IO_INDEX: &str = "registry+https://github.com/rust-lang/crates.io-index";
    if registry == Registry::Cargo && artifact.source == CRATES_IO_INDEX {
        return format!(
            "https://static.crates.io/crates/{name}/{name}-{version}.crate",
            name = artifact.name,
            version = artifact.version
        );
    }
    artifact.source.clone()
}

fn pin(artifact: &Artifact, registry: Registry) -> UseCaseResult<IngestPin> {
    let git = artifact
        .metadata
        .get("origin")
        .and_then(serde_json::Value::as_str)
        == Some("git");
    if !git {
        return Ok(IngestPin {
            registry,
            name: artifact.name.clone(),
            version: artifact.version.clone(),
            digest: artifact.digest.clone(),
            filename: artifact.filename.clone(),
            source: download_source(artifact, registry),
            git: None,
        });
    }
    // A Cargo git dependency is fetched by `git`, not downloaded, and `ingest` requires
    // its filename to be derived from the crate name. The commit is the only part of the
    // plan's record that must be carried into the pin: without it there is nothing to
    // resolve, and a defaulted empty revision would fail only later, at transfer.
    let commit = artifact
        .metadata
        .get("revision")
        .and_then(serde_json::Value::as_str)
        .filter(|commit| !commit.is_empty())
        .ok_or_else(|| {
            ConfigurationError::new(format!(
                "the plan pins {} {} as a git dependency without a resolved commit",
                artifact.name, artifact.version
            ))
        })?;
    // The revision names the same commit: the plan already resolved the lockfile's
    // reference, and re-resolving a branch or tag here could reach different bytes.
    Ok(IngestPin {
        registry,
        name: artifact.name.clone(),
        version: artifact.version.clone(),
        digest: artifact.digest.clone(),
        filename: format!("{}-git.tar", artifact.name),
        source: artifact.source.clone(),
        git: Some(super::GitPin {
            repository: artifact.source.clone(),
            revision: commit.to_owned(),
            commit: commit.to_owned(),
        }),
    })
}
