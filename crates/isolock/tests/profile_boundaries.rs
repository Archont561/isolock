#![allow(clippy::unwrap_used, clippy::expect_used)] // Test fixtures fail fast on invalid setup.
#![cfg(unix)]

mod support;

use isolock_cas::{FileStore, Sha256Digest};
use isolock_plan::profile::{ArchiveFormat, ArtifactKind, PlatformTools, ProfileManifest};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use support::{archive, text, Fixture, PLATFORM, RUST_PROFILE};

#[test]
fn git_fetch_uses_the_ref_head_above_the_immutable_plan_floor() {
    let fixture = plan_before_payload_is_published();
    let floor = fixture.plan.storage.commit.as_deref().unwrap();
    assert!(!published_path(&fixture.repository, &fixture.late_digest).exists());
    let cas_backup = fixture.project.root.join(".isolock/cas-backup");
    fs::rename(fixture.project.cas().root(), &cas_backup).unwrap();
    fs::create_dir_all(fixture.project.cas().root()).unwrap();
    let old_head =
        fixture
            .project
            .run(&["fetch", "--profile", RUST_PROFILE, "--platform", PLATFORM]);
    let old_message = text(&old_head);
    assert!(!old_head.status.success());
    assert!(
        old_message.contains(fixture.late_digest.as_str()),
        "{old_message}"
    );
    fs::remove_dir_all(fixture.project.cas().root()).unwrap();
    fs::rename(cas_backup, fixture.project.cas().root()).unwrap();

    fixture.publish_after_plan();
    let head = git(&fixture.repository, &["rev-parse", "HEAD"]);
    assert_ne!(head.trim(), floor);
    git(
        &fixture.repository,
        &["merge-base", "--is-ancestor", floor, head.trim()],
    );
    let published = fixture.project.success(&[
        "push",
        "--profile",
        RUST_PROFILE,
        "--platform",
        PLATFORM,
        "--remote",
        fixture.repository.to_str().unwrap(),
    ]);
    assert!(text(&published).contains("Published"));
    fixture.assert_plan_and_inputs_unchanged();
    fs::remove_dir_all(fixture.project.cas().root()).unwrap();
    let digest = fixture.plan.digest().unwrap();
    let output = fixture.project.success(&[
        "fetch",
        "--profile",
        RUST_PROFILE,
        "--platform",
        PLATFORM,
        "--manifest",
        digest.as_str(),
    ]);
    assert!(text(&output).contains("broader storage snapshot"));
    assert_eq!(
        fixture.project.cas().digests().unwrap(),
        fixture.plan.reachable_blobs()
    );
    fixture.assert_plan_and_inputs_unchanged();

    // An offline restore still works when neither the storage ref nor the transport cache exists.
    fs::remove_dir_all(&fixture.repository).unwrap();
    fs::remove_dir_all(fixture.project.root.join(".isolock/transport")).unwrap();
    fixture.project.sync(RUST_PROFILE);
    assert!(fixture.project.bin(RUST_PROFILE, "cargo").is_file());
    fixture.assert_plan_and_inputs_unchanged();
}

#[test]
fn git_fetch_rejects_a_ref_head_that_dropped_the_pinned_floor() {
    let fixture = plan_before_payload_is_published();
    fixture.publish_after_plan();
    fixture.project.success(&[
        "push",
        "--profile",
        RUST_PROFILE,
        "--platform",
        PLATFORM,
        "--remote",
        fixture.repository.to_str().unwrap(),
    ]);
    replace_head_with_unrelated_root(&fixture.repository);
    fs::remove_dir_all(fixture.project.cas().root()).unwrap();
    let digest = fixture.plan.digest().unwrap();
    let output = fixture.project.run(&[
        "fetch",
        "--profile",
        RUST_PROFILE,
        "--platform",
        PLATFORM,
        "--manifest",
        digest.as_str(),
    ]);
    let message = text(&output);
    assert!(!output.status.success());
    assert!(
        message.contains("does not contain pinned storage commit"),
        "{message}"
    );
    assert!(message.contains(fixture.plan.storage.commit.as_deref().unwrap()));
    assert!(!fixture
        .project
        .cas()
        .verified(&fixture.late_digest)
        .unwrap());
}

#[test]
fn git_profile_publication_rejects_a_ref_head_that_dropped_the_pinned_floor() {
    let fixture = plan_before_payload_is_published();
    fixture.publish_after_plan();
    replace_head_with_unrelated_root(&fixture.repository);
    let head = git(&fixture.repository, &["rev-parse", "HEAD"]);
    let output = fixture.project.run(&[
        "push",
        "--profile",
        RUST_PROFILE,
        "--platform",
        PLATFORM,
        "--remote",
        fixture.repository.to_str().unwrap(),
    ]);
    let message = text(&output);
    assert!(!output.status.success());
    assert!(
        message.contains("does not contain pinned storage commit"),
        "{message}"
    );
    assert!(message.contains(fixture.plan.storage.commit.as_deref().unwrap()));
    assert_eq!(git(&fixture.repository, &["rev-parse", "HEAD"]), head);
    fixture.assert_plan_and_inputs_unchanged();
}

#[test]
fn git_fetch_refuses_bytes_that_do_not_match_the_locked_digest() {
    let fixture = plan_before_payload_is_published();
    fixture.publish_after_plan();
    fixture.project.success(&[
        "push",
        "--profile",
        RUST_PROFILE,
        "--platform",
        PLATFORM,
        "--remote",
        fixture.repository.to_str().unwrap(),
    ]);
    fs::write(
        published_path(&fixture.repository, &fixture.late_digest),
        b"different payload bytes",
    )
    .unwrap();
    commit(&fixture.repository);
    fs::remove_dir_all(fixture.project.cas().root()).unwrap();
    let digest = fixture.plan.digest().unwrap();
    let output = fixture.project.run(&[
        "fetch",
        "--profile",
        RUST_PROFILE,
        "--platform",
        PLATFORM,
        "--manifest",
        digest.as_str(),
    ]);
    let message = text(&output);
    assert!(!output.status.success());
    assert!(message.contains("SHA-256 mismatch"), "{message}");
    assert!(!fixture
        .project
        .cas()
        .verified(&fixture.late_digest)
        .unwrap());
}

#[test]
fn git_fetch_fails_when_the_configured_storage_ref_is_unavailable() {
    let fixture = plan_before_payload_is_published();
    fs::remove_dir_all(&fixture.repository).unwrap();
    fs::remove_dir_all(fixture.project.cas().root()).unwrap();
    let digest = fixture.plan.digest().unwrap();
    let output = fixture.project.run(&[
        "fetch",
        "--profile",
        RUST_PROFILE,
        "--platform",
        PLATFORM,
        "--manifest",
        digest.as_str(),
    ]);
    assert!(!output.status.success());
    assert!(text(&output).contains("Git transport failed"));
}

struct LatePayloadFixture {
    project: Fixture,
    repository: PathBuf,
    plan: ProfileManifest,
    late_digest: Sha256Digest,
    plan_bytes: Vec<u8>,
    locked_inputs: BTreeMap<&'static str, Vec<u8>>,
}

impl LatePayloadFixture {
    fn publish_after_plan(&self) {
        self.project.success(&[
            "export",
            "--profile",
            RUST_PROFILE,
            "--platform",
            PLATFORM,
            "--output",
            self.repository.to_str().unwrap(),
        ]);
        self.assert_plan_and_inputs_unchanged();
        fs::remove_dir_all(self.repository.join("plans")).unwrap();
        commit(&self.repository);
    }

    fn assert_plan_and_inputs_unchanged(&self) {
        let plan_path = self
            .project
            .root
            .join(format!(".isolock/plans/{RUST_PROFILE}-{PLATFORM}.lock"));
        assert_eq!(fs::read(plan_path).unwrap(), self.plan_bytes);
        for (path, expected) in &self.locked_inputs {
            assert_eq!(
                fs::read(self.project.root.join(path)).unwrap().as_slice(),
                expected.as_slice(),
                "{path} changed during fetch/publication"
            );
        }
    }
}

#[allow(clippy::too_many_lines)] // Builds a real Git source, lock, and late-published payload.
fn plan_before_payload_is_published() -> LatePayloadFixture {
    let project = Fixture::new();
    let initial = project.plan(RUST_PROFILE);
    let repository = project.temp.path().join("storage");
    project.success(&[
        "export",
        "--profile",
        RUST_PROFILE,
        "--platform",
        PLATFORM,
        "--output",
        repository.to_str().unwrap(),
    ]);
    fs::remove_dir_all(repository.join("plans")).unwrap();
    git(&repository, &["init", "--quiet"]);
    git(&repository, &["checkout", "--quiet", "-b", "isolock/v1"]);
    git(
        &repository,
        &["config", "receive.denyCurrentBranch", "updateInstead"],
    );
    fs::write(
        repository.join("isolock-storage.json"),
        b"{\"schema-version\":1,\"format\":\"reviewed-artifacts\"}\n",
    )
    .unwrap();
    let late_digest = initial
        .artifacts
        .iter()
        .find(|artifact| artifact.kind == ArtifactKind::Cargo)
        .unwrap()
        .digest
        .clone();
    fs::remove_file(published_path(&repository, &late_digest)).unwrap();
    commit(&repository);
    let first_commit = git(&repository, &["rev-parse", "HEAD"]);
    let config_path = project.root.join("isolock.toml");
    let source = fs::read_to_string(&config_path).unwrap();
    fs::write(
        &config_path,
        source.replace(
            "[storage]",
            &format!(
                "[storage]\ntransport='git'\nreference='isolock/v1'\nsource={}\n",
                toml::Value::String(repository.to_str().unwrap().into())
            ),
        ),
    )
    .unwrap();
    let plan = project.plan(RUST_PROFILE);
    assert_eq!(plan.storage.kind, "git");
    assert_eq!(plan.storage.commit.as_deref(), Some(first_commit.trim()));
    assert_eq!(
        plan.artifacts
            .iter()
            .find(|artifact| artifact.kind == ArtifactKind::Cargo)
            .unwrap()
            .digest,
        late_digest
    );
    let plan_bytes = fs::read(
        project
            .root
            .join(format!(".isolock/plans/{RUST_PROFILE}-{PLATFORM}.lock")),
    )
    .unwrap();
    let locked_inputs = [
        "Cargo.lock",
        "Cargo.toml",
        "isolock.toml",
        "pixi.lock",
        "pixi.toml",
    ]
    .into_iter()
    .map(|path| (path, fs::read(project.root.join(path)).unwrap()))
    .collect();
    git(&project.root, &["init", "--quiet"]);
    git(&project.root, &["config", "user.name", "Fixture publisher"]);
    git(
        &project.root,
        &["config", "user.email", "publisher@example.invalid"],
    );
    LatePayloadFixture {
        project,
        repository,
        plan,
        late_digest,
        plan_bytes,
        locked_inputs,
    }
}

fn published_path(repository: &Path, digest: &Sha256Digest) -> PathBuf {
    repository.join("cas").join(digest.sharded_path())
}

fn replace_head_with_unrelated_root(repository: &Path) {
    let tree = git(repository, &["write-tree"]);
    let root = git(
        repository,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit-tree",
            tree.trim(),
            "-m",
            "unrelated storage root",
        ],
    );
    let branch = git(repository, &["symbolic-ref", "--short", "HEAD"]);
    let reference = format!("refs/heads/{}", branch.trim());
    git(repository, &["update-ref", &reference, root.trim()]);
}

fn git(repository: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(repository)
        .args(arguments)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", text(&output));
    String::from_utf8(output.stdout).unwrap()
}
fn commit(repository: &Path) {
    git(repository, &["add", "."]);
    git(
        repository,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "-m",
            "fixture snapshot",
        ],
    );
}

#[test]
fn platform_specific_seeds_and_cargo_policy_resolve_without_importing_other_targets() {
    let mut project = Fixture::new();
    let mut seed = project.profiles["rust-standalone"].seeds["isolock"].clone();
    seed.platform = "osx-arm64".into();
    seed.digest = project.blob("mac-seed", b"mac seed bytes");
    let mut runtime = project.profiles["rust-standalone"].runtimes["rust"].clone();
    runtime.platform = "osx-arm64".into();
    let profile = project.profiles.get_mut("rust-standalone").unwrap();
    profile.platforms.push("osx-arm64".into());
    let mut cargo = profile.cargo.clone();
    cargo.target = "aarch64-apple-darwin".into();
    profile.platform_tools.insert(
        "osx-arm64".into(),
        PlatformTools {
            seeds: BTreeMap::from([("isolock".into(), seed.clone())]),
            runtimes: BTreeMap::from([("rust".into(), runtime)]),
            cargo: Some(cargo),
        },
    );
    project.write_config(None);
    let linux = project.plan("rust-standalone");
    project.success(&[
        "plan",
        "--profile",
        "rust-standalone",
        "--platform",
        "osx-arm64",
    ]);
    let path = project
        .root
        .join(".isolock/plans/rust-standalone-osx-arm64.lock");
    let mac: isolock_plan::profile::ProfileManifest =
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(mac.specification.seeds["isolock"], seed);
    assert!(mac
        .artifacts
        .iter()
        .all(|artifact| artifact.platform == "osx-arm64"));
    assert!(linux
        .artifacts
        .iter()
        .all(|artifact| artifact.platform == PLATFORM));
    assert_ne!(linux.cargo_payloads, mac.cargo_payloads);
    let output = project.run(&[
        "sync",
        "--profile",
        "rust-standalone",
        "--platform",
        "osx-arm64",
        "--offline",
    ]);
    assert!(!output.status.success());
    assert!(text(&output).contains("host fallback is forbidden"));
}

#[test]
fn archive_links_and_traversal_never_escape_private_staging() {
    for link in [false, true] {
        let mut project = Fixture::new();
        let content = project.temp.path().join("hostile");
        fs::create_dir(&content).unwrap();
        if link {
            std::os::unix::fs::symlink(project.temp.path().join("escaped"), content.join("escape"))
                .unwrap();
        } else {
            fs::write(content.join("escape"), b"must not escape").unwrap();
        }
        let path = project.temp.path().join("hostile.tar");
        let mut tar = Command::new("tar");
        tar.arg("-cf").arg(&path).arg("-C").arg(&content);
        if !link {
            tar.arg("--transform=s,^escape$,../escaped,");
        }
        tar.arg("escape");
        assert!(tar.status().unwrap().success());
        let bytes = fs::read(path).unwrap();
        let tool = project.tool("hostile-runtime", "runtime.tar", &bytes, ArchiveFormat::Tar);
        project
            .profiles
            .get_mut("rust-standalone")
            .unwrap()
            .runtimes
            .insert("rust".into(), tool);
        project.write_config(None);
        project.plan("rust-standalone");
        let output = project.run(&[
            "sync",
            "--profile",
            "rust-standalone",
            "--platform",
            PLATFORM,
            "--offline",
        ]);
        assert!(!output.status.success(), "{}", text(&output));
        assert!(!project.temp.path().join("escaped").exists());
        assert!(!project
            .root
            .join(".isolock/receipts/rust-standalone-linux-64.json")
            .exists());
    }
}

#[test]
fn locked_drift_preflights_invalid_inputs_and_environment_changes_before_transfer() {
    let project = Fixture::new();
    project.plan(RUST_PROFILE);
    let output = project
        .command(&[
            "sync",
            "--profile",
            RUST_PROFILE,
            "--platform",
            PLATFORM,
            "--locked",
        ])
        .env("ISOLOCK_PIXI_ENVIRONMENT", "not-present")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(text(&output).contains("specification.environment"));
    fs::write(project.root.join("pixi.lock"), "invalid lockfile").unwrap();
    let output = project.run(&[
        "plan",
        "--profile",
        RUST_PROFILE,
        "--platform",
        PLATFORM,
        "--ci",
    ]);
    assert!(!output.status.success());
    assert!(text(&output).contains("inputs.pixi.lock"));
    assert!(!project.root.join(".isolock/transport").exists());
    assert!(!project.root.join(".isolock/profiles").exists());
}

#[test]
fn corrupt_channel_metadata_is_not_reused() {
    let project = Fixture::new();
    let manifest = project.plan(RUST_PROFILE);
    project.sync(RUST_PROFILE);
    let channel = project
        .root
        .join(".isolock/channels/conda")
        .join(manifest.digest().unwrap().as_str());
    let subchannel = fs::read_dir(&channel)
        .unwrap()
        .find_map(|entry| {
            let entry = entry.unwrap();
            entry.file_type().unwrap().is_dir().then(|| entry.path())
        })
        .unwrap();
    fs::write(
        subchannel.join("linux-64/repodata.json"),
        b"corrupt metadata",
    )
    .unwrap();
    let output = project.run(&[
        "sync",
        "--profile",
        RUST_PROFILE,
        "--platform",
        PLATFORM,
        "--offline",
    ]);
    assert!(!output.status.success());
    assert!(text(&output).contains("modified"));
}

#[test]
fn gc_requires_complete_roots_and_refuses_noncanonical_or_symlinked_cas_paths() {
    let project = Fixture::new();
    project.plan(RUST_PROFILE);
    let garbage = Sha256Digest::from_bytes(b"garbage");
    project.cas().put_bytes(&garbage, b"garbage").unwrap();
    let output = project.run(&["gc", "--apply", "--root", "missing-linux-64"]);
    assert!(!output.status.success());
    assert!(project.cas().path(&garbage).is_file());
    let outside = project.temp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let store = FileStore::new(project.temp.path().join("unsafe-cas"));
    fs::create_dir_all(store.root()).unwrap();
    std::os::unix::fs::symlink(&outside, store.root().join("sha256")).unwrap();
    assert!(store.put_bytes(&garbage, b"garbage").is_err());
    assert!(store.digests().is_err());
    assert!(fs::read_dir(outside).unwrap().next().is_none());
}

#[test]
fn offline_sync_never_uses_transport_even_with_an_explicit_manifest() {
    let project = Fixture::new();
    let manifest = project.plan(RUST_PROFILE);
    let seed = &manifest.specification.seeds["pixi"].digest;
    fs::remove_file(project.cas().path(seed)).unwrap();
    let output = project.run(&[
        "sync",
        "--profile",
        RUST_PROFILE,
        "--platform",
        PLATFORM,
        "--manifest",
        manifest.digest().unwrap().as_str(),
        "--offline",
    ]);
    assert!(!output.status.success());
    assert!(text(&output).contains("missing artifacts"));
    assert!(!project.root.join(".isolock/transport").exists());
}

#[test]
fn javascript_sri_and_wheel_catalog_hashes_are_enforced() {
    let mut project = Fixture::new();
    let bytes = archive(
        &[(
            "package/package.json",
            "{\"name\":\"hello-cli\",\"version\":\"1.0.0\",\"bin\":{}}",
            false,
        )],
        "-czf",
    );
    let digest = project.blob("changed-js", &bytes);
    project
        .catalog
        .iter_mut()
        .find(|entry| entry.name == "hello-cli")
        .unwrap()
        .digest = digest;
    project.write_catalog();
    project.plan("bun-standalone");
    let output = project.run(&[
        "sync",
        "--profile",
        "bun-standalone",
        "--platform",
        PLATFORM,
        "--offline",
    ]);
    assert!(!output.status.success());
    assert!(text(&output).contains("integrity mismatch"));
    project
        .catalog
        .iter_mut()
        .find(|entry| entry.name == "demo")
        .unwrap()
        .digest = Sha256Digest::from_bytes(b"different");
    project.write_catalog();
    let output = project.run(&[
        "plan",
        "--profile",
        "python-standalone",
        "--platform",
        PLATFORM,
    ]);
    assert!(!output.status.success());
    assert!(text(&output).contains("catalog wheel"));
}

type NpmArchiveFiles<'a> = [(&'a str, &'a str, bool)];
type NpmArchiveCase<'a> = (&'a str, &'a NpmArchiveFiles<'a>, &'a str);

fn assert_npm_archive_rejected(case: &str, files: &NpmArchiveFiles<'_>, expected: &str) {
    let mut project = Fixture::new();
    let bytes = archive(files, "-czf");
    project.replace_hello_cli_archive(&bytes);
    project.plan("bun-standalone");
    let output = project.run(&[
        "sync",
        "--profile",
        "bun-standalone",
        "--platform",
        PLATFORM,
        "--offline",
    ]);
    assert!(!output.status.success(), "{case} was accepted");
    assert!(
        text(&output).contains(expected),
        "{case} failed for the wrong reason: {}",
        text(&output)
    );
    assert!(!project
        .root
        .join(".isolock/receipts/bun-standalone-linux-64.json")
        .exists());
}

#[test]
fn npm_tarballs_reject_ambiguous_roots_and_invalid_package_identity() {
    let cases: &[NpmArchiveCase<'_>] = &[
        (
            "multiple top-level entries",
            &[
                (
                    "package/package.json",
                    "{\"name\":\"hello-cli\",\"version\":\"1.0.0\"}",
                    false,
                ),
                ("sibling.txt", "extra", false),
            ],
            "exactly one root directory",
        ),
        (
            "non-directory root",
            &[(
                "package.json",
                "{\"name\":\"hello-cli\",\"version\":\"1.0.0\"}",
                false,
            )],
            "exactly one root directory",
        ),
        (
            "missing package.json",
            &[("package/cli.sh", "#!/bin/sh\\necho missing\\n", true)],
            "has no package.json",
        ),
        (
            "malformed package.json",
            &[("package/package.json", "{not-json", false)],
            "invalid package.json",
        ),
        (
            "package name mismatch",
            &[(
                "package/package.json",
                "{\"name\":\"different-cli\",\"version\":\"1.0.0\"}",
                false,
            )],
            "name/version disagrees",
        ),
        (
            "package version mismatch",
            &[(
                "package/package.json",
                "{\"name\":\"hello-cli\",\"version\":\"9.9.9\"}",
                false,
            )],
            "name/version disagrees",
        ),
    ];
    for (case, files, expected) in cases {
        assert_npm_archive_rejected(case, files, expected);
    }
}

#[test]
fn pixi_must_link_exactly_the_expected_conda_record_set() {
    let mut project = Fixture::new();
    let seed = String::from_utf8(project.blobs["pixi-seed"].clone()).unwrap();
    let conda = Sha256Digest::from_bytes(&project.blobs["conda-rust"]);
    let seed = seed.replace(conda.as_str(), &"0".repeat(64));
    let tool = project.tool(
        "wrong-pixi-output",
        "pixi",
        seed.as_bytes(),
        ArchiveFormat::Raw,
    );
    project
        .profiles
        .get_mut(RUST_PROFILE)
        .unwrap()
        .seeds
        .insert("pixi".into(), tool);
    project.write_config(None);
    project.plan(RUST_PROFILE);
    let output = project.run(&[
        "sync",
        "--profile",
        RUST_PROFILE,
        "--platform",
        PLATFORM,
        "--offline",
    ]);
    assert!(!output.status.success());
    assert!(text(&output).contains("installed Conda prefix does not match"));
    assert!(!project
        .root
        .join(".isolock/receipts/rust-pixi-linux-64.json")
        .exists());
    assert!(!project.root.join(".pixi/envs/rust").exists());
}

#[test]
fn local_manifest_selection_needs_no_remote_source() {
    let project = Fixture::new();
    let manifest = project.plan(RUST_PROFILE);
    project.success(&[
        "sync",
        "--profile",
        RUST_PROFILE,
        "--platform",
        PLATFORM,
        "--manifest",
        manifest.digest().unwrap().as_str(),
        "--locked",
    ]);
    assert!(project.bin(RUST_PROFILE, "cargo").is_file());
}

/// A placeholder digest must not survive validation or planning.
///
/// ISO-32. An all-zeros digest is syntactically valid and no content produces it, so
/// accepting it let `config check` and `plan` both pass on a pin that could only fail
/// later at `sync`, after the review step that was meant to catch it.
#[test]
fn a_placeholder_digest_is_rejected_by_validation_and_planning() {
    let project = Fixture::new();
    project.write_config(None);
    let path = project.root.join("isolock.toml");
    let placeholder = "0".repeat(64);
    let config = fs::read_to_string(&path).unwrap();
    let seed = project
        .profiles
        .get(RUST_PROFILE)
        .unwrap()
        .seeds
        .get("isolock")
        .unwrap()
        .digest
        .as_str()
        .to_owned();
    assert!(
        config.contains(&seed),
        "fixture must contain the reviewed seed digest"
    );
    fs::write(&path, config.replace(&seed, &placeholder)).unwrap();

    let check = project.run(&["config", "check"]);
    assert!(!check.status.success(), "{check:?}");
    let stderr = text(&check);
    assert!(stderr.contains("placeholder digest"), "{stderr}");
    // The message must name the artifact, not just the profile.
    assert!(stderr.contains("isolock"), "{stderr}");

    let plan = project.run(&["plan", "--profile", RUST_PROFILE, "--platform", PLATFORM]);
    assert!(!plan.status.success(), "{plan:?}");
    assert!(
        !project
            .root
            .join(format!(".isolock/plans/{RUST_PROFILE}-{PLATFORM}.lock"))
            .exists(),
        "plan wrote a lockfile for a placeholder pin"
    );
}

/// Reads the registries `isolock.yml` actually declares, rather than a copy of them.
///
/// A test holding its own list would keep passing after the workflow stopped offering a
/// registry that this report emits a dispatch for.
fn workflow_registries() -> Vec<String> {
    let workflow = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../.github/workflows/isolock.yml"
    ))
    .expect("the documented workflow is in the repository");
    let parsed: serde_yaml::Value = serde_yaml::from_str(&workflow).expect("the workflow is YAML");
    parsed["on"]["workflow_dispatch"]["inputs"]["registry"]["options"]
        .as_sequence()
        .expect("registry is a choice input")
        .iter()
        .filter_map(serde_yaml::Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// AC #1 and #4: a drift report names the command that resolves it.
///
/// The report is where an operator learns the profile cannot be published, so withholding
/// the dispatch left them assembling several hundred package arguments by hand. Every
/// command it emits has to be one the workflow accepts, for a registry the workflow declares.
#[test]
fn a_drift_report_emits_a_dispatch_command_the_workflow_accepts() {
    let project = Fixture::new();
    project.plan(RUST_PROFILE);
    // Empty the CAS so every artifact is missing, which is the state a fresh clone is in.
    let cas = project.root.join(".isolock/cas");
    fs::remove_dir_all(&cas).unwrap();
    fs::create_dir_all(&cas).unwrap();

    let output = project.run(&[
        "plan",
        "--profile",
        RUST_PROFILE,
        "--platform",
        PLATFORM,
        "--ci",
    ]);
    // AC #1: the remedy is printed, and drift is still a failure.
    assert!(
        !output.status.success(),
        "drift is a failure even when the remedy is printed"
    );
    let printed = text(&output);
    assert!(printed.contains("missing artifacts"), "{printed}");
    // A locked input is not an artifact: it belongs to no registry, so no dispatch publishes
    // it and no package name identifies it. Reporting a bare digest left the reader with a
    // value and no remedy, which is what this report exists to prevent.
    let inputs = printed
        .lines()
        .filter(|line| line.contains("(locked input)"))
        .collect::<Vec<_>>();
    assert!(
        !inputs.is_empty(),
        "an absent lock input is named by its path: {printed}"
    );
    for line in &inputs {
        assert!(
            line.contains("pixi.toml") || line.contains("pixi.lock") || line.contains("Cargo.lock"),
            "a locked input is named by its path, not only its digest: {line}"
        );
    }
    let commands = printed
        .lines()
        .filter(|line| line.starts_with("gh workflow run "))
        .collect::<Vec<_>>();
    assert!(
        !commands.is_empty(),
        "a drift report must name the command that resolves it: {printed}"
    );
    let declared = workflow_registries();
    for command in commands {
        // AC #4: parse it the way the workflow will, against the workflow's own options.
        let fields = command
            .strip_prefix(
                "gh workflow run isolock.yml -f manifest=isolock.ingest.json -f registry=",
            )
            .unwrap_or_else(|| panic!("not a dispatch for this workflow: {command}"));
        let (registry, packages) = fields
            .split_once(" -f packages=\"")
            .unwrap_or_else(|| panic!("no packages field: {command}"));
        assert!(
            declared.contains(&registry.to_owned()),
            "registry {registry} is not offered by the workflow: {declared:?}"
        );
        let packages = packages
            .strip_suffix('"')
            .unwrap_or_else(|| panic!("unterminated packages field: {command}"));
        for package in packages.split_whitespace() {
            let (name, version) = package
                .split_once("==")
                .unwrap_or_else(|| panic!("not a NAME==VERSION entry: {package}"));
            assert!(!name.is_empty() && !version.is_empty(), "{package}");
        }
    }
}

/// AC #2: a profile whose artifacts are all present emits no dispatch and passes.
#[test]
fn a_materialized_profile_reports_no_dispatch_command_and_passes() {
    let project = Fixture::new();
    project.plan(RUST_PROFILE);
    let output = project.run(&[
        "plan",
        "--profile",
        RUST_PROFILE,
        "--platform",
        PLATFORM,
        "--ci",
    ]);
    assert!(
        output.status.success(),
        "a satisfied profile passes: {}",
        text(&output)
    );
    assert!(
        !text(&output).contains("gh workflow run"),
        "nothing is missing, so there is nothing to dispatch: {}",
        text(&output)
    );
}

/// AC #3: the alias, the subcommand, and the generated script name one action.
///
/// `bootstrap` was listed as an alias and `bootstrap.sh` was the documented step, so a
/// reader following the guide ran a script and a reader following `--help` ran a
/// subcommand, with nothing saying they are the same thing. Both texts now say so, and the
/// alias keeps working for anyone who already scripts it.
#[test]
fn the_profile_step_names_itself_consistently() {
    let help = text(&project_help());
    assert!(
        help.contains("[alias: bootstrap]"),
        "the alias is stated in help, so it reads as one action: {help}"
    );
    let template = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../templates/bootstrap.sh"
    ))
    .expect("the bootstrap template is in the repository");
    assert!(
        template.contains("`isolock sync` for the selected profile"),
        "the script says which command it runs"
    );
    assert!(
        template.contains("that same command: one step, one name"),
        "the script says the three names are one step"
    );
}

/// Runs the CLI's own `--help`, keeping the assertion close to what an operator sees.
fn project_help() -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_isolock"))
        .arg("--help")
        .output()
        .expect("the built CLI answers --help")
}
