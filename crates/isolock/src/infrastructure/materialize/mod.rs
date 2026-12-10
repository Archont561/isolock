//! Profile-local launchers over verified seeds, runtime prefixes and shared payloads.

pub(crate) mod archive;
mod conda;
mod launchers;
mod payloads;
mod relocation;
mod seeds;

pub use seeds::bootstrap_manifest;

use crate::application::ports::{Installed, ProcessRunner};
use crate::infrastructure::profile_store::{self, Workspace};
use isolock_cas::{digest_file, Sha256Digest};
use isolock_plan::profile::{
    canonical_digest, ArchiveFormat, Artifact, ArtifactKind, ProfileManifest, Provider,
};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
struct Receipt<'a> {
    schema_version: u32,
    manifest: Sha256Digest,
    profile: &'a str,
    platform: &'a str,
    provider: Provider,
    environment: &'a Option<String>,
    prefix: PathBuf,
    artifacts: &'a [Artifact],
    materializers: &'a BTreeMap<String, u32>,
    linked_artifacts: BTreeMap<String, Vec<Sha256Digest>>,
    payloads: BTreeMap<String, PathBuf>,
    derived_inputs: BTreeMap<PathBuf, Sha256Digest>,
}

#[derive(Default)]
struct Derived {
    seeds: BTreeMap<String, PathBuf>,
    runtimes: BTreeMap<String, PathBuf>,
    cargo: Option<PathBuf>,
    wheels: Option<PathBuf>,
    javascript: Option<PathBuf>,
    pixi_prefix: Option<PathBuf>,
}

impl Derived {
    fn provision(
        processes: &dyn ProcessRunner,
        workspace: &Workspace,
        manifest: &ProfileManifest,
    ) -> Result<Self, String> {
        if manifest.specification.provider == Provider::Composed {
            return Ok(Self::default());
        }
        let seeds = seeds::provision(processes, workspace, manifest)?;
        // Resolved before the install because a Pixi profile with PyPI dependencies has to
        // hand Pixi the wheel files themselves; it cannot reach an index from inside the
        // isolated workspace, and the closure that names those wheels is already sealed.
        let wheels = payloads::wheels(processes, workspace, manifest)?;
        let pixi_prefix = if manifest.specification.provider == Provider::Pixi {
            Some(conda::install(
                processes,
                workspace,
                manifest,
                seeds.get("pixi").ok_or("locked Pixi seed is missing")?,
                wheels.as_deref(),
            )?)
        } else {
            None
        };
        let mut runtimes = BTreeMap::new();
        for artifact in manifest
            .artifacts
            .iter()
            .filter(|artifact| artifact.kind == ArtifactKind::Runtime)
        {
            runtimes.insert(
                artifact.name.clone(),
                runtime(processes, workspace, artifact)?,
            );
        }
        Ok(Self {
            seeds,
            runtimes,
            pixi_prefix,
            cargo: payloads::cargo(processes, workspace, manifest)?,
            wheels,
            javascript: payloads::javascript(processes, workspace, manifest)?,
        })
    }

    fn paths(&self) -> BTreeMap<String, PathBuf> {
        let mut paths = BTreeMap::new();
        for (kind, path) in [
            ("cargo", &self.cargo),
            ("pypi", &self.wheels),
            ("javascript", &self.javascript),
            ("conda-prefix", &self.pixi_prefix),
        ] {
            if let Some(path) = path {
                paths.insert(kind.into(), path.clone());
            }
        }
        for (name, path) in &self.runtimes {
            paths.insert(format!("runtime-{name}"), path.clone());
        }
        paths
    }
}

pub fn install(
    processes: &dyn ProcessRunner,
    workspace: &Workspace,
    manifests: &BTreeMap<String, ProfileManifest>,
    selected: &str,
) -> Result<Installed, String> {
    let manifest = manifests
        .get(selected)
        .ok_or("selected manifest is missing")?;
    let mut progress = Progress::default();
    install_one(processes, workspace, manifests, manifest, &mut progress)?;
    Ok(Installed {
        prefix: progress
            .prefixes
            .remove(selected)
            .ok_or_else(|| "selected profile was not materialized".to_string())?,
        warnings: progress.warnings,
    })
}

/// The accumulating results of a constituent install.
///
/// Passed as one value so recursion carries the state without threading two `&mut` parameters
/// through every call.
#[derive(Default)]
struct Progress {
    prefixes: BTreeMap<String, PathBuf>,
    warnings: Vec<String>,
}

fn install_one(
    processes: &dyn ProcessRunner,
    workspace: &Workspace,
    manifests: &BTreeMap<String, ProfileManifest>,
    manifest: &ProfileManifest,
    progress: &mut Progress,
) -> Result<(), String> {
    if progress.prefixes.contains_key(&manifest.profile) {
        return Ok(());
    }
    for name in manifest.constituents.keys() {
        install_one(
            processes,
            workspace,
            manifests,
            manifests.get(name).ok_or("constituent is missing")?,
            progress,
        )?;
    }
    let digest = manifest.digest()?;
    let destination = workspace
        .root
        .join(".isolock/profiles")
        .join(&manifest.profile)
        .join(&manifest.platform)
        .join(digest.as_str());
    let derived = Derived::provision(processes, workspace, manifest)?;
    if !archive::reusable_profile(&destination, digest.as_str())? {
        let stage = payloads::stage(&destination)?;
        progress
            .warnings
            .extend(launchers::create(&launchers::Scope {
                processes,
                workspace,
                manifest,
                derived: &derived,
                paths: launchers::Paths {
                    stage: stage.path(),
                    destination: &destination,
                },
                prefixes: &progress.prefixes,
            })?);
        archive::seal(stage.path(), digest.as_str())?;
        archive::publish(stage, &destination)?;
    }
    project_javascript(workspace, manifest, &derived)?;
    publish_receipt(workspace, manifest, &destination, &derived)?;
    seeds::link(
        &destination.join("bin"),
        &destination
            .parent()
            .ok_or("profile has no parent")?
            .join("bin"),
    )?;
    profile_store::write_file(
        &workspace
            .root
            .join(".isolock/activate")
            .join(format!("{}-{}", manifest.profile, manifest.platform)),
        format!(". {}\n", payloads::quote(&destination.join("activate"))).as_bytes(),
        false,
    )?;
    profile_store::refresh_roots(workspace, &[])?;
    progress
        .prefixes
        .insert(manifest.profile.clone(), destination);
    Ok(())
}

/// Points the workspace's `node_modules` at this profile's restored tree.
///
/// Only one projection may own the name, so a workspace already pointed elsewhere is refused
/// rather than silently repointed: the other profile's packages would vanish from under code
/// that had been resolving them.
fn project_javascript(
    workspace: &Workspace,
    manifest: &ProfileManifest,
    derived: &Derived,
) -> Result<(), String> {
    let Some(javascript) = &derived.javascript else {
        return Ok(());
    };
    let lock = manifest
        .specification
        .javascript_lock
        .as_deref()
        .map(Path::new)
        .and_then(Path::parent)
        .unwrap_or(Path::new(""));
    let alias = workspace.root.join(lock).join("node_modules");
    let target = javascript.join("node_modules");
    if fs::read_link(&alias).is_ok_and(|current| current != target) {
        return Err("another JavaScript profile owns node_modules; use a separate workspace or explicitly remove the old projection".into());
    }
    seeds::link(&target, &alias)
}

fn publish_receipt(
    workspace: &Workspace,
    manifest: &ProfileManifest,
    destination: &Path,
    derived: &Derived,
) -> Result<(), String> {
    let mut inputs = BTreeMap::new();
    let digest = manifest.digest()?;
    if derived.pixi_prefix.is_some() {
        let project = workspace
            .root
            .join(".isolock/workspaces")
            .join(digest.as_str());
        for name in ["pixi.toml", "pixi.lock", "pixi-config.toml"] {
            let path = project.join(name);
            inputs.insert(
                path.clone(),
                digest_file(&path).map_err(|error| error.to_string())?,
            );
        }
        let seal = workspace
            .root
            .join(".isolock/channels/conda")
            .join(digest.as_str())
            .join(".isolock-tree.json");
        inputs.insert(
            seal.clone(),
            digest_file(&seal).map_err(|error| error.to_string())?,
        );
    }
    let mut paths = derived.paths();
    for child in manifest.constituents.keys() {
        paths.insert(
            format!("constituent-{child}"),
            workspace
                .root
                .join(".isolock/receipts")
                .join(format!("{child}-{}.json", manifest.platform)),
        );
    }
    let receipt = Receipt {
        schema_version: 1,
        manifest: digest,
        profile: &manifest.profile,
        platform: &manifest.platform,
        provider: manifest.specification.provider,
        environment: &manifest.specification.environment,
        prefix: derived
            .pixi_prefix
            .clone()
            .unwrap_or_else(|| destination.into()),
        artifacts: &manifest.artifacts,
        materializers: &manifest.materializers,
        linked_artifacts: linked_artifacts(&manifest.artifacts),
        payloads: paths,
        derived_inputs: inputs,
    };
    profile_store::write_json(
        &workspace
            .root
            .join(".isolock/receipts")
            .join(format!("{}-{}.json", manifest.profile, manifest.platform)),
        &receipt,
        false,
    )
}

fn linked_artifacts(artifacts: &[Artifact]) -> BTreeMap<String, Vec<Sha256Digest>> {
    let mut linked_artifacts: BTreeMap<String, Vec<Sha256Digest>> = BTreeMap::new();
    for artifact in artifacts {
        let kind = match artifact.kind {
            ArtifactKind::Conda => "conda-prefix",
            ArtifactKind::Cargo => "cargo-vendor",
            ArtifactKind::Wheel => "wheelhouse",
            ArtifactKind::Javascript => "node-modules",
            ArtifactKind::Seed => "seeds",
            ArtifactKind::Runtime => "runtimes",
        };
        let digests = linked_artifacts.entry(kind.into()).or_default();
        if !digests.contains(&artifact.digest) {
            digests.push(artifact.digest.clone());
        }
    }
    linked_artifacts
}

fn runtime(
    processes: &dyn ProcessRunner,
    workspace: &Workspace,
    artifact: &Artifact,
) -> Result<PathBuf, String> {
    let key = canonical_digest(&(1, artifact))?;
    let destination = workspace.root.join(".isolock/runtimes").join(key.as_str());
    let entry = artifact
        .metadata
        .get("entry")
        .and_then(serde_json::Value::as_str);
    if !archive::reusable(&destination, key.as_str())? {
        let stage = payloads::stage(&destination)?;
        if archive::tool_format(artifact)? == ArchiveFormat::Raw {
            if !workspace
                .cas
                .verified(&artifact.digest)
                .map_err(|error| error.to_string())?
            {
                return Err("runtime is missing from CAS".into());
            }
            fs::copy(
                workspace.cas.path(&artifact.digest),
                stage.path().join(&artifact.name),
            )
            .map_err(|error| error.to_string())?;
            if digest_file(&stage.path().join(&artifact.name)).map_err(|error| error.to_string())?
                != artifact.digest
            {
                return Err("runtime changed while copying".into());
            }
            archive::executable(&stage.path().join(&artifact.name))?;
        } else {
            archive::unpack(processes, &workspace.cas, artifact, stage.path())?;
        }
        archive::seal(stage.path(), key.as_str())?;
        archive::publish(stage, &destination)?;
    }
    Ok(if archive::tool_format(artifact)? == ArchiveFormat::Raw {
        destination.join(&artifact.name)
    } else {
        entry.map_or(destination.clone(), |entry| destination.join(entry))
    })
}

fn executable(prefix: &Path, name: &str) -> Result<PathBuf, String> {
    let path = prefix.join("bin").join(name);
    if !path.is_file() {
        return Err(format!(
            "verified runtime prefix does not provide bin/{name}; host fallback is forbidden"
        ));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::configuration::Settings;

    /// The profile this repository ships, reduced to the fields the launchers read.
    ///
    /// Copying the shape by hand is how the first version of these tests ended up asserting
    /// against fields the planner never writes, so the fixture is the real plan with the
    /// payloads, seeds and Cargo closure removed.
    const MANIFEST: &str = r#"{
  "schema-version": 1,
  "profile": "py",
  "platform": "linux-64",
  "configuration-digest": "330e24e0f30892d0186ea75df28f7e171d8baf25296e8dc2a6160435367f18ed",
  "specification": {
    "provider": "pixi",
    "platforms": [
      "linux-64"
    ],
    "environment": "ci",
    "pixi-lock": "pixi.lock",
    "pixi-manifest": "pixi.toml",
    "cargo-lock": null,
    "pypi-lock": null,
    "javascript-lock": null,
    "catalog": null,
    "compose": [],
    "seeds": {},
    "runtimes": {},
    "cargo": {
      "cargo-version": "1.100.0",
      "target": "x86_64-unknown-linux-gnu",
      "features": [],
      "all-features": false
    },
    "cargo-git": [],
    "platform-tools": {}
  },
  "storage": {
    "kind": "git",
    "repository": "https://github.com/Archont561/isolock.git",
    "reference": "isolock/v1",
    "commit": "9ae66787254916a68818886de3d86c2e90d6ff65"
  },
  "inputs": {},
  "artifacts": [
    {
      "kind": "conda",
      "name": "python",
      "version": "3.11.0",
      "platform": "linux-64",
      "digest": "1111111111111111111111111111111111111111111111111111111111111111",
      "filename": "python-3.11.0.conda",
      "source": "https://conda.anaconda.org/conda-forge/linux-64/python-3.11.0.conda",
      "metadata": null,
      "integrity": null,
      "destinations": []
    }
  ],
  "cargo-payloads": {},
  "constituents": {},
  "materializers": {
    "cargo": 1,
    "conda": 1,
    "pixi": 1,
    "seed": 1,
    "seeds": 1,
    "wheel": 1
  }
}"#;

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "isolock-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("a clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).expect("a workspace root");
        root
    }

    /// The seed and interpreter a launcher needs in order to be written at all.
    /// Neither test is about provisioning; they differ only in whether a wheelhouse exists.
    fn derived(root: &Path, wheels: Option<PathBuf>) -> Derived {
        let seed = root.join("seed-isolock");
        std::fs::write(&seed, "#!/bin/sh\n").expect("a seed");
        let prefix = root.join("prefix");
        std::fs::create_dir_all(prefix.join("bin")).expect("a bin directory");
        std::fs::write(prefix.join("bin/python"), "#!/bin/sh\n").expect("a python");
        let mut seeds = BTreeMap::new();
        seeds.insert("isolock".to_owned(), seed);
        Derived {
            seeds,
            pixi_prefix: Some(prefix),
            wheels,
            ..Derived::default()
        }
    }

    fn materialize(root: &Path, derived: &Derived) -> (Result<Vec<String>, String>, PathBuf) {
        // The interpreter is a shell script, so it exits successfully for every probe unless a
        // test says otherwise; `pip` presence is the only thing `provides_pip` can observe.
        materialize_with(
            root,
            derived,
            &crate::application::ports::fakes::FakeProcesses::new().succeeding(),
        )
    }

    fn materialize_with(
        root: &Path,
        derived: &Derived,
        processes: &dyn crate::application::ports::ProcessRunner,
    ) -> (Result<Vec<String>, String>, PathBuf) {
        let manifest: ProfileManifest = serde_json::from_str(MANIFEST).expect("a profile manifest");
        let workspace = Workspace::new(root, &Settings::default());
        let stage = root.join("stage");
        std::fs::create_dir_all(&stage).expect("a stage");
        let destination = root.join("destination");
        let outcome = launchers::create(&launchers::Scope {
            processes,
            workspace: &workspace,
            manifest: &manifest,
            derived,
            paths: launchers::Paths {
                stage: &stage,
                destination: &destination,
            },
            prefixes: &BTreeMap::new(),
        });
        (outcome, stage)
    }

    /// A Conda Python with no PyPI closure is a complete profile.
    ///
    /// `payloads::wheels` returns `None` for exactly this shape — no wheels, no `pypi-lock`, no
    /// Python runtime seed — and the install launcher used to demand that `None` as though it
    /// were a missing wheelhouse. The report that found this described it as "a locked wheelhouse
    /// is required" for a profile that pins no wheels at all.
    #[test]
    fn a_conda_python_without_wheels_materializes_without_a_wheelhouse() {
        let root = scratch("python");
        let derived = derived(&root, None);
        let (outcome, stage) = materialize(&root, &derived);
        assert!(
            outcome.is_ok(),
            "a Conda Python with no wheels must materialize: {outcome:?}"
        );
        assert!(
            !stage.join("bin/pip").exists(),
            "no install launcher may be written when there is nothing for it to install"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A restored Python that cannot import pip is reported when the profile is prepared.
    ///
    /// The interpreter here is the fixture's shell script, so the probe's verdict is decided by
    /// the fake: this asserts the wiring — that a failing `import pip` becomes a warning on the
    /// profile — not the interpreter's actual contents.
    #[test]
    fn a_restored_python_without_pip_reports_it_at_materialization() {
        let root = scratch("pip-missing");
        let derived = derived(&root, None);
        let processes = crate::application::ports::fakes::FakeProcesses::new()
            .failing_because(1, "No module named pip");
        let (outcome, _stage) = materialize_with(&root, &derived, &processes);
        let warnings = outcome.expect("a Python without pip still materializes");
        assert_eq!(
            warnings.len(),
            1,
            "one warning, not a silent pass: {warnings:?}"
        );
        assert!(
            warnings[0].contains("no pip"),
            "the warning must name the condition: {warnings:?}"
        );
        assert!(
            warnings[0].contains("python -m pip install"),
            "the warning must name what will fail, not just that something might: {warnings:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A profile that pins wheels is not asked about pip, because its launcher is the answer.
    ///
    /// Without this, an implementation that warned unconditionally would pass the test above
    /// while telling every wheel-bearing profile about a problem it does not have.
    #[test]
    fn a_wheel_profile_is_not_probed_for_pip() {
        let root = scratch("pip-present");
        let wheels = root.join("wheelhouse");
        std::fs::create_dir_all(&wheels).expect("a wheelhouse");
        let derived = derived(&root, Some(wheels));
        let processes = crate::application::ports::fakes::FakeProcesses::new().succeeding();
        let (outcome, _stage) = materialize_with(&root, &derived, &processes);
        assert_eq!(
            outcome.expect("a wheel profile materializes"),
            Vec::<String>::new()
        );
        assert!(
            processes
                .invocations()
                .iter()
                .all(|invocation| !invocation.arguments().contains("import pip")),
            "a wheel profile has no reason to interrogate its interpreter: {:?}",
            processes.programs()
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The same profile with a wheelhouse keeps the install launcher, so the fix above cannot
    /// quietly drop pip for profiles that do pin wheels.
    #[test]
    fn a_python_with_wheels_still_gets_an_install_launcher() {
        let root = scratch("wheelhouse");
        let wheels = root.join("wheelhouse");
        std::fs::create_dir_all(&wheels).expect("a wheelhouse");
        let derived = derived(&root, Some(wheels.clone()));
        let (outcome, stage) = materialize(&root, &derived);
        assert!(
            outcome.is_ok(),
            "a Python profile with wheels materializes: {outcome:?}"
        );
        let script = std::fs::read_to_string(stage.join("bin/pip"))
            .expect("a Python profile with wheels keeps its install launcher");
        assert!(
            script.contains(&wheels.to_string_lossy().to_string()),
            "the install launcher must find the locked wheels, not any wheelhouse on the host"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
