//! A publication states its budgets as measured numbers, and a refusal names the one it hit.
//!
//! The budgets already existed and already refused. What these tests pin is that the numbers
//! reach an operator: a successful publication reports the live tree against the ceiling, a
//! dry run reports the same measurement without writing, and a refusal says which reviewed
//! budget was exceeded, by how much, and what a successor would have to cover. Nothing here
//! asserts that the published content changed, because reporting a budget must not.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)] // Invalid fixtures must fail the test.

mod support;

use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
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

/// The published tree, as `(path, object, size)` rows.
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
        (
            path.to_owned(),
            fields[2].to_owned(),
            fields[3].parse::<u64>().unwrap(),
        )
    })
    .collect()
}

/// The distinct bytes the tree occupies: one charge per object, which is what the budget
/// counts, so a payload published twice would be charged once and a test asserting sizes
/// against this number would still be honest.
fn live_bytes(rows: &[(String, String, u64)]) -> u64 {
    let mut objects: BTreeMap<&str, u64> = BTreeMap::new();
    for (_, object, size) in rows {
        objects.insert(object, *size);
    }
    objects.values().sum()
}

/// A Git publisher whose reviewed batch carries the profile's whole closure.
fn prepare(fixture: &Fixture) {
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
    write_batch(fixture);
    fixture.success(&["push", "--manifest", "reviewed.json"]);
    fixture.success(&["plan", "--profile", PROFILE, "--platform", PLATFORM]);
}

/// Writes and ingests a manifest carrying every fixture payload the profile locks.
fn write_batch(fixture: &Fixture) {
    let originals = fixture.root.join("originals");
    fs::create_dir(&originals).unwrap();
    let mut artifacts = Vec::new();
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
}

/// The line reporting the live tree, or the whole output when there is none.
fn live_line(output: &str) -> &str {
    output
        .lines()
        .find(|line| line.starts_with("live tree: "))
        .unwrap_or_else(|| panic!("no live tree reported in: {output}"))
}

#[test]
fn a_publication_reports_the_live_tree_against_the_ceiling() {
    let fixture = Fixture::new();
    prepare(&fixture);
    let published = fixture.success_text(&["push", "--profile", PROFILE, "--platform", PLATFORM]);

    let line = live_line(&published);
    assert!(
        line.contains(" of 1500.0 MiB ("),
        "the ceiling is stated with the measurement: {published}"
    );
    // The same tree, counted the same way, so the reported size is the tree's size and not a
    // second opinion about it.
    let rows = tree(&fixture, "isolock/v1");
    let measured = live_bytes(&rows);
    let headroom = 1500 * 1024 * 1024 - measured;
    let expected = format!("of 1500.0 MiB ({} of headroom)", human(headroom));
    assert!(
        line.ends_with(&expected),
        "the reported headroom must match the published tree ({measured} B): {published}"
    );
}

#[test]
fn a_dry_run_reports_the_same_cost_and_writes_nothing() {
    let fixture = Fixture::new();
    prepare(&fixture);
    let before = tree(&fixture, "isolock/v1");
    let rehearsed = fixture.success_text(&["push", "--manifest", "reviewed.json", "--dry-run"]);
    assert!(
        rehearsed.starts_with("Dry run: nothing was written"),
        "a dry run says it wrote nothing: {rehearsed}"
    );
    assert!(
        rehearsed.contains("within budget"),
        "a dry run says what a real publication would do: {rehearsed}"
    );
    // The rehearsal staged the batch, which is already published, so the numbers match the
    // tree that is there; the tree itself is untouched, which is the promise of the flag.
    assert_eq!(
        live_line(&rehearsed),
        format!(
            "live tree: {} of 1500.0 MiB ({} of headroom)",
            human(live_bytes(&before)),
            human(1500 * 1024 * 1024 - live_bytes(&before))
        ),
        "a dry run measures the tree a real publication would leave: {rehearsed}"
    );
    assert_eq!(
        tree(&fixture, "isolock/v1"),
        before,
        "a dry run must not change the published generation"
    );
}

#[test]
fn a_refused_rollover_names_the_budget_it_exceeded_and_by_how_much() {
    let fixture = Fixture::new();
    prepare(&fixture);
    fixture.success(&["push", "--profile", PROFILE, "--platform", PLATFORM]);
    let live = live_bytes(&tree(&fixture, "isolock/v1"));
    // A policy whose budgets cannot hold the closure it would have to retain.
    write_policy(&fixture, live / 2);
    review_later(&fixture);
    let refused = fixture.run(&[
        "push",
        "--manifest",
        "later.json",
        "--epoch-policy",
        "epoch.json",
    ]);

    assert!(
        !refused.status.success(),
        "a closure that cannot fit must be refused: {}",
        text(&refused)
    );
    let message = text(&refused);
    // Which budget, how far past it, and out of what: a refusal that says only "exceeds
    // budgets" leaves the operator guessing at all three.
    for claimed in [
        "retained closure exceeds reviewed epoch budgets",
        "reviewed live budget: ",
        " of ",
        "over by ",
    ] {
        assert!(
            message.contains(claimed),
            "the refusal must state {claimed:?}: {message}"
        );
    }
    // And the budget it names is the reviewed one, not an invented figure: half the tree the
    // fixture measured, which is what it wrote into the policy.
    assert!(
        message.contains(&format!(" of {} (over by ", human(live / 2))),
        "the refusal must name the budget it was measured against: {message}"
    );
    assert!(
        !reference_exists(&fixture, "isolock/v2"),
        "a refused rollover must not start a successor generation"
    );
}

/// Writes a source-pinned policy whose two budgets are `budget`.
fn write_policy(fixture: &Fixture, budget: u64) {
    fs::write(
        fixture.root.join("epoch.json"),
        serde_json::to_vec_pretty(&json!({
            "schema-version":1,"source-ref":"isolock/v1","source-commit":tip(fixture),
            "next-ref":"isolock/v2",
            "max-live-bytes": budget, "max-history-bytes": budget,
            "retain-batches":[],"retain-manifests":[]
        }))
        .unwrap(),
    )
    .unwrap();
}

/// Ingests one more reviewed original, so a rollover has something to append.
fn review_later(fixture: &Fixture) {
    const BYTES: &[u8] = b"a later reviewed original\n";
    fs::write(fixture.root.join("originals/later.bin"), BYTES).unwrap();
    fs::write(
        fixture.root.join("later.json"),
        serde_json::to_vec_pretty(&json!({"schema-version":1,"artifacts":[{
            "registry":"generic","name":"later","version":"1.0.0","filename":"later.bin",
            "source":"https://github.com/example/reviewed/later.bin",
            "sha256": isolock_cas::Sha256Digest::from_bytes(BYTES)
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
}

/// Whether a storage reference exists on the remote.
fn reference_exists(fixture: &Fixture, reference: &str) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(fixture.temp.path())
        .args(["--git-dir", remote(fixture).to_str().unwrap()])
        .args(["rev-parse", "--verify", "--quiet", reference])
        .output()
        .unwrap()
        .status
        .success()
}

fn tip(fixture: &Fixture) -> String {
    git(
        fixture.temp.path(),
        &[
            "--git-dir",
            remote(fixture).to_str().unwrap(),
            "rev-parse",
            "isolock/v1",
        ],
    )
}

/// Formats bytes the way the report does.
///
/// The test repeats the unit rule rather than importing it, so it checks what an operator
/// reads: a size is only comparable once both sides agree on the unit it was written in.
fn human(count: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    if count >= MIB {
        let tenths = count.saturating_mul(10) / MIB;
        format!("{}.{} MiB", tenths / 10, tenths % 10)
    } else if count >= 1024 {
        format!("{:.1} KiB", count as f64 / 1024.0)
    } else {
        format!("{count} B")
    }
}

/// The absolute ceiling, as a policy budget.
///
/// A policy may name exactly `MAX_TREE_BYTES`, because `validate` rejects only budgets
/// *greater* than it. That makes "never refuse on live" expressible today, and this test is
/// the evidence for the guide's claim that it needs no new policy surface.
const CEILING: u64 = 1500 * 1024 * 1024;

#[test]
fn a_reviewed_policy_may_budget_the_whole_ceiling() {
    let fixture = Fixture::new();
    prepare(&fixture);
    fixture.success(&["push", "--profile", PROFILE, "--platform", PLATFORM]);
    // Larger than any fixture, so the publication appends and proves the budget accepted.
    write_policy(&fixture, CEILING);
    review_later(&fixture);

    let published = fixture.success_text(&[
        "push",
        "--manifest",
        "later.json",
        "--epoch-policy",
        "epoch.json",
    ]);
    // The numbers come from ISO-54, so this also shows what a ceiling budget looks like in
    // an operator's output: measured against the ceiling it chose, not against a mystery.
    assert!(
        published.contains("reviewed live budget: "),
        "a policied publication reports its reviewed budget: {published}"
    );
    assert!(
        published.contains(&format!("of {}", human(CEILING))),
        "the reported budget is the ceiling the policy named: {published}"
    );
    assert!(
        !reference_exists(&fixture, "isolock/v2"),
        "budgets this large must append rather than roll over"
    );
}

#[test]
fn an_impossible_rollover_is_refused_before_the_closure_is_built() {
    let fixture = Fixture::new();
    prepare(&fixture);
    fixture.success(&["push", "--profile", PROFILE, "--platform", PLATFORM]);
    let tip = tip(&fixture);
    review_later(&fixture);

    // A live budget below the history budget. An orphan successor charges one set of objects
    // against both, so this policy can never produce a successor, and learning that must not
    // cost the closure build or the orphan index rewrite that a measurement would need.
    fs::write(
        fixture.root.join("epoch.json"),
        serde_json::to_vec_pretty(&json!({
            "schema-version":1,"source-ref":"isolock/v1","source-commit":tip,
            "next-ref":"isolock/v2",
            "max-live-bytes": 1024, "max-history-bytes": 8192,
            "retain-batches":[],"retain-manifests":[]
        }))
        .unwrap(),
    )
    .unwrap();
    let refused = fixture.run(&[
        "push",
        "--manifest",
        "later.json",
        "--epoch-policy",
        "epoch.json",
    ]);

    let message = text(&refused);
    assert!(
        !refused.status.success(),
        "an impossible rollover must be refused: {message}"
    );
    // The refusal explains the invariant rather than restating that a budget was exceeded,
    // because no measurement could have made this policy work.
    assert!(
        message.contains("cannot roll over")
            && message.contains(&human(1024))
            && message.contains(&human(8192)),
        "the refusal names both budgets and the invariant: {message}"
    );
    assert!(
        !reference_exists(&fixture, "isolock/v2"),
        "a refused rollover must not start a successor"
    );
    assert_eq!(
        tip_of(&fixture, "isolock/v1"),
        tip,
        "a refused rollover must leave the source generation untouched"
    );
}

/// The commit a reference names.
fn tip_of(fixture: &Fixture, reference: &str) -> String {
    git(
        fixture.temp.path(),
        &[
            "--git-dir",
            remote(fixture).to_str().unwrap(),
            "rev-parse",
            reference,
        ],
    )
}

/// A fixture rolled forward to the point where a policy is reviewed for a successor.
fn ready_for_rollover() -> Fixture {
    let fixture = Fixture::new();
    prepare(&fixture);
    fixture.success(&["push", "--profile", PROFILE, "--platform", PLATFORM]);
    fixture.success(&["push", "--manifest", "reviewed.json"]);
    review_later(&fixture);
    fixture
}

/// Whether a rollover under `budget` succeeds.
fn rollover_with(fixture: &Fixture, budget: u64) -> bool {
    write_policy(fixture, budget);
    fixture
        .run(&[
            "push",
            "--manifest",
            "later.json",
            "--epoch-policy",
            "epoch.json",
        ])
        .status
        .success()
}

#[test]
fn the_budget_is_decided_against_distinct_objects_not_paths() {
    // Everything here is measured on one fixture. Two fixtures never produce byte-identical
    // successors -- the fixture's temp path reaches a plan artifact, so sizes shift by a few
    // bytes -- and comparing across them made an earlier version of this test flaky.
    let fixture = ready_for_rollover();
    let deployed = live_bytes(&tree(&fixture, "isolock/v1"));
    let budget = deployed - 1;

    // The deployed tree cannot append under this budget, so the publication rolls over.
    assert!(
        rollover_with(&fixture, budget),
        "a budget one byte below the deployed tree must roll over"
    );

    // The successor published under that budget is now the measurement. If a budget counted
    // *paths*, this successor would have been refused: it names more bytes than the budget
    // allows. It was published, so paths are not what the budget bounded.
    let successor = tree(&fixture, "isolock/v2");
    let distinct = live_bytes(&successor);
    let per_path: u64 = successor.iter().map(|(_, _, size)| size).sum();
    assert!(
        per_path > budget,
        "the fixture must name more bytes than its budget ({}) for this to prove anything: \
         per-path {}. A shared object -- the profile alias and its plan -- is what makes the \
         two counts differ.",
        human(budget),
        human(per_path)
    );
    assert!(
        distinct <= budget,
        "the successor holds {} distinct bytes, which must fit the {} it was admitted under",
        human(distinct),
        human(budget)
    );
}

#[test]
fn a_refused_rollover_reports_the_budget_it_was_measured_against() {
    let fixture = ready_for_rollover();
    write_policy(&fixture, 8 * 1024);
    let message = text(&fixture.run(&[
        "push",
        "--manifest",
        "later.json",
        "--epoch-policy",
        "epoch.json",
    ]));
    assert!(
        message.contains("retained closure exceeds reviewed epoch budgets")
            && message.contains(&format!(" of {}", human(8 * 1024)))
            && message.contains("over by "),
        "the refusal names the budget and the shortfall: {message}"
    );
}

/// How many of `needle` git subprocesses one publication starts.
///
/// git records its own child processes, which is exactly the cost a rollover pays and the
/// one a test can pin. A `PATH` shim does not work here: the sealed runner only passes the
/// caller's environment on, and `PATH` is not in it.
fn subprocesses(fixture: &Fixture, needle: &str, arguments: &[&str]) -> usize {
    let trace = fixture.root.join("trace.json");
    let output = fixture
        .command(arguments)
        .env("GIT_TRACE2_EVENT", &trace)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", text(&output));
    fs::read_to_string(&trace)
        .unwrap_or_default()
        .matches(needle)
        .count()
}

#[test]
fn a_successor_is_staged_in_a_fixed_number_of_index_writes() {
    // The same batch is published twice: once as an append, which stages the batch and
    // nothing else, and once as a rollover, which additionally rebuilds the whole orphan
    // tree. Differencing the two isolates the cost of building the successor from the cost
    // of the publication that precedes it.
    let appending = ready_for_rollover();
    let deployed = live_bytes(&tree(&appending, "isolock/v1"));
    let append_writes = subprocesses(
        &appending,
        "update-index",
        &["push", "--manifest", "later.json"],
    );

    let rolling = ready_for_rollover();
    write_policy(&rolling, deployed - 1);
    let rollover_writes = subprocesses(
        &rolling,
        "update-index",
        &[
            "push",
            "--manifest",
            "later.json",
            "--epoch-policy",
            "epoch.json",
        ],
    );

    let retained = tree(&rolling, "isolock/v2").len();
    let successor_cost = rollover_writes.saturating_sub(append_writes);
    // Writing the successor used to cost one `update-index` per retained path -- sixty-nine
    // calls in total on this fixture, before the tree was written in one `--index-info`
    // pass. What must not come back is a cost that tracks the number of paths.
    assert!(
        successor_cost < retained,
        "rebuilding an orphan tree of {retained} paths cost {successor_cost} index writes \
         ({rollover_writes} for the rollover against {append_writes} for the same batch \
         appended); the tree must be written in a fixed number of calls, not one per path"
    );
}
