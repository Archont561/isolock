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
//! A seed is emitted only when a cold consumer could re-fetch it, which is narrower than
//! "the plan holds it". A seed declared with a local `file://` source is provisioned from
//! the host that holds it, and `ingest --download` cannot fetch a local URL, so such a seed
//! stays with `seed-pins` and is reported here. A seed pinned to a public HTTPS source is
//! different: its bytes are reviewed and published like any other original, and emitting
//! that record is what lets a profile with seeds reach a published generation at all.
//!
//! Lockfile inputs are the other half of that closure and are emitted only on request. An
//! input is a project file with no URL, so its record names a `file://` source and the
//! dispatch that publishes it must supply the bytes; emitting one into a manifest a
//! `--download` run reads unchanged would make that run fail at acquisition.

use super::{IngestPin, IngestPinsOutcome, IngestPinsRequest, Provenance};
use crate::application::ports::{PlanStore, UseCaseResult, WorkspaceSelection};
use crate::configuration::ConfigurationError;
use isolock_cas::Sha256Digest;
use isolock_core::Registry;
use isolock_plan::profile::{Artifact, ArtifactKind};
use std::collections::BTreeSet;

/// The registry an artifact is reviewed under, or `None` when it is not importable.
///
/// The plan's `ArtifactKind` is a materialization concept (a wheel becomes a wheelhouse);
/// the manifest's `registry` is a provenance concept. The mapping lives here, in one
/// place, so the generator cannot invent a registry its consumer would refuse.
///
/// `None` means the kind has no importable provenance at all; every kind currently has
/// one, and `representable` decides per artifact. A tool is skipped with a note rather
/// than treated as an error: every real profile seeds at least one, and failing on that
/// would make the command unusable on the profiles it exists to serve.
fn registry_for(artifact: &Artifact) -> Option<Provenance> {
    match artifact.kind {
        ArtifactKind::Conda => Some(Provenance::Registry(Registry::Conda)),
        ArtifactKind::Wheel => Some(Provenance::Registry(Registry::Pypi)),
        ArtifactKind::Cargo => Some(Provenance::Registry(Registry::Cargo)),
        ArtifactKind::Javascript => Some(Provenance::Registry(Registry::Npm)),
        // A seed or runtime is obtained from a release URL rather than an ecosystem, so its
        // provenance is `generic` — but only when that URL is one a cold consumer could
        // re-fetch. A tool declared with a `file://` source is provisioned from the host
        // that holds it, and `ingest --download` cannot fetch a local URL; recording it as a
        // published original would claim a provenance the reviewer cannot verify. Those stay
        // with `seed-pins`, which is where the rest of this module starts.
        ArtifactKind::Seed | ArtifactKind::Runtime => artifact
            .source
            .starts_with("https://")
            .then_some(Provenance::Generic),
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
    if request.inputs {
        // A lockfile input is in the closure and in no registry: `profile::build` digests it
        // while reading the lock, and `reachable_channels` expects it under `cas/`. Nothing
        // else emits it, so a generation published without these records cannot satisfy the
        // plan it is audited against — the restore fails on the first input, by digest.
        for (path, digest) in &manifest.inputs {
            if request.registry.is_some() {
                continue;
            }
            pins.push(input_pin(path, digest));
        }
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
fn download_source(artifact: &Artifact, registry: Provenance) -> String {
    const CRATES_IO_INDEX: &str = "registry+https://github.com/rust-lang/crates.io-index";
    if registry == Provenance::Registry(Registry::Cargo) && artifact.source == CRATES_IO_INDEX {
        return format!(
            "https://static.crates.io/crates/{name}/{name}-{version}.crate",
            name = artifact.name,
            version = artifact.version
        );
    }
    artifact.source.clone()
}

/// The reviewed record for one lockfile input.
///
/// An input has no ecosystem, no version and no URL, so its provenance is `file://<basename>`:
/// a statement that the bytes are supplied beside the manifest rather than fetched. That is
/// the only source shape the ingestion contract admits for a project-local file, and it is
/// why `ingest --download` refuses these records — the route publishes them by supplying them.
///
/// The version is the digest prefix so two revisions of one lockfile stay two identities: a
/// fixed version would make the second publication look like a re-review of the first.
/// The name is derived from the whole relative path rather than its basename, and kept
/// distinct from a seed's: `pixi.toml` is an input while `pixi` is also a seed, and one
/// identity holding both kinds of provenance would make the two indistinguishable to a
/// reviewer. Slashes and dots become dashes so a nested lockfile stays one identifier.
fn input_pin(path: &str, digest: &Sha256Digest) -> IngestPin {
    let basename = path.rsplit('/').next().unwrap_or(path);
    IngestPin {
        registry: Provenance::Generic,
        name: path.to_ascii_lowercase().replace(['/', '.'], "-"),
        version: digest.as_str()[..12].to_owned(),
        digest: digest.clone(),
        filename: basename.to_owned(),
        source: format!("file://{basename}"),
        git: None,
    }
}

fn pin(artifact: &Artifact, registry: Provenance) -> UseCaseResult<IngestPin> {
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
