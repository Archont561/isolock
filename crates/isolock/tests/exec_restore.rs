//! `exec --restore`: fetch, verify, materialize, then run the child (ISO-73).
//!
//! Every assertion is about a process that did or did not run, because the point of the opt-in is
//! that a child never starts against a profile that was not restored.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)] // Fixtures fail fast on invalid setup.

mod support;

use std::fs;
use std::path::Path;
use support::{text, Fixture, PLATFORM, RUST_PROFILE};

/// A child that announces itself, so "did it run?" is answerable from the output.
const CHILD: &str = "child-ran";

fn exec(project: &Fixture, extra: &[&str]) -> std::process::Output {
    let mut arguments = vec!["exec", "--profile", RUST_PROFILE, "--platform", PLATFORM];
    arguments.extend_from_slice(extra);
    arguments.extend_from_slice(&["--", "sh", "-c", "printf child-ran"]);
    project.run(&arguments)
}

/// Removes the restored prefix, so a restore has real work to do.
fn unmaterialized(project: &Fixture) {
    let profiles = project.root.join(".isolock/profiles");
    if profiles.exists() {
        fs::remove_dir_all(&profiles).unwrap();
    }
}

#[test]
fn a_restore_runs_the_locked_command_after_materializing() {
    let project = Fixture::new();
    project.plan(RUST_PROFILE);
    // Nothing is restored, so without `--restore` the child would run against a missing profile.
    let without = exec(&project, &[]);
    assert!(
        !without.status.success(),
        "exec without --restore must not silently succeed: {}",
        text(&without)
    );

    let output = exec(&project, &["--restore", "--offline"]);
    assert!(output.status.success(), "{}", text(&output));
    assert!(
        String::from_utf8_lossy(&output.stdout).contains(CHILD),
        "the child must run after the restore: stdout=[{}] stderr=[{}]",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    // The restoration's own report belongs on stderr: stdout is the child's.
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("ready"),
        "the restore is reported: {stderr}"
    );
    assert!(
        !String::from_utf8_lossy(&output.stdout).contains("ready"),
        "our report must not pollute the child's stdout: {}",
        text(&output)
    );
}

#[test]
fn offline_names_every_missing_artifact_and_never_runs_the_child() {
    let project = Fixture::new();
    project.plan(RUST_PROFILE);
    unmaterialized(&project);
    // Empty the CAS: the plan still names its closure, but no bytes are local.
    let cas = project.root.join(".isolock/cas");
    fs::remove_dir_all(&cas).unwrap();

    let output = exec(&project, &["--restore", "--offline"]);
    assert!(!output.status.success(), "{}", text(&output));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("missing artifacts"),
        "the failure names the condition: {stderr}"
    );
    // AC-2: the report names what is missing rather than saying only that something is.
    assert!(
        stderr.contains("rust==1.0.0") || stderr.contains("(Conda)"),
        "each absent artifact must be named: {stderr}"
    );
    assert!(
        !text(&output).contains(CHILD),
        "the child must not run when its profile is incomplete: {}",
        text(&output)
    );
}

#[test]
fn corrupt_bytes_fail_before_the_child_runs() {
    let project = Fixture::new();
    let manifest = project.plan(RUST_PROFILE);
    unmaterialized(&project);
    // Replace one payload with bytes that do not match its digest.
    let artifact = manifest
        .artifacts
        .iter()
        .find(|artifact| artifact.kind == isolock_plan::profile::ArtifactKind::Conda)
        .expect("the fixture pins a Conda package");
    let path = project.root.join(".isolock/cas");
    let blob = cas_path(&path, artifact.digest.as_str());
    fs::write(&blob, b"tampered bytes").unwrap();

    let output = exec(&project, &["--restore", "--offline"]);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(
        !text(&output).contains(CHILD),
        "corrupt bytes must stop the run: {}",
        text(&output)
    );
}

/// The CAS path for a digest, matching the store's own sharded layout.
fn cas_path(root: &Path, digest: &str) -> std::path::PathBuf {
    root.join("sha256")
        .join(&digest[0..2])
        .join(&digest[2..4])
        .join(digest)
}

#[test]
fn plan_drift_fails_before_the_child_runs() {
    let project = Fixture::new();
    project.plan(RUST_PROFILE);
    unmaterialized(&project);
    // A manifest digest the locked plan does not carry.
    let bogus = "0".repeat(64);
    let output = exec(&project, &["--restore", "--offline", "--manifest", &bogus]);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("manifest digest mismatch"),
        "drift is named as drift: {}",
        text(&output)
    );
    assert!(!text(&output).contains(CHILD), "{}", text(&output));
}

#[test]
fn a_missing_profile_fails_before_the_child_runs() {
    let project = Fixture::new();
    project.plan(RUST_PROFILE);
    unmaterialized(&project);
    fs::remove_file(
        project
            .root
            .join(format!(".isolock/plans/{RUST_PROFILE}-{PLATFORM}.lock")),
    )
    .unwrap();

    let output = exec(&project, &["--restore", "--offline"]);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("no locked profile plan"),
        "an absent plan is named: {}",
        text(&output)
    );
    assert!(!text(&output).contains(CHILD), "{}", text(&output));
}

#[test]
fn contradictory_flags_are_rejected_before_any_work() {
    let project = Fixture::new();
    project.plan(RUST_PROFILE);
    unmaterialized(&project);

    // `--offline` constrains a fetch; without `--restore` there is no fetch to constrain.
    let output = exec(&project, &["--offline"]);
    assert_eq!(
        output.status.code(),
        Some(2),
        "a contradictory invocation is a usage error: {}",
        text(&output)
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("--restore"),
        "the rejection says what is missing: {}",
        text(&output)
    );
    assert!(!text(&output).contains(CHILD), "{}", text(&output));
}
