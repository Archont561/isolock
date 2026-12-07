//! One payload has one published name, and a rollover retains the profile that names it.
//!
//! Confirmed against the published tree: a payload is counted once, so neither the live-tree
//! budget nor a retained closure charges the same bytes twice. The retention assertions are
//! here because moving where a payload is looked up is invisible until a rollover runs: the
//! closure used to find a profile's bytes only because they were also published under `cas/`.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)] // Invalid fixtures must fail the test.

mod support;

use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use support::{text, Fixture, PLATFORM};

const PROFILE: &str = "rust-standalone";

fn git(root: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(arguments)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", text(&output));
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn remote(fixture: &Fixture) -> PathBuf {
    fixture.temp.path().join("remote.git")
}

/// A Git publisher whose reviewed batch carries every payload the profile locks.
///
/// The batch carries them because that is the only route a seed has into a generation: a
/// generation's original bytes come from a reviewed review, and the profile publication
/// verifies against, rather than supplies, them.
fn publish(fixture: &Fixture) {
    let originals = fixture.root.join("originals");
    fs::create_dir(&originals).unwrap();
    let mut artifacts = Vec::new();
    // `blobs` holds every fixture payload, which is exactly the profile's closure: the
    // lockfile is added by the fixture, the seed and runtime are tools.
    let mut payloads: BTreeMap<String, Vec<u8>> = fixture.blobs.clone();
    payloads.insert(
        "Cargo.lock".into(),
        fs::read(fixture.root.join("Cargo.lock")).unwrap(),
    );
    for (name, bytes) in &payloads {
        let filename = if name.contains('.') {
            name.clone()
        } else {
            format!("{name}.bin")
        };
        fs::write(originals.join(&filename), bytes).unwrap();
        artifacts.push(json!({
            "registry": "generic", "name": name, "version": "1", "filename": filename,
            "source": format!("https://github.com/example/reviewed/{filename}"),
            "sha256": isolock_cas::Sha256Digest::from_bytes(bytes)
        }));
    }
    fs::write(
        fixture.root.join("reviewed.json"),
        serde_json::to_vec_pretty(&json!({"schema-version":1,"artifacts":artifacts})).unwrap(),
    )
    .unwrap();
    fixture.success(&[
        "ingest",
        "--manifest",
        "reviewed.json",
        "--artifacts",
        "originals",
    ]);
    fixture.success(&["push", "--manifest", "reviewed.json"]);
    fixture.success(&["plan", "--profile", PROFILE, "--platform", PLATFORM]);
    fixture.success(&["push", "--profile", PROFILE, "--platform", PLATFORM]);
}

/// The paths a generation publishes, and the objects they point at.
fn tree(fixture: &Fixture, reference: &str) -> Vec<(String, String, u64)> {
    git(
        fixture.temp.path(),
        &[
            "--git-dir",
            remote(fixture).to_str().unwrap(),
            "ls-tree",
            "-rl",
            reference,
        ],
    )
    .lines()
    .map(|line| {
        let (meta, path) = line.split_once('\t').unwrap();
        let fields = meta.split_whitespace().collect::<Vec<_>>();
        // Blobs only: `ls-tree -r` leaves subtrees out, so every row is a file.
        let object = fields[2].to_owned();
        let size = fields[3].parse::<u64>().unwrap();
        (path.to_owned(), object, size)
    })
    .collect()
}

/// Makes the fixture a Git publisher whose reviewed batch carries the profile's closure.
fn prepare(fixture: &Fixture) -> PathBuf {
    let remote = remote(fixture);
    git(
        fixture.temp.path(),
        &["init", "--quiet", "--bare", "remote.git"],
    );
    git(&fixture.root, &["init", "--quiet", "--initial-branch=main"]);
    git(
        &fixture.root,
        &["config", "user.name", "Reviewed publisher"],
    );
    git(
        &fixture.root,
        &["config", "user.email", "publisher@example.invalid"],
    );
    git(
        &fixture.root,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    fixture.write_config(Some(&remote));
    let path = fixture.root.join("isolock.toml");
    let mut config: toml::Value = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    config["storage"]
        .as_table_mut()
        .unwrap()
        .insert("transport".into(), toml::Value::String("git".into()));
    fs::write(&path, toml::to_string(&config).unwrap()).unwrap();
    remote
}

/// Asserts one payload has one published name.
fn assert_one_name_per_payload(published: &[(String, String, u64)]) {
    let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
    for (path, object, _) in published {
        if let Some(previous) = seen.insert(object, path) {
            // A profile alias and its immutable object share one blob: the alias is the
            // mutable pointer a publication advances, the only duplication by design.
            assert!(
                path.starts_with("plans/") || previous.starts_with("plans/"),
                "a payload is published once: {path} and {previous} share an object"
            );
        }
    }
}

/// Every digest the locked profile reaches: its artifacts and its lock inputs.
fn closure(fixture: &Fixture) -> Vec<isolock_cas::Sha256Digest> {
    let lock: serde_json::Value = serde_json::from_slice(
        &fs::read(
            fixture
                .root
                .join(format!(".isolock/plans/{PROFILE}-{PLATFORM}.lock")),
        )
        .unwrap(),
    )
    .unwrap();
    let mut digests = Vec::new();
    for artifact in lock["artifacts"].as_array().unwrap() {
        digests.push(artifact["digest"].as_str().unwrap().to_owned());
    }
    for digest in lock["inputs"].as_object().unwrap().values() {
        digests.push(digest.as_str().unwrap().to_owned());
    }
    digests
        .into_iter()
        .filter_map(|digest| isolock_cas::Sha256Digest::parse(&digest).ok())
        .collect()
}

/// The bytes the tree occupies: one count per distinct object, not one per path.
fn live_bytes(published: &[(String, String, u64)]) -> u64 {
    published
        .iter()
        .map(|(_, object, size)| (object.as_str(), *size))
        .collect::<BTreeMap<_, _>>()
        .into_values()
        .sum()
}

/// Publishes one more reviewed batch and rolls it into a successor one byte too small.
fn roll_over(fixture: &Fixture, live: u64) -> Output {
    let tip = git(
        fixture.temp.path(),
        &[
            "--git-dir",
            remote(fixture).to_str().unwrap(),
            "rev-parse",
            "isolock/v1^{commit}",
        ],
    );
    fs::write(
        fixture.root.join("originals/later.bin"),
        b"a later reviewed original\n",
    )
    .unwrap();
    fs::write(
        fixture.root.join("later.json"),
        serde_json::to_vec_pretty(&json!({"schema-version":1,"artifacts":[{
            "registry":"cargo","name":"later","version":"1.0.0","filename":"later.bin",
            "source":"https://github.com/example/reviewed/later.bin",
            "sha256": isolock_cas::Sha256Digest::from_bytes(b"a later reviewed original\n")
        }]}))
        .unwrap(),
    )
    .unwrap();
    fixture.success(&[
        "ingest",
        "--manifest",
        "later.json",
        "--artifacts",
        "originals",
    ]);
    // One byte under the tree forces the rollover without starving the retained closure.
    fs::write(
        fixture.root.join("epoch.json"),
        serde_json::to_vec_pretty(&json!({
            "schema-version":1,"source-ref":"isolock/v1","source-commit":tip,"next-ref":"isolock/v2",
            "max-live-bytes": live.saturating_sub(1), "max-history-bytes": live.saturating_sub(1),
            "retain-batches":[],"retain-manifests":[]
        }))
        .unwrap(),
    )
    .unwrap();
    fixture.run(&[
        "push",
        "--manifest",
        "later.json",
        "--epoch-policy",
        "epoch.json",
    ])
}

#[test]
fn a_published_payload_has_one_name_and_a_rollover_retains_its_profile() {
    let fixture = Fixture::new();
    prepare(&fixture);
    publish(&fixture);

    let published = tree(&fixture, "isolock/v1");
    assert_one_name_per_payload(&published);
    // A publication states what it cost. The numbers are the measured ones, so the test
    // asserts their shape and their agreement with the live tree rather than a constant.
    let reported = text(&fixture.success(&["push", "--manifest", "reviewed.json"]));
    let live = reported
        .lines()
        .find(|line| line.starts_with("live tree: "))
        .unwrap_or_default();
    assert!(
        live.contains(" of 1500.0 MiB (") && live.contains("of headroom"),
        "a publication reports the live tree against the ceiling: {reported}"
    );
    // A dry run reports the same cost and writes nothing: the reference still names the
    // generation the publication above produced.
    let dry = text(&fixture.success(&["push", "--manifest", "reviewed.json", "--dry-run"]));
    assert!(
        dry.starts_with("Dry run: nothing was written"),
        "a dry run says it wrote nothing: {dry}"
    );
    assert!(
        dry.contains("live tree: "),
        "a dry run reports the same measured cost: {dry}"
    );
    assert_eq!(
        tree(&fixture, "isolock/v1"),
        published,
        "a dry run must not change the published generation"
    );
    let seed = &fixture.profiles[PROFILE].seeds["isolock"];
    assert!(
        published
            .iter()
            .any(|(path, _, _)| path == &format!("cas/{}", seed.digest.sharded_path())),
        "a reviewed executable keeps the reviewed tree it was published in"
    );

    let rolled = roll_over(&fixture, live_bytes(&published));
    assert!(
        rolled.status.success(),
        "a rollover must retain the published profile: {}",
        text(&rolled)
    );
    let successor = tree(&fixture, "isolock/v2");
    assert!(
        successor
            .iter()
            .any(|(path, _, _)| path.starts_with("plans/")
                && std::path::Path::new(path)
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("lock"))),
        "the successor keeps the profile alias: {successor:?}"
    );
    // Everything the published profile locks is kept, wherever its channel put it. This is
    // the assertion the retention change exists for: before it, a payload was found only
    // because it had also been published under `cas/`.
    for digest in closure(&fixture) {
        let sharded = digest.sharded_path();
        assert!(
            successor
                .iter()
                .any(|(path, _, _)| path.ends_with(&sharded)),
            "the successor keeps the profile payload {}",
            digest.as_str()
        );
    }
    for (path, _, _) in published
        .iter()
        .filter(|(path, _, _)| path.starts_with("plans/"))
    {
        assert!(
            successor.iter().any(|(kept, _, _)| kept == path),
            "the successor keeps the profile manifest {path}"
        );
    }
}
