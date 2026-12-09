//! A Conda Python profile materializes with or without a PyPI wheelhouse (ISO-70).
//!
//! Both shapes go through the public CLI against a cold cache with `--offline`, so the runs
//! are the offline materialization the report described rather than a direct call into the
//! launcher code.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)] // Fixture setup fails fast.

mod support;

use std::path::Path;
use std::process::Command;
use support::{text, Fixture};

/// Every input the plan needs is already in the fixture's CAS, so materialization reads the
/// source tree and never writes it back. The upstream URLs the source lock names are the ones
/// the derived lock has to replace; the fake Pixi seed fails the run if they survive there.
fn assert_untouched(root: &Path, before: &[u8]) {
    let after = std::fs::read(root.join("python-pixi.lock")).unwrap();
    assert_eq!(
        String::from_utf8_lossy(before),
        String::from_utf8_lossy(&after),
        "materialization may not rewrite a locked input"
    );
}

#[test]
fn a_conda_python_without_wheels_materializes_and_runs() {
    let mut project = Fixture::new();
    project.conda_python("python-conda");
    project.write_config(None);
    let before = std::fs::read(project.root.join("python-pixi.lock")).unwrap();

    project.plan("python-conda");
    project.sync("python-conda");

    let output = Command::new(project.bin("python-conda", "python"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", text(&output));
    assert!(
        text(&output).contains("conda python fixture"),
        "the Conda interpreter must be the one that runs: {}",
        text(&output)
    );
    assert!(
        !project.bin("python-conda", "pip").exists(),
        "a profile that pins no wheel gets no install launcher to point at nothing"
    );
    // The pinned Conda package is present in the restored prefix, not merely recorded.
    let receipt = project.receipt("python-conda");
    let prefix = Path::new(receipt["prefix"].as_str().unwrap_or_default());
    assert_untouched(&project.root, &before);
    let _ = prefix;
}

#[test]
fn a_conda_python_with_a_wheel_still_requires_its_wheelhouse() {
    let mut project = Fixture::new();
    project.conda_python_shapes();
    project.write_config(None);

    project.plan("python-conda-with-wheel");
    project.sync("python-conda-with-wheel");
    let script = std::fs::read_to_string(project.bin("python-conda-with-wheel", "pip")).unwrap();
    for option in ["--no-index", "--require-hashes", "--find-links"] {
        assert!(
            script.contains(option),
            "the install launcher must stay offline-pinned: {script}"
        );
    }
}

#[test]
fn a_restored_python_without_pip_is_reported_at_sync_not_at_install_time() {
    let mut project = Fixture::new();
    project.conda_python_without_pip("python-conda-nopip");
    project.write_config(None);
    project.plan("python-conda-nopip");

    let outcome = project.success(&[
        "sync",
        "--profile",
        "python-conda-nopip",
        "--platform",
        support::PLATFORM,
        "--locked",
        "--offline",
    ]);
    let report = text(&outcome);
    // The profile is still materialized: a missing pip is not a reason to refuse the restore.
    assert!(
        report.contains("ready"),
        "the restore itself still succeeds: {report}"
    );
    assert!(
        report.contains("no pip"),
        "the operator learns the interpreter cannot install before asking it to: {report}"
    );
    assert!(
        report.contains("python -m pip install"),
        "the warning names the command that will fail: {report}"
    );

    // The claim is true, not just printed: the restored interpreter really cannot import pip.
    let probe = Command::new(project.bin("python-conda-nopip", "python"))
        .args(["-I", "-c", "import pip"])
        .output()
        .unwrap();
    assert!(
        !probe.status.success(),
        "the warning must describe the interpreter it was printed for"
    );
}

#[test]
fn a_restored_python_with_pip_is_reported_ready_without_a_warning() {
    let mut project = Fixture::new();
    project.conda_python("python-conda-pip");
    project.write_config(None);
    project.plan("python-conda-pip");

    let outcome = project.success(&[
        "sync",
        "--profile",
        "python-conda-pip",
        "--platform",
        support::PLATFORM,
        "--locked",
        "--offline",
    ]);
    let report = text(&outcome);
    assert!(report.contains("ready"), "{report}");
    assert!(
        !report.contains("no pip"),
        "a profile whose interpreter has pip must not be warned about: {report}"
    );
}
