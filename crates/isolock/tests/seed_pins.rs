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

#[test]
#[allow(clippy::too_many_lines)] // One publication, one claim: the tree classifies itself.
fn a_published_generation_classifies_a_path_by_its_directory() {
    // The point of the split is that a reviewer can look at a storage tree and say
    // what a blob is without decoding a manifest, so the assertion is made against
    // a generation that was actually published rather than against the model.
    let project = Project::new();
    project.ok(&["ingest", "--artifacts", "originals"]);

    let remote = project.root().join("remote.git");
    let git = |arguments: &[&str]| {
        let output = Command::new("git")
            .args(arguments)
            .current_dir(project.root())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    };
    git(&["init", "--quiet", "--bare", remote.to_str().unwrap()]);
    git(&["init", "--quiet", "--initial-branch=main"]);
    git(&["config", "user.name", "channel test"]);
    git(&["config", "user.email", "channel@example.invalid"]);
    git(&["remote", "add", "origin", remote.to_str().unwrap()]);
    let config = project.root().join("isolock.toml");
    fs::write(
        &config,
        format!(
            "[storage]\nsource = \"{}\"\ntransport = \"git\"\n\n{}",
            remote.display(),
            fs::read_to_string(&config)
                .unwrap()
                .split_once("\n\n")
                .map(|(_, rest)| rest)
                .unwrap_or_default()
        ),
    )
    .unwrap();

    // Reviewed originals are published first, because a plan locks the payload
    // generation it observed; the profile publication then adds the export tree on
    // top of that same commit.
    project.ok(&["push", "--manifest", "isolock.ingest.json"]);
    project.ok(&["plan", "--profile", "default", "--platform", "linux-64"]);
    project.ok(&["push", "--profile", "default", "--platform", "linux-64"]);
    // Read the published generation from the remote, not from anything the
    // publisher left behind locally.
    git(&[
        "fetch",
        "--quiet",
        "--depth=1",
        "origin",
        "refs/heads/isolock/v1:refs/isolock/v1",
    ]);
    let listed = git(&["ls-tree", "-r", "--name-only", "refs/isolock/v1"]);
    let seed = Sha256Digest::from_bytes(BINARY);
    // The seed's bytes are addressable, exactly once. This fixture also ingests them as
    // a reviewed original, and the reviewed record is what put them in the generation, so
    // the reviewed tree is the name they keep: a digest has one published path, chosen by
    // whichever document published it, and the profile's use of those bytes as a seed does
    // not give them a second name.
    assert!(
        listed.contains(&format!("cas/{}", seed.sharded_path())),
        "{listed}"
    );
    assert_eq!(
        listed
            .lines()
            .filter(|path| path.ends_with(seed.sharded_path().as_str()))
            .count(),
        1,
        "one payload has one published name: {listed}"
    );
    // Every blob path in the generation is classified by its directory alone, with no
    // manifest consulted.
    let mut tools = 0;
    let mut artifacts = 0;
    for path in listed.lines().filter(|path| path.starts_with("cas/")) {
        let rest = path.strip_prefix("cas/").expect("checked above");
        let (channel, sharded) = match rest.strip_prefix("tools/") {
            Some(sharded) => ("tools", sharded),
            None => ("artifact", rest),
        };
        // A path is one of the two only if the remainder is exactly a sharded
        // digest, so no third kind can hide in the tree.
        let parts: Vec<_> = sharded.split('/').collect();
        assert_eq!(parts.len(), 4, "unclassifiable path: {path}");
        assert_eq!(parts[0], "sha256", "{path}");
        assert_eq!(parts[3].len(), 64, "{path}");
        assert!(
            parts[3].starts_with(&format!("{}{}", parts[1], parts[2])),
            "{path}"
        );
        if channel == "tools" {
            tools += 1;
        } else {
            artifacts += 1;
        }
    }
    // This fixture's profile is a plain one with nothing locked in the tools tree, so
    // every blob it publishes belongs to the reviewed tree and none is an executable.
    assert_eq!(tools, 0, "{listed}");
    assert!(artifacts >= 1, "{listed}");
}

/// A project that declares its seed beside the profile, which is the layout the
/// configuration in this repository shipped with until the derivation replaced it.
struct Seeded {
    temp: TempDir,
}

impl Seeded {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let digest = Sha256Digest::from_bytes(BINARY);
        fs::create_dir_all(temp.path().join("originals")).unwrap();
        fs::write(temp.path().join("originals/isolock"), BINARY).unwrap();
        // The comment is deliberate: the point of the edit is that a reviewer's prose
        // survives it, and a re-serializing writer would drop this line.
        fs::write(
            temp.path().join("isolock.toml"),
            format!(
                "[storage]\n\n\
                 # Reviewed by a person.\n\
                 [profiles.default]\n\
                 provider = \"standalone\"\n\
                 platforms = [\"linux-64\"]\n\n\
                 [profiles.default.seeds.isolock]\n\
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

    fn ok(&self, arguments: &[&str]) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_isolock"))
            .args(arguments)
            .current_dir(self.root())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn config(&self) -> String {
        fs::read_to_string(self.root().join("isolock.toml")).unwrap()
    }

    /// The project declared its seed beside the profile; the derivation moves it.
    fn ready(&self) {
        self.ok(&["ingest", "--artifacts", "originals"]);
        self.ok(&["plan", "--profile", "default", "--platform", "linux-64"]);
    }
}

#[test]
fn writing_replaces_a_profile_level_seed_instead_of_duplicating_the_key() {
    let project = Seeded::new();
    project.ready();
    let reported = project.ok(&[
        "seed-pins",
        "--profile",
        "default",
        "--platform",
        "linux-64",
        "--write",
    ]);
    let config = project.config();
    // `Profile::resolve` extends the profile's own seeds with the platform's, so a key
    // present in both places is a conflict. Exactly one declaration must survive.
    assert!(
        !config.contains("[profiles.default.seeds.isolock]"),
        "{config}"
    );
    assert!(
        config.contains("[profiles.default.platform-tools.linux-64.seeds.isolock]"),
        "{config}"
    );
    assert_eq!(config.matches("digest = ").count(), 1, "{config}");
    // The move is reported, not silent: the operator's file lost a header.
    assert!(reported.contains("Moved seeds.isolock"), "{reported}");
    let check = Command::new(env!("CARGO_BIN_EXE_isolock"))
        .args(["config", "check"])
        .current_dir(project.root())
        .output()
        .unwrap();
    assert!(check.status.success(), "{}", text(&check));
}

#[test]
fn writing_preserves_the_comments_a_reviewer_wrote() {
    let project = Seeded::new();
    project.ready();
    project.ok(&[
        "seed-pins",
        "--profile",
        "default",
        "--platform",
        "linux-64",
        "--write",
    ]);
    let config = project.config();
    // A re-serializing writer would have dropped this line, and the reviewer would have
    // no way to tell that the file they reviewed is not the file on disk.
    assert!(config.contains("# Reviewed by a person."), "{config}");
}

#[test]
fn writing_twice_leaves_one_block_and_a_loadable_file() {
    let project = Seeded::new();
    project.ready();
    let arguments = [
        "seed-pins",
        "--profile",
        "default",
        "--platform",
        "linux-64",
        "--write",
    ];
    project.ok(&arguments);
    let once = project.config();
    // Re-deriving is the ordinary case: a seed changes, the pins are regenerated.
    // Appending a second copy of the same header would make the file unparsable.
    project.ok(&arguments);
    assert_eq!(once, project.config());
    assert_eq!(
        project
            .config()
            .matches("[profiles.default.platform-tools.linux-64.seeds.isolock]")
            .count(),
        1,
        "{}",
        project.config()
    );
}

#[test]
fn the_move_is_neutral_for_the_locked_plan() {
    let project = Seeded::new();
    project.ready();
    let before = project.ok(&["plan", "--profile", "default", "--platform", "linux-64"]);
    project.ok(&[
        "seed-pins",
        "--profile",
        "default",
        "--platform",
        "linux-64",
        "--write",
    ]);
    // Moving a seed under `platform-tools` states where it is provisioned from; it does
    // not change which bytes the profile is seeded with, so the plan must still verify.
    let check = Command::new(env!("CARGO_BIN_EXE_isolock"))
        .args([
            "plan",
            "--profile",
            "default",
            "--platform",
            "linux-64",
            "--ci",
        ])
        .current_dir(project.root())
        .output()
        .unwrap();
    assert!(
        check.status.success(),
        "{}{}\nbefore: {before}",
        String::from_utf8_lossy(&check.stdout),
        String::from_utf8_lossy(&check.stderr)
    );
}
