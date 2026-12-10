//! Profile publication, retention and materialization failures through the public CLI.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)] // Invalid fixtures must fail the test.

mod support;

use isolock_cas::Sha256Digest;
use isolock_plan::profile::{canonical_digest, ArchiveFormat};
use serde_json::{json, Value};
use std::fs;
use support::{archive, text, Fixture, PLATFORM, RUST_PROFILE};

fn failure(project: &Fixture, arguments: &[&str], expected: &str) {
    let output = project.run(arguments);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(text(&output).contains(expected), "{}", text(&output));
}

#[test]
fn invalid_shared_gc_registrations_never_delete_unreachable_bytes() {
    let project = Fixture::new();
    project.plan(RUST_PROFILE);
    let garbage = Sha256Digest::from_bytes(b"unreachable");
    project.cas().put_bytes(&garbage, b"unreachable").unwrap();
    let directory = project.cas().root().join(".isolock-roots");
    let foreign = project.temp.path().join("other-workspace");
    let path = directory.join(format!(
        "{}.json",
        canonical_digest(&foreign).unwrap().as_str()
    ));
    for (value, expected) in [
        (json!({}), "invalid shared CAS roots"),
        (
            json!({"schema-version":2,"workspace":foreign,"roots":[],"blobs":[]}),
            "unsupported shared CAS root schema",
        ),
        (
            json!({"schema-version":1,"workspace":foreign,"roots":[],"blobs":["not-a-digest"]}),
            "SHA-256 digest",
        ),
    ] {
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        failure(&project, &["gc", "--apply"], expected);
        assert!(project.cas().verified(&garbage).unwrap());
    }
    fs::remove_file(&path).unwrap();
    let incorrect = directory.join("incorrect.json");
    fs::write(
        &incorrect,
        serde_json::to_vec(&json!({"schema-version":1,"workspace":foreign,"roots":[],"blobs":[]}))
            .unwrap(),
    )
    .unwrap();
    failure(
        &project,
        &["gc", "--apply"],
        "shared CAS root identity mismatch",
    );
    fs::remove_file(incorrect).unwrap();
    fs::create_dir(directory.join("not-a-file")).unwrap();
    failure(
        &project,
        &["gc", "--apply"],
        "invalid shared CAS root registration",
    );
    assert!(project.cas().verified(&garbage).unwrap());
}

#[test]
fn invalid_receipts_stop_gc_instead_of_silently_dropping_retention_roots() {
    let project = Fixture::new();
    project.plan(RUST_PROFILE);
    let directory = project.root.join(".isolock/receipts");
    fs::create_dir(&directory).unwrap();
    for (bytes, expected) in [
        (b"not JSON".to_vec(), "invalid receipt prevents safe GC"),
        (b"{}".to_vec(), "receipt has no manifest root"),
        (br#"{"manifest":"not-a-digest"}"#.to_vec(), "SHA-256 digest"),
        (
            serde_json::to_vec(&json!({"manifest":"0".repeat(64)})).unwrap(),
            "missing constituent manifest",
        ),
    ] {
        fs::write(directory.join("broken.json"), bytes).unwrap();
        failure(&project, &["gc", "--apply"], expected);
    }
}

#[test]
fn aliases_and_immutable_objects_cannot_be_silently_repurposed_or_overwritten() {
    let project = Fixture::new();
    let manifest = project.plan(RUST_PROFILE);
    let alias = project
        .root
        .join(".isolock/plans/rust-standalone-linux-64.lock");
    fs::write(&alias, serde_json::to_vec(&manifest).unwrap()).unwrap();
    failure(
        &project,
        &[
            "sync",
            "--profile",
            "rust-standalone",
            "--platform",
            PLATFORM,
            "--locked",
            "--offline",
        ],
        "identity does not match its alias",
    );
    fs::remove_file(alias).unwrap();
    let object = project.root.join(format!(
        ".isolock/plans/objects/{}.json",
        manifest.digest().unwrap().as_str()
    ));
    fs::write(&object, b"a corrupt pre-existing immutable object").unwrap();
    failure(
        &project,
        &["plan", "--profile", RUST_PROFILE, "--platform", PLATFORM],
        "refusing to mutate an immutable",
    );
    assert_eq!(
        fs::read(object).unwrap(),
        b"a corrupt pre-existing immutable object"
    );
}

#[test]
fn compressed_archived_seeds_are_selected_by_their_pinned_entry() {
    let mut project = Fixture::new();
    let bytes = archive(
        &[("bin/isolock", "#!/bin/sh\necho compressed-seed\n", true)],
        "-czf",
    );
    let mut seed = project.tool(
        "compressed-isolock",
        "isolock.tar.gz",
        &bytes,
        ArchiveFormat::TarGz,
    );
    seed.entry = Some("bin/isolock".into());
    let digest = seed.digest.clone();
    project
        .profiles
        .get_mut(RUST_PROFILE)
        .unwrap()
        .seeds
        .insert("isolock".into(), seed);
    project.write_config(None);
    project.plan(RUST_PROFILE);
    project.success(&[
        "seed-manifest",
        "--profile",
        RUST_PROFILE,
        "--platform",
        PLATFORM,
    ]);
    let manifest = fs::read_to_string(
        project
            .root
            .join(format!(".isolock/seeds/{RUST_PROFILE}-{PLATFORM}.manifest")),
    )
    .unwrap();
    assert!(manifest.contains("bin/isolock tar-gz"));
    project.sync(RUST_PROFILE);
    let owned = project
        .root
        .join(".isolock/bin/.seeds")
        .join(digest.as_str())
        .join("isolock");
    assert_eq!(
        fs::read(&owned).unwrap(),
        b"#!/bin/sh\necho compressed-seed\n"
    );
    fs::write(&owned, b"modified seed").unwrap();
    failure(
        &project,
        &[
            "sync",
            "--profile",
            RUST_PROFILE,
            "--platform",
            PLATFORM,
            "--offline",
        ],
        "provisioned seed executable was modified",
    );
}

#[test]
fn corrupt_runtime_archives_never_publish_a_success_receipt() {
    for format in [ArchiveFormat::Tar, ArchiveFormat::TarGz] {
        let mut project = Fixture::new();
        let runtime = project.tool(
            "corrupt-runtime",
            "runtime.tar.gz",
            b"not a valid archive",
            format,
        );
        project
            .profiles
            .get_mut("rust-standalone")
            .unwrap()
            .runtimes
            .insert("rust".into(), runtime);
        project.write_config(None);
        project.plan("rust-standalone");
        let output = project.run(&[
            "sync",
            "--profile",
            "rust-standalone",
            "--platform",
            PLATFORM,
            "--offline",
        ]);
        assert!(!output.status.success(), "{}", text(&output));
        assert!(text(&output).contains("archive"), "{}", text(&output));
        assert!(!project
            .root
            .join(".isolock/receipts/rust-standalone-linux-64.json")
            .exists());
    }
}

#[test]
fn pypi_lock_pins_require_exact_versions_and_only_sha256_hashes() {
    let project = Fixture::new();
    for (line, expected) in [
        ("demo~=1.0", "exact name==version"),
        ("demo==", "platform-resolved, exact pins"),
        ("demo==1.*", "platform-resolved, exact pins"),
        ("demo==1.0;sys_platform", "platform-resolved, exact pins"),
        ("demo==1.0 --hash=sha512:abc", "only SHA-256 hashes"),
        ("demo==1.0", "require SHA-256 hashes"),
    ] {
        fs::write(project.root.join("requirements.lock"), line).unwrap();
        failure(
            &project,
            &[
                "plan",
                "--profile",
                "python-standalone",
                "--platform",
                PLATFORM,
            ],
            expected,
        );
    }
}

#[test]
fn unsupported_javascript_locks_and_shadowed_npm_locks_fail_before_planning() {
    let mut project = Fixture::new();
    for (filename, expected) in [
        ("unsupported.lock", "unsupported JavaScript lockfile name"),
        ("pnpm-lock.yaml", "invalid pnpm lockfile"),
        ("yarn.lock", "invalid Yarn lockfile"),
    ] {
        fs::write(project.root.join(filename), "not a lockfile").unwrap();
        project
            .profiles
            .get_mut("bun-standalone")
            .unwrap()
            .javascript_lock = Some(filename.into());
        project.write_config(None);
        failure(
            &project,
            &[
                "plan",
                "--profile",
                "bun-standalone",
                "--platform",
                PLATFORM,
            ],
            expected,
        );
    }
    project
        .profiles
        .get_mut("bun-standalone")
        .unwrap()
        .javascript_lock = Some("package-lock.json".into());
    project.write_config(None);
    fs::write(project.root.join("npm-shrinkwrap.json"), "{}").unwrap();
    failure(
        &project,
        &[
            "plan",
            "--profile",
            "bun-standalone",
            "--platform",
            PLATFORM,
        ],
        "shadows the selected package-lock",
    );
}

#[test]
fn non_utf8_and_escaping_lock_inputs_do_not_become_reproducible_plans() {
    let project = Fixture::new();
    fs::write(project.root.join("Cargo.lock"), b"\xFF").unwrap();
    failure(
        &project,
        &[
            "plan",
            "--profile",
            "rust-standalone",
            "--platform",
            PLATFORM,
        ],
        "not UTF-8",
    );
    fs::remove_file(project.root.join("Cargo.lock")).unwrap();
    let outside = project.temp.path().join("outside.lock");
    fs::write(&outside, b"version = 4\n").unwrap();
    std::os::unix::fs::symlink(outside, project.root.join("Cargo.lock")).unwrap();
    failure(
        &project,
        &[
            "plan",
            "--profile",
            "rust-standalone",
            "--platform",
            PLATFORM,
        ],
        "symlink escapes project root",
    );
}

#[test]
fn pixi_planning_records_the_selected_locked_wheels_and_their_python_constraint() {
    let project = Fixture::new();
    let digest = Sha256Digest::from_bytes(b"reviewed wheel");
    let url = "https://files.pythonhosted.org/demo-1.0.0-py3-none-any.whl";
    fs::write(project.root.join("pixi.lock"), format!("version: 6\nenvironments:\n  rust:\n    channels: []\n    packages:\n      linux-64:\n      - pypi: {url}\npackages:\n- pypi: {url}\n  name: demo\n  version: 1.0.0\n  sha256: {}\n  requires_python: '>=3.11'\n", digest.as_str())).unwrap();
    let manifest = project.plan(RUST_PROFILE);
    let wheel = manifest
        .artifacts
        .iter()
        .find(|artifact| artifact.name == "demo")
        .unwrap();
    assert_eq!(wheel.digest, digest);
    assert_eq!(wheel.filename, "demo-1.0.0-py3-none-any.whl");
    assert_eq!(
        wheel.metadata["requires-python"],
        Value::String(">=3.11".into())
    );
}

#[test]
fn a_locked_wheel_without_sha256_keeps_its_own_refusal() {
    // The one refusal a declaration cannot answer. If `Other` were conflated with a source
    // package, this would start offering `omitted-workspace-packages` as the remedy — teaching
    // an operator to exclude a package that is merely malformed.
    let project = Fixture::new();
    let url = "https://files.pythonhosted.org/demo-1.0.0-py3-none-any.whl";
    fs::write(
        project.root.join("pixi.lock"),
        format!("version: 6\nenvironments:\n  rust:\n    channels: []\n    packages:\n      linux-64:\n      - pypi: {url}\npackages:\n- pypi: {url}\n  name: demo\n  version: 1.0.0\n  requires_python: '>=3.11'\n"),
    )
    .unwrap();

    let output = project.run(&["plan", "--profile", RUST_PROFILE, "--platform", PLATFORM]);
    assert!(!output.status.success(), "{}", text(&output));
    let report = text(&output);
    assert!(
        report.contains("locked wheels require SHA-256"),
        "an unhashed wheel is unhashed, not excludable: {report}"
    );
    assert!(
        !report.contains("omitted-workspace-packages"),
        "the exclusion must not be offered for bytes that are simply missing: {report}"
    );
}

#[test]
fn an_unpinned_pixi_conda_build_is_planned_from_its_record() {
    // Exercises the Conda arm of `pixi_artifact`: a build without `sha256` must be refused as
    // that, and one with a digest must plan with the record kept as metadata.
    let project = Fixture::new();
    let url = "https://conda.anaconda.org/conda-forge/linux-64/tool-1.0.0-0.conda";
    fs::write(
        project.root.join("pixi.lock"),
        format!("version: 6\nenvironments:\n  rust:\n    channels: []\n    packages:\n      linux-64:\n      - conda: {url}\npackages:\n- conda: {url}\n  name: tool\n  version: 1.0.0\n  build: '0'\n  subdir: linux-64\n"),
    )
    .unwrap();

    let output = project.run(&["plan", "--profile", RUST_PROFILE, "--platform", PLATFORM]);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(
        text(&output).contains("locked Conda packages require SHA-256"),
        "a digestless Conda build is refused as such: {}",
        text(&output)
    );
}

/// A Pixi lock naming a workspace source package alongside a real wheel.
///
/// A source package has no `sha256`, which is exactly what makes it unplannable: there is no
/// digest to verify. This is the shape reported in issue #98.
fn workspace_package_lock(project: &Fixture) -> Sha256Digest {
    let digest = Sha256Digest::from_bytes(b"reviewed wheel beside a workspace package");
    let url = "https://files.pythonhosted.org/demo-1.0.0-py3-none-any.whl";
    fs::write(
        project.root.join("pixi.lock"),
        format!(
            "version: 6\nenvironments:\n  rust:\n    channels: []\n    packages:\n      linux-64:\n      - pypi: {url}\n      - pypi: file:///workspace/app\npackages:\n- pypi: {url}\n  name: demo\n  version: 1.0.0\n  sha256: {}\n  requires-python: '>=3.11'\n- pypi: file:///workspace/app\n  name: workspace-app\n  version: 0.1.0\n",
            digest.as_str()
        ),
    )
    .unwrap();
    digest
}

#[test]
fn a_workspace_source_package_is_refused_with_a_named_remedy() {
    let project = Fixture::new();
    workspace_package_lock(&project);
    project.write_config(None);

    let output = project.run(&["plan", "--profile", RUST_PROFILE, "--platform", PLATFORM]);
    assert!(!output.status.success(), "{}", text(&output));
    let report = text(&output);
    assert!(
        report.contains("source packages are not permitted in a locked Pixi profile"),
        "the refusal still stands without a declaration: {report}"
    );
    assert!(
        report.contains("omitted-workspace-packages"),
        "the refusal must name the declaration that would resolve it: {report}"
    );
}

#[test]
fn a_declared_workspace_package_plans_the_rest_of_the_closure_and_is_reported_absent() {
    let mut project = Fixture::new();
    let digest = workspace_package_lock(&project);
    project
        .profiles
        .get_mut(RUST_PROFILE)
        .unwrap()
        .omitted_workspace_packages = vec!["workspace-app".into()];
    project.write_config(None);

    let output = project.success(&["plan", "--profile", RUST_PROFILE, "--platform", PLATFORM]);
    let report = text(&output);
    // AC-2: the report names the excluded package rather than leaving it to be discovered.
    assert!(
        report.contains("workspace package workspace-app is not in the payload"),
        "the plan must report the omission: {report}"
    );

    let manifest = project.manifest(RUST_PROFILE);
    assert!(
        manifest
            .artifacts
            .iter()
            .any(|artifact| artifact.name == "demo" && artifact.digest == digest),
        "the lock's third-party closure still plans"
    );
    assert!(
        !manifest
            .artifacts
            .iter()
            .any(|artifact| artifact.name == "workspace-app"),
        "the excluded package must never appear as a payload artifact"
    );
}

#[test]
fn declaring_one_workspace_package_does_not_excuse_another() {
    // The declaration names packages, so a lock that grows a second one still fails. A boolean
    // would have let this pass without anyone deciding to exclude it.
    let mut project = Fixture::new();
    workspace_package_lock(&project);
    project
        .profiles
        .get_mut(RUST_PROFILE)
        .unwrap()
        .omitted_workspace_packages = vec!["something-else".into()];
    project.write_config(None);

    let output = project.run(&["plan", "--profile", RUST_PROFILE, "--platform", PLATFORM]);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(
        text(&output).contains("workspace-app"),
        "the undeclared package is named in the refusal: {}",
        text(&output)
    );
}

#[test]
fn alternate_cargo_registries_are_replaced_by_the_same_verified_offline_vendor_source() {
    let project = Fixture::new();
    let lock = project.root.join("Cargo.lock");
    let source = fs::read_to_string(&lock).unwrap().replace(
        "registry+https://github.com/rust-lang/crates.io-index",
        "registry+https://registry.example.invalid/index",
    );
    fs::write(lock, source).unwrap();
    project.plan("rust-standalone");
    project.sync("rust-standalone");
    let receipt = project.receipt("rust-standalone");
    let prefix = std::path::Path::new(receipt["prefix"].as_str().unwrap());
    let config: toml::Value =
        toml::from_str(&fs::read_to_string(prefix.join("cargo-home/config.toml")).unwrap())
            .unwrap();
    assert_eq!(config["net"]["offline"].as_bool(), Some(true));
    let replacement = config["source"]
        .as_table()
        .unwrap()
        .values()
        .find(|source| {
            source.get("registry").and_then(toml::Value::as_str)
                == Some("https://registry.example.invalid/index")
        })
        .unwrap();
    assert_eq!(replacement["replace-with"].as_str(), Some("isolock-vendor"));
}

#[test]
fn a_pixi_install_failure_repeats_the_childs_reason_instead_of_a_bare_verdict() {
    // A failing `pixi install` is the one place a restore loses its explanation: the child is
    // the only thing that knows why, and `conda.rs` used to discard its streams. The fixture
    // seed is a shell script, so the reason can be chosen exactly. The volume is declared
    // roomy rather than assumed roomy, so the disk branch is not taken here and the child
    // keeps the last word -- which is the property that proves the streams are no longer
    // discarded, on any host running the suite.
    let mut project = Fixture::new();
    project.available_mib(64 * 1024);
    let seed = project.tool(
        "pixi-seed",
        "pixi",
        b"#!/bin/sh\necho 'x failed to link libz' >&2\nexit 1\n",
        ArchiveFormat::Raw,
    );
    project
        .profiles
        .get_mut(RUST_PROFILE)
        .unwrap()
        .seeds
        .insert("pixi".into(), seed);
    project.write_config(None);
    project.plan(RUST_PROFILE);
    failure(
        &project,
        &[
            "sync",
            "--profile",
            RUST_PROFILE,
            "--platform",
            PLATFORM,
            "--locked",
            "--offline",
        ],
        "locked offline Pixi materialization failed: x failed to link libz",
    );
}
