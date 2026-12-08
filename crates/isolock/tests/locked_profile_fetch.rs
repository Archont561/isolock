//! A locked profile can be fetched before it has been published.

#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn git(home: &Path, root: &Path, arguments: &[&str]) -> Output {
    Command::new("git")
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .arg("-C")
        .arg(root)
        .args(arguments)
        .output()
        .unwrap()
}

fn ok(output: &Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A producer repository with a bare remote beside it.
fn producer(root: &Path, home: &Path) {
    fs::create_dir_all(root.join("originals")).unwrap();
    fs::write(root.join("code.txt"), "code\n").unwrap();
    ok(&git(
        home,
        root,
        &["init", "--quiet", "--initial-branch=main"],
    ));
    ok(&git(home, root, &["config", "user.name", "Locked profile"]));
    ok(&git(
        home,
        root,
        &["config", "user.email", "c@example.invalid"],
    ));
    ok(&git(home, root, &["add", "code.txt"]));
    ok(&git(home, root, &["commit", "--quiet", "-m", "init"]));
}

/// The project configuration pointing at `storage` as the Git generation store.
fn configure(root: &Path, storage: &Path) {
    fs::write(
        root.join("isolock.toml"),
        format!(
            "[storage]\nreference = \"isolock/v1\"\nsource = \"{}\"\ntransport = \"git\"\n\
             cas-dir = \".isolock/cas\"\n\n[profiles.dev]\nplatforms = [\"linux-64\"]\n\n\
             [profiles.dev.seeds.isolock]\nversion = \"0.1.0\"\nplatform = \"linux-64\"\n\
             digest = \"{}\"\nfilename = \"isolock-0.1.0.tar.gz\"\n\
             source = \"https://example.invalid/isolock\"\nformat = \"raw\"\n",
            storage.display(),
            "ab".repeat(32)
        ),
    )
    .unwrap();
}

/// One reviewed artifact, ingested and published into `remote`.
fn publish_one_artifact(root: &Path, home: &Path, remote: &str) {
    let bytes = vec![b'a'; 2048];
    fs::write(root.join("originals/demo.crate"), &bytes).unwrap();
    fs::write(
        root.join("demo.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "schema-version": 1,
            "artifacts": [{
                "registry": "cargo", "name": "demo", "version": "1.0.0",
                "filename": "demo.crate",
                "sha256": isolock_cas::Sha256Digest::from_bytes(&bytes),
                "source": "https://github.com/example/reviewed/demo.crate",
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    ok(&isolock(
        root,
        home,
        &[
            "ingest",
            "--manifest",
            "demo.json",
            "--artifacts",
            "originals",
        ],
    ));
    ok(&isolock(
        root,
        home,
        &["push", "--manifest", "demo.json", "--remote", remote],
    ));
}

/// Locks the one profile the fixtures declare.
fn lock(root: &Path, home: &Path) {
    let planned = isolock(
        root,
        home,
        &["plan", "--profile", "dev", "--platform", "linux-64"],
    );
    assert!(
        planned.status.success(),
        "the fixture must lock first: {}",
        String::from_utf8_lossy(&planned.stderr)
    );
}

fn fetch(root: &Path, home: &Path) -> Output {
    isolock(
        root,
        home,
        &["fetch", "--profile", "dev", "--platform", "linux-64"],
    )
}

fn isolock(root: &Path, home: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_isolock"))
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .current_dir(root)
        .args(arguments)
        .output()
        .unwrap()
}

#[test]
fn a_locked_profile_is_fetchable_before_it_is_published() {
    let temp = tempfile::tempdir().unwrap();
    let (root, home) = (temp.path(), temp.path());
    producer(root, home);
    ok(&git(
        home,
        root,
        &["init", "--quiet", "--bare", "remote.git"],
    ));
    configure(root, &root.join("remote.git"));
    // Publish the payload, then lock the profile in front of the generation the push created.
    publish_one_artifact(root, home, "remote.git");
    lock(root, home);
    // The locked profile is not in the pinned generation yet. Fetching it must still reach the
    // payload, rather than asking the source for a manifest publication is about to create.
    let stderr = String::from_utf8_lossy(&fetch(root, home).stderr).into_owned();
    assert!(
        !stderr.contains("does not exist in"),
        "the source must not be asked for an unpublished manifest: {stderr}"
    );
}

/// A transport failure names what Git objected to.
///
/// The generic clause alone could not distinguish a refused fetch from a server that will not
/// serve a commit by id, which sent the operator to check credentials for a problem that had
/// nothing to do with them.
#[test]
fn an_unreachable_git_source_reports_gits_reason() {
    let temp = tempfile::tempdir().unwrap();
    let (root, home) = (temp.path(), temp.path());
    producer(root, home);
    ok(&git(
        home,
        root,
        &["init", "--quiet", "--bare", "storage.git"],
    ));
    configure(root, &root.join("storage.git"));
    publish_one_artifact(root, home, "storage.git");
    lock(root, home);
    // The source is there when the plan locks and gone when the fetch runs, which is the case a
    // generic "check the source, reference and repository access" said nothing useful about.
    fs::remove_dir_all(root.join("storage.git")).unwrap();
    let fetched = fetch(root, home);
    let stderr = String::from_utf8_lossy(&fetched.stderr);
    assert!(
        !fetched.status.success(),
        "a missing source cannot be fetched: {stderr}"
    );
    assert!(
        stderr.contains("Git transport failed"),
        "the generic clause is still there: {stderr}"
    );
    assert!(
        stderr.contains("does not appear to be a git repository"),
        "and Git's own reason follows it: {stderr}"
    );
}
