//! Cargo git dependencies are planned only from a reviewed pin, never derived.
//!
//! A `Cargo.lock` records a commit but no content hash for a git package, so the
//! digest has to come from a reviewer. These tests hold that boundary: the pin
//! must match the lockfile exactly, and anything unpinnable fails closed.
#![allow(clippy::unwrap_used, clippy::expect_used)] // Invalid contract fixtures must fail tests.

use isolock_cas::Sha256Digest;
use isolock_plan::profile::{
    build_profiles, ArchiveFormat, ArtifactKind, CargoGitPin, CargoPolicy, PlanRequest,
    PlatformTools, Profile, ProfileManifest, Provider, StorageIdentity, ToolArtifact,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const PLATFORM: &str = "linux-64";
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const REPOSITORY: &str = "https://example.test/org/lib";

/// A lockfile naming one app, one git crate, and one registry crate.
fn lockfile(commit: &str) -> String {
    format!(
        r#"version = 4

[[package]]
name = "app"
version = "0.1.0"

[[package]]
name = "lib"
version = "0.1.0"
source = "git+{REPOSITORY}?rev={commit}#{commit}"

[[package]]
name = "serde"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "{checksum}"
"#,
        checksum = "a".repeat(64),
    )
}

/// A leaf profile needs a verified isolock seed; unrelated to this feature.
fn tools() -> PlatformTools {
    PlatformTools {
        seeds: BTreeMap::from([(
            "isolock".into(),
            ToolArtifact {
                version: "1.0.0".into(),
                platform: PLATFORM.into(),
                digest: Sha256Digest::from_bytes(b"seed"),
                filename: "isolock".into(),
                source: "https://example.test/isolock".into(),
                format: ArchiveFormat::Raw,
                entry: None,
            },
        )]),
        ..PlatformTools::default()
    }
}

fn pin(name: &str, version: &str, commit: &str, repository: &str) -> CargoGitPin {
    CargoGitPin {
        name: name.into(),
        version: version.into(),
        repository: repository.into(),
        commit: commit.into(),
        digest: Sha256Digest::from_bytes(b"exported commit tree"),
    }
}

struct Project {
    temp: tempfile::TempDir,
}

impl Project {
    fn new() -> Self {
        Self {
            temp: tempfile::tempdir().unwrap(),
        }
    }

    fn root(&self) -> &Path {
        self.temp.path()
    }

    /// Writes the lockfile and returns the profile that selects it.
    fn profile(&self, source: &str, pins: Vec<CargoGitPin>) -> Profile {
        fs::write(self.root().join("Cargo.lock"), source).unwrap();
        Profile {
            provider: Provider::Standalone,
            platforms: vec![PLATFORM.into()],
            cargo_lock: Some("Cargo.lock".into()),
            cargo: CargoPolicy {
                cargo_version: "1.88.0".into(),
                target: "x86_64-unknown-linux-gnu".into(),
                features: Vec::new(),
                all_features: true,
            },
            cargo_git: pins,
            platform_tools: BTreeMap::from([(PLATFORM.to_owned(), tools())]),
            ..Profile::default()
        }
    }

    fn plan(&self, profile: &Profile) -> Result<BTreeMap<String, ProfileManifest>, String> {
        let profiles = BTreeMap::from([("rust".to_owned(), profile.clone())]);
        build_profiles(&PlanRequest {
            root: self.root(),
            profile: "rust",
            platform: PLATFORM,
            profiles: &profiles,
            storage: StorageIdentity::default(),
        })
    }
}

fn cargo_artifacts(manifest: &ProfileManifest) -> Vec<&isolock_plan::profile::Artifact> {
    manifest
        .artifacts
        .iter()
        .filter(|artifact| artifact.kind == ArtifactKind::Cargo)
        .collect()
}

#[test]
fn a_reviewed_pin_plans_the_git_dependency_with_its_archive_digest() {
    let project = Project::new();
    let profile = project.profile(
        &lockfile(COMMIT),
        vec![pin("lib", "0.1.0", COMMIT, REPOSITORY)],
    );
    let plans = project.plan(&profile).unwrap();
    let artifacts = cargo_artifacts(&plans["rust"]);
    assert_eq!(artifacts.len(), 2, "registry plus git");

    let git = artifacts
        .iter()
        .find(|artifact| artifact.name == "lib")
        .unwrap();
    assert_eq!(git.filename, "lib-git.tar");
    assert_eq!(git.metadata["origin"], "git");
    assert_eq!(git.metadata["revision"], COMMIT);
    assert_eq!(git.metadata["repository"], REPOSITORY);
    assert_eq!(
        git.digest,
        Sha256Digest::from_bytes(b"exported commit tree")
    );
    // The source stays a bare repository URL: `public_source` refuses `?` and `#`,
    // so the rev travels in metadata for materialisation to build Cargo's key from.
    assert_eq!(git.source, REPOSITORY);
    assert_eq!(git.metadata["reference"], format!("rev={COMMIT}"));
}

#[test]
fn a_git_dependency_without_a_pin_still_fails_closed() {
    let project = Project::new();
    let profile = project.profile(&lockfile(COMMIT), Vec::new());
    let error = project.plan(&profile).unwrap_err();
    assert!(
        error.contains("requires exactly one reviewed pin"),
        "{error}"
    );
}

#[test]
fn a_pin_for_a_different_commit_is_rejected() {
    let project = Project::new();
    let other = "f".repeat(40);
    let profile = project.profile(
        &lockfile(COMMIT),
        vec![pin("lib", "0.1.0", &other, REPOSITORY)],
    );
    let error = project.plan(&profile).unwrap_err();
    assert!(
        error.contains("does not match the lockfile commit"),
        "{error}"
    );
}

#[test]
fn a_pin_for_a_different_repository_is_rejected() {
    let project = Project::new();
    let profile = project.profile(
        &lockfile(COMMIT),
        vec![pin(
            "lib",
            "0.1.0",
            COMMIT,
            "https://example.test/other/lib",
        )],
    );
    let error = project.plan(&profile).unwrap_err();
    assert!(
        error.contains("does not match the lockfile repository"),
        "{error}"
    );
}

#[test]
fn a_lockfile_that_pins_only_a_branch_or_tag_is_rejected() {
    let project = Project::new();
    // `?rev=main#main`: Cargo recorded a reference, not a resolved commit.
    let source = lockfile(COMMIT).replace(&format!("?rev={COMMIT}#{COMMIT}"), "?rev=main#main");
    let profile = project.profile(&source, vec![pin("lib", "0.1.0", COMMIT, REPOSITORY)]);
    let error = project.plan(&profile).unwrap_err();
    // The message must name the crate, the offending reference, and the remedy, so a
    // reviewer can act on it without reading source.
    assert!(error.contains("lib"), "{error}");
    assert!(error.contains("main"), "{error}");
    assert!(error.contains("cargo update -p lib --precise"), "{error}");
    assert!(error.contains(REPOSITORY), "{error}");
    // The reviewed-pin rationale, not only the format rule.
    assert!(error.contains("not a reviewed pin"), "{error}");
}

#[test]
fn a_lockfile_tag_reference_names_the_crate_and_remedy() {
    let project = Project::new();
    // `?tag=v1.2.3#v1.2.3`: a tag, which moves as the tag is re-pointed.
    let source = lockfile(COMMIT).replace(&format!("?rev={COMMIT}#{COMMIT}"), "?tag=v1.2.3#v1.2.3");
    let profile = project.profile(&source, vec![pin("lib", "0.1.0", COMMIT, REPOSITORY)]);
    let error = project.plan(&profile).unwrap_err();
    assert!(error.contains("lib"), "{error}");
    assert!(error.contains("v1.2.3"), "{error}");
    assert!(error.contains("cargo update -p lib --precise"), "{error}");
    assert!(error.contains("not a reviewed pin"), "{error}");
}

#[test]
fn a_lockfile_with_no_resolved_commit_names_the_crate_and_remedy() {
    let project = Project::new();
    // `?rev=main` with no fragment: Cargo recorded no resolved commit at all.
    let source = lockfile(COMMIT).replace(&format!("?rev={COMMIT}#{COMMIT}"), "?rev=main");
    let profile = project.profile(&source, vec![pin("lib", "0.1.0", COMMIT, REPOSITORY)]);
    let error = project.plan(&profile).unwrap_err();
    assert!(error.contains("lib"), "{error}");
    assert!(error.contains("has no resolved commit"), "{error}");
    assert!(error.contains("cargo update -p lib --precise"), "{error}");
    assert!(error.contains("not a reviewed pin"), "{error}");
}

#[test]
fn a_pin_that_matches_no_lockfile_git_dependency_is_rejected() {
    let project = Project::new();
    let profile = project.profile(
        &lockfile(COMMIT),
        vec![
            pin("lib", "0.1.0", COMMIT, REPOSITORY),
            pin("ghost", "9.9.9", COMMIT, REPOSITORY),
        ],
    );
    let error = project.plan(&profile).unwrap_err();
    assert!(error.contains("is not a git dependency"), "{error}");
}

#[test]
fn two_pins_for_the_same_package_are_rejected() {
    let project = Project::new();
    let profile = project.profile(
        &lockfile(COMMIT),
        vec![
            pin("lib", "0.1.0", COMMIT, REPOSITORY),
            pin("lib", "0.1.0", COMMIT, REPOSITORY),
        ],
    );
    let error = project.plan(&profile).unwrap_err();
    assert!(error.contains("exactly one reviewed pin"), "{error}");
}

#[test]
fn a_registry_only_lockfile_is_unchanged_by_the_new_field() {
    let project = Project::new();
    let source = format!(
        r#"version = 4

[[package]]
name = "serde"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "{}"
"#,
        "a".repeat(64)
    );
    let profile = project.profile(&source, Vec::new());
    let plans = project.plan(&profile).unwrap();
    let artifacts = cargo_artifacts(&plans["rust"]);
    assert_eq!(artifacts.len(), 1);
    assert_eq!(artifacts[0].filename, "serde-1.0.0.crate");
    assert_eq!(artifacts[0].metadata, serde_json::Value::Null);
}

// ---------------------------------------------------------------------------
// ISO-30: a git crate that depends on a second git crate. The nested package
// gets its own source in Cargo.lock, so it needs its own reviewed pin. These
// fixtures reproduce what cargo_lock reports for `app -> outer(git) -> inner(git)`.
// ---------------------------------------------------------------------------

const OUTER_REPOSITORY: &str = "https://example.test/org/outer";
const INNER_REPOSITORY: &str = "https://example.test/org/inner";
const OUTER_COMMIT: &str = "1111111111111111111111111111111111111111";
const INNER_COMMIT: &str = "2222222222222222222222222222222222222222";

/// A lockfile with two distinct git sources plus one registry crate.
fn nested_lockfile() -> String {
    format!(
        r#"version = 4

[[package]]
name = "app"
version = "0.1.0"

[[package]]
name = "outer"
version = "0.1.0"
source = "git+{OUTER_REPOSITORY}?rev={OUTER_COMMIT}#{OUTER_COMMIT}"

[[package]]
name = "inner"
version = "0.1.0"
source = "git+{INNER_REPOSITORY}?rev={INNER_COMMIT}#{INNER_COMMIT}"

[[package]]
name = "serde"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "{checksum}"
"#,
        checksum = "a".repeat(64),
    )
}

#[test]
fn two_nested_git_sources_are_both_planned_from_their_own_pins() {
    let project = Project::new();
    let profile = project.profile(
        &nested_lockfile(),
        vec![
            pin("outer", "0.1.0", OUTER_COMMIT, OUTER_REPOSITORY),
            pin("inner", "0.1.0", INNER_COMMIT, INNER_REPOSITORY),
        ],
    );
    let plans = project.plan(&profile).unwrap();
    let artifacts = cargo_artifacts(&plans["rust"]);

    // registry + outer + inner
    assert_eq!(artifacts.len(), 3, "{artifacts:#?}");

    let outer = artifacts
        .iter()
        .find(|artifact| artifact.name == "outer")
        .unwrap();
    assert_eq!(outer.metadata["repository"], OUTER_REPOSITORY);
    assert_eq!(outer.metadata["revision"], OUTER_COMMIT);

    // The nested crate gets its own artifact and its own repository, not the outer's.
    let inner = artifacts
        .iter()
        .find(|artifact| artifact.name == "inner")
        .unwrap();
    assert_eq!(inner.metadata["repository"], INNER_REPOSITORY);
    assert_eq!(inner.metadata["revision"], INNER_COMMIT);
    assert_ne!(inner.metadata["repository"], outer.metadata["repository"]);
}

#[test]
fn a_nested_git_source_without_its_own_pin_fails_at_plan_time_and_names_it() {
    let project = Project::new();
    // Only the first-level crate is pinned, which is the reviewed state before
    // ISO-30: the nested source does not inherit the outer crate's pin.
    let profile = project.profile(
        &nested_lockfile(),
        vec![pin("outer", "0.1.0", OUTER_COMMIT, OUTER_REPOSITORY)],
    );
    let error = project.plan(&profile).unwrap_err();
    assert!(error.contains("inner"), "{error}");
    assert!(
        error.contains("requires exactly one reviewed pin"),
        "{error}"
    );
    // Naming the repository is what makes the message actionable here, since the
    // reviewer must pin a different repo than the one they already reviewed.
    assert!(error.contains(INNER_REPOSITORY), "{error}");
}

#[test]
fn a_nested_git_source_pinned_to_the_wrong_repository_is_rejected() {
    let project = Project::new();
    let profile = project.profile(
        &nested_lockfile(),
        vec![
            pin("outer", "0.1.0", OUTER_COMMIT, OUTER_REPOSITORY),
            // Right commit, wrong repository: the pin would ship different bytes.
            pin("inner", "0.1.0", INNER_COMMIT, OUTER_REPOSITORY),
        ],
    );
    let error = project.plan(&profile).unwrap_err();
    assert!(error.contains("inner"), "{error}");
    assert!(
        error.contains("does not match the lockfile repository"),
        "{error}"
    );
}
