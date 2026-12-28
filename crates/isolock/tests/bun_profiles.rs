#![allow(clippy::unwrap_used, clippy::expect_used)] // Regression fixtures fail fast on invalid setup.
#![cfg(unix)]

mod support;

use base64::{engine::general_purpose::STANDARD, Engine};
use isolock_cas::Sha256Digest;
use isolock_plan::profile::ArtifactKind;
use rstest::fixture;
use rstest_bdd_macros::{given, scenario, then, when};
use std::cell::RefCell;
use std::fs;
use std::process::Command;
use support::{archive, text, Fixture, PLATFORM};

struct World {
    project: RefCell<Fixture>,
}

#[fixture]
fn world() -> World {
    World {
        project: RefCell::new(Fixture::new()),
    }
}

fn add_package(project: &mut Fixture, name: &str, version: &str) -> String {
    let package_json = format!(r#"{{"name":"{name}","version":"{version}"}}"#);
    let bytes = archive(
        &[
            ("package/package.json", package_json.as_str(), false),
            ("package/index.js", "module.exports = 1;\n", false),
        ],
        "-czf",
    );
    let digest = project.blob(&format!("bun-{name}-{version}"), &bytes);
    let digest_bytes = (0..64)
        .step_by(2)
        .map(|index| u8::from_str_radix(&digest.as_str()[index..index + 2], 16).unwrap())
        .collect::<Vec<_>>();
    let integrity = format!("sha256-{}", STANDARD.encode(digest_bytes));
    let filename = format!("{name}-{version}.tgz");
    project.catalog.push(isolock_plan::profile::CatalogEntry {
        name: name.into(),
        version: version.into(),
        platform: PLATFORM.into(),
        digest,
        filename: filename.clone(),
        source: format!("https://registry.npmjs.org/{name}/-/{filename}"),
        integrity: Some(integrity.clone()),
    });
    integrity
}

fn configure_versioned_hello_package(project: &mut Fixture) {
    let root = "node v22.15";
    let package_json = r#"{"name":"hello-cli","version":"1.0.0","bin":{"hello":"cli.sh"}}"#;
    let metadata_path = format!("{root}/package.json");
    let executable_path = format!("{root}/cli.sh");
    let bytes = archive(
        &[
            (metadata_path.as_str(), package_json, false),
            (
                executable_path.as_str(),
                "#!/bin/sh\necho locked-hello\n",
                true,
            ),
        ],
        "-czf",
    );
    let hello_cli = project.replace_hello_cli_archive(&bytes);
    let cliui = add_package(project, "cliui", "1.0.0");
    let lock = format!(
        r#"{{
  "lockfileVersion": 2,
  "configVersion": 1,
  "workspaces": {{
    "": {{
      "name": "app",
      "version": "1.0.0",
      "dependencies": {{
        "cliui": "1.0.0",
        "hello-cli": "1.0.0"
      }}
    }}
  }},
  "packages": {{
    "cliui": ["cliui@1.0.0", "", {{"dependencies": {{"hello-cli": "1.0.0"}}}}, "{cliui}"],
    "hello-cli": ["hello-cli@1.0.0", "", {{}}, "{hello_cli}"],
    "cliui/hello-cli": ["hello-cli@1.0.0", "", {{}}, "{hello_cli}"]
  }}
}}
"#
    );
    fs::write(
        project.root.join("package.json"),
        r#"{"name":"app","version":"1.0.0","dependencies":{"cliui":"1.0.0","hello-cli":"1.0.0"}}"#,
    )
    .unwrap();
    fs::write(project.root.join("bun.lock"), lock).unwrap();
    project
        .profiles
        .get_mut("bun-standalone")
        .unwrap()
        .javascript_lock = Some("bun.lock".into());
    project.write_catalog();
    project.write_config(None);
}

fn configure_bun_lock(project: &mut Fixture, version: u8, config_version: Option<u8>) -> Vec<u8> {
    let cliui = add_package(project, "cliui", "1.0.0");
    let wrap_ansi = add_package(project, "wrap-ansi", "1.0.0");
    let string_width_8 = add_package(project, "string-width", "8.3.0");
    let string_width_7 = add_package(project, "string-width", "7.2.0");
    let config_version = config_version
        .map(|value| format!("\"configVersion\": {value},\n"))
        .unwrap_or_default();
    let lock = format!(
        r#"// JSONC text lockfile fixture, matching Bun's text-lock shape.
{{
  "lockfileVersion": {version},
  {config_version}  "workspaces": {{
    "": {{
      "name": "app",
      "version": "1.0.0",
      "dependencies": {{
        "cliui": "1.0.0",
        "wrap-ansi": "1.0.0",
        "string-width": "8.3.0",
      }},
    }},
  }},
  "packages": {{
    "cliui": ["cliui@1.0.0", "", {{ "dependencies": {{ "string-width": "^7.2.0" }} }}, "{cliui}"],
    "wrap-ansi": ["wrap-ansi@1.0.0", "", {{ "dependencies": {{ "string-width": "^7.2.0" }} }}, "{wrap_ansi}"],
    "string-width": ["string-width@8.3.0", "", {{}}, "{string_width_8}"],
    "cliui/string-width": ["string-width@7.2.0", "", {{}}, "{string_width_7}"],
    "wrap-ansi/string-width": ["string-width@7.2.0", "", {{}}, "{string_width_7}"],
  }},
}}
"#
    );
    fs::write(project.root.join("package.json"), br#"{"name":"app","version":"1.0.0","dependencies":{"cliui":"1.0.0","wrap-ansi":"1.0.0","string-width":"8.3.0"}}"#).unwrap();
    fs::write(project.root.join("bun.lock"), &lock).unwrap();
    project
        .profiles
        .get_mut("bun-standalone")
        .unwrap()
        .javascript_lock = Some("bun.lock".into());
    project.write_catalog();
    project.write_config(None);
    lock.into_bytes()
}

fn bun_plan_command(project: &Fixture) -> std::process::Output {
    project.run(&[
        "plan",
        "--profile",
        "bun-standalone",
        "--platform",
        PLATFORM,
        "--ci",
    ])
}

#[given("a Bun v2 lockfile repeats string-width 7.2.0 under cliui and wrap-ansi beside a top-level 8.3.0")]
fn repeated_bun_descriptor(world: &World) {
    configure_bun_lock(&mut world.project.borrow_mut(), 2, Some(1));
}

#[when("I check the Bun plan repeatedly and synchronize it offline")]
fn check_and_sync_bun(world: &World) {
    let project = world.project.borrow();
    let manifest = project.plan("bun-standalone");
    let lock_path = project
        .root
        .join(".isolock/plans/bun-standalone-linux-64.lock");
    let locked = fs::read(&lock_path).unwrap();
    for _ in 0..8 {
        let output = bun_plan_command(&project);
        assert!(output.status.success(), "{}", text(&output));
        assert!(text(&output).contains("locked inputs match"));
        assert_eq!(fs::read(&lock_path).unwrap(), locked);
    }
    assert_eq!(
        manifest.inputs["bun.lock"],
        Sha256Digest::from_bytes(&fs::read(project.root.join("bun.lock")).unwrap())
    );
    project.sync("bun-standalone");
}

#[then("the original v2 lockfile remains the planned input")]
fn original_bun_input(world: &World) {
    let project = world.project.borrow();
    let source = fs::read(project.root.join("bun.lock")).unwrap();
    assert!(String::from_utf8_lossy(&source).contains("\"lockfileVersion\": 2"));
    assert!(String::from_utf8_lossy(&source).contains("\"configVersion\": 1"));
    let manifest = project.manifest("bun-standalone");
    assert_eq!(
        manifest.inputs["bun.lock"],
        Sha256Digest::from_bytes(&source)
    );
    let package = manifest
        .artifacts
        .iter()
        .find(|artifact| {
            artifact.kind == ArtifactKind::Javascript
                && artifact.name == "string-width"
                && artifact.version == "7.2.0"
        })
        .unwrap();
    assert_eq!(
        package.destinations,
        vec![
            "node_modules/cliui/node_modules/string-width",
            "node_modules/wrap-ansi/node_modules/string-width",
        ]
    );
}

#[then("both nested string-width installations are materialized")]
fn nested_bun_packages(world: &World) {
    let project = world.project.borrow();
    let payload = std::path::PathBuf::from(
        project.receipt("bun-standalone")["payloads"]["javascript"]
            .as_str()
            .unwrap(),
    );
    for installation in [
        "node_modules/cliui/node_modules/string-width",
        "node_modules/wrap-ansi/node_modules/string-width",
    ] {
        let package_json = payload.join(installation).join("package.json");
        let metadata: serde_json::Value =
            serde_json::from_slice(&fs::read(package_json).unwrap()).unwrap();
        assert_eq!(metadata["name"], "string-width");
        assert_eq!(metadata["version"], "7.2.0");
    }
}

#[given("a version-rooted npm tarball locked at two executable installation paths")]
fn versioned_hello_package(world: &World) {
    configure_versioned_hello_package(&mut world.project.borrow_mut());
}

#[when("I plan and synchronize the Bun package profile offline")]
fn sync_versioned_hello(world: &World) {
    let project = world.project.borrow();
    project.plan("bun-standalone");
    project.sync("bun-standalone");
}

#[then("each planned installation contains the package and its executable shim")]
fn versioned_hello_installations(world: &World) {
    let project = world.project.borrow();
    let manifest = project.manifest("bun-standalone");
    let artifact = manifest
        .artifacts
        .iter()
        .find(|artifact| artifact.kind == ArtifactKind::Javascript && artifact.name == "hello-cli")
        .unwrap();
    assert_eq!(
        artifact.destinations,
        vec![
            "node_modules/cliui/node_modules/hello-cli",
            "node_modules/hello-cli",
        ]
    );
    let payload = std::path::PathBuf::from(
        project.receipt("bun-standalone")["payloads"]["javascript"]
            .as_str()
            .unwrap(),
    );
    for installation in &artifact.destinations {
        let package = payload.join(installation);
        let metadata: serde_json::Value =
            serde_json::from_slice(&fs::read(package.join("package.json")).unwrap()).unwrap();
        assert_eq!(metadata["name"], "hello-cli");
        assert_eq!(metadata["version"], "1.0.0");
        assert!(package.join("cli.sh").is_file());
        assert!(!package.join("node v22.15").exists());

        let prefix = installation
            .rsplit_once("node_modules/")
            .map(|(prefix, _)| prefix)
            .unwrap();
        let shim = payload.join(prefix).join("node_modules/.bin/hello");
        let output = Command::new(&shim).output().unwrap();
        assert!(output.status.success(), "{}", text(&output));
        assert!(text(&output).contains("locked-hello"));
    }
}

#[test]
fn bun_v0_and_v1_lockfiles_still_plan_while_preserving_the_original_input() {
    for version in [0, 1] {
        let mut project = Fixture::new();
        let original = configure_bun_lock(&mut project, version, None);
        let manifest = project.plan("bun-standalone");
        assert_eq!(
            manifest.inputs["bun.lock"],
            Sha256Digest::from_bytes(&original)
        );
        assert_eq!(fs::read(project.root.join("bun.lock")).unwrap(), original);
        let repeated = manifest
            .artifacts
            .iter()
            .find(|artifact| {
                artifact.kind == ArtifactKind::Javascript
                    && artifact.name == "string-width"
                    && artifact.version == "7.2.0"
            })
            .unwrap();
        assert_eq!(repeated.destinations.len(), 2);
    }
}

#[test]
fn unsupported_bun_versions_and_v2_config_versions_fail_with_actionable_errors() {
    for (version, config_version, expected) in [
        (3, Some(1), "unsupported Bun lockfile version 3"),
        (
            2,
            Some(2),
            "unsupported Bun lockfile v2 configVersion; expected 1",
        ),
        (
            2,
            None,
            "unsupported Bun lockfile v2 configVersion; expected 1",
        ),
    ] {
        let mut project = Fixture::new();
        configure_bun_lock(&mut project, version, config_version);
        let output = project.run(&[
            "plan",
            "--profile",
            "bun-standalone",
            "--platform",
            PLATFORM,
        ]);
        assert!(!output.status.success());
        assert!(text(&output).contains(expected), "{}", text(&output));
    }
}

#[test]
fn malformed_bun_jsonc_fails_closed_with_an_actionable_diagnostic() {
    let mut project = Fixture::new();
    configure_bun_lock(&mut project, 2, Some(1));
    fs::write(
        project.root.join("bun.lock"),
        r#"{"lockfileVersion": 2, "configVersion": 1, /* unterminated"#,
    )
    .unwrap();

    let output = project.run(&[
        "plan",
        "--profile",
        "bun-standalone",
        "--platform",
        PLATFORM,
    ]);
    assert!(!output.status.success());
    assert!(
        text(&output).contains("invalid Bun lockfile JSONC: unterminated block comment"),
        "{}",
        text(&output)
    );
}

#[test]
fn duplicate_bun_descriptors_with_conflicting_metadata_fail_closed() {
    let mut project = Fixture::new();
    configure_bun_lock(&mut project, 2, Some(1));
    let path = project.root.join("bun.lock");
    let source = fs::read_to_string(&path).unwrap();
    let source = source.replace(
        r#""wrap-ansi/string-width": ["string-width@7.2.0", "", {},"#,
        r#""wrap-ansi/string-width": ["string-width@7.2.0", "", { "dependencies": { "conflict": "^1.0.0" } },"#,
    );
    fs::write(path, source).unwrap();
    let output = project.run(&[
        "plan",
        "--profile",
        "bun-standalone",
        "--platform",
        PLATFORM,
    ]);
    assert!(!output.status.success());
    assert!(
        text(&output)
            .contains("repeats descriptor \"string-width@7.2.0\" with conflicting metadata"),
        "{}",
        text(&output)
    );
}

#[scenario(
    path = "../../backlog/features/profiled-environment-materialization.feature",
    index = 3
)]
fn bdd_bun_v2_duplicate_installations(world: World) {
    let _ = world;
}

#[scenario(
    path = "../../backlog/features/profiled-environment-materialization.feature",
    index = 4
)]
fn bdd_versioned_npm_root_repeated_installations(world: World) {
    let _ = world;
}
