//! An artifact above one Git blob is published as parts and restored from them.
//!
//! A Git blob has a practical ceiling, and a toolchain artifact can exceed it. The loop
//! therefore splits such an artifact into `.partNNN` files plus a manifest, and the
//! consumer must rebuild the original bytes from exactly that set. The guarantee under
//! test is the one that matters for a restore: what the consumer ends up with is
//! byte-identical to what the publisher ingested, having travelled only through Git.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)] // Invalid fixtures must fail the test.

use isolock_cas::{digest_file, Sha256Digest, SHARD_SIZE_BYTES};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PROFILE: &str = "rust-standalone";
const PLATFORM: &str = "linux-64";

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_isolock")
}

struct Project {
    temp: tempfile::TempDir,
    root: PathBuf,
}

impl Project {
    /// A single-profile Rust project whose one reviewed artifact is chosen by the caller.
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("oversized project");
        fs::create_dir_all(&root).unwrap();
        Self { temp, root }
    }

    /// Declares the profile and the reviewed artifact that carries the runtime prefix.
    ///
    /// The artifact is a `runtimes.rust` entry because that is a tar prefix the fixture
    /// can build cheaply; the size is what this test varies.
    fn configure(&self, artifact: &[u8]) -> Sha256Digest {
        fs::write(self.root.join("Cargo.lock"), "version = 4\n").unwrap();
        let workspace = self.root.join("tools");
        fs::create_dir_all(&workspace).unwrap();
        let digest = Sha256Digest::from_bytes(artifact);
        fs::write(workspace.join("rust-prefix.tar"), artifact).unwrap();
        fs::write(
            self.root.join("isolock.toml"),
            format!(
                "schema-version = 1\n\n\
                 [storage]\ncas-dir = \".isolock/cas\"\ntransport = \"git\"\n\n\
                 [profiles.{PROFILE}]\nprovider = \"standalone\"\nplatforms = [\"{PLATFORM}\"]\n\
                 cargo-lock = \"Cargo.lock\"\n\n\
                 [profiles.{PROFILE}.cargo]\ncargo-version = \"1.88.0\"\n\
                 target = \"x86_64-unknown-linux-gnu\"\nall-features = true\n\n\
                 [profiles.{PROFILE}.platform-tools.{PLATFORM}.seeds.isolock]\n\
                 version = \"0.1.0\"\nplatform = \"{PLATFORM}\"\ndigest = \"{}\"\n\
                 filename = \"rust-prefix.tar\"\n\
                 source = \"file://{}/tools/rust-prefix.tar\"\nformat = \"tar\"\n\
                 entry = \"bin\"\n",
                digest.as_str(),
                self.root.display()
            ),
        )
        .unwrap();
        digest
    }

    fn run(&self, arguments: &[&str]) -> Output {
        Command::new(binary())
            .args(arguments)
            .current_dir(&self.root)
            .output()
            .unwrap()
    }

    fn ok(&self, arguments: &[&str]) -> Output {
        let output = self.run(arguments);
        assert!(
            output.status.success(),
            "isolock {} failed: {}",
            arguments.join(" "),
            text(&output)
        );
        output
    }

    fn root(&self) -> &Path {
        &self.root
    }
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn git(root: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(arguments)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", text(&output));
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// An artifact one byte over the shard ceiling, built from a real tar prefix.
///
/// The bytes must be a valid prefix archive, so padding is appended as extra members
/// rather than as trailing garbage, which tar would treat as a corrupt archive.
fn oversized_prefix() -> Vec<u8> {
    let workspace = tempfile::tempdir().unwrap();
    let content = vec![b'x'; 1024 * 1024];
    let blocks = usize::try_from(SHARD_SIZE_BYTES / content.len() as u64).unwrap() + 1;
    for index in 0..blocks {
        fs::write(workspace.path().join(format!("block-{index:03}")), &content).unwrap();
    }
    fs::create_dir_all(workspace.path().join("prefix/bin")).unwrap();
    fs::write(
        workspace.path().join("prefix/bin/cargo"),
        "#!/bin/sh\necho cargo-fixture\n",
    )
    .unwrap();
    let archive = workspace.path().join("prefix.tar");
    let output = Command::new("tar")
        .current_dir(workspace.path())
        .args(["-cf"])
        .arg(&archive)
        .arg("prefix")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", text(&output));
    let mut bytes = fs::read(&archive).unwrap();
    // The prefix members alone are tiny; the block files make this archive oversized
    // only if they are inside it, so build the tar over every member instead.
    if bytes.len() <= usize::try_from(SHARD_SIZE_BYTES).unwrap() {
        let output = Command::new("tar")
            .current_dir(workspace.path())
            .args(["-cf"])
            .arg(&archive)
            .arg("prefix")
            .args(
                (0..blocks)
                    .map(|index| format!("block-{index:03}"))
                    .collect::<Vec<_>>(),
            )
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", text(&output));
        bytes = fs::read(&archive).unwrap();
    }
    assert!(
        bytes.len() as u64 > SHARD_SIZE_BYTES,
        "the fixture archive must exceed the shard ceiling, was {}",
        bytes.len()
    );
    bytes
}

/// Makes the project a Git publisher: an initialised repository pointed at a bare remote.
fn prepare_remote(project: &Project, artifact: &[u8]) -> PathBuf {
    let remote = project.temp.path().join("remote.git");
    git(
        project.temp.path(),
        &["init", "--quiet", "--bare", "remote.git"],
    );
    git(
        project.root(),
        &["init", "--quiet", "--initial-branch=main"],
    );
    git(
        project.root(),
        &["config", "user.name", "Oversized publisher"],
    );
    git(
        project.root(),
        &["config", "user.email", "publisher@example.invalid"],
    );
    git(
        project.root(),
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    let contents = fs::read_to_string(project.root().join("isolock.toml")).unwrap();
    fs::write(
        project.root().join("isolock.toml"),
        contents.replace(
            "transport = \"git\"",
            &format!("transport = \"git\"\nsource = \"{}\"", remote.display()),
        ),
    )
    .unwrap();
    // The profile's own inputs are byte-pinned in the payload commit too: a manifest
    // cannot reference a lockfile the generation does not also carry.
    let lock_bytes = fs::read(project.root().join("Cargo.lock")).unwrap();
    fs::write(
        project.root().join("reviewed.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "schema-version": 1,
            "artifacts": [
                {
                    "registry": "generic",
                    "name": "rust-prefix",
                    "version": "1.0.0",
                    "filename": "rust-prefix.tar",
                    "source": "https://example.invalid/rust-prefix.tar",
                    "sha256": Sha256Digest::from_bytes(artifact).as_str(),
                },
                {
                    "registry": "generic",
                    "name": "cargo-lock",
                    "version": "1.0.0",
                    "filename": "Cargo.lock",
                    "source": "https://example.invalid/Cargo.lock",
                    "sha256": Sha256Digest::from_bytes(&lock_bytes).as_str(),
                },
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    remote
}

/// Publishes the reviewed payloads, then the profile manifest that pins them.
///
/// A published generation is two commits: the payloads, then the manifest describing
/// them. Locking the plan between the two is what lets the manifest name the commit a
/// consumer verifies the parts against.
fn publish(project: &Project, artifact: &[u8], digest: &Sha256Digest) {
    let originals = project.root().join("originals");
    fs::create_dir_all(&originals).unwrap();
    fs::write(originals.join("rust-prefix.tar"), artifact).unwrap();
    let lock_bytes = fs::read(project.root().join("Cargo.lock")).unwrap();
    fs::write(originals.join("Cargo.lock"), &lock_bytes).unwrap();

    // `ingest` still refuses an original this large, because acquisition is a separate
    // decision from publication; publication is what must carry the bytes.
    let refused = project.run(&[
        "ingest",
        "--manifest",
        "reviewed.json",
        "--artifacts",
        "originals",
    ]);
    let refused_text = text(&refused);
    assert!(
        refused_text.contains("95 MiB") || refused_text.contains("sharded"),
        "acquisition should still say what its limit is: {refused_text}"
    );

    // Publish directly from a CAS the caller populated, which is the state `ingest`
    // reaches for a smaller artifact.
    let store = isolock_cas::FileStore::new(project.root().join(".isolock/cas"));
    store
        .put_file(digest, &originals.join("rust-prefix.tar"))
        .unwrap();
    store
        .put_file(
            &Sha256Digest::from_bytes(&lock_bytes),
            &originals.join("Cargo.lock"),
        )
        .unwrap();
    let pushed = project.ok(&["push", "--manifest", "reviewed.json"]);
    assert!(!text(&pushed).is_empty());

    project.ok(&["plan", "--profile", PROFILE, "--platform", PLATFORM]);
    project.ok(&["push", "--profile", PROFILE, "--platform", PLATFORM]);
}

/// The published generation carries parts and a manifest, and no whole blob.
fn assert_published(project: &Project, remote: &Path, digest: &Sha256Digest) {
    let tree = git(
        project.temp.path(),
        &[
            "--git-dir",
            remote.to_str().unwrap(),
            "ls-tree",
            "-r",
            "--name-only",
            "isolock/v1",
        ],
    );
    let parts = tree
        .lines()
        .filter(|line| line.contains(".part0"))
        .collect::<Vec<_>>();
    assert!(
        parts.len() >= 2,
        "a 96 MiB artifact must publish as at least two parts: {tree}"
    );
    // A generation stores the artifact under its payload path and again under the tree
    // its channel publishes from, so each directory holding parts needs its own manifest
    // beside them: a part without one is a set nothing can describe.
    let manifests = tree
        .lines()
        .filter(|line| line.ends_with(".shards.json"))
        .collect::<Vec<_>>();
    assert!(
        !manifests.is_empty(),
        "the shard set must publish its manifest: {tree}"
    );
    for part in &parts {
        let directory = part.rsplit_once('/').unwrap().0;
        assert!(
            manifests.iter().any(|manifest| manifest
                .rsplit_once('/')
                .is_some_and(|(parent, _)| parent == directory)),
            "every part must sit beside the manifest describing it: {part}\n{tree}"
        );
    }
    assert!(
        !tree
            .lines()
            .any(|line| line.ends_with("rust-prefix.tar") || line.ends_with(digest.as_str())),
        "the whole artifact must not also be published as one blob: {tree}"
    );
}

/// A consumer with no CAS of its own restores the generation by its manifest digest.
///
/// It shares the producer's project files, because the reviewed specification is part
/// of what a generation locks: a different seed source is a different profile.
fn restore(project: &Project, artifact: &[u8], digest: &Sha256Digest) {
    let consumer = Project::new();
    for file in ["isolock.toml", "Cargo.lock"] {
        fs::copy(project.root().join(file), consumer.root().join(file)).unwrap();
    }
    fs::create_dir_all(consumer.root().join("tools")).unwrap();
    fs::write(consumer.root().join("tools/rust-prefix.tar"), artifact).unwrap();
    assert!(
        !consumer.root().join(".isolock/cas").exists(),
        "the consumer must start with no CAS of its own"
    );

    // A cold consumer restores a published generation by its manifest digest: its own
    // plan would describe its own inputs, and a restore names the generation it was
    // given rather than the one it would have locked. The locked alias is the plan the
    // producer published, and its content digest names the object it was stored as.
    let objects = project.root().join(".isolock/plans/objects");
    let manifest_digest = fs::read_dir(&objects)
        .expect("the producer must store the plan it locks")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .find_map(|name| name.strip_suffix(".json").map(str::to_owned))
        .expect("the producer locks exactly one published manifest");
    let restored = consumer.ok(&[
        "fetch",
        "--manifest",
        &manifest_digest,
        "--profile",
        PROFILE,
        "--platform",
        PLATFORM,
    ]);
    assert!(
        text(&restored).contains("Fetched"),
        "the restore should report transferred blobs: {}",
        text(&restored)
    );

    // The bytes the consumer holds are the bytes the publisher reviewed.
    let stored = isolock_cas::FileStore::new(consumer.root().join(".isolock/cas"));
    let path = stored.path(digest);
    assert!(
        path.exists(),
        "the consumer must hold the artifact under its digest"
    );
    assert_eq!(
        &digest_file(&path).unwrap(),
        digest,
        "the reassembled artifact must hash to the reviewed digest"
    );
}

#[test]
fn an_artifact_above_one_git_blob_is_published_as_parts_and_restored() {
    let project = Project::new();
    let artifact = oversized_prefix();
    let digest = project.configure(&artifact);

    let remote = prepare_remote(&project, &artifact);
    publish(&project, &artifact, &digest);
    assert_published(&project, &remote, &digest);
    restore(&project, &artifact, &digest);
}
