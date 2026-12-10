//! Derive a selected, local-file-only Conda workspace; seed Pixi alone links the prefix.
//!
//! Pixi's offline mode intentionally ignores remote mirrors on a cold cache. We therefore
//! derive (and retain) local lock/manifest inputs from the verified selected records. The
//! original project inputs and archives remain immutable and locked in the profile plan.

use super::{archive, payloads};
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
    wheelhouse: Option<&Path>,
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
    derive_workspace(&project, &channel, wheelhouse, manifest)?;
    let prefix = project.join(".pixi/envs").join(environment);
    let public = workspace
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
        .join(".pixi/envs");
    let published = manifest
        .specification
        .published_environment
        .as_deref()
        .unwrap_or(environment);
    let public_prefix = public.join(published);
    let marker = published_marker(&workspace.root, published);
    refuse_unmanaged(&public_prefix, &marker)?;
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
    publish_prefix(&prefix, &public_prefix)?;
    // Published and checked byte for byte, the derived prefix is a second copy of the same
    // 2 GB. Leaving it behind doubled the cost of a restore against a ceiling the gates set
    // themselves, so it goes — but only after the copy proves it holds every file.
    reclaim_derived_prefix(&project, environment, &prefix, &public_prefix)?;
    mark_published(&workspace.root, published)?;
    publish_tool(&workspace.root, manifest.platform.as_str(), "pixi", pixi)?;
    Ok(public_prefix)
}

/// Exposes a verified seed at `.pixi/tools/<platform>/<name>`, beside the environments.
///
/// This is the path developer tooling has always invoked, and nothing wrote it. It is a
/// real executable rather than a link into `.isolock/`: the tool directory is the public
/// surface of a restored toolset, and a link there would make the airlock an implementation
/// detail an operator has to resolve to understand what they are running.
///
/// The bytes are the executable `seeds::provision` already verified and extracted, so the
/// provenance is the seed's archive digest rather than this copy's own. An archived seed
/// hashes differently once unpacked, which is why the published tool is not compared
/// against the pinned digest directly.
fn publish_tool(root: &Path, platform: &str, name: &str, executable: &Path) -> Result<(), String> {
    // Taken as the project directory rather than the environment path it sits beside: an
    // implicit `default` environment makes "the environment path" ambiguous, and getting
    // it wrong publishes the tool one level away from where tooling looks for it.
    let directory = root.join(".pixi/tools").join(platform);
    let destination = directory.join(name);
    if destination.is_dir() {
        return Err(format!(
            "refusing to overwrite an unmanaged tool at {}; move it aside before restoring the profile",
            destination.display()
        ));
    }
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let temporary =
        tempfile::NamedTempFile::new_in(&directory).map_err(|error| error.to_string())?;
    fs::copy(executable, temporary.path()).map_err(|error| error.to_string())?;
    // The copy carries the seed's mode; re-asserting it keeps a restrictive umask from
    // producing a tool that exists but cannot be executed.
    super::archive::executable(temporary.path())?;
    temporary
        .persist(&destination)
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// Publishes the verified prefix at its public path as a relocated copy.
///
/// The verified prefix stays where Pixi built it and keeps its own receipt. This is a
/// second materialisation: a copy at the path developer tooling invokes, with the recorded
/// prefix rewritten to that path.
///
/// It is a copy rather than a link because Pixi compares the directory recorded inside a
/// prefix against the path it was asked about, and a link is resolved before that comparison.
/// A copy alone is not enough either -- it is the relocation that makes the recorded path
/// agree with the new location. Publishing nothing is what `ISO-66` AC-4 recorded as blocked;
/// publishing a link is what made every `pixi run` at the project root fail.
///
/// The public copy is deliberately *not* covered by the receipt. Its content is a function of
/// the verified prefix plus one path substitution, so a digest over it would attest to the
/// substitution rather than to the derivation, and would fail the moment the project moved.
fn publish_prefix(prefix: &Path, public_prefix: &Path) -> Result<(), String> {
    let parent = public_prefix
        .parent()
        .ok_or("published prefix has no parent")?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let staging = tempfile::tempdir_in(parent).map_err(|error| error.to_string())?;
    let staged = staging.path().join("prefix");
    super::relocation::copy_prefix(prefix, &staged)?;
    // Relocation searches for the canonical prefix path, so the staged copy has to be
    // canonicalised before the substitution is attempted.
    let relocated = super::relocation::relocate(&staged, prefix, public_prefix)?;
    if relocated == 0 {
        // A prefix that names nowhere it was built is already relocatable; saying so is
        // better than publishing in silence and having the operator wonder.
        eprintln!("published prefix recorded no absolute references to relocate");
    }
    // `refuse_unmanaged` already decided this path is ours to replace, and `rename` cannot
    // overwrite an existing directory, so the previous publication is cleared first.
    match fs::symlink_metadata(public_prefix) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(public_prefix),
        Ok(_) => fs::remove_file(public_prefix),
        Err(_) => Ok(()),
    }
    .map_err(|error| error.to_string())?;
    fs::rename(&staged, public_prefix).map_err(|error| error.to_string())?;
    Ok(())
}

/// Refuses a public environment path this workspace did not publish.
///
/// A restored prefix is never written into (decision-12), so replacing a tree here means
/// deleting somebody's environment. Two shapes are this workspace's own: the link older
/// releases published, and a directory recorded in `marker` by a previous restore. Anything
/// else is refused by name before an install runs, which is the difference between a stalled
/// restore and a refusal that says what to do about it.
fn refuse_unmanaged(public_prefix: &Path, marker: &Path) -> Result<(), String> {
    let Ok(metadata) = fs::symlink_metadata(public_prefix) else {
        return Ok(());
    };
    if metadata.file_type().is_symlink() || marker.is_file() {
        return Ok(());
    }
    Err("refusing to overwrite an unmanaged Pixi environment; move it aside before restoring the profile".into())
}

/// Records that `published` was produced by this workspace, so a later restore may refresh it.
///
/// The recorded name is the whole of the claim: it says which environment this workspace
/// publishes, not that any directory claiming that name is ours. The marker is removed by
/// nothing, because losing it only means the next restore asks the operator to move the tree
/// aside, which is the safe direction.
fn mark_published(root: &Path, published: &str) -> Result<(), String> {
    let marker = published_marker(root, published);
    if let Some(parent) = marker.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    profile_store::write_file(
        &marker,
        b"{\"schema-version\":1,\n \"published-by\":\"isolock\"}\n",
        true,
    )
}

/// Removes the derived workspace's own environment after a successful publication.
///
/// The workspace directory itself stays: its `pixi.toml`, `pixi.lock`, and `pixi-config.toml`
/// are the immutable inputs a later run compares against, and clearing them would make every
/// sync look like a first sync. Only the installed environment under it is a duplicate of the
/// published one, and only that is removed.
///
/// The removal is guarded by a comparison first. If the published prefix is somehow not the
/// tree that was just verified, deleting the source would destroy the only good copy, so a
/// mismatch leaves both in place and fails the sync loudly instead.
fn reclaim_derived_prefix(
    project: &Path,
    environment: &str,
    prefix: &Path,
    public_prefix: &Path,
) -> Result<(), String> {
    if !super::relocation::is_relocated_copy(prefix, public_prefix, prefix, public_prefix)? {
        return Err(format!(
            "published prefix {} is not the verified tree at {}; leaving both in place",
            public_prefix.display(),
            prefix.display()
        ));
    }
    let path = project.join(".pixi/envs").join(environment);
    if path != prefix {
        return Ok(());
    }
    if path.is_dir() {
        fs::remove_dir_all(&path).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn published_marker(root: &Path, published: &str) -> PathBuf {
    root.join(".isolock/published")
        .join(format!("{published}.json"))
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

/// Refuses a locked wheel the derived workspace cannot offer Pixi.
///
/// Pixi resolves a `path` dependency from the file it is pointed at, so the wheels have to be
/// present before the install runs. They are published by `payloads::wheels`, which seals and
/// verifies them, so this only checks the correspondence between that tree and the closure.
fn staged_wheels(
    wheelhouse: &Path,
    manifest: &ProfileManifest,
) -> Result<Vec<(String, PathBuf)>, String> {
    let mut staged = Vec::new();
    for artifact in manifest
        .artifacts
        .iter()
        .filter(|artifact| artifact.kind == ArtifactKind::Wheel)
    {
        let path = wheelhouse.join(&artifact.filename);
        if !path.is_file() {
            return Err(format!(
                "locked wheel {} is missing from the published wheelhouse",
                artifact.filename
            ));
        }
        staged.push((artifact.name.clone(), path));
    }
    Ok(staged)
}

fn derive_workspace(
    project: &Path,
    channels: &Path,
    wheelhouse: Option<&Path>,
    manifest: &ProfileManifest,
) -> Result<(), String> {
    let environment = manifest
        .specification
        .environment
        .as_deref()
        .ok_or("missing Pixi environment")?;
    let solved = conda_solve(channels, manifest)?;
    // `install` is only reached for a Pixi profile, so a wheelhouse here is this profile's.
    let wheels = match wheelhouse {
        Some(wheelhouse) => staged_wheels(wheelhouse, manifest)?,
        None => Vec::new(),
    };
    let manifest_toml = workspace_manifest(
        environment,
        &manifest.platform,
        &solved.channels,
        solved.dependencies,
        &wheels,
    );
    let mut entries = solved.locations;
    let mut wheel_packages = Vec::new();
    for (name, path) in &wheels {
        let artifact = manifest
            .artifacts
            .iter()
            .find(|artifact| artifact.kind == ArtifactKind::Wheel && artifact.name == *name)
            .ok_or("staged wheel is not in the selected closure")?;
        // Pixi identifies a path dependency by the path it was given, so the lock records the
        // same string the manifest does. One derivation writes both, so they cannot disagree.
        let location = path.to_string_lossy().into_owned();
        entries.push(serde_json::json!({"pypi": location}));
        wheel_packages.push(serde_json::json!({
            "pypi": location,
            "name": artifact.name,
            "version": artifact.version,
        }));
    }
    let mut packages = solved.packages;
    packages.extend(wheel_packages);
    let selected = serde_json::json!({
        "channels": solved.channels.iter().map(|url| serde_json::json!({"url": url})).collect::<Vec<_>>(),
        // The wheels are path dependencies, so no index is consulted; the entry is what Pixi
        // expects in a lock that also lists PyPI packages, and it is the default one.
        "indexes": PINDEXES,
        "packages": { &manifest.platform: entries },
    });
    // Pixi validates its implicit default environment too, even when installing a
    // named environment. It references the exact same closure and is never installed.
    let environments = BTreeMap::from([("default", &selected), (environment, &selected)]);
    let lock = lock_document(&manifest.platform, environments, packages)?;
    profile_store::write_file(
        &project.join("pixi.toml"),
        toml::to_string(&manifest_toml)
            .map_err(|error| error.to_string())?
            .as_bytes(),
        true,
    )?;
    profile_store::write_file(&project.join("pixi.lock"), &lock, true)
}

/// The Conda half of a derived workspace: the channel URLs, the manifest entries, the lock's
/// package list, and the per-environment package locations.
struct CondaSolve {
    channels: BTreeSet<String>,
    dependencies: toml::value::Table,
    locations: Vec<serde_json::Value>,
    packages: Vec<serde_json::Value>,
}

fn conda_solve(channels_path: &Path, manifest: &ProfileManifest) -> Result<CondaSolve, String> {
    let mut solved = CondaSolve {
        channels: BTreeSet::new(),
        dependencies: toml::value::Table::new(),
        locations: Vec::new(),
        packages: Vec::new(),
    };
    for artifact in manifest
        .artifacts
        .iter()
        .filter(|artifact| artifact.kind == ArtifactKind::Conda)
    {
        let record = record(artifact);
        let channel = file_url(&channels_path.join(channel_key(artifact)?))?;
        solved.channels.insert(channel.clone());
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
        if solved
            .dependencies
            .insert(artifact.name.clone(), spec)
            .is_some()
        {
            return Err("multiple Conda versions of one package in selected closure".into());
        }
        // The channel URL already ends in a separator, so the subdirectory follows it
        // directly; that is the spelling Pixi records in its own lock.
        let location = format!(
            "{}{}/{}",
            channel,
            record["subdir"].as_str().ok_or("missing subdir")?,
            artifact.filename
        );
        solved
            .locations
            .push(serde_json::json!({"conda": location}));
        let mut package = record.clone();
        package["conda"] = location.into();
        solved.packages.push(package);
    }
    Ok(solved)
}

/// The version Pixi writes once a workspace declares PyPI packages.
///
/// A version 6 lock is still readable, but Pixi upgrades it on sight, and `--locked` treats
/// that upgrade as a workspace it must re-solve. Emitting the current version keeps the
/// install a pure replay of what the plan fixed.
const LOCK_VERSION: u64 = 7;

/// The index a path dependency never reaches, but which a lock listing PyPI packages records.
const PINDEXES: [&str; 1] = ["https://pypi.org/simple"];

fn lock_document(
    platform: &str,
    environments: BTreeMap<&str, &serde_json::Value>,
    packages: Vec<serde_json::Value>,
) -> Result<Vec<u8>, String> {
    let document = serde_json::json!({
        "version": LOCK_VERSION,
        "platforms": [{"name": platform}],
        "environments": environments,
        "packages": packages,
    });
    serde_yaml::to_string(&document)
        .map(String::into_bytes)
        .map_err(|error| error.to_string())
}

fn workspace_manifest(
    environment: &str,
    platform: &str,
    channel_urls: &BTreeSet<String>,
    dependencies: toml::value::Table,
    wheels: &[(String, PathBuf)],
) -> toml::Value {
    let mut table = toml::value::Table::from_iter([
        (
            "workspace".into(),
            toml::Value::Table(toml::value::Table::from_iter([
                ("name".into(), "isolock-selected".into()),
                // Pixi otherwise fetches a conda-to-PyPI name mapping when the workspace has
                // both kinds of dependency, which offline mode cannot do. The mapping only
                // suppresses duplicate installs; the selected closure already resolved them.
                ("conda-pypi-map".into(), false.into()),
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
            "pypi-dependencies".into(),
            toml::Value::Table(toml::value::Table::from_iter(wheels.iter().map(
                |(name, path)| {
                    (
                        name.clone(),
                        toml::Value::Table(toml::value::Table::from_iter([(
                            "path".into(),
                            path.to_string_lossy().into_owned().into(),
                        )])),
                    )
                },
            ))),
        ),
        (
            "environments".into(),
            toml::Value::Table(toml::value::Table::from_iter([(
                environment.into(),
                toml::Value::Array(vec![]),
            )])),
        ),
    ]);
    // An empty `[pypi-dependencies]` header reads as "this profile has PyPI dependencies",
    // which is what sends Pixi looking for a name map it cannot fetch offline. A profile with
    // no wheels must say nothing at all.
    if wheels.is_empty() {
        table.remove("pypi-dependencies");
    }
    toml::Value::Table(table)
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
    use isolock_plan::profile::{Profile, Provider, StorageIdentity};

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

    /// A project root with a restored `ci` environment in place.
    fn project_with(environment: &str) -> (tempfile::TempDir, PathBuf) {
        let root = tempfile::tempdir().expect("temp dir");
        let public = root.path().join(".pixi/envs").join(environment);
        std::fs::create_dir_all(&public).expect("public environment");
        (root, public)
    }

    #[test]
    fn a_verified_seed_is_published_beside_the_environments() {
        use std::os::unix::fs::PermissionsExt as _;
        let (root, _public) = project_with("ci");
        let seed = root.path().join("pixi");
        std::fs::write(&seed, b"#!/bin/sh\necho pixi 0.0.0\n").expect("seed");
        publish_tool(root.path(), "linux-64", "pixi", &seed).expect("published");
        let published = root.path().join(".pixi/tools/linux-64/pixi");
        assert!(published.is_file(), "{published:?}");
        // A copy, not a link into `.isolock/`: the tool directory is the public surface of
        // a restored toolset, so what an operator runs is what is there.
        assert!(!std::fs::symlink_metadata(&published)
            .expect("metadata")
            .file_type()
            .is_symlink());
        assert_eq!(
            std::fs::read(&published).expect("published bytes"),
            std::fs::read(&seed).expect("seed bytes")
        );
        // The seed's own mode is what makes it executable, whatever the umask was.
        assert!(
            std::fs::metadata(&published)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o111
                != 0
        );
    }

    #[test]
    fn publishing_a_tool_twice_leaves_one_current_copy() {
        let (root, _public) = project_with("ci");
        let seed = root.path().join("pixi");
        std::fs::write(&seed, b"old\n").expect("seed");
        publish_tool(root.path(), "linux-64", "pixi", &seed).expect("published");
        // A re-sync restores from a seed that may have been re-derived, so the published
        // tool must follow it rather than keep the bytes from the first restore.
        std::fs::write(&seed, b"new\n").expect("seed");
        publish_tool(root.path(), "linux-64", "pixi", &seed).expect("republished");
        assert_eq!(
            std::fs::read(root.path().join(".pixi/tools/linux-64/pixi")).expect("published"),
            b"new\n"
        );
    }

    #[test]
    fn publishing_refuses_to_replace_an_unmanaged_tool_directory() {
        let (root, _public) = project_with("ci");
        let occupied = root.path().join(".pixi/tools/linux-64/pixi");
        std::fs::create_dir_all(&occupied).expect("unmanaged directory");
        let seed = root.path().join("seed");
        std::fs::write(&seed, b"bytes\n").expect("seed");
        let error = publish_tool(root.path(), "linux-64", "pixi", &seed).expect_err("refused");
        // The message names the path and the remedy: whoever put it there has to move it.
        assert!(error.contains("unmanaged tool"), "{error}");
        assert!(error.contains("pixi"), "{error}");
    }

    #[test]
    fn an_unmanaged_public_environment_is_refused_before_anything_is_installed() {
        let (root, public) = project_with("ci");
        std::fs::remove_dir(&public).expect("removed placeholder");
        std::fs::write(&public, b"not a directory").expect("unmanaged file");
        let error =
            refuse_unmanaged(&public, &published_marker(root.path(), "ci")).expect_err("refused");
        assert!(error.contains("unmanaged Pixi environment"), "{error}");
    }

    #[test]
    fn a_linked_public_environment_is_accepted() {
        let (root, public) = project_with("ci");
        std::fs::remove_dir(&public).expect("removed placeholder");
        std::os::unix::fs::symlink(root.path().join(".pixi/envs/elsewhere"), &public)
            .expect("link");
        // What older releases restored is exactly this shape, so re-syncing must not fail.
        refuse_unmanaged(&public, &published_marker(root.path(), "ci"))
            .expect("a link is a managed shape");
    }

    #[test]
    fn a_published_directory_is_refreshed_instead_of_refused() {
        let (root, public) = project_with("ci");
        std::fs::remove_dir(&public).expect("removed placeholder");
        std::fs::create_dir(&public).expect("published directory");
        // A real directory is what the relocation publishes, so the next restore has to
        // accept it. Without the marker the same shape is refused -- see the test above --
        // which is what keeps this from becoming "any directory is ours".
        let marker = published_marker(root.path(), "ci");
        let error = refuse_unmanaged(&public, &marker).expect_err("refused before publishing");
        assert!(error.contains("unmanaged Pixi environment"), "{error}");
        mark_published(root.path(), "ci").expect("marker");
        refuse_unmanaged(&public, &marker).expect("a published directory is a managed shape");
    }

    /// A manifest with the one Conda record a fake pixi will "install".
    fn manifest_with_conda_package() -> ProfileManifest {
        let mut specification: isolock_plan::profile::Profile = serde_json::from_str(
            r#"{"platforms":["linux-64"],"compose":[],"cargo":{},"environment":"ci",
                "pixi-lock":"pixi.lock","pixi-manifest":"pixi.toml"}"#,
        )
        .expect("reviewed profile");
        specification.provider = isolock_plan::profile::Provider::Pixi;
        let mut manifest = ProfileManifest {
            schema_version: isolock_plan::profile::PROFILE_SCHEMA_VERSION,
            profile: "dev".into(),
            platform: "linux-64".into(),
            configuration_digest: isolock_cas::Sha256Digest::from_bytes(b"reviewed"),
            specification,
            storage: Default::default(),
            inputs: Default::default(),
            artifacts: Vec::new(),
            cargo_payloads: Default::default(),
            constituents: Default::default(),
            materializers: Default::default(),
        };
        manifest.artifacts.push(Artifact {
            kind: ArtifactKind::Conda,
            name: "rust".into(),
            version: "1.0.0".into(),
            platform: "linux-64".into(),
            digest: isolock_cas::Sha256Digest::from_bytes(b"conda bytes"),
            filename: "rust-1.0.0-0.conda".into(),
            source: "https://conda.anaconda.org/conda-forge/linux-64/rust-1.0.0-0.conda".into(),
            // The checksum the derived channel record carries has to be the artifact's
            // own digest, so the fixture states it where the other record fields go.
            metadata: serde_json::json!({
                "record": {
                    "name": "rust",
                    "version": "1.0.0",
                    "build": "0",
                    "build_number": 0,
                    "subdir": "linux-64",
                    "sha256": isolock_cas::Sha256Digest::from_bytes(b"conda bytes").as_str(),
                }
            }),
            integrity: None,
            destinations: Vec::new(),
        });
        manifest
    }

    #[test]
    fn an_install_publishes_the_verified_seed_as_a_platform_tool() {
        let root = tempfile::tempdir().expect("temp dir");
        let workspace = workspace_at(root.path());
        let manifest = manifest_with_conda_package();
        let digest = manifest.digest().expect("digest");
        // A fake pixi stands in for the install: this asserts what Isolock publishes
        // around it, not what Conda does.
        let pixi = root.path().join("pixi-seed");
        std::fs::write(&pixi, b"#!/bin/sh\nexit 0\n").expect("seed");
        // The Conda artifact has to be a verified CAS object, because the derived channel
        // is built by copying the locked bytes rather than by trusting the record.
        let archive = root.path().join("rust-1.0.0-0.conda");
        std::fs::write(&archive, b"conda bytes").expect("archive");
        workspace
            .cas
            .put_file(&manifest.artifacts[0].digest, &archive)
            .expect("cas");
        let prefix = root
            .path()
            .join(".isolock/workspaces")
            .join(digest.as_str())
            .join(".pixi/envs/ci");
        std::fs::create_dir_all(prefix.join("conda-meta")).expect("prefix");
        std::fs::write(
            prefix.join("conda-meta/rust-1.0.0-0.json"),
            serde_json::json!({
                "name": "rust",
                "sha256": manifest.artifacts[0].digest.as_str(),
            })
            .to_string(),
        )
        .expect("record");
        install(
            &FakeProcesses::new().succeeding(),
            &workspace,
            &manifest,
            &pixi,
            None,
        )
        .expect("install");
        // The path developer tooling invokes; nothing wrote it before ISO-66 AC-4.
        let published = root.path().join(".pixi/tools/linux-64/pixi");
        assert!(published.is_file(), "{published:?}");
        assert_eq!(
            std::fs::read(&published).expect("published"),
            std::fs::read(&pixi).expect("seed")
        );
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

    /// A wheel artifact as the plan records it: a name, a version, and a file that exists.
    fn wheel(name: &str, version: &str, filename: &str) -> Artifact {
        Artifact {
            kind: ArtifactKind::Wheel,
            name: name.into(),
            version: version.into(),
            platform: "linux-64".into(),
            digest: isolock_cas::Sha256Digest::from_bytes(filename.as_bytes()),
            filename: filename.into(),
            source: "https://files.pythonhosted.org/packages/".into(),
            metadata: serde_json::Value::Null,
            integrity: None,
            destinations: Vec::new(),
        }
    }

    fn manifest_with_wheels(wheels: Vec<Artifact>) -> ProfileManifest {
        ProfileManifest {
            schema_version: 1,
            profile: "rust-pixi".into(),
            platform: "linux-64".into(),
            configuration_digest: isolock_cas::Sha256Digest::from_bytes(b"configuration"),
            specification: Profile {
                provider: Provider::Pixi,
                environment: Some("ci".into()),
                ..Profile::default()
            },
            storage: StorageIdentity::default(),
            inputs: BTreeMap::new(),
            artifacts: wheels,
            cargo_payloads: BTreeMap::new(),
            constituents: BTreeMap::new(),
            materializers: BTreeMap::new(),
        }
    }

    /// A published wheelhouse holding exactly the files the closure names.
    fn wheelhouse_with(root: &Path, wheels: &[Artifact]) -> PathBuf {
        let wheelhouse = root.join(".isolock/vendor/pypi/key");
        std::fs::create_dir_all(&wheelhouse).expect("wheelhouse");
        for wheel in wheels {
            std::fs::write(wheelhouse.join(&wheel.filename), b"PK\x03\x04").expect("wheel");
        }
        wheelhouse
    }

    #[test]
    fn a_locked_wheel_is_offered_to_pixi_by_path() {
        let root = tempfile::tempdir().expect("temp dir");
        let wheels = vec![
            wheel("alint", "0.22.1", "alint-0.22.1-py3-none-any.whl"),
            wheel("rumdl", "0.3.4", "rumdl-0.3.4-py3-none-any.whl"),
        ];
        let wheelhouse = wheelhouse_with(root.path(), &wheels);
        let manifest = manifest_with_wheels(wheels);
        derive_workspace(
            &root.path().join("workspace"),
            &root.path().join("channel"),
            Some(&wheelhouse),
            &manifest,
        )
        .expect("derived");
        let derived =
            std::fs::read_to_string(root.path().join("workspace/pixi.toml")).expect("manifest");
        // Offline in one line: a path dependency reaches no index, and Pixi is told not to
        // fetch the Conda-to-PyPI name map it would otherwise need to reconcile the two.
        assert!(derived.contains("conda-pypi-map = false"), "{derived}");
        assert!(
            derived.contains("\n[pypi-dependencies.alint]\npath = \""),
            "{derived}"
        );
        assert!(
            derived.contains("alint-0.22.1-py3-none-any.whl\""),
            "{derived}"
        );
        assert!(
            derived.contains("\n[pypi-dependencies.rumdl]\n"),
            "{derived}"
        );
    }

    #[test]
    fn the_lock_records_the_wheels_the_manifest_names() {
        let root = tempfile::tempdir().expect("temp dir");
        let wheels = vec![wheel("alint", "0.22.1", "alint-0.22.1-py3-none-any.whl")];
        let wheelhouse = wheelhouse_with(root.path(), &wheels);
        let manifest = manifest_with_wheels(wheels);
        derive_workspace(
            &root.path().join("workspace"),
            &root.path().join("channel"),
            Some(&wheelhouse),
            &manifest,
        )
        .expect("derived");
        let lock = std::fs::read_to_string(root.path().join("workspace/pixi.lock")).expect("lock");
        // Pixi upgrades a version 6 lock on sight and treats the upgrade as a workspace it
        // must re-solve, which `--locked` refuses. The current version keeps the install a
        // replay of the plan instead of a fresh solve. Key order is not significant here:
        // the document is a mapping, and the serializer canonicalises it.
        assert!(lock.contains("version: 7"), "{lock}");
        assert!(lock.contains("pypi: "), "{lock}");
        assert!(lock.contains("name: alint"), "{lock}");
        assert!(lock.contains("version: 0.22.1"), "{lock}");
        // The same string both sides: Pixi identifies a path dependency by the path it was
        // given, so a lock that spelled it differently would not describe the manifest.
        assert!(lock.contains("alint-0.22.1-py3-none-any.whl"), "{lock}");
    }

    #[test]
    fn a_closure_wheel_missing_from_the_wheelhouse_is_refused() {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = manifest_with_wheels(vec![wheel(
            "alint",
            "0.22.1",
            "alint-0.22.1-py3-none-any.whl",
        )]);
        let empty = root.path().join(".isolock/vendor/pypi/key");
        std::fs::create_dir_all(&empty).expect("wheelhouse");
        let error = derive_workspace(
            &root.path().join("workspace"),
            &root.path().join("channel"),
            Some(&empty),
            &manifest,
        )
        .expect_err("refused");
        assert!(
            error.contains("missing from the published wheelhouse"),
            "{error}"
        );
    }

    #[test]
    fn a_conda_only_profile_emits_no_pypi_section() {
        let root = tempfile::tempdir().expect("temp dir");
        derive_workspace(
            &root.path().join("workspace"),
            &root.path().join("channel"),
            None,
            &manifest_with_wheels(Vec::new()),
        )
        .expect("derived");
        let derived =
            std::fs::read_to_string(root.path().join("workspace/pixi.toml")).expect("manifest");
        // An empty table would still read as "this profile has PyPI dependencies", which is
        // what made Pixi look for a name map it cannot fetch offline.
        assert!(!derived.contains("[pypi-dependencies"), "{derived}");
    }
}
