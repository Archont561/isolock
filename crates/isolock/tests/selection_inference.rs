//! Selection inference as an operator sees it.
//!
//! The use-case contract is unchanged: a use case still refuses an empty
//! selection. Inference happens once, in the CLI context, and it always prints
//! what it filled. These tests hold the observable behaviour, and the unit tests
//! in `config_provider` hold the precedence rules themselves.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)] // Invalid fixtures must fail the test.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use tempfile::TempDir;

fn seed_block(profile: &str, platform: &str) -> String {
    format!(
        r#"[profiles.{profile}.platform-tools.{platform}.seeds.isolock]
version = "0.1.0"
platform = "{platform}"
digest = "3a080c3b2abb7d685039f8278ac7edf6fe5b7d00472c01e1d757a3a14bf0de7d"
filename = "isolock"
source = "file:///nonexistent/isolock"
format = "raw"
"#
    )
}

fn project(profiles: &[&str]) -> TempDir {
    project_for(profiles, "linux-64")
}

fn project_for(profiles: &[&str], platform: &str) -> TempDir {
    let temp = tempfile::tempdir().unwrap();
    let mut config = String::from("[storage]\ncas-dir = \".isolock/cas\"\n\n");
    for profile in profiles {
        let _ = writeln!(
            config,
            "[profiles.{profile}]\nprovider = \"standalone\"\nplatforms = [\"{platform}\"]\n"
        );
        config.push_str(&seed_block(profile, platform));
        config.push('\n');
    }
    fs::write(temp.path().join("isolock.toml"), config).unwrap();
    temp
}

fn run(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_isolock"))
        .args(arguments)
        .current_dir(root)
        .output()
        .unwrap()
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn a_command_with_one_profile_needs_no_flags_and_says_what_it_chose() {
    let project = project(&["only"]);
    // The plan needs no seed bytes to describe itself, so this exercises the
    // selectors rather than the artifact pipeline.
    let output = run(project.path(), &["plan"]);
    let reported = text(&output);
    assert!(
        reported.contains("inferred profile only from the single declared profile"),
        "{reported}"
    );
    assert!(
        reported.contains("platform linux-64 from this host"),
        "{reported}"
    );
    assert!(reported.contains("Profile only/"), "{reported}");
}

#[test]
fn several_profiles_are_refused_by_name() {
    let project = project(&["alpha", "beta"]);
    let output = run(project.path(), &["plan"]);
    let reported = text(&output);
    assert!(!output.status.success(), "{reported}");
    assert!(reported.contains("alpha"), "{reported}");
    assert!(reported.contains("beta"), "{reported}");
}

#[test]
fn an_explicit_selection_is_not_re_announced() {
    let project = project(&["only"]);
    let output = run(
        project.path(),
        &["plan", "--profile", "only", "--platform", "linux-64"],
    );
    let reported = text(&output);
    assert!(!reported.contains("inferred"), "{reported}");
    assert!(reported.contains("Profile only/linux-64"), "{reported}");
}

#[test]
fn an_explicit_platform_wins_over_the_host() {
    // The host is linux-64; asking for another supported target must be obeyed
    // rather than corrected, because a plan may target a platform other than the
    // one materializing it.
    let project = project_for(&["only"], "osx-arm64");
    let output = run(project.path(), &["plan", "--platform", "osx-arm64"]);
    let reported = text(&output);
    // The message must describe only what was inferred. Claiming an inferred
    // platform here would present an explicit flag as a decision made for the user.
    assert!(!reported.contains("inferred platform"), "{reported}");
    assert!(
        reported.contains("inferred profile only from the single declared profile"),
        "{reported}"
    );
    assert!(reported.contains("Profile only/osx-arm64"), "{reported}");
}
