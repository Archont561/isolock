//! Publication must reach a credential the code repository only names conditionally.
//!
//! `actions/checkout` writes its token to a separate file and names it with
//! `includeIf.gitdir:<checkout>/.git.path`, not a plain include. The publisher's private
//! repository lives in a staging directory, so that condition is false there and the
//! credential is silently absent: a runner's publish fails with "could not read Username"
//! while any host that authenticates out of band succeeds. That is why the defect was
//! invisible for so long, and why the fixture has to be shaped like the runner.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)] // Invalid fixtures must fail the test.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

/// Runs git with a hermetic environment, so no host configuration or credential applies.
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

/// A producer whose only credential is named by an `includeIf.gitdir:` include.
fn producer(root: &Path, home: &Path) {
    fs::create_dir_all(root.join("originals")).unwrap();
    fs::write(root.join("isolock.toml"), "[storage]\ncas-dir='cas'\n").unwrap();
    fs::write(
        root.join(".gitignore"),
        "cas/\noriginals/\n.isolock/\nremote.git/\n",
    )
    .unwrap();
    fs::write(root.join("code.txt"), "code\n").unwrap();
    ok(&git(
        home,
        root,
        &["init", "--quiet", "--initial-branch=main"],
    ));
    ok(&git(
        home,
        root,
        &["config", "user.name", "Publication credential"],
    ));
    ok(&git(
        home,
        root,
        &["config", "user.email", "c@example.invalid"],
    ));
    ok(&git(
        home,
        root,
        &["add", "code.txt", "isolock.toml", ".gitignore"],
    ));
    ok(&git(home, root, &["commit", "--quiet", "-m", "test: code"]));
    ok(&git(
        home,
        root,
        &["init", "--quiet", "--bare", "remote.git"],
    ));
    ok(&git(home, root, &["remote", "add", "origin", "remote.git"]));
    name_credential(root, home, &format!("{}/.git", root.display()));
}

/// Names one credential file with an `includeIf.gitdir:` condition, as the action does.
fn name_credential(root: &Path, home: &Path, git_dir: &str) {
    let credentials = home.join("git-credentials.config");
    if !credentials.exists() {
        fs::write(
            &credentials,
            "[http \"https://github.com/\"]\n\textraheader = AUTHORIZATION: basic cmV2aWV3ZWQ=\n",
        )
        .unwrap();
    }
    ok(&git(
        home,
        root,
        &[
            "config",
            "--add",
            &format!("includeIf.gitdir:{git_dir}.path"),
            credentials.to_str().unwrap(),
        ],
    ));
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

/// Reviews and ingests one small artifact, then publishes it.
fn publish_one_artifact(root: &Path, home: &Path) -> Output {
    let bytes = vec![b'a'; 2048];
    fs::write(root.join("originals/demo.crate"), &bytes).unwrap();
    fs::write(
        root.join("demo.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "schema-version": 1,
            "artifacts": [{
                "registry": "cargo",
                "name": "demo",
                "version": "1.0.0",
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
    isolock(root, home, &["push", "--manifest", "demo.json"])
}

/// The premise: the condition is true in the checkout and false anywhere else.
#[test]
fn a_conditional_include_applies_only_in_the_checkout() {
    let temp = tempfile::tempdir().unwrap();
    let (root, home) = (temp.path(), temp.path());
    producer(root, home);
    let resolved = git(
        home,
        root,
        &["config", "--get", "http.https://github.com/.extraheader"],
    );
    ok(&resolved);
    assert!(
        String::from_utf8_lossy(&resolved.stdout).contains("basic"),
        "the checkout resolves its own conditional include"
    );
    let private = home.join("private");
    ok(&git(home, home, &["init", "--quiet", "--bare"]));
    let elsewhere = Command::new("git")
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_DIR", &private)
        .args(["config", "--get", "http.https://github.com/.extraheader"])
        .output()
        .unwrap();
    assert!(
        !elsewhere.status.success(),
        "the condition is false outside the checkout, which is the whole defect"
    );
}

/// A conditional credential must not stop publication.
#[test]
fn publication_succeeds_with_a_conditionally_included_credential() {
    let temp = tempfile::tempdir().unwrap();
    let (root, home) = (temp.path(), temp.path());
    producer(root, home);
    ok(&publish_one_artifact(root, home));
    let published = git(home, &root.join("remote.git"), &["rev-parse", "isolock/v1"]);
    ok(&published);
}

/// Several conditions naming one credential file must not duplicate its settings.
///
/// `actions/checkout` writes a condition for the checkout, the workspace, and each worktree,
/// all naming the same file. Carrying it once per condition duplicates the `extraheader`,
/// which a remote rejects as a duplicate Authorization header rather than honouring.
#[test]
fn one_credential_file_named_by_several_conditions_is_carried_once() {
    let temp = tempfile::tempdir().unwrap();
    let (root, home) = (temp.path(), temp.path());
    producer(root, home);
    name_credential(root, home, "/github/workspace/.git");
    name_credential(root, home, "/elsewhere/.git");
    // The checkout now names the same file three times, as a runner's does.
    let conditions = git(
        home,
        root,
        &["config", "--get-regexp", "^includeif\\.gitdir"],
    );
    ok(&conditions);
    assert_eq!(
        String::from_utf8_lossy(&conditions.stdout).lines().count(),
        3,
        "the fixture must name one file three times"
    );
    ok(&publish_one_artifact(root, home));
}

/// A remote that cannot be inspected says why, rather than only that the lookup failed.
///
/// The generic clause alone could not distinguish a refused connection from a duplicated
/// credential header, which is exactly how one publication defect looked like another.
#[test]
fn an_uninspectable_storage_remote_reports_gits_reason() {
    let temp = tempfile::tempdir().unwrap();
    let (root, home) = (temp.path(), temp.path());
    producer(root, home);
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
    // A directory that exists but is not a repository: the remote resolves, the lookup fails.
    fs::create_dir_all(root.join("not-a-repository")).unwrap();
    let output = isolock(
        root,
        home,
        &[
            "push",
            "--manifest",
            "demo.json",
            "--remote",
            "not-a-repository",
            "--dry-run",
        ],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "an uninspectable remote cannot be published to: {stderr}"
    );
    assert!(
        stderr.contains("cannot inspect storage remote"),
        "the generic clause is still there: {stderr}"
    );
    // A reason follows only when there was one, and it names what could not be read. Asserting
    // the remote's own path rather than Git's wording keeps this from depending on the Git
    // version that produced the message.
    assert!(
        stderr.contains("is not an empty branch:"),
        "a reason follows the clause, or nothing did: {stderr}"
    );
    assert!(
        stderr.contains("not-a-repository"),
        "and the reason names the remote: {stderr}"
    );
}
