//! Project one locked profile manifest into the plan+CAS shape the proxy serves.
//!
//! The proxy speaks one language: an [`AirlockPlan`] and an in-memory CAS. A profile
//! describes the same bytes with more structure, so this adapter is the only place that
//! knows both. It deliberately does not write `.isolock/plan.json`: a session must not
//! mutate state that planning and drift detection read.

use super::inputs;
use crate::application::ports::{ProfileSession, SessionSettings};
use isolock_core::Registry;
use isolock_plan::profile::{Artifact, ArtifactKind, ProfileManifest};
use isolock_plan::{AirlockPlan, PlannedArtifact, PlannedArtifactMetadata};
use std::path::PathBuf;

/// Projects the selected manifest into a session, or explains why it cannot.
///
/// # Errors
/// Returns a message when the materialized prefix is missing, so a profile session never
/// silently falls back to the host toolchain.
pub fn prepare(
    settings: &SessionSettings,
    manifest: &ProfileManifest,
    root: &std::path::Path,
) -> Result<SessionSettings, String> {
    let digest = manifest
        .digest()
        .map_err(|error| format!("cannot identify the selected profile: {error}"))?;
    let prefix = root
        .join(".isolock/profiles")
        .join(&manifest.profile)
        .join(&manifest.platform)
        .join(digest.as_str());
    if !prefix.join("bin").is_dir() {
        return Err(format!(
            "profile {}/{} is not materialized; run `isolock sync --profile {} --platform {}` first",
            manifest.profile, manifest.platform, manifest.profile, manifest.platform
        ));
    }
    let mut session = settings.clone();
    session.profile = Some(ProfileSession {
        profile: manifest.profile.clone(),
        platform: manifest.platform.clone(),
        cargo_home: prefix.join("cargo-home"),
        prefix,
        plan: plan(manifest)?,
    });
    Ok(session)
}

/// Builds the registry-visible snapshot for the proxy.
///
/// Seeds and runtimes are toolchain prefixes, not packages a manager asks for, and a git
/// artifact is served from its local `[source]` stanza, so none of them belong here. The
/// match is exhaustive so a new kind must be classified deliberately.
///
/// # Errors
/// Returns a message when an artifact cannot be recorded.
fn plan(manifest: &ProfileManifest) -> Result<AirlockPlan, String> {
    let mut plan = AirlockPlan::new();
    for artifact in &manifest.artifacts {
        if let Some(registry) = registry(artifact.kind) {
            plan.add_with_metadata(
                PlannedArtifact {
                    registry,
                    name: artifact.name.clone(),
                    version: artifact.version.clone(),
                    digest: artifact.digest.clone(),
                },
                metadata(artifact),
            );
        }
    }
    Ok(plan)
}

/// The registry the proxy answers on, or `None` when the artifact is not a package.
fn registry(kind: ArtifactKind) -> Option<Registry> {
    match kind {
        ArtifactKind::Conda => Some(Registry::Conda),
        ArtifactKind::Cargo => Some(Registry::Cargo),
        ArtifactKind::Wheel => Some(Registry::Pypi),
        ArtifactKind::Javascript => Some(Registry::Npm),
        ArtifactKind::Seed | ArtifactKind::Runtime => None,
    }
}

/// Carries the filename and registry metadata so the proxy can answer a metadata request.
fn metadata(artifact: &Artifact) -> PlannedArtifactMetadata {
    PlannedArtifactMetadata {
        filename: Some(artifact.filename.clone()),
        subdir: None,
        registry_metadata: (!artifact.metadata.is_null()).then(|| artifact.metadata.clone()),
        requires_python: None,
    }
}

/// Loads the projected plan and its CAS blobs.
///
/// # Errors
/// Returns the same messages the legacy path emits for unreadable or invalid blobs.
pub fn load(settings: &SessionSettings) -> Result<(AirlockPlan, isolock_cas::InMemoryCas), String> {
    if let Some(profile) = &settings.profile {
        return Ok((profile.plan.clone(), inputs::cas(settings, &profile.plan)?));
    }
    inputs::load(settings)
}

/// The absolute `bin` directory a profile session puts first on `PATH`.
#[must_use]
pub fn prefix_bin(profile: &ProfileSession) -> PathBuf {
    profile.prefix.join("bin")
}

/// Where a program installed by `cargo install` goes.
///
/// Not under the prefix: the prefix is one sealed tree, so anything inside it — even a sibling
/// of `bin/` — fails the receipt on the next `sync`. Installed programs are machine-global and
/// unsigned, so they live outside the profile, keyed by its digest rather than by name so two
/// derivations of one profile never share them.
pub fn install_root(profile: &ProfileSession) -> PathBuf {
    let digest = profile
        .prefix
        .file_name()
        .unwrap_or_else(|| std::ffi::OsStr::new("unknown"));
    let isolock = profile
        .prefix
        .parent()
        .and_then(|platform| platform.parent())
        .and_then(|name| name.parent())
        .and_then(|profiles| profiles.parent());
    isolock.map_or_else(
        || profile.prefix.join("installed"),
        |root| root.join("installed").join(digest),
    )
}

#[cfg(test)]
mod install_root_tests {
    use super::{install_root, prefix_bin};
    use crate::application::ports::ProfileSession;
    use std::path::PathBuf;

    fn profile(prefix: PathBuf) -> ProfileSession {
        ProfileSession {
            profile: "dev".into(),
            platform: "linux-64".into(),
            prefix,
            cargo_home: PathBuf::new(),
            plan: isolock_plan::AirlockPlan::default(),
        }
    }

    #[test]
    fn installs_land_outside_the_sealed_prefix() {
        let prefix = PathBuf::from("/p/.isolock/profiles/dev/linux-64/abc123");
        let root = install_root(&profile(prefix.clone()));
        assert_eq!(root, PathBuf::from("/p/.isolock/installed/abc123"));
        // Not under the prefix at all: the prefix is one sealed tree, so a directory beside
        // `bin/` would fail the receipt just as an installed binary inside it would.
        assert!(!root.starts_with(&prefix));
        assert!(!root.starts_with(prefix_bin(&profile(prefix))));
    }

    #[test]
    fn two_derivations_of_one_profile_do_not_share_installs() {
        let first = install_root(&profile(PathBuf::from(
            "/p/.isolock/profiles/dev/linux-64/aaa",
        )));
        let second = install_root(&profile(PathBuf::from(
            "/p/.isolock/profiles/dev/linux-64/bbb",
        )));
        assert_ne!(
            first, second,
            "a new derivation must not inherit old programs"
        );
    }
}
