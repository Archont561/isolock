//! `seed-pins` derives the block a reviewer would otherwise transcribe by hand.
//!
//! The guarantees under test: a digest is only emitted for bytes CAS verifies, a
//! name that the plan does not hold fails rather than producing a pin for some
//! other asset, and the emitted block is accepted by `config check` unchanged.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)] // Invalid fixtures must fail the test.

use isolock_cas::Sha256Digest;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use tempfile::TempDir;

const BINARY: &[u8] = b"not a real isolock binary, but its bytes are reviewed\n";

struct Project {
    temp: TempDir,
}

impl Project {
    /// A project whose plan seeds from a local artifact, so CAS is populated by
    /// `ingest` alone and no network is involved.
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let digest = Sha256Digest::from_bytes(BINARY);
        fs::create_dir_all(temp.path().join("originals")).unwrap();
        fs::write(temp.path().join("originals/isolock"), BINARY).unwrap();
        fs::write(
            temp.path().join("isolock.toml"),
            format!(
                "[storage]\n\n\
                 [profiles.default]\n\
                 provider = \"standalone\"\n\
                 platforms = [\"linux-64\"]\n\n\
                 [profiles.default.platform-tools.linux-64.seeds.isolock]\n\
                 version = \"0.1.0\"\n\
                 platform = \"linux-64\"\n\
                 digest = \"{digest}\"\n\
                 filename = \"isolock\"\n\
                 source = \"file:///nonexistent/isolock\"\n\
                 format = \"raw\"\n",
                digest = digest.as_str()
            ),
        )
        .unwrap();
        fs::write(
            temp.path().join("isolock.ingest.json"),
            format!(
                r#"{{
  "schema-version": 1,
  "artifacts": [{{
    "registry": "generic",
    "name": "isolock",
    "version": "0.1.0",
    "sha256": "{}",
    "filename": "isolock",
    "source": "file:///nonexistent/isolock"
  }}]
}}"#,
                digest.as_str()
            ),
        )
        .unwrap();
        Self { temp }
    }

    fn root(&self) -> &Path {
        self.temp.path()
    }

    fn run(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_isolock"))
            .args(arguments)
            .current_dir(self.root())
            .output()
            .unwrap()
    }

    fn ok(&self, arguments: &[&str]) -> String {
        let output = self.run(arguments);
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn derived_pins_name_bytes_cas_verifies() {
    let project = Project::new();
    project.ok(&["ingest", "--artifacts", "originals"]);
    project.ok(&["plan", "--profile", "default", "--platform", "linux-64"]);
    let output = project.ok(&[
        "seed-pins",
        "--profile",
        "default",
        "--platform",
        "linux-64",
    ]);
    let digest = Sha256Digest::from_bytes(BINARY);
    // The emitted digest is the one over the bytes, not a value copied from the
    // manifest by assumption: the same bytes are re-hashed here.
    assert!(
        output.contains(&format!("digest = \"{}\"", digest.as_str())),
        "{output}"
    );
    assert!(output.contains("[profiles.default.platform-tools.linux-64.seeds.isolock]"));
    assert!(output.contains("format = \"raw\""));
}

#[test]
fn a_pin_is_refused_when_the_bytes_are_not_in_cas() {
    let project = Project::new();
    project.ok(&["plan", "--profile", "default", "--platform", "linux-64"]);
    let output = project.run(&[
        "seed-pins",
        "--profile",
        "default",
        "--platform",
        "linux-64",
    ]);
    assert!(!output.status.success());
    assert!(
        text(&output).contains("its bytes are not in CAS"),
        "{}",
        text(&output)
    );
}

#[test]
fn a_name_the_plan_does_not_hold_is_refused() {
    let project = Project::new();
    project.ok(&["ingest", "--artifacts", "originals"]);
    project.ok(&["plan", "--profile", "default", "--platform", "linux-64"]);
    let output = project.run(&[
        "seed-pins",
        "--profile",
        "default",
        "--platform",
        "linux-64",
        "--adapter",
        "pixi",
    ]);
    assert!(!output.status.success());
    // It names the refusal rather than emitting a pin for the wrong asset.
    assert!(
        text(&output).contains("no seed or runtime for the requested names"),
        "{}",
        text(&output)
    );
}

#[test]
fn the_derived_block_validates_as_written() {
    let project = Project::new();
    project.ok(&["ingest", "--artifacts", "originals"]);
    project.ok(&["plan", "--profile", "default", "--platform", "linux-64"]);
    let output = project.ok(&[
        "seed-pins",
        "--profile",
        "default",
        "--platform",
        "linux-64",
    ]);
    // Keep the header the generator prints; the configuration body starts after
    // the blank line that separates it.
    let block = output.split_once("\n\n").unwrap().1;
    let config = project.root().join("isolock.toml");
    let original = fs::read_to_string(&config).unwrap();
    let head = original
        .split_once("[profiles.default.platform-tools.linux-64.seeds.isolock]")
        .unwrap()
        .0;
    fs::write(&config, format!("{head}{block}")).unwrap();
    let check = project.run(&["config", "check"]);
    assert!(check.status.success(), "{}", text(&check));
    assert!(
        text(&check).contains("Configuration is valid"),
        "{}",
        text(&check)
    );
}
