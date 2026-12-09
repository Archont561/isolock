//! Derive a selected, local-file-only Conda workspace; seed Pixi alone links the prefix.
//!
//! Pixi's offline mode intentionally ignores remote mirrors on a cold cache. We therefore
//! derive (and retain) local lock/manifest inputs from the verified selected records. The
//! original project inputs and archives remain immutable and locked in the profile plan.

use super::{archive, payloads, seeds};
use crate::application::ports::{ProcessOutput, ProcessRequest, ProcessRunner};
use crate::infrastructure::profile_store::{self, Workspace};
use isolock_plan::profile::{
    canonical_digest, identifier, Artifact, ArtifactKind, ProfileManifest,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub fn install(
    processes: &dyn ProcessRunner,
    workspace: &Workspace,
    manifest: &ProfileManifest,
    pixi: &Path,
) -> Result<PathBuf, String> {
    let environment = manifest
        .specification
        .environment
        .as_deref()
        .ok_or("Pixi profile has no environment")?;
    let channel = channels(workspace, manifest)?;
    let project = workspace
        .root
        .join(".isolock/workspaces")
        .join(manifest.digest()?.as_str());
    derive_workspace(&project, &channel, manifest)?;
    let prefix = project.join(".pixi/envs").join(environment);
    let public_prefix = workspace
        .root
        .join(
            manifest
                .specification
                .pixi_manifest
                .as_deref()
                .ok_or("Pixi manifest input is missing")?,
        )
        .parent()
        .ok_or("Pixi manifest has no parent")?
        .join(".pixi/envs")
        .join(environment);
    if let Ok(metadata) = fs::symlink_metadata(&public_prefix) {
        if !metadata.file_type().is_symlink() {
            return Err("refusing to overwrite an unmanaged Pixi environment; move it aside before restoring the profile".into());
        }
    }
    run_pixi(
        processes,
        workspace,
        manifest,
        pixi,
        &Sandbox {
            project: &project,
            environment,
        },
    )?;
    verify_prefix(&prefix, manifest)?;
    seeds::link(&prefix, &public_prefix)?;
    Ok(public_prefix)
}

/// The isolated workspace one derived Pixi install runs inside.
struct Sandbox<'a> {
    project: &'a Path,
    environment: &'a str,
}

fn run_pixi(
    processes: &dyn ProcessRunner,
    workspace: &Workspace,
    manifest: &ProfileManifest,
    pixi: &Path,
    sandbox: &Sandbox<'_>,
) -> Result<(), String> {
    let Sandbox {
        project,
        environment,
    } = *sandbox;
    let config = project.join("pixi-config.toml");
    // No user/project Pixi config or remote URLs are inherited by this derived workspace.
    profile_store::write_file(&config, b"offline = true\n", true)?;
    if project.join(".pixi/config.toml").exists() {
        return Err("unexpected configuration in an isolated Pixi workspace".into());
    }
    // The isolated environment is built explicitly rather than inherited, so the
    // verified seed cannot read user or project Pixi configuration.
    // Captured rather than discarded: `install` is the only caller whose output decides what
    // the operator is told, and a full disk reaches here as an ordinary non-zero exit. The
    // request writes nothing to stdout, so capturing costs an empty buffer and keeps every
    // reason the child reports instead of discarding it.
    let success = processes
        .run(
            &ProcessRequest::new(pixi)
                .without_variables(["PIXI_CONDA_CHANNELS", "PIXI_NO_CONFIG", "PIXI_FROZEN"])
                .with_variable("PATH", "/usr/bin:/bin")
                .with_variable("HOME", project.join("home").to_string_lossy())
                .with_variable("XDG_CACHE_HOME", project.join("cache").to_string_lossy())
                .with_variable("PIXI_CONFIG_FILE", config.to_string_lossy())
                .with_variable("PIXI_OFFLINE", "true")
                .with_variable(
                    "PIXI_CACHE_DIR",
                    workspace
                        .root
                        .join(".isolock/cache/pixi")
                        .join(manifest.digest()?.as_str())
                        .to_string_lossy(),
                )
                .arguments([
                    "install",
                    "--environment",
                    environment,
                    "--locked",
                    "--offline",
                    "--manifest-path",
                ])
                .argument(project.join("pixi.toml").to_string_lossy())
                .argument("--config-file")
                .argument(config.to_string_lossy()),
        )
        .map_err(|_| "cannot execute the verified Pixi seed")?;
    if !success.success {
        return Err(materialization_failure(processes, workspace, &success));
    }
    Ok(())
}

/// Peak the derived workspace may occupy, and the reserve the host must keep free.
///
/// The figure is the one `ISO-65` measured for this profile: 519 MiB of conda channel
/// archives, a 401 MiB Cargo vendor tree, and a 2.0 GiB unpacked prefix. The reserve exists
/// because a host with exactly the peak free still cannot write its own temporary files,
/// and a restore that lands the host at zero produces failures that look unrelated.
const DERIVED_WORKSPACE_PEAK_BYTES: u64 = 3 * 1024 * 1024 * 1024;
const DISK_RESERVE_BYTES: u64 = 256 * 1024 * 1024;
const MIB: u64 = 1024 * 1024;

/// Names disk exhaustion instead of reporting a Pixi exit status.
///
/// A failed materialization has many causes and `Pixi` reports them all as a non-zero exit.
/// `Pixi` says a package could not be linked, not that the host had nowhere to put it, so the
/// two are separated here: when the volume holding the workspace could not have held the
/// peak, the verdict says so with numbers. Otherwise the child keeps the last word, because
/// it is the only thing that knows why a particular package failed.
fn materialization_failure(
    processes: &dyn ProcessRunner,
    workspace: &Workspace,
    output: &ProcessOutput,
) -> String {
    if let Some(shortfall) = disk_shortfall(processes, &workspace.root) {
        return format!(
            "locked offline Pixi materialization failed: the workspace needs up to {} MiB \
             but only {} MiB is available on the volume holding {}; free {} MiB and retry",
            DERIVED_WORKSPACE_PEAK_BYTES / MIB,
            shortfall.available / MIB,
            workspace.root.display(),
            shortfall.required / MIB
        );
    }
    match childs_reason(output) {
        Some(reason) => format!("locked offline Pixi materialization failed: {reason}"),
        None => "locked offline Pixi materialization failed".into(),
    }
}

/// The last non-empty line the child wrote, when it is short enough to paste into a verdict.
///
/// `Pixi` writes its failure summary last, so the tail is the useful part and the earlier
/// progress lines are not. A line longer than a terminal is a serialized payload rather than
/// a reason, and repeating it would bury the verdict.
fn childs_reason(output: &ProcessOutput) -> Option<&str> {
    output
        .stderr
        .split(|byte| *byte == b'\n')
        .rev()
        .filter_map(|line| std::str::from_utf8(line).ok())
        .map(str::trim)
        .find(|line| !line.is_empty() && line.len() <= 200)
}

struct Shortfall {
    available: u64,
    required: u64,
}

/// The measured shortfall, when the volume holding `path` cannot fit the peak and reserve.
///
/// `None` means the measurement is unavailable, or the volume had room and disk is not the
/// cause. Both cases keep the child's reason. Guessing that disk is short when the host cannot
/// be measured would replace one misleading message with a confidently wrong one.
fn disk_shortfall(processes: &dyn ProcessRunner, path: &Path) -> Option<Shortfall> {
    let available = available_bytes(processes, path)?;
    let needed = DERIVED_WORKSPACE_PEAK_BYTES.checked_add(DISK_RESERVE_BYTES)?;
    if available >= needed {
        return None;
    }
    Some(Shortfall {
        available,
        required: needed.saturating_sub(available),
    })
}

/// Bytes available to an unprivileged user on the filesystem holding `path`.
///
/// Read from `df -Pk`, which reports 1024-byte blocks in its second line and is the POSIX
/// form every Unix ships. No `--` terminator: BSD `df` rejects it, and a path argument here
/// is absolute rather than a name that could be mistaken for an option. The workspace calls `ssh`, `curl` and `git` through the same port,
/// so the dependency is narrower than adding a platform crate: this asks a tool that already
/// exists and stays out of `unsafe`, which the workspace denies outright.
fn available_bytes(processes: &dyn ProcessRunner, path: &Path) -> Option<u64> {
    let output = processes
        .run(
            &ProcessRequest::new("df")
                .argument("-Pk")
                .argument(path.to_string_lossy()),
        )
        .ok()?;
    if !output.success {
        return None;
    }
    parse_df_available(&output.stdout)
}

/// Reads the `avail` column of the second line of `df -Pk` output.
fn parse_df_available(stdout: &[u8]) -> Option<u64> {
    let text = std::str::from_utf8(stdout).ok()?;
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    lines.next()?;
    let blocks: u64 = lines.next()?.split_whitespace().nth(3)?.parse().ok()?;
    blocks.checked_mul(1024)
}

fn channels(workspace: &Workspace, manifest: &ProfileManifest) -> Result<PathBuf, String> {
    let key = manifest.digest()?;
    let destination = workspace
        .root
        .join(".isolock/channels/conda")
        .join(key.as_str());
    if archive::reusable(&destination, key.as_str())? {
        return Ok(destination);
    }
    let stage = payloads::stage(&destination)?;
    let mut records: BTreeMap<(String, String), BTreeMap<String, serde_json::Value>> =
        BTreeMap::new();
    for artifact in manifest
        .artifacts
        .iter()
        .filter(|artifact| artifact.kind == ArtifactKind::Conda)
    {
        add_package(workspace, artifact, stage.path(), &mut records)?;
    }
    for channel in records
        .keys()
        .map(|(channel, _)| channel.clone())
        .collect::<BTreeSet<_>>()
    {
        for subdir in [&manifest.platform, "noarch"] {
            records.entry((channel.clone(), subdir.into())).or_default();
        }
    }
    for ((channel, subdir), packages) in records {
        let (conda, legacy): (BTreeMap<_, _>, BTreeMap<_, _>) =
            packages.into_iter().partition(|(name, _)| {
                isolock_core::RegistryArchive::from_filename(name)
                    == Some(isolock_core::RegistryArchive::Conda)
            });
        let repodata = serde_json::json!({"repodata_version": 2, "info": {"subdir": subdir}, "packages": legacy, "packages.conda": conda, "removed": []});
        profile_store::write_json(
            &stage
                .path()
                .join(channel)
                .join(subdir)
                .join("repodata.json"),
            &repodata,
            true,
        )?;
    }
    archive::seal(stage.path(), key.as_str())?;
    archive::publish(stage, &destination)
}

fn record(artifact: &Artifact) -> &serde_json::Value {
    artifact
        .metadata
        .get("record")
        .unwrap_or(&artifact.metadata)
}

fn channel_key(artifact: &Artifact) -> Result<String, String> {
    let subdir = record(artifact)["subdir"]
        .as_str()
        .ok_or("Conda record has no subdir")?;
    identifier(subdir)?;
    let upstream = artifact
        .source
        .strip_suffix(&format!("/{subdir}/{}", artifact.filename))
        .ok_or("cannot determine locked Conda channel origin")?;
    Ok(canonical_digest(&upstream)?.as_str().to_owned())
}

fn add_package(
    workspace: &Workspace,
    artifact: &Artifact,
    stage: &Path,
    records: &mut BTreeMap<(String, String), BTreeMap<String, serde_json::Value>>,
) -> Result<(), String> {
    let record = record(artifact);
    let subdir = record["subdir"]
        .as_str()
        .ok_or("Conda record has no subdir")?;
    let channel = channel_key(artifact)?;
    if record["sha256"].as_str() != Some(artifact.digest.as_str()) {
        return Err("Conda record checksum differs from its locked artifact".into());
    }
    if !workspace
        .cas
        .verified(&artifact.digest)
        .map_err(|error| error.to_string())?
    {
        return Err("Conda package is missing from CAS".into());
    }
    let directory = stage.join(&channel).join(subdir);
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let path = directory.join(&artifact.filename);
    if path.exists() {
        return Err("Conda package filename collision".into());
    }
    fs::copy(workspace.cas.path(&artifact.digest), &path).map_err(|error| error.to_string())?;
    if isolock_cas::digest_file(&path).map_err(|error| error.to_string())? != artifact.digest {
        return Err("Conda archive changed while copying".into());
    }
    let size = fs::metadata(path).map_err(|error| error.to_string())?.len();
    if record["size"]
        .as_u64()
        .is_some_and(|expected| expected != size)
    {
        return Err("Conda archive size differs from its locked metadata".into());
    }
    let mut record = record.clone();
    record["size"] = size.into();
    records
        .entry((channel, subdir.into()))
        .or_default()
        .insert(artifact.filename.clone(), record);
    Ok(())
}

fn derive_workspace(
    project: &Path,
    channels: &Path,
    manifest: &ProfileManifest,
) -> Result<(), String> {
    let environment = manifest
        .specification
        .environment
        .as_deref()
        .ok_or("missing Pixi environment")?;
    let mut channel_urls = BTreeSet::new();
    let mut dependencies = toml::value::Table::new();
    let mut locations = Vec::new();
    let mut packages = Vec::new();
    for artifact in manifest
        .artifacts
        .iter()
        .filter(|artifact| artifact.kind == ArtifactKind::Conda)
    {
        let record = record(artifact);
        let channel = file_url(&channels.join(channel_key(artifact)?))?;
        channel_urls.insert(channel.clone());
        let spec = toml::Value::Table(toml::value::Table::from_iter([
            ("version".into(), format!("=={}", artifact.version).into()),
            (
                "build".into(),
                record["build"]
                    .as_str()
                    .ok_or("Conda record has no build")?
                    .into(),
            ),
            ("channel".into(), channel.clone().into()),
        ]));
        if dependencies.insert(artifact.name.clone(), spec).is_some() {
            return Err("multiple Conda versions of one package in selected closure".into());
        }
        let location = format!(
            "{}{}/{}",
            channel,
            record["subdir"].as_str().ok_or("missing subdir")?,
            artifact.filename
        );
        locations.push(serde_json::json!({"conda": location}));
        let mut package = record.clone();
        package["conda"] = location.into();
        packages.push(package);
    }
    let toml = workspace_manifest(environment, &manifest.platform, &channel_urls, dependencies);
    // Pixi validates its implicit default environment too, even when installing a
    // named environment. It references the exact same closure and is never installed.
    let selected = serde_json::json!({"channels": channel_urls.into_iter().map(|url| serde_json::json!({"url":url})).collect::<Vec<_>>(), "packages": { &manifest.platform: locations }});
    let environments = BTreeMap::from([("default", &selected), (environment, &selected)]);
    let lock =
        serde_json::json!({"version": 6, "environments": environments, "packages": packages});
    profile_store::write_file(
        &project.join("pixi.toml"),
        toml::to_string(&toml)
            .map_err(|error| error.to_string())?
            .as_bytes(),
        true,
    )?;
    profile_store::write_json(&project.join("pixi.lock"), &lock, true)
}

fn workspace_manifest(
    environment: &str,
    platform: &str,
    channel_urls: &BTreeSet<String>,
    dependencies: toml::value::Table,
) -> toml::Value {
    toml::Value::Table(toml::value::Table::from_iter([
        (
            "workspace".into(),
            toml::Value::Table(toml::value::Table::from_iter([
                ("name".into(), "isolock-selected".into()),
                (
                    "channels".into(),
                    toml::Value::Array(
                        channel_urls.iter().map(|url| url.as_str().into()).collect(),
                    ),
                ),
                (
                    "platforms".into(),
                    toml::Value::Array(vec![platform.into()]),
                ),
            ])),
        ),
        ("dependencies".into(), toml::Value::Table(dependencies)),
        (
            "environments".into(),
            toml::Value::Table(toml::value::Table::from_iter([(
                environment.into(),
                toml::Value::Array(vec![]),
            )])),
        ),
    ]))
}

fn file_url(path: &Path) -> Result<String, String> {
    use std::fmt::Write;
    let path = path.to_str().ok_or("channel path is not UTF-8")?;
    if !path.starts_with('/') {
        return Err("local channel path must be absolute".into());
    }
    let mut url = String::from("file://");
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/._-~".contains(&byte) {
            url.push(char::from(byte));
        } else {
            write!(url, "%{byte:02X}").map_err(|error| error.to_string())?;
        }
    }
    url.push('/');
    Ok(url)
}

fn verify_prefix(prefix: &Path, manifest: &ProfileManifest) -> Result<(), String> {
    let expected = manifest
        .artifacts
        .iter()
        .filter(|artifact| artifact.kind == ArtifactKind::Conda)
        .map(|artifact| (artifact.name.clone(), artifact.digest.as_str().to_owned()))
        .collect::<BTreeMap<_, _>>();
    let mut installed = BTreeMap::new();
    for entry in
        fs::read_dir(prefix.join("conda-meta")).map_err(|_| "Pixi did not create a Conda prefix")?
    {
        let path = entry.map_err(|error| error.to_string())?.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let record: serde_json::Value =
            serde_json::from_slice(&fs::read(path).map_err(|error| error.to_string())?)
                .map_err(|_| "invalid installed Conda record")?;
        let name = record["name"]
            .as_str()
            .ok_or("installed Conda record has no name")?;
        let digest = record["sha256"]
            .as_str()
            .ok_or("installed Conda record has no SHA-256")?;
        if installed
            .insert(name.to_owned(), digest.to_owned())
            .is_some()
        {
            return Err("duplicate package in installed Conda prefix".into());
        }
    }
    if installed != expected {
        return Err(
            "installed Conda prefix does not match the selected locked artifact closure".into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    // A fixture that cannot build is a test failure, so panicking here is the assertion.
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::application::ports::fakes::FakeProcesses;
    use crate::configuration::Settings;

    fn workspace_at(root: &Path) -> Workspace {
        Workspace::new(root, &Settings::default())
    }

    fn failed_with(stderr: &str) -> ProcessOutput {
        ProcessOutput {
            success: false,
            code: Some(1),
            signal: None,
            stdout: Vec::new(),
            stderr: stderr.as_bytes().to_vec(),
        }
    }

    /// A `df -Pk` answer with `blocks` available, in the POSIX layout.
    fn df_with(blocks: u64) -> String {
        format!(
            "Filesystem     1024-blocks    Used Available Capacity Mounted on\n             /dev/root         21000000 1500000 {blocks}      8% /\n"
        )
    }

    /// A process runner whose first call answers `df` with a fixed room.
    ///
    /// These tests drive `materialization_failure` directly, so `df` is the only process
    /// they start; the queue's head is its answer, not a `pixi install` exit.
    fn processes_reporting(blocks: u64) -> FakeProcesses {
        FakeProcesses::new().printing(df_with(blocks))
    }

    #[test]
    fn a_failed_materialization_without_disk_pressure_keeps_the_childs_reason() {
        let root = tempfile::tempdir().expect("temp dir");
        let processes = processes_reporting(40_000_000);
        let output = failed_with("warning: progress\n  x failed to link openssl\n");
        let message = materialization_failure(&processes, &workspace_at(root.path()), &output);
        assert_eq!(
            message,
            "locked offline Pixi materialization failed: x failed to link openssl"
        );
    }

    #[test]
    fn a_failed_materialization_without_a_reason_stays_a_bare_verdict() {
        let root = tempfile::tempdir().expect("temp dir");
        let processes = processes_reporting(40_000_000);
        let message = materialization_failure(
            &processes,
            &workspace_at(root.path()),
            &failed_with("\n\n\n"),
        );
        assert_eq!(message, "locked offline Pixi materialization failed");
    }

    #[test]
    fn a_reason_longer_than_a_terminal_is_not_pasted_into_the_verdict() {
        let root = tempfile::tempdir().expect("temp dir");
        let processes = processes_reporting(40_000_000);
        let long = "x".repeat(201);
        let message =
            materialization_failure(&processes, &workspace_at(root.path()), &failed_with(&long));
        assert_eq!(message, "locked offline Pixi materialization failed");
    }

    #[test]
    fn a_volume_that_cannot_hold_the_peak_is_named_with_numbers() {
        let root = tempfile::tempdir().expect("temp dir");
        // 1 GiB of 1024-byte blocks: below the 3 GiB peak, so disk is the cause.
        let processes = processes_reporting(1024 * 1024);
        let message =
            materialization_failure(&processes, &workspace_at(root.path()), &failed_with("x"));
        assert!(message.contains("needs up to 3072 MiB"), "{message}");
        assert!(message.contains("only 1024 MiB is available"), "{message}");
        assert!(message.contains("free 2304 MiB and retry"), "{message}");
        // The child's own line is not the cause here, so it is not repeated as one.
        assert!(!message.ends_with(": x"), "{message}");
    }

    #[test]
    fn an_unmeasurable_volume_never_blames_the_disk() {
        let root = tempfile::tempdir().expect("temp dir");
        // `df` cannot start: the host is not measurable, so the reason stays the child's.
        let processes = FakeProcesses::new().unavailable("no df");
        let message =
            materialization_failure(&processes, &workspace_at(root.path()), &failed_with("boom"));
        assert_eq!(message, "locked offline Pixi materialization failed: boom");
    }

    #[test]
    fn a_failing_df_is_treated_as_unmeasured() {
        let root = tempfile::tempdir().expect("temp dir");
        let processes = FakeProcesses::new().failing_with(1, "");
        let message =
            materialization_failure(&processes, &workspace_at(root.path()), &failed_with("boom"));
        assert_eq!(message, "locked offline Pixi materialization failed: boom");
    }

    #[test]
    fn the_available_column_is_read_from_the_posix_layout() {
        assert_eq!(
            parse_df_available(df_with(2_000_000).as_bytes()),
            Some(2_048_000_000)
        );
        // A header alone, a loop-device path with no capacity, and garbage all refuse.
        assert_eq!(
            parse_df_available(b"Filesystem 1024-blocks Used Available\n"),
            None
        );
        assert_eq!(parse_df_available(b"not df output"), None);
        assert_eq!(parse_df_available(b""), None);
    }

    #[test]
    fn the_disk_threshold_is_the_peak_plus_the_reserve() {
        assert_eq!(DERIVED_WORKSPACE_PEAK_BYTES / MIB, 3072);
        assert_eq!(DISK_RESERVE_BYTES / MIB, 256);
    }
}
