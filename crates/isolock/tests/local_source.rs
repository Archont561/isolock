//! The local-provenance rule for reviewed artifact sources.
//!
//! `init` pins a seed whose bytes are on local disk, so the manifest a reviewer
//! writes for it names a `file://` source. Ingestion used to reject that outright,
//! which made `init` and `ingest` disagree about the same pin. These tests hold the
//! rule that replaced the prefix check: `file://` is admissible only where the
//! bytes are supplied and digested, never where a download would be expected.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)] // Invalid fixtures must fail the test.

use isolock_cas::Sha256Digest;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

const ORIGINAL: &[u8] = b"local seed bytes for the prose test\n";

struct Project {
    temp: TempDir,
}

impl Project {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("isolock.toml"), "[storage]\n").unwrap();
        Self { temp }
    }

    fn root(&self) -> &Path {
        self.temp.path()
    }

    fn original(&self, source: &str) -> PathBuf {
        let originals = self.root().join("originals");
        fs::create_dir_all(&originals).unwrap();
        fs::write(originals.join("seed.bin"), ORIGINAL).unwrap();
        let manifest = json!({
            "schema-version": 1,
            "artifacts": [{
                "registry": "generic",
                "name": "seed",
                "version": "0.1.0",
                "sha256": Sha256Digest::from_bytes(ORIGINAL),
                "filename": "seed.bin",
                "source": source,
            }]
        });
        let path = self.root().join("isolock.ingest.json");
        fs::write(&path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
        originals
    }

    fn ingest(&self, originals: &Path, extra: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_isolock"));
        command
            .args(["ingest", "--artifacts"])
            .arg(originals)
            .args(extra)
            .current_dir(self.root());
        command.output().unwrap()
    }

    /// `--artifacts` and `--download` are mutually exclusive, so download mode is
    /// invoked on its own.
    fn download(&self) -> Output {
        Command::new(env!("CARGO_BIN_EXE_isolock"))
            .args(["ingest", "--download"])
            .current_dir(self.root())
            .output()
            .unwrap()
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
fn a_supplied_file_source_is_ingested() {
    let project = Project::new();
    let originals = project.original("file:///nowhere/the-seed-bytes");
    let output = project.ingest(&originals, &[]);
    assert!(output.status.success(), "{}", text(&output));
    assert!(
        text(&output).contains("Verified 1 reviewed artifact"),
        "{}",
        text(&output)
    );
}

#[test]
fn a_local_source_cannot_be_downloaded() {
    let project = Project::new();
    project.original("file:///nowhere/the-seed-bytes");
    // Nothing is supplied, and `curl` cannot fetch a `file://` URL. The failure
    // must name the real mistake rather than surfacing as a download error.
    let output = project.download();
    assert!(!output.status.success());
    assert!(
        text(&output).contains("cannot be downloaded"),
        "{}",
        text(&output)
    );
}

#[test]
fn an_unsupported_scheme_is_still_rejected() {
    let project = Project::new();
    let originals = project.original("ftp://example.invalid/seed.bin");
    let output = project.ingest(&originals, &[]);
    assert!(!output.status.success());
    assert!(
        text(&output).contains("public HTTPS URLs or local file URLs"),
        "{}",
        text(&output)
    );
}

#[test]
fn a_local_source_with_a_bad_digest_is_rejected() {
    let project = Project::new();
    let originals = project.original("file:///nowhere/the-seed-bytes");
    let manifest = json!({
        "schema-version": 1,
        "artifacts": [{
            "registry": "generic",
            "name": "seed",
            "version": "0.1.0",
            "sha256": Sha256Digest::from_bytes(b"different bytes entirely"),
            "filename": "seed.bin",
            "source": "file:///nowhere/the-seed-bytes",
        }]
    });
    fs::write(
        project.root().join("isolock.ingest.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    let output = project.ingest(&originals, &[]);
    assert!(!output.status.success());
    assert!(
        text(&output).contains("SHA-256 mismatch"),
        "{}",
        text(&output)
    );
}

#[test]
fn a_credential_bearing_local_source_is_rejected() {
    let project = Project::new();
    let originals = project.original("file://user:secret@example/seed.bin");
    let output = project.ingest(&originals, &[]);
    assert!(!output.status.success());
    assert!(text(&output).contains("credentials"), "{}", text(&output));
}
