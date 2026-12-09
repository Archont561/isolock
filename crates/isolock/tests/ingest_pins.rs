//! `ingest-pins` derives the reviewed ingestion manifest a project would otherwise
//! assemble by hand from a conda, PyPI, or Cargo lock.
//!
//! The guarantees under test are the ones that make the output safe to review: every
//! emitted digest is the digest of the artifact the plan pinned, seeds are left to
//! `seed-pins` rather than double-reviewed, and what the command emits is accepted by
//! `ingest` without an edit.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)] // Invalid fixtures must fail the test.

use isolock_cas::Sha256Digest;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use tempfile::TempDir;

/// The bytes of conda package `index`. Distinct per package so a duplicated record is
/// detectable, and stable so a test can hash the same bytes the fixture locked.
fn conda_bytes(index: usize) -> Vec<u8> {
    format!("conda package {index} bytes for the ingestion pin fixture\n").into_bytes()
}
const WHEEL: &[u8] = b"wheel bytes for the ingestion pin fixture\n";
const SEED: &[u8] = b"#!/bin/sh\necho seed\n";

/// A Pixi v7 lockfile pinning `packages` conda artifacts and one PyPI wheel.
///
/// Built by concatenation rather than one format string: it is mostly literal YAML, and a
/// single long escape-heavy literal is unreadable and easy to get wrong.
fn pixi_lock(packages: usize) -> String {
    let wheel = Sha256Digest::from_bytes(WHEEL);
    let mut lock = vec![
        "version: 7".to_owned(),
        "platforms:".to_owned(),
        "- name: linux-64".to_owned(),
        "environments:".to_owned(),
        "  default:".to_owned(),
        "    channels:".to_owned(),
        "    - url: https://conda.anaconda.org/conda-forge/".to_owned(),
        "    indexes:".to_owned(),
        "    - https://pypi.org/simple".to_owned(),
        "    packages:".to_owned(),
        "      linux-64:".to_owned(),
    ];
    for index in 0..packages {
        lock.push(format!("      - conda: {}", conda_url(index)));
    }
    lock.push(
        "      - pypi: https://files.pythonhosted.org/packages/demo-1.0.0-py3-none-any.whl"
            .to_owned(),
    );
    lock.push("packages:".to_owned());
    for index in 0..packages {
        // A distinct digest per package, so a duplicated row would still verify and the
        // count assertion is what catches a dropped record.
        let digest = Sha256Digest::from_bytes(&conda_bytes(index));
        lock.push(format!("- conda: {}", conda_url(index)));
        lock.push("  build_number: 0".to_owned());
        lock.push(format!("  sha256: {}", digest.as_str()));
        lock.push("  depends: []".to_owned());
        lock.push("  license: MIT".to_owned());
        lock.push("  size: 20".to_owned());
        lock.push("  timestamp: 1700000000000".to_owned());
    }
    lock.push(
        "- pypi: https://files.pythonhosted.org/packages/demo-1.0.0-py3-none-any.whl".to_owned(),
    );
    lock.push("  name: demo".to_owned());
    lock.push("  version: 1.0.0".to_owned());
    lock.push(format!("  sha256: {}", wheel.as_str()));
    lock.push(String::new());
    lock.join("\n")
}

fn conda_url(index: usize) -> String {
    format!("https://conda.anaconda.org/conda-forge/linux-64/package-name-{index:04}-1.2.3-h0123456789_0.conda")
}

/// Where a fixture seed's bytes come from.
#[derive(Clone, Copy)]
enum SeedSource<'a> {
    /// Supplied from the repository: `ingest --download` cannot fetch it.
    Local(&'a Path),
    /// A reviewed public release URL, which is what a publishable seed carries.
    Public,
}

/// One seed's reviewed block.
fn seed_block(name: &str, version: &str, digest: &Sha256Digest, source: SeedSource<'_>) -> String {
    let (filename, source, format) = match source {
        SeedSource::Local(root) => (
            "seed".to_owned(),
            format!("file://{}/tools/seed", root.display()),
            "raw",
        ),
        SeedSource::Public => (
            "pixi-x86_64-unknown-linux-musl.tar.gz".to_owned(),
            "https://github.com/prefix-dev/pixi/releases/download/v0.84.2/pixi-x86_64-unknown-linux-musl.tar.gz".to_owned(),
            "tar-gz",
        ),
    };
    let mut block = vec![
        format!("[profiles.default.platform-tools.linux-64.seeds.{name}]"),
        format!("version = \"{version}\""),
        "platform = \"linux-64\"".to_owned(),
        format!("digest = \"{}\"", digest.as_str()),
        format!("filename = \"{filename}\""),
        format!("source = \"{source}\""),
        format!("format = \"{format}\""),
    ];
    if format == "tar-gz" {
        // A tar-gz seed names the executable inside the archive; a raw one does not.
        block.push("entry = \"pixi\"".to_owned());
    }
    block.push(String::new());
    block.join("\n")
}

/// The reviewed configuration for the conda-plus-wheel fixture.
fn configuration(root: &Path, seed: &Sha256Digest, pixi: SeedSource<'_>) -> String {
    let seed_block = |name: &str, version: &str, source| seed_block(name, version, seed, source);
    [
        "schema-version = 1".to_owned(),
        "[storage]".to_owned(),
        "cas-dir = \".isolock/cas\"".to_owned(),
        "[profiles.default]".to_owned(),
        "provider = \"pixi\"".to_owned(),
        "platforms = [\"linux-64\"]".to_owned(),
        "environment = \"default\"".to_owned(),
        "pixi-manifest = \"pixi.toml\"".to_owned(),
        "pixi-lock = \"pixi.lock\"".to_owned(),
        seed_block("isolock", "0.1.0", SeedSource::Local(root)),
        seed_block("pixi", "0.84.2", pixi),
    ]
    .join("\n")
}

struct Project {
    temp: TempDir,
}

impl Project {
    /// A Pixi profile locking one conda package and one PyPI wheel.
    ///
    /// The lockfile is real YAML in the shape Pixi v7 writes, because the command reads
    /// it through `rattler_lock`; a hand-shaped JSON stand-in would test the fixture
    /// rather than the parser.
    fn new() -> Self {
        Self::with_packages(1)
    }

    /// A profile locking `packages` conda artifacts, each with its own digest.
    ///
    /// Sized on demand because the interesting limit is 4 MiB: one package cannot show
    /// whether a real environment fits, and hundreds can.
    fn with_packages(packages: usize) -> Self {
        Self::build(packages, |root| SeedSource::Local(root))
    }

    /// The same profile, but with `pixi` pinned to a public release URL.
    ///
    /// This is the shape a profile that can actually be published has: the seed's bytes come
    /// from somewhere a runner can reach, so the seed becomes a reviewed original instead of
    /// an artifact no dispatch can supply.
    fn with_public_seed() -> Self {
        Self::build(1, |_| SeedSource::Public)
    }

    fn build(packages: usize, pixi: impl Fn(&Path) -> SeedSource<'_>) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let seed = Sha256Digest::from_bytes(SEED);
        fs::create_dir_all(root.join("channel/linux-64")).unwrap();
        fs::write(
            root.join("channel/linux-64/repodata.json"),
            "{\"info\":{},\"packages\":{},\"packages.conda\":{}}",
        )
        .unwrap();
        fs::write(
            root.join("pixi.toml"),
            "[workspace]\nplatforms = [\"linux-64\"]\n",
        )
        .unwrap();
        // Built by concatenation rather than one format string: the lockfile is mostly
        // literal YAML, and a single long escape-heavy literal is unreadable and easy to
        // get wrong.
        let lock = pixi_lock(packages);
        fs::write(root.join("pixi.lock"), lock).unwrap();
        fs::create_dir_all(root.join(".isolock")).unwrap();
        // The seed binary is written where the pin's source names it, so `init`-style
        // local provenance is exercised rather than an unreachable URL.
        fs::create_dir_all(root.join("tools")).unwrap();
        fs::write(root.join("tools/seed"), SEED).unwrap();
        let configuration = configuration(root, &seed, pixi(root));
        fs::write(root.join("isolock.toml"), configuration).unwrap();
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

    /// The manifest the command printed, extracted from its surrounding report.
    fn manifest(&self) -> serde_json::Value {
        let output = self.ok(&["ingest-pins"]);
        let start = output.find('{').expect("the report contains a manifest");
        let end = output.rfind('}').expect("the manifest is closed");
        serde_json::from_str(&output[start..=end]).expect("the manifest is valid JSON")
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
fn lockfile_inputs_are_emitted_only_when_the_bytes_are_supplied() {
    let project = Project::new();
    project.ok(&["plan"]);
    // The default manifest is the one a `--download` dispatch reads, and a `file://` record
    // there would make that dispatch fail at acquisition. So the flag is what opts in.
    let default = project.manifest();
    assert!(
        !default["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|artifact| artifact["source"]
                .as_str()
                .is_some_and(|source| source.starts_with("file://"))),
        "an input record reached a manifest that is downloaded"
    );
    let output = project.ok(&["ingest-pins", "--inputs"]);
    let start = output.find('{').expect("the report contains a manifest");
    let end = output.rfind('}').expect("the manifest is closed");
    let manifest: serde_json::Value = serde_json::from_str(&output[start..=end]).unwrap();
    let inputs: Vec<&serde_json::Value> = manifest["artifacts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|artifact| {
            artifact["source"]
                .as_str()
                .is_some_and(|source| source.starts_with("file://"))
        })
        .collect();
    // The fixture locks a pixi manifest and a pixi lock; both are in the closure and neither
    // is an artifact, so both must appear once the bytes are declared as supplied.
    let names: Vec<&str> = inputs
        .iter()
        .map(|artifact| artifact["filename"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"pixi.toml"), "pixi.toml missing: {names:?}");
    assert!(names.contains(&"pixi.lock"), "pixi.lock missing: {names:?}");
    // The digest is the one the plan locked: an input published under another digest would
    // leave the closure exactly as unsatisfied as leaving it out.
    let locked = fs::read(project.root().join("pixi.toml")).unwrap();
    let expected = Sha256Digest::from_bytes(&locked);
    let record = inputs
        .iter()
        .find(|artifact| artifact["filename"] == "pixi.toml")
        .unwrap();
    assert_eq!(record["sha256"], expected.as_str());
    // Two revisions of one lockfile are two identities; a fixed version would make the
    // second publication look like a re-review of the first.
    assert_eq!(record["version"], &expected.as_str()[..12]);
    // And it does not borrow the seed's identity: `pixi` is a seed and `pixi-toml` is an
    // input, so a reviewer can tell which kind of provenance each record claims.
    assert_eq!(record["name"], "pixi-toml");
}

#[test]
fn an_input_record_cannot_be_downloaded() {
    let project = Project::new();
    project.ok(&["plan"]);
    let output = project.ok(&["ingest-pins", "--inputs"]);
    let start = output.find('{').expect("the report contains a manifest");
    let end = output.rfind('}').expect("the manifest is closed");
    let manifest: serde_json::Value = serde_json::from_str(&output[start..=end]).unwrap();
    let inputs = serde_json::json!({
        "schema-version": manifest["schema-version"],
        "artifacts": manifest["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|artifact| artifact["source"]
                .as_str()
                .is_some_and(|source| source.starts_with("file://")))
            .cloned()
            .collect::<Vec<_>>(),
    });
    fs::write(project.root().join("inputs.json"), inputs.to_string()).unwrap();
    // Refusing is the point: the dispatch publishes these by supplying them, so a run that
    // tried to download one would fail later with an error that never named the mistake.
    let refused = project.run(&[
        "ingest",
        "--manifest",
        "inputs.json",
        "--download",
        "--registry",
        "generic",
    ]);
    assert!(!refused.status.success());
    assert!(
        text(&refused).contains("a local file:// source cannot be downloaded"),
        "{}",
        text(&refused)
    );
}

#[test]
fn derived_digests_are_the_digests_of_the_pinned_bytes() {
    let project = Project::new();
    project.ok(&["plan"]);
    let manifest = project.manifest();
    assert_eq!(manifest["schema-version"], 1);
    let artifacts = manifest["artifacts"].as_array().unwrap();
    assert_eq!(
        artifacts.len(),
        2,
        "one conda package and one wheel: {artifacts:?}"
    );

    // Re-hash the bytes rather than compare against the lockfile the command read:
    // comparing an emitted digest to its own source would prove nothing.
    for (registry, bytes) in [("conda", conda_bytes(0)), ("pypi", WHEEL.to_vec())] {
        let record = artifacts
            .iter()
            .find(|record| record["registry"] == registry)
            .unwrap_or_else(|| panic!("no {registry} record: {artifacts:?}"));
        let expected = Sha256Digest::from_bytes(&bytes);
        assert_eq!(record["sha256"].as_str(), Some(expected.as_str()));
    }
}

#[test]
fn a_locally_supplied_seed_is_left_to_seed_pins() {
    // Both fixture seeds are declared with a `file://` source, so a cold consumer could not
    // re-fetch them: `ingest --download` fetches HTTPS only. They stay out of the manifest,
    // because an ingestion record for one would claim a provenance review nobody performed.
    let project = Project::new();
    project.ok(&["plan"]);
    let output = project.ok(&["ingest-pins"]);
    let manifest = project.manifest();
    for artifact in manifest["artifacts"].as_array().unwrap() {
        assert!(
            matches!(
                artifact["registry"].as_str(),
                Some("conda" | "cargo" | "pypi" | "npm")
            ),
            "unexpected registry: {artifact}"
        );
        assert!(
            !matches!(artifact["name"].as_str(), Some("isolock" | "pixi")),
            "a locally supplied seed must not become an ingestion record: {artifact}"
        );
    }
    // The omission is stated, not silent.
    assert!(
        output.contains("Not importable and therefore not pinned: isolock, pixi"),
        "{output}"
    );
}

#[test]
fn a_seed_with_a_public_source_is_published_as_a_reviewed_original() {
    // This is what lets a profile with seeds reach a published generation at all: the seed
    // is pinned to a release URL, so its bytes are reviewed and published like any other
    // original rather than waiting for a route that does not exist.
    let project = Project::with_public_seed();
    project.ok(&["plan"]);
    let output = project.ok(&["ingest-pins"]);
    let manifest = project.manifest();
    let record = manifest["artifacts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|artifact| artifact["name"] == "pixi")
        .unwrap_or_else(|| panic!("the published seed is missing: {manifest}"));
    // `generic` is the contract's own word for a source in no ecosystem. It is not a
    // registry the proxy serves, which is exactly why it is right here.
    assert_eq!(record["registry"], "generic", "{record}");
    assert_eq!(record["filename"], "pixi-x86_64-unknown-linux-musl.tar.gz");
    assert_eq!(
        record["sha256"].as_str(),
        Some(Sha256Digest::from_bytes(SEED).as_str()),
        "the record pins the digest of the bytes the plan verified"
    );
    // The skip line names only what was left out: the published seed is not in it, and the
    // local one still is. Searching the whole output would match the seed's own filename.
    let skipped = output
        .lines()
        .find(|line| line.contains("Not importable and therefore not pinned:"))
        .unwrap_or_else(|| panic!("the omission is stated: {output}"));
    assert!(
        skipped.contains("isolock"),
        "the local seed is named: {skipped}"
    );
    assert!(
        !skipped.contains("pixi"),
        "a published seed is not reported as skipped: {skipped}"
    );
}

#[test]
fn the_reason_a_seed_stays_out_is_the_source_a_consumer_could_not_reach() {
    // The exclusion is not "seeds are secondary": it is that a record promises bytes a cold
    // consumer can re-fetch. Stating the reason here means a later change has to reverse an
    // argument rather than quietly widen the manifest.
    //
    // 1. A locally supplied seed is not recorded.
    let local = Project::new();
    local.ok(&["plan"]);
    let derived = local.manifest();
    assert!(
        !derived["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|artifact| artifact["name"] == "pixi"),
        "a locally supplied seed is not in the manifest: {derived}"
    );

    // 2. And such a record would be unpublishable if it existed: `ingest --download` refuses
    //    a `file://` source, because `curl` cannot fetch one. The refusal is the reason the
    //    record is withheld, so it is asserted directly.
    let mut forced = derived.clone();
    forced["artifacts"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "registry": "generic",
            "name": "pixi",
            "version": "0.84.2",
            "sha256": Sha256Digest::from_bytes(SEED).as_str(),
            "filename": "seed",
            "source": format!("file://{}/tools/seed", local.root().display()),
            "metadata": {
                "filename": "seed",
                "subdir": null,
                "registry_metadata": null,
                "requires_python": null
            }
        }));
    fs::write(
        local.root().join("isolock.ingest.json"),
        format!("{forced:#}\n"),
    )
    .unwrap();
    let refused = local.run(&[
        "ingest",
        "--download",
        "--registry",
        "generic",
        "--",
        "pixi==0.84.2",
    ]);
    let refused_text = text(&refused);
    assert!(
        refused_text.contains("a local file:// source cannot be downloaded"),
        "a local source cannot be downloaded, which is why the record is withheld: {refused_text}"
    );

    // 3. The same seed with a public source is recorded, so the rule is about reachability
    //    and not about the artifact's kind.
    let public = Project::with_public_seed();
    public.ok(&["plan"]);
    let manifest = public.manifest();
    assert!(
        manifest["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|artifact| artifact["name"] == "pixi"),
        "the public seed is recorded: {manifest}"
    );
}

#[test]
fn a_generic_selection_emits_only_the_seeds() {
    let project = Project::with_public_seed();
    project.ok(&["plan"]);
    let output = project.ok(&["ingest-pins", "--registry", "generic"]);
    assert!(output.contains("\"registry\": \"generic\""), "{output}");
    assert!(!output.contains("\"registry\": \"conda\""), "{output}");
    assert!(!output.contains("\"registry\": \"pypi\""), "{output}");
}

#[test]
fn the_derived_manifest_is_accepted_by_ingest_unchanged() {
    let project = Project::new();
    project.ok(&["plan"]);
    // Write exactly what the command printed, with no edit.
    let manifest = project.manifest();
    fs::write(
        project.root().join("isolock.ingest.json"),
        format!("{manifest:#}\n"),
    )
    .unwrap();
    let originals = project.root().join("originals");
    fs::create_dir_all(&originals).unwrap();
    fs::write(
        originals.join("package-name-0000-1.2.3-h0123456789_0.conda"),
        conda_bytes(0),
    )
    .unwrap();
    fs::write(originals.join("demo-1.0.0-py3-none-any.whl"), WHEEL).unwrap();

    let output = project.run(&["ingest", "--artifacts", "originals"]);
    assert!(
        output.status.success(),
        "ingest must accept the manifest derived for it: {}",
        text(&output)
    );
    assert!(
        text(&output).contains("Verified 2 reviewed artifact(s)"),
        "{}",
        text(&output)
    );
}

#[test]
fn a_realistic_environment_fits_the_manifest_limit() {
    // 500 packages is a scientific Conda environment, the case that motivated the
    // command. It must fit the 4 MiB limit `ingest` applies when it reads the file back,
    // because a generator whose output its own consumer rejects is worse than none.
    let project = Project::with_packages(500);
    project.ok(&["plan"]);
    let manifest = project.manifest();
    let records = manifest["artifacts"].as_array().unwrap();
    assert_eq!(
        records.len(),
        501,
        "500 conda packages plus one wheel, none dropped"
    );
    let bytes = format!("{manifest:#}").len();
    assert!(
        bytes < 4 * 1024 * 1024,
        "a 500-package manifest must fit the 4 MiB limit, was {bytes} bytes"
    );
}

#[test]
fn a_registry_selection_narrows_the_manifest() {
    let project = Project::new();
    project.ok(&["plan"]);
    let output = project.ok(&["ingest-pins", "--registry", "pypi"]);
    assert!(output.contains("\"registry\": \"pypi\""), "{output}");
    assert!(!output.contains("\"registry\": \"conda\""), "{output}");
}

#[test]
fn a_registry_the_plan_does_not_hold_is_refused() {
    let project = Project::new();
    project.ok(&["plan"]);
    let output = project.run(&["ingest-pins", "--registry", "npm"]);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(
        text(&output).contains("holds no npm artifact to pin"),
        "{}",
        text(&output)
    );
}

#[test]
fn a_registry_the_plan_does_not_supply_is_refused_by_name() {
    // Every provenance the command now emits is real, so the refusal has to name one the
    // plan genuinely cannot supply rather than an accepted-but-unused registry.
    let project = Project::new();
    project.ok(&["plan"]);
    let output = project.run(&["ingest-pins", "--registry", "npm"]);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(
        text(&output).contains("holds no npm artifact to pin"),
        "{}",
        text(&output)
    );
}

#[test]
fn an_unknown_registry_is_refused_by_name() {
    let project = Project::new();
    project.ok(&["plan"]);
    let output = project.run(&["ingest-pins", "--registry", "maven"]);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(
        text(&output).contains("unsupported registry maven"),
        "{}",
        text(&output)
    );
}

/// A `Cargo.lock` whose only dependency is the fixture repository at `commit`.
fn cargo_lock(root: &Path, commit: &str) -> String {
    format!(
        "version = 3\n\n[[package]]\nname = \"gitdep\"\nversion = \"0.1.0\"\n\
         source = \"git+file://{}/repo?rev={commit}#{commit}\"\n",
        root.display()
    )
}

/// The standalone Rust profile that pins `commit` as its only git dependency.
fn git_configuration(root: &Path, commit: &str, digest: &Sha256Digest) -> String {
    let source = format!("file://{}/repo", root.display());
    [
        "schema-version = 1".to_owned(),
        "[storage]".to_owned(),
        "cas-dir = \".isolock/cas\"".to_owned(),
        "[profiles.rust]".to_owned(),
        "provider = \"standalone\"".to_owned(),
        "platforms = [\"linux-64\"]".to_owned(),
        "cargo-lock = \"Cargo.lock\"".to_owned(),
        "[profiles.rust.cargo]".to_owned(),
        "cargo-version = \"1.88.0\"".to_owned(),
        "target = \"x86_64-unknown-linux-gnu\"".to_owned(),
        "all-features = true".to_owned(),
        "[[profiles.rust.cargo-git]]".to_owned(),
        "name = \"gitdep\"".to_owned(),
        "version = \"0.1.0\"".to_owned(),
        format!("repository = \"{source}\""),
        format!("commit = \"{commit}\""),
        format!("digest = \"{}\"", digest.as_str()),
        "[profiles.rust.platform-tools.linux-64.seeds.isolock]".to_owned(),
        "version = \"0.1.0\"".to_owned(),
        "platform = \"linux-64\"".to_owned(),
        format!("digest = \"{}\"", digest.as_str()),
        "filename = \"gitdep.tar\"".to_owned(),
        format!("source = \"file://{}/gitdep.tar\"", root.display()),
        "format = \"raw\"".to_owned(),
        String::new(),
    ]
    .join("\n")
}

/// A standalone Rust profile whose only dependency is one reviewed git pin.
struct GitProject {
    temp: TempDir,
    commit: String,
}

impl GitProject {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let repository = root.join("repo");
        fs::create_dir_all(&repository).unwrap();
        let git = |arguments: &[&str]| {
            let output = Command::new("git")
                .arg("-C")
                .arg(&repository)
                .args(arguments)
                .env("GIT_AUTHOR_NAME", "fixture")
                .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
                .env("GIT_COMMITTER_NAME", "fixture")
                .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
                .output()
                .unwrap();
            assert!(output.status.success(), "{}", text(&output));
            String::from_utf8_lossy(&output.stdout).into_owned()
        };
        fs::write(
            repository.join("Cargo.toml"),
            "[package]\nname = \"gitdep\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        fs::write(repository.join("lib.rs"), "pub fn hello() {}\n").unwrap();
        git(&["init", "-q"]);
        git(&["add", "-A"]);
        git(&["commit", "-qm", "fixture"]);
        let commit = git(&["rev-parse", "HEAD"]).trim().to_owned();

        // `ingest` re-exports the commit itself with no `--prefix`, so the reviewed
        // digest must be of exactly that export.
        let archive = root.join("gitdep.tar");
        let output = Command::new("git")
            .arg("-C")
            .arg(&repository)
            .args(["archive", "--format=tar", "--output"])
            .arg(&archive)
            .arg(&commit)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", text(&output));
        let digest = Sha256Digest::from_bytes(&fs::read(&archive).unwrap());

        fs::write(root.join("Cargo.lock"), cargo_lock(root, &commit)).unwrap();
        fs::create_dir_all(root.join(".isolock")).unwrap();
        fs::write(
            root.join("isolock.toml"),
            git_configuration(root, &commit, &digest),
        )
        .unwrap();
        Self { temp, commit }
    }

    fn root(&self) -> &Path {
        self.temp.path()
    }

    fn ok(&self, arguments: &[&str]) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_isolock"))
            .args(arguments)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", text(&output));
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn manifest(&self) -> serde_json::Value {
        let output = self.ok(&["ingest-pins"]);
        let start = output.find('{').expect("the report contains a manifest");
        let end = output.rfind('}').expect("the manifest is closed");
        serde_json::from_str(&output[start..=end]).expect("the manifest is valid JSON")
    }
}

#[test]
fn a_cargo_git_pin_keeps_the_filename_and_commit_ingest_requires() {
    let project = GitProject::new();
    project.ok(&["plan"]);
    let manifest = project.manifest();
    let records = manifest["artifacts"].as_array().unwrap();
    assert_eq!(records.len(), 1, "one git dependency: {records:?}");
    let record = &records[0];
    assert_eq!(record["registry"], "cargo");
    // The three rules `ingest` enforces on a git pin: derived filename, source equal to
    // the repository, and a full commit rather than a tag or branch.
    assert_eq!(record["filename"], "gitdep-git.tar");
    assert_eq!(record["git"]["repository"], record["source"]);
    assert_eq!(record["git"]["commit"], project.commit);
    assert_eq!(record["git"]["revision"], project.commit);
}

#[test]
fn a_derived_git_pin_is_accepted_by_ingest() {
    let project = GitProject::new();
    project.ok(&["plan"]);
    let manifest = project.manifest();
    fs::write(
        project.root().join("isolock.ingest.json"),
        format!("{manifest:#}\n"),
    )
    .unwrap();
    // `ingest` reads a git pin by re-exporting the commit, so the directory only has to
    // exist; the digest it checks is the one the export produces.
    fs::create_dir_all(project.root().join("originals")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_isolock"))
        .args(["ingest", "--artifacts", "originals"])
        .current_dir(project.root())
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", text(&output));
    assert!(
        text(&output).contains("Verified 1 reviewed artifact(s)"),
        "{}",
        text(&output)
    );
}

#[test]
fn a_project_with_no_locked_plan_is_told_to_plan() {
    let project = Project::new();
    let output = project.run(&["ingest-pins"]);
    assert!(!output.status.success(), "{}", text(&output));
    let text = text(&output);
    assert!(
        text.contains("no locked profile plan") || text.contains("run isolock plan"),
        "{text}"
    );
}

/// The two records a real Rust project could not derive before these fixes existed.
const CRATE_BYTES: &[u8] = b"crate bytes for the ingestion pin fixture\n";

/// A standalone Rust profile with one crates.io registry dependency, no git pins.
///
/// `source` in a planned registry artifact is the registry *identity*
/// (`registry+https://github.com/rust-lang/crates.io-index`), which is correct for the
/// plan and useless as a download URL. Deriving the manifest from it failed the `ingest`
/// contract on the first crate — so no Rust project could publish at all.
fn registry_configuration(root: &Path, digest: &Sha256Digest) -> String {
    [
        "schema-version = 1".to_owned(),
        "[storage]".to_owned(),
        "cas-dir = \".isolock/cas\"".to_owned(),
        "[profiles.rust]".to_owned(),
        "provider = \"standalone\"".to_owned(),
        "platforms = [\"linux-64\"]".to_owned(),
        "cargo-lock = \"Cargo.lock\"".to_owned(),
        "[profiles.rust.cargo]".to_owned(),
        "cargo-version = \"1.88.0\"".to_owned(),
        "target = \"x86_64-unknown-linux-gnu\"".to_owned(),
        "all-features = true".to_owned(),
        "[profiles.rust.platform-tools.linux-64.seeds.isolock]".to_owned(),
        "version = \"0.1.0\"".to_owned(),
        "platform = \"linux-64\"".to_owned(),
        format!("digest = \"{}\"", digest.as_str()),
        "filename = \"seed.tar\"".to_owned(),
        format!("source = \"file://{}/seed.tar\"", root.display()),
        "format = \"raw\"".to_owned(),
        String::new(),
    ]
    .join("\n")
}

struct RegistryProject {
    temp: TempDir,
}

impl RegistryProject {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let checksum = Sha256Digest::from_bytes(CRATE_BYTES);
        fs::write(
            root.join("Cargo.lock"),
            format!(
                "version = 4\n\n[[package]]\nname = \"demo\"\nversion = \"1.0.0\"\n\
                 source = \"registry+https://github.com/rust-lang/crates.io-index\"\n\
                 checksum = \"{}\"\n",
                checksum.as_str()
            ),
        )
        .unwrap();
        fs::create_dir_all(root.join(".isolock")).unwrap();
        fs::write(
            root.join("isolock.toml"),
            registry_configuration(root, &Sha256Digest::from_bytes(SEED)),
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

    fn manifest(&self) -> serde_json::Value {
        let output = self.run(&["ingest-pins"]);
        assert!(output.status.success(), "{}", text(&output));
        let printed = text(&output);
        let start = printed.find('{').expect("the report contains a manifest");
        let end = printed.rfind('}').expect("the manifest is closed");
        serde_json::from_str(&printed[start..=end]).expect("the manifest is valid JSON")
    }
}

#[test]
fn a_registry_cargo_pin_names_a_download_url_not_the_registry_index() {
    let project = RegistryProject::new();
    let output = project.run(&["plan"]);
    assert!(output.status.success(), "{}", text(&output));
    let manifest = project.manifest();
    let record = &manifest["artifacts"][0];
    assert_eq!(record["registry"], "cargo");
    assert_eq!(record["filename"], "demo-1.0.0.crate");
    let source = record["source"].as_str().unwrap();
    // The registry index is not a download URL; emitting it made every Rust profile
    // fail derivation, because `ingest` requires a public https URL here.
    assert!(
        !source.contains("crates.io-index"),
        "the registry index is not a download URL: {source}"
    );
    assert_eq!(
        "https://static.crates.io/crates/demo/demo-1.0.0.crate",
        source
    );
    // The digest still comes from the lockfile, unchanged by the URL rewrite.
    assert_eq!(
        record["sha256"],
        Sha256Digest::from_bytes(CRATE_BYTES).as_str()
    );
}

#[test]
fn a_derived_registry_pin_is_accepted_by_ingest() {
    let project = RegistryProject::new();
    assert!(project.run(&["plan"]).status.success());
    let manifest = project.manifest();
    fs::write(
        project.root().join("isolock.ingest.json"),
        format!("{manifest:#}\n"),
    )
    .unwrap();
    let originals = project.root().join("originals");
    fs::create_dir_all(&originals).unwrap();
    fs::write(originals.join("demo-1.0.0.crate"), CRATE_BYTES).unwrap();
    let output = project.run(&["ingest", "--artifacts", "originals"]);
    assert!(
        output.status.success(),
        "ingest must accept the derived registry pin: {}",
        text(&output)
    );
}

/// The two seeds a Pixi profile needs: the CLI itself and Pixi, which runs Conda.
fn pixi_seeds(digest: &str) -> String {
    format!(
        "[profiles.default.platform-tools.linux-64.seeds.isolock]\n\
         version = \"0.1.0\"\n\
         platform = \"linux-64\"\n\
         digest = \"{digest}\"\n\
         filename = \"seed.tar\"\n\
         source = \"https://example.invalid/seed.tar\"\n\
         format = \"raw\"\n\
         [profiles.default.platform-tools.linux-64.seeds.pixi]\n\
         version = \"0.84.2\"\n\
         platform = \"linux-64\"\n\
         digest = \"{digest}\"\n\
         filename = \"pixi.tar.gz\"\n\
         source = \"https://example.invalid/pixi.tar.gz\"\n\
         format = \"tar-gz\"\n\
         entry = \"pixi\"\n"
    )
}

/// Conda-forge names that begin with an underscore must survive review.
///
/// Every Linux solve pulls `_openmp_mutex` and `_libgcc_mutex`. The package-name rule
/// required an alphanumeric first byte, so `--registry conda` on a real conda-forge
/// environment failed on the first package, and with it the whole profile.
#[test]
fn a_conda_package_whose_name_begins_with_an_underscore_is_pinned() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let bytes = b"underscore conda package bytes\n";
    let digest = Sha256Digest::from_bytes(bytes);
    let seed_digest = Sha256Digest::from_bytes(SEED).as_str().to_owned();
    let seed_digest = seed_digest.as_str();
    let url = "https://conda.anaconda.org/conda-forge/linux-64/_openmp_mutex-4.5-20_gnu.conda";
    let lock = [
        "version: 7".to_owned(),
        "platforms:".to_owned(),
        "- name: linux-64".to_owned(),
        "environments:".to_owned(),
        "  default:".to_owned(),
        "    channels:".to_owned(),
        "    - url: https://conda.anaconda.org/conda-forge/".to_owned(),
        "    packages:".to_owned(),
        "      linux-64:".to_owned(),
        format!("      - conda: {url}"),
        "packages:".to_owned(),
        format!("- conda: {url}"),
        "  build_number: 20".to_owned(),
        format!("  sha256: {}", digest.as_str()),
        "  depends: []".to_owned(),
        "  license: BSD-3-Clause".to_owned(),
        String::new(),
    ]
    .join("\n");
    fs::write(root.join("pixi.lock"), lock).unwrap();
    fs::create_dir_all(root.join(".isolock")).unwrap();
    fs::write(
        root.join("isolock.toml"),
        [
            "schema-version = 1".to_owned(),
            "[storage]".to_owned(),
            "cas-dir = \".isolock/cas\"".to_owned(),
            "[profiles.default]".to_owned(),
            "provider = \"pixi\"".to_owned(),
            "platforms = [\"linux-64\"]".to_owned(),
            "environment = \"default\"".to_owned(),
            "pixi-lock = \"pixi.lock\"".to_owned(),
            "pixi-manifest = \"pixi.toml\"".to_owned(),
            // A Pixi profile runs from Conda, so it needs both seeds: the CLI and Pixi.
            pixi_seeds(seed_digest),
        ]
        .join("\n"),
    )
    .unwrap();
    fs::write(root.join("pixi.toml"), "[workspace]\nname = \"demo\"\n").unwrap();

    let plan = Command::new(env!("CARGO_BIN_EXE_isolock"))
        .arg("plan")
        .current_dir(root)
        .output()
        .unwrap();
    assert!(plan.status.success(), "{}", text(&plan));
    let output = Command::new(env!("CARGO_BIN_EXE_isolock"))
        .args(["ingest-pins", "--registry", "conda"])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "a leading underscore is a legitimate conda name: {}",
        text(&output)
    );
    assert!(text(&output).contains("_openmp_mutex"), "{}", text(&output));
}

#[test]
fn a_redirected_manifest_is_the_whole_stdout() {
    let project = Project::new();
    project.ok(&["plan"]);
    let output = project.run(&["ingest-pins", "--manifest-only"]);
    assert!(output.status.success(), "{}", text(&output));
    // The point of the mode: a reader who redirects gets a file, and the file is a manifest.
    // Anything printed above the first brace would survive the redirect and break the parse,
    // which is exactly what an operator cannot see happening.
    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str::<serde_json::Value>(&stdout).expect("stdout is the manifest alone");
    assert_eq!(
        stdout.chars().next(),
        Some('{'),
        "stdout must open with the manifest, not with a report"
    );
}

#[test]
fn a_redirected_manifest_moves_the_explanation_to_stderr() {
    let project = Project::new();
    project.ok(&["plan"]);
    let output = project.run(&["ingest-pins", "--manifest-only"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    // Moving the prose rather than deleting it: what it says about the next step is the part
    // a person needs, so only the destination changes.
    assert!(stderr.contains("record(s)"), "{stderr}");
    assert!(stderr.contains("review every record"), "{stderr}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!stdout.contains("record(s)"), "{stdout}");
}

#[test]
fn a_redirected_manifest_omitting_a_local_seed_still_parses() {
    let project = Project::new();
    project.ok(&["plan"]);
    let output = project.run(&["ingest-pins", "--manifest-only"]);
    // The skipped-seed note is the longest piece of prose the command writes, and it is the
    // one most likely to be appended after the JSON rather than before it.
    let stdout = String::from_utf8_lossy(&output.stdout);
    let manifest: serde_json::Value =
        serde_json::from_str(&stdout).expect("stdout is the manifest alone");
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.contains("Not importable and therefore not pinned") {
        assert!(
            !stdout.contains("Not importable"),
            "the omission note reached the manifest"
        );
    }
    assert!(manifest["artifacts"].is_array(), "{manifest}");
}

#[test]
fn a_refused_manifest_only_run_prints_nothing_to_stdout() {
    let project = Project::new();
    project.ok(&["plan"]);
    let output = project.run(&["ingest-pins", "--manifest-only", "--registry", "bogus"]);
    assert!(!output.status.success(), "an unknown registry is refused");
    // A redirect that fails must leave an empty file rather than half a manifest, or the next
    // step reads a truncated one and reports the truncation instead of the real cause.
    assert!(
        output.stdout.is_empty(),
        "refused run wrote to stdout: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}
