//! A reviewed publication merges at the current storage tip and never forces a ref.

use super::budget;
use super::epoch::{self, Policy};
use super::git::Publisher;
use super::manifest::{Artifact, Manifest};
use crate::application::ports::{ProcessRunner, ProfileSnapshot, WorkspaceSelection};
use crate::configuration::Settings;
use crate::infrastructure::profile_store::{StoreLease, Workspace};
use isolock_cas::SHARD_SIZE_BYTES;
use isolock_plan::{AirlockPlan, PlannedArtifact, PlannedArtifactMetadata};
use std::fs;
use std::path::Path;

/// One reviewed publication request.
pub struct Publication<'a> {
    /// The process boundary Git publication runs on.
    pub processes: &'a dyn ProcessRunner,
    /// Project root every relative path resolves against.
    pub root: &'a Path,
    /// Validated settings describing the storage reference.
    pub settings: &'a Settings,
    /// The explicit profile selection, when publishing a profile.
    pub workspace: &'a WorkspaceSelection,
    /// Exports the currently locked profile for publication.
    pub snapshot: &'a dyn ProfileSnapshot,
    /// Reviewed JSON pins already verified in CAS.
    pub path: &'a Path,
    /// Git remote name, local repository directory, or HTTPS URL.
    pub remote: &'a str,
    /// Reviewed epoch policy, when publication rolls over.
    pub epoch_policy: Option<&'a Path>,
    /// The reviewed ecosystem/package selection.
    pub selection: super::Selection<'a>,
    /// Measure and report the budgets without writing to the reference.
    pub dry_run: bool,
}

pub fn publish(request: Publication<'_>) -> Result<String, String> {
    let Publication {
        processes,
        root,
        settings,
        workspace,
        snapshot,
        path,
        remote,
        epoch_policy,
        selection,
        dry_run,
    } = request;
    // A profile publication names its target first, so the recovery message is publication-specific.
    // An inferred selector is not a request: publishing artifacts must not become
    // profile publication merely because the host platform was filled in.
    // `asked` means the operator named the target. A filled-in profile is not a
    // request either: otherwise `push --manifest` on a single-profile project would
    // look like profile publication purely because inference supplied the name.
    let asked = (workspace.profile.is_some() && !workspace.inferred.profile)
        || (workspace.platform.is_some() && !workspace.inferred.platform);
    if asked {
        // Publication writes to a shared branch, so its target is named rather
        // than inferred. Inference is for reads and materialization, where a
        // wrong guess is discarded; here it would publish under a platform the
        // operator never selected.
        if workspace.inferred.platform || workspace.inferred.profile {
            return Err("profile publication requires --platform and --profile".into());
        }
        if epoch_policy.is_some() {
            return Err("epoch rollover requires a reviewed artifact batch, not profile publication; publish payloads and explicitly replan profile adoption separately".into());
        }
        if selection.registry.is_some() || !selection.packages.is_empty() {
            return Err("profile publication cannot select registry packages".into());
        }
        return super::profiles::publish_profile(
            processes,
            root,
            snapshot,
            &settings.storage.reference,
            remote,
        );
    }
    let manifest =
        Manifest::read(&root.join(path))?.select(selection.registry, selection.packages)?;
    let policy = epoch_policy
        .map(|path| Policy::read(&root.join(path)))
        .transpose()?;
    let mut publisher = Publisher::open(processes, root, remote, &settings.storage.reference)?;
    // A dry run reviews the same tip and stages the same tree, but it stops before the one
    // command that writes: `finish` pushes the generation. Opening the real reference is
    // therefore already the read-only rehearsal, and the reviewed reference itself is a
    // valid name for it, which a private placeholder would not be.
    if !dry_run {
        if let Some(status) = epoch::review(&mut publisher, policy.as_ref(), Some(&manifest))? {
            return Ok(status);
        }
    }
    let workspace = Workspace::new(root, settings);
    let _lease = StoreLease::acquire(&workspace)?;
    let staging = tempfile::tempdir().map_err(|_| "cannot stage sharded publication")?;
    let message = publication_message(&manifest);
    stage_manifest(&mut publisher, &workspace, &manifest, staging.path())?;
    if dry_run {
        // The tree is now staged exactly as the real publication would stage it, so the
        // measurement is the real cost. Nothing has been pushed: every command so far wrote
        // to a private index and object store, and the temp directory is dropped here.
        let measured = measure(&publisher, policy.as_ref())?;
        return Ok(report(&measured, dry_run));
    }
    // Measured against the tree this publication is about to write, so an operator who is
    // one publication away from the ceiling learns that from the output rather than from the
    // next refusal. Fitting is not a precondition here: a reviewed policy exists so that a
    // publication over its budget rolls into a successor, and the successor's own budget is
    // the one that can legitimately refuse.
    let measured = measure(&publisher, policy.as_ref())?;
    let published = match policy {
        Some(policy) => epoch::finish(publisher, policy, &manifest, &message)?,
        None => publisher.finish(&message)?,
    };
    Ok(format!("{published}\n{}", measured.lines().join("\n")))
}

fn publication_message(manifest: &Manifest) -> String {
    let identities = manifest
        .artifacts
        .iter()
        .map(|artifact| {
            if artifact.registry == "conda" {
                format!(
                    "conda/{}=={} [{}]",
                    artifact.name, artifact.version, artifact.filename
                )
            } else {
                format!(
                    "{}/{}=={}",
                    artifact.registry, artifact.name, artifact.version
                )
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    format!("chore(deps): add {identities}")
}

/// Measures one staged generation against the ceiling and, when present, the policy.
fn measure(publisher: &Publisher<'_>, policy: Option<&Policy>) -> Result<budget::Report, String> {
    budget::Report::measure(
        publisher,
        policy.map(|policy| (policy.live_limit(), policy.history_limit())),
    )
}

/// The operator-facing text for a measurement taken instead of a publication.
///
/// It states what the next real publication would do with these numbers, because the
/// decision a dry run exists to inform is whether to review a successor policy now.
fn report(measured: &budget::Report, dry_run: bool) -> String {
    let verdict = if measured.fits() {
        "within budget: a real publication of this batch would append to the current generation"
    } else {
        "over budget: a real publication of this batch would need a reviewed successor policy"
    };
    let head = if dry_run {
        "Dry run: nothing was written"
    } else {
        "Publication budgets"
    };
    format!("{head}\n{}\n{verdict}", measured.lines().join("\n"))
}

fn stage_manifest(
    publisher: &mut Publisher<'_>,
    workspace: &Workspace,
    manifest: &Manifest,
    staging: &Path,
) -> Result<(), String> {
    for artifact in &manifest.artifacts {
        if !workspace
            .cas
            .verified(&artifact.sha256)
            .map_err(|error| error.to_string())?
        {
            return Err("reviewed artifact is missing from CAS; run isolock ingest first".into());
        }
    }
    let mut plan: AirlockPlan = publisher
        .read("plan.json")?
        .map(|bytes| {
            serde_json::from_slice(&bytes).map_err(|_| "published airlock plan is invalid")
        })
        .transpose()?
        .unwrap_or_default();
    for artifact in &manifest.artifacts {
        // A Git blob has a size ceiling, so an artifact above it is published as parts
        // and a manifest rather than refused. Everything below the ceiling keeps the
        // single-blob path, so no published generation changes shape here.
        let source = workspace.cas.path(&artifact.sha256);
        // A payload is published once, into the channel that owns it. Writing every
        // reviewed artifact under `cas/` would give an executable two names for one blob
        // as soon as the profile export republished it, and the live-tree budget counts
        // paths, so the duplicate would be charged as bytes.
        let path = artifact.channel_path();
        let size = fs::metadata(&source)
            .map_err(|_| "cannot inspect a verified CAS artifact for publication")?
            .len();
        if size > SHARD_SIZE_BYTES {
            publisher.put_sharded_file(&path, &source, staging)?;
        } else {
            publisher.put_file(&path, &source, false)?;
        }
        publisher.put_bytes(
            &format!("ingestion/records/{}.json", artifact.key()?.as_str()),
            &json(artifact)?,
            false,
        )?;
        merge_artifact(&mut plan, artifact)?;
    }
    publisher.put_bytes("plan.json", &json(&plan)?, true)?;
    publisher.put_bytes(
        &format!("ingestion/objects/{}.json", manifest.digest()?.as_str()),
        &json(manifest)?,
        false,
    )?;
    Ok(())
}

pub(super) fn json(value: &impl serde::Serialize) -> Result<Vec<u8>, String> {
    let mut bytes =
        serde_json::to_vec_pretty(value).map_err(|_| "cannot serialize storage metadata")?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn same_published_identity(
    registry: isolock_core::Registry,
    previous: &PlannedArtifact,
    previous_metadata: &PlannedArtifactMetadata,
    artifact: &Artifact,
) -> bool {
    if previous.registry != registry {
        return false;
    }
    if registry == isolock_core::Registry::Conda {
        // A Conda archive filename is its exact published identity. Keep different builds
        // side by side, but do not let one filename alias two package identities. Match the
        // proxy's legacy inferred filename when old metadata did not record one.
        let previous_filename = previous_metadata
            .filename
            .clone()
            .unwrap_or_else(|| format!("{}-{}-0.conda", previous.name, previous.version));
        previous_filename == artifact.filename
    } else {
        previous.name == artifact.name && previous.version == artifact.version
    }
}

pub(super) fn merge_artifact(plan: &mut AirlockPlan, artifact: &Artifact) -> Result<(), String> {
    // `plan.json` is the registry packages a proxy serves and a drift check compares against
    // an `AirlockPlan`, whose registry set is the four ecosystems the proxy answers for. A
    // seed is published and retained like any other original — its payload and its record are
    // written above and its restore is verified end to end — but it has no entry here,
    // because nothing could ever serve it from that plan. The profile manifest is what pins a
    // seed's digest, and that is checked on restore.
    if let Some(registry) = artifact.registry() {
        let mut metadata = artifact.metadata.clone();
        metadata.filename = Some(artifact.filename.clone());
        let previous = plan
            .artifacts_with_metadata()
            .find(|(previous, previous_metadata)| {
                same_published_identity(registry, previous, previous_metadata, artifact)
            })
            .map(|(previous, metadata)| (previous.clone(), metadata.clone()));
        if let Some((previous, old_metadata)) = previous {
            if previous.name != artifact.name
                || previous.version != artifact.version
                || previous.digest != artifact.sha256
                || old_metadata != metadata
            {
                return Err(
                    "published package identity already has different bytes or metadata".into(),
                );
            }
        } else {
            plan.add_with_metadata(
                PlannedArtifact {
                    registry,
                    name: artifact.name.clone(),
                    version: artifact.version.clone(),
                    digest: artifact.sha256.clone(),
                },
                metadata,
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{merge_artifact, Artifact};
    use isolock_cas::Sha256Digest;
    use isolock_plan::{AirlockPlan, PlannedArtifactMetadata};
    use serde_json::json;

    fn conda_build(filename: &str, bytes: &[u8], build: &str, build_number: u64) -> Artifact {
        Artifact {
            registry: "conda".into(),
            name: "fastar".into(),
            version: "0.12.0".into(),
            sha256: Sha256Digest::from_bytes(bytes),
            filename: filename.into(),
            source: format!("https://conda.example/{filename}"),
            metadata: PlannedArtifactMetadata {
                filename: Some(filename.into()),
                subdir: Some("linux-64".into()),
                registry_metadata: Some(json!({
                    "package_record": {
                        "name": "fastar",
                        "version": "0.12.0",
                        "build": build,
                        "build_number": build_number,
                        "subdir": "linux-64",
                        "depends": []
                    }
                })),
                ..PlannedArtifactMetadata::default()
            },
            git: None,
        }
    }

    #[test]
    fn conda_builds_coexist_but_an_exact_build_cannot_be_rewritten() {
        let build_three = conda_build(
            "fastar-0.12.0-h12345678_3.conda",
            b"fastar build 3 archive",
            "h12345678_3",
            3,
        );
        let build_four = conda_build(
            "fastar-0.12.0-h12345678_4.conda",
            b"fastar build 4 archive",
            "h12345678_4",
            4,
        );
        let mut plan = AirlockPlan::new();

        merge_artifact(&mut plan, &build_three).unwrap();
        merge_artifact(&mut plan, &build_four).unwrap();
        merge_artifact(&mut plan, &build_three).unwrap();
        assert_eq!(plan.len(), 2, "re-ingesting the same build is idempotent");
        let published = plan
            .artifacts_with_metadata()
            .map(|(artifact, metadata)| {
                (
                    artifact.digest.clone(),
                    metadata.filename.clone(),
                    metadata.registry_metadata.clone(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(published.len(), 2);
        assert_eq!(
            published[0],
            (
                build_three.sha256.clone(),
                Some(build_three.filename.clone()),
                build_three.metadata.registry_metadata.clone(),
            )
        );
        assert_eq!(
            published[1],
            (
                build_four.sha256.clone(),
                Some(build_four.filename.clone()),
                build_four.metadata.registry_metadata.clone(),
            )
        );

        let mut changed_bytes = build_three.clone();
        changed_bytes.sha256 = Sha256Digest::from_bytes(b"rewritten build 3");
        assert!(merge_artifact(&mut plan, &changed_bytes).is_err());

        let mut filename_alias = build_three.clone();
        filename_alias.name = "renamed".into();
        assert!(merge_artifact(&mut plan, &filename_alias).is_err());

        let mut changed_metadata = build_three;
        changed_metadata.metadata.registry_metadata = Some(json!({
            "package_record": {
                "name": "fastar",
                "version": "0.12.0",
                "build": "h12345678_3",
                "build_number": 3,
                "subdir": "linux-64",
                "depends": ["different-dependency"]
            }
        }));
        assert!(merge_artifact(&mut plan, &changed_metadata).is_err());
    }

    #[test]
    fn non_conda_artifact_identity_remains_registry_name_and_version() {
        let mut plan = AirlockPlan::new();
        let original = Artifact {
            registry: "pypi".into(),
            name: "demo".into(),
            version: "1.0.0".into(),
            sha256: Sha256Digest::from_bytes(b"wheel bytes"),
            filename: "demo-1.0.0.whl".into(),
            source: "https://pypi.example/demo-1.0.0.whl".into(),
            metadata: PlannedArtifactMetadata {
                filename: Some("demo-1.0.0.whl".into()),
                ..PlannedArtifactMetadata::default()
            },
            git: None,
        };
        merge_artifact(&mut plan, &original).unwrap();

        let mut variant = original;
        variant.filename = "demo-variant.whl".into();
        variant.sha256 = Sha256Digest::from_bytes(b"different wheel bytes");
        variant.metadata.filename = Some(variant.filename.clone());
        assert!(merge_artifact(&mut plan, &variant).is_err());
    }
}
