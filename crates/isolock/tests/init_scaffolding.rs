//! `isolock init` scaffolds a valid project whose pins are real and whose gaps are honest.
//!
//! The point of these tests is that scaffolding must not fabricate a pin. A digest names
//! bytes a reviewer holds, so a generated one would be a placeholder, and ISO-32 exists so
//! that placeholders cannot pass the gates. The journey below fills only the reviewed
//! fields and never edits structural configuration.
#![allow(clippy::unwrap_used, clippy::expect_used)] // Fixtures fail fast on invalid setup.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

const PLATFORM: &str = "linux-64";

struct Project {
    temp: TempDir,
    root: PathBuf,
    /// A stripped copy of the binary. `init` pins the executable that runs it, and a
    /// debug build exceeds the reviewed-ingest size limit, so the journey needs an
    /// executable whose bytes can actually be ingested, as a release build's can.
    executable: PathBuf,
}

impl Project {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        fs::create_dir(&root).unwrap();
        let executable = temp.path().join("isolock");
        fs::copy(env!("CARGO_BIN_EXE_isolock"), &executable).unwrap();
        let stripped = Command::new("strip")
            .args(["--strip-unneeded"])
            .arg(&executable)
            .status()
            .unwrap();
        assert!(stripped.success(), "cannot strip the fixture binary");
        Self {
            temp,
            root,
            executable,
        }
    }

    /// Runs the binary under test from the project directory.
    fn run(&self, arguments: &[&str]) -> Output {
        Command::new(&self.executable)
            .args(arguments)
            .current_dir(&self.root)
            .env("HOME", self.temp.path().join("home"))
            .env("XDG_CONFIG_HOME", self.temp.path().join("config"))
            .output()
            .unwrap()
    }

    fn success(&self, arguments: &[&str]) -> Output {
        let output = self.run(arguments);
        assert!(
            output.status.success(),
            "command {arguments:?} failed: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        output
    }
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// Writes a reviewed manifest pinning this binary, the bytes a project always has.
fn pin_the_seed(project: &Project) -> PathBuf {
    let originals = project.root.join("originals");
    fs::create_dir_all(&originals).unwrap();
    let executable = &project.executable;
    let name = "isolock-seed";
    let bytes = fs::read(executable).unwrap();
    fs::write(originals.join(name), &bytes).unwrap();
    let digest = isolock_cas::Sha256Digest::from_bytes(&bytes);
    let manifest = format!(
        "{{\n  \"schema-version\": 1,\n  \"artifacts\": [\n    {{\n      \"registry\": \"generic\",\n      \"name\": \"isolock\",\n      \"version\": \"0.1.0\",\n      \"sha256\": \"{}\",\n      \"filename\": \"{name}\",\n      \"source\": \"https://example.test/isolock\"\n    }}\n  ]\n}}\n",
        digest.as_str()
    );
    fs::write(project.root.join("isolock.ingest.json"), manifest).unwrap();
    originals
}

/// The documented path: a source another machine can fetch from.
///
/// `init` cannot know one, so it writes no seed pin at all without it -- and a profile with no
/// seed pin is one that cannot restore. Every test that exercises the loop therefore states a
/// source, exactly as an operator following the docs would.
const SEED_SOURCE: &str = "https://example.test/isolock";

fn init(project: &Project) {
    project.success(&[
        "init",
        "--profile",
        "dev",
        "--platform",
        PLATFORM,
        "--seed-source",
        SEED_SOURCE,
    ]);
}

#[test]
fn init_writes_a_configuration_that_validates_and_refuses_to_overwrite() {
    let project = Project::new();
    init(&project);
    assert!(project.root.join("isolock.toml").is_file());
    assert!(project.root.join("isolock.ingest.json").is_file());

    // AC #2: the generated configuration validates immediately.
    let check = project.success(&["config", "check"]);
    assert!(
        text(&check).contains("Configuration is valid (schema 1)."),
        "{}",
        text(&check)
    );

    // AC #1: a second run refuses rather than replacing reviewed files.
    let again = project.run(&[
        "init",
        "--profile",
        "dev",
        "--platform",
        PLATFORM,
        "--seed-source",
        SEED_SOURCE,
    ]);
    assert!(!again.status.success(), "{again:?}");
    let refusal = text(&again);
    assert!(refusal.contains("refusing to overwrite"), "{refusal}");
    assert!(refusal.contains("isolock.toml"), "{refusal}");
    assert!(
        refusal.contains("--force"),
        "the remedy must be named: {refusal}"
    );

    // The explicit flag replaces them.
    project.success(&[
        "init",
        "--profile",
        "dev",
        "--platform",
        PLATFORM,
        "--seed-source",
        SEED_SOURCE,
        "--force",
    ]);
}

/// AC #3: no digest, version, or source is fabricated.
#[test]
fn init_generates_no_placeholder_pins() {
    let project = Project::new();
    init(&project);
    let configuration = fs::read_to_string(project.root.join("isolock.toml")).unwrap();
    assert!(
        !configuration.contains("0000000000000000000000000000000000000000000000000000000000000000"),
        "a placeholder digest was generated:\n{configuration}"
    );
    // The one digest present is computed over the running binary, which really is on disk.
    // That is the `isolock` binary the child process pins, not this test harness.
    let seed = configuration
        .split("digest = \"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("the seed digest");
    let expected = isolock_cas::Sha256Digest::from_bytes(&fs::read(&project.executable).unwrap());
    assert_eq!(
        seed,
        expected.as_str(),
        "the generated digest must describe real bytes"
    );

    // The manifest names exactly one artifact: the running executable, whose digest is
    // the same value the configuration seeds from. Anything else would be invented.
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(project.root.join("isolock.ingest.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["schema-version"], 1);
    let artifacts = manifest["artifacts"].as_array().unwrap();
    assert_eq!(
        artifacts.len(),
        1,
        "exactly the one artifact init can state"
    );
    let seed_record = &artifacts[0];
    assert_eq!(seed_record["name"], "isolock");
    assert_eq!(seed_record["sha256"].as_str(), Some(seed));
    assert_eq!(
        seed_record["sha256"].as_str(),
        Some(expected.as_str()),
        "the manifest digest must describe the same real bytes as the configuration"
    );
    assert_eq!(
        seed_record["filename"].as_str(),
        project.executable.file_name().and_then(|n| n.to_str())
    );
}

/// AC #5: fill only the reviewed fields, then plan, ingest, and sync.
#[test]
fn a_scaffolded_project_completes_plan_ingest_and_sync() {
    let project = Project::new();
    init(&project);
    let originals = pin_the_seed(&project);

    project.success(&[
        "ingest",
        "--manifest",
        "isolock.ingest.json",
        "--artifacts",
        originals.to_str().unwrap(),
    ]);
    project.success(&["plan", "--profile", "dev", "--platform", PLATFORM]);
    // `--offline` reads the CAS directly, so a locally reviewed project needs no remote.
    let sync = project.success(&[
        "sync",
        "--profile",
        "dev",
        "--platform",
        PLATFORM,
        "--offline",
    ]);
    assert!(text(&sync).contains("ready"), "{}", text(&sync));

    // The scaffolded configuration was never hand-edited to make this work.
    let configuration = fs::read_to_string(project.root.join("isolock.toml")).unwrap();
    assert!(configuration.contains("[profiles.dev]"));
}

/// AC #2's second half: an unpopulated project fails only for the missing artifact.
#[test]
fn an_unpopulated_project_plans_and_reports_only_the_missing_artifact() {
    let project = Project::new();
    init(&project);

    let plan = project.success(&["plan", "--profile", "dev", "--platform", PLATFORM]);
    let report = text(&plan);
    assert!(
        report.contains("are not yet in CAS"),
        "plan must fail for the honest reason: {report}"
    );
    assert!(
        !report.contains("invalid") && !report.contains("requires"),
        "plan hit a structural error instead: {report}"
    );
}

/// M-11's exit criterion: the loop runs without hand-editing a generated file.
///
/// `init` writes both reviewed files, and `ingest` reads the manifest it wrote. The only
/// manual step left is supplying the bytes, which is what `--artifacts` names.
#[test]
fn init_then_ingest_needs_no_hand_edited_manifest() {
    let project = Project::new();
    init(&project);
    let originals = project.root.join("originals");
    fs::create_dir_all(&originals).unwrap();
    // The bytes `init` pinned are this executable's; the artifact directory holds them
    // under the filename the generated manifest names.
    fs::copy(&project.executable, originals.join("isolock")).unwrap();

    let output = project.run(&["ingest", "--artifacts", "originals"]);
    assert!(
        output.status.success(),
        "ingest must accept the manifest init wrote: {}",
        text(&output)
    );
    assert!(
        text(&output).contains("Verified 1 reviewed artifact(s)"),
        "{}",
        text(&output)
    );
}

/// AC: `init` says so when the executable it pins cannot be ingested.
///
/// The fixture strips the binary for the same reason this warning exists, so the warning
/// has to be exercised against a copy that is demonstrably too large. The assertion is
/// about the size the warning quotes, not a fixed string, because a debug binary's size
/// depends on the toolchain.
#[test]
fn init_warns_when_the_executable_it_pins_is_too_large_to_ingest() {
    let project = Project::new();
    // Pad the executable past the acquisition ceiling. Appending keeps it executable
    // and changes its digest, which is exactly the situation a debug build creates.
    let padded = project.temp.path().join("padded-isolock");
    fs::copy(&project.executable, &padded).unwrap();
    // Extended sparsely: the ceiling is 512 MiB, and writing that many bytes to prove a
    // size check would cost more than the check. `init` hashes the file, which reads it
    // once, but nothing needs a real 512 MiB of content.
    let file = fs::OpenOptions::new().write(true).open(&padded).unwrap();
    file.set_len(isolock_core::MAX_ORIGINAL_BYTES + 1).unwrap();
    drop(file);
    let size = fs::metadata(&padded).unwrap().len();
    assert!(
        size > isolock_core::MAX_ORIGINAL_BYTES,
        "the fixture must exceed the ceiling"
    );

    let output = std::process::Command::new(&padded)
        .args(["init", "--profile", "dev", "--platform", PLATFORM])
        .current_dir(&project.root)
        .env("HOME", project.temp.path().join("home"))
        .env("XDG_CONFIG_HOME", project.temp.path().join("config"))
        .output()
        .unwrap();
    let printed = text(&output);
    assert!(
        printed.contains("above the 512.0 MiB ingest ceiling"),
        "a pin the next step must refuse has to be named now: {printed}"
    );
    // The warning quotes the real size, so a reader can tell how far over it is.
    let mib = format!(
        "{}.{} MiB",
        size / (1024 * 1024),
        (size * 10 / (1024 * 1024)) % 10
    );
    assert!(
        printed.contains(&mib),
        "the warning quotes the executable's size ({mib}): {printed}"
    );
    assert!(
        printed.contains("release build"),
        "the warning names the remedy: {printed}"
    );
}

/// The acquisition refusal must describe the limit that actually exists.
///
/// This message once said Git sharded publication was not implemented, which stopped being
/// true when publication learned to split an artifact into parts. The refusal is about
/// holding one verified download, and it has to say that rather than name a missing feature.
#[test]
fn the_acquisition_limit_names_acquisition_not_publication() {
    let project = Project::new();
    // `init` first: it refuses to replace a manifest that already exists.
    project.success(&[
        "init",
        "--profile",
        "dev",
        "--platform",
        PLATFORM,
        "--seed-source",
        SEED_SOURCE,
    ]);
    let originals = project.root.join("originals");
    fs::create_dir_all(&originals).unwrap();
    // An original above the ceiling, created sparsely. Acquisition refuses on its metadata
    // before it reads a byte, so the pinned digest is never compared; a placeholder keeps
    // this test about the ceiling instead of about hashing 512 MiB.
    let path = originals.join("big.bin");
    let file = fs::File::create(&path).unwrap();
    file.set_len(isolock_core::MAX_ORIGINAL_BYTES + 1).unwrap();
    drop(file);
    let digest = isolock_cas::Sha256Digest::from_bytes(b"never verified: refused on size");
    fs::write(
        project.root.join("isolock.ingest.json"),
        format!(
            "{{\n  \"schema-version\": 1,\n  \"artifacts\": [\n    {{\n      \"registry\": \"generic\",\n      \"name\": \"big\",\n      \"version\": \"1\",\n      \"sha256\": \"{}\",\n      \"filename\": \"big.bin\",\n      \"source\": \"https://example.test/big.bin\"\n    }}\n  ]\n}}\n",
            digest.as_str()
        ),
    )
    .unwrap();
    let output = project.run(&[
        "ingest",
        "--manifest",
        "isolock.ingest.json",
        "--artifacts",
        "originals",
    ]);

    // A refusal is a failure, not a warning printed on a successful exit.
    assert!(
        !output.status.success(),
        "ingesting an oversized original must fail"
    );
    let message = text(&output);
    assert!(
        message.contains("ingest ceiling is 512.0 MiB"),
        "the limit is named: {message}"
    );
    assert!(
        !message.contains("not implemented"),
        "the refusal must not claim a shipped feature is missing: {message}"
    );
    assert!(
        message.contains("split into parts"),
        "the refusal says what publication can do with the bytes: {message}"
    );
    // The file is one byte over the ceiling, so a rounded size would print the same number
    // twice: "up to 512.0 MiB; this one is 512.0 MiB" tells the operator nothing.
    assert!(
        message.contains("(536870913 bytes)"),
        "the offending size is exact, so it cannot equal the ceiling it exceeds: {message}"
    );
}

/// The generated configuration must pass this repository's own lint gate.
///
/// `init` wrote a two-line comment into `isolock.toml`, and `.alint.yml` forbids consecutive
/// comment lines in any `*.toml`. A generated file that fails `tools quality all` the moment
/// it is committed is a scaffold that hands the operator a broken first commit.
#[test]
fn the_generated_configuration_has_no_consecutive_comment_lines() {
    let project = Project::new();
    init(&project);
    let configuration = fs::read_to_string(project.root.join("isolock.toml")).unwrap();
    let lines: Vec<&str> = configuration.lines().collect();
    for (index, window) in lines.windows(2).enumerate() {
        let first = window[0].trim_start();
        let second = window[1].trim_start();
        let comment = |line: &str| line.starts_with('#') || line.starts_with(';');
        assert!(
            !(comment(first) && comment(second)),
            "lines {} and {} are consecutive comments, which .alint.yml forbids in *.toml:\n{}",
            index + 1,
            index + 2,
            configuration
        );
    }
}

/// The documented loop's first two verbs must compose.
///
/// `init` pins the executable it was run from, which lives outside the scaffolded project,
/// and `ingest` addresses every pin by basename inside one directory. Left unsaid, the loop
/// fails at its second verb on a path the operator never chose -- so `init` has to name the
/// directory, and `ingest` has to name the path it searched when it fails.
#[test]
fn init_names_the_directory_ingest_must_be_pointed_at() {
    let project = Project::new();
    let banner = text(
        &project
            .success(&[
                "init",
                "--profile",
                "dev",
                "--platform",
                PLATFORM,
                "--seed-source",
                SEED_SOURCE,
            ])
            .to_owned(),
    );
    assert!(
        banner.contains("--artifacts"),
        "init must name the flag that completes the loop: {banner}"
    );
    // The manifest states a portable address on purpose; the banner states where the bytes
    // actually are. Those are two different facts and only the second can tell an operator
    // which directory to stage.
    let directory = Path::new(project.executable.to_str().unwrap())
        .parent()
        .unwrap();
    assert!(
        banner.contains(&directory.display().to_string()),
        "the banner must name {directory:?} itself, not a guess: {banner}"
    );
}

/// AC #3: a scaffold never describes the machine that generated it.
///
/// The digest `init` writes is computed over the running binary, so it is truthful anywhere.
/// The *source* is a claim about where a second machine fetches those bytes, and this machine's
/// filesystem is the one place that definitely is not portable. A `file://` locator therefore
/// must never reach a generated file, in either mode.
#[test]
fn init_never_writes_a_file_url() {
    // Mode 1: no source supplied. Nothing may be pinned at all.
    let bare = Project::new();
    bare.success(&["init", "--profile", "dev", "--platform", PLATFORM]);
    let config = fs::read_to_string(bare.root.join("isolock.toml")).unwrap();
    assert!(
        !config.contains("file://"),
        "a scaffold must not carry this machine's filesystem:\n{config}"
    );
    assert!(
        !config.contains("\nsource = "),
        "no uncommented source line may be written without a supplied address:\n{config}"
    );
    assert!(
        !bare.root.join("isolock.ingest.json").exists(),
        "an empty manifest is rejected by ingest, so none is written"
    );
    // The digest is still stated, commented, because it is a real fact about these bytes.
    assert!(
        config.contains("digest = \""),
        "the digest of the running binary is truthful and worth showing:\n{config}"
    );

    // Mode 2: a source supplied. It must be the supplied one, not the local path.
    let supplied = Project::new();
    supplied.success(&[
        "init",
        "--profile",
        "dev",
        "--platform",
        PLATFORM,
        "--seed-source",
        SEED_SOURCE,
    ]);
    let config = fs::read_to_string(supplied.root.join("isolock.toml")).unwrap();
    assert!(!config.contains("file://"), "{config}");
    assert!(
        config.contains(&format!("source = \"{SEED_SOURCE}\"")),
        "{config}"
    );
    let manifest = fs::read_to_string(supplied.root.join("isolock.ingest.json")).unwrap();
    assert!(!manifest.contains("file://"), "{manifest}");
    assert!(manifest.contains(SEED_SOURCE), "{manifest}");
}

/// A profile with no seed pin names the missing block rather than a provider rule.
#[test]
fn a_seed_less_scaffold_says_what_to_add() {
    let project = Project::new();
    project.success(&["init", "--profile", "dev", "--platform", PLATFORM]);
    let plan = project.run(&["plan", "--profile", "dev", "--platform", PLATFORM]);
    assert!(!plan.status.success(), "{plan:?}");
    let message = text(&plan);
    assert!(
        message.contains("seeds.isolock") && message.contains("derive-seeds"),
        "the failure must name the block to add and a way to derive it: {message}"
    );
}

/// The loop closes: init, plan, seed-manifest, ingest, sync.
///
/// This is the workflow the project documents, run in order. It is a transcript rather than
/// a unit test because each verb's output is the next verb's input, and that coupling is
/// exactly what broke.
#[test]
fn the_documented_loop_reaches_a_ready_profile() {
    let project = Project::new();
    let manifest_directory = {
        let banner = text(
            &project
                .success(&[
                    "init",
                    "--profile",
                    "dev",
                    "--platform",
                    PLATFORM,
                    "--seed-source",
                    SEED_SOURCE,
                ])
                .to_owned(),
        );
        assert!(banner.contains("--artifacts"), "{banner}");
        Path::new(project.executable.to_str().unwrap())
            .parent()
            .unwrap()
            .to_path_buf()
    };
    project.success(&["plan", "--profile", "dev", "--platform", PLATFORM]);
    project.success(&["seed-manifest", "--profile", "dev", "--platform", PLATFORM]);
    let ingested = project.success(&[
        "ingest",
        "--artifacts",
        &manifest_directory.display().to_string(),
    ]);
    assert!(
        text(&ingested).contains("Verified 1 reviewed artifact"),
        "{}",
        text(&ingested)
    );
    let synced = project.success(&["sync", "--profile", "dev", "--platform", PLATFORM]);
    assert!(
        text(&synced).contains("ready:"),
        "the loop did not reach a materialised profile: {}",
        text(&synced)
    );
}

/// A missing original names the path, so the failure is actionable.
#[test]
fn a_missing_original_names_the_directory_it_searched() {
    let project = Project::new();
    init(&project);
    let failed = project.run(&["ingest", "--artifacts", "."]);
    assert!(!failed.status.success(), "{failed:?}");
    let message = text(&failed);
    assert!(
        message.contains("--artifacts"),
        "the failure must name the remedy: {message}"
    );
    assert!(
        message.contains("isolock"),
        "the failure must name the artifact: {message}"
    );
}
