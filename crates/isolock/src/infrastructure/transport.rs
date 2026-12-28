//! Selective directory transport and an explicitly reported full-snapshot Git fallback.

use crate::application::ports::{
    BlobStore, ProcessOutput, ProcessRequest, ProcessRunner, UseCaseResult,
};
use crate::configuration::{ConfigurationError, Storage, Transport};
use crate::infrastructure::profile_store;
use isolock_cas::{FileStore, Sha256Digest};
use isolock_plan::profile::{canonical_digest, Channel, ProfileManifest, StorageIdentity};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub enum Snapshot {
    Directory(PathBuf),
    Git { repository: PathBuf, commit: String },
}

pub fn identity(
    processes: &dyn ProcessRunner,
    root: &Path,
    storage: &Storage,
    locked: Option<&StorageIdentity>,
) -> Result<StorageIdentity, String> {
    if storage.transport == Transport::Directory {
        if locked.is_some_and(|identity| identity.kind != "directory") {
            return Err("locked input changed: storage.kind".into());
        }
        return Ok(StorageIdentity {
            reference: Some(storage.reference.clone()),
            ..StorageIdentity::default()
        });
    }
    let source = storage
        .source
        .as_deref()
        .ok_or("Git transport requires storage.source")?;
    if let Some(locked) = locked {
        if locked.kind != "git"
            || locked.repository.as_deref() != Some(source)
            || locked.reference.as_deref() != Some(&storage.reference)
        {
            return Err("locked input changed: storage.repository or storage.reference".into());
        }
        return Ok(locked.clone());
    }
    let snapshot = git_snapshot(processes, root, source, &storage.reference)?;
    let Snapshot::Git { commit, .. } = snapshot else {
        return Err("Git snapshot was not created".into());
    };
    Ok(StorageIdentity {
        kind: "git".into(),
        repository: Some(source.into()),
        reference: Some(storage.reference.clone()),
        commit: Some(commit),
    })
}

pub fn snapshot(
    processes: &dyn ProcessRunner,
    root: &Path,
    storage: &Storage,
    locked: Option<&StorageIdentity>,
) -> Result<Snapshot, String> {
    let source = storage
        .source
        .as_deref()
        .ok_or("no artifact source configured; populate CAS or configure storage.source")?;
    match storage.transport {
        Transport::Directory => Ok(Snapshot::Directory(
            crate::infrastructure::config::absolute(root, Path::new(source)),
        )),
        Transport::Git => {
            let floor = if let Some(identity) = locked {
                if identity.kind != "git"
                    || identity.repository.as_deref() != Some(source)
                    || identity.reference.as_deref() != Some(&storage.reference)
                {
                    return Err(
                        "locked input changed: storage.repository or storage.reference".into(),
                    );
                }
                let commit = identity
                    .commit
                    .as_deref()
                    .ok_or("Git profile plan has no pinned storage commit")?;
                if !isolock_core::is_full_commit(commit) {
                    return Err("invalid pinned Git storage commit".into());
                }
                Some(commit)
            } else {
                None
            };
            // Resolve the configured ref, not the plan's commit. The immutable plan
            // commit is a history floor: newer publications may add the selected bytes,
            // but a ref reset that drops the floor must never satisfy the lock.
            let snapshot = git_snapshot(processes, root, source, &storage.reference)?;
            if let (Some(floor), Snapshot::Git { repository, commit }) = (floor, &snapshot) {
                ensure_floor(processes, repository, storage, floor, commit)?;
            }
            Ok(snapshot)
        }
    }
}

fn git_snapshot(
    processes: &dyn ProcessRunner,
    root: &Path,
    source: &str,
    reference: &str,
) -> Result<Snapshot, String> {
    if source.starts_with('-')
        || reference.starts_with('-')
        || reference.contains(['\0', '\n', '\r', ':'])
    {
        return Err("invalid Git source or reference".into());
    }
    let key = canonical_digest(&source)?;
    let repository = root.join(".isolock/transport").join(key.as_str());
    fs::create_dir_all(&repository).map_err(|error| error.to_string())?;
    git(processes, &repository, &["init", "--bare", "--quiet"])?;
    eprintln!("isolock transport: Git fallback fetches a broader storage snapshot; profile selection is local, not blob-selective transfer");
    git(
        processes,
        &repository,
        &[
            "fetch",
            "--quiet",
            "--depth=1",
            "--no-tags",
            "--",
            source,
            reference,
        ],
    )?;
    let commit = resolved_head(processes, &repository)?;
    Ok(Snapshot::Git { repository, commit })
}

/// Requires the plan's storage commit to be reachable from the configured ref head.
///
/// The transport initially fetches a shallow head so ordinary restores do not import the
/// storage ref's entire history. When the locked floor is older, it deepens only as far as
/// needed, doubling the requested depth. A shallow boundary left by an earlier fetch is
/// considered only when it lies on this head's ancestry, so unrelated cached shallow tips
/// cannot make an unrelated ref look like it has more history to inspect.
fn ensure_floor(
    processes: &dyn ProcessRunner,
    repository: &Path,
    storage: &Storage,
    floor: &str,
    head: &str,
) -> Result<(), String> {
    let source = storage
        .source
        .as_deref()
        .ok_or("Git transport requires storage.source")?;
    let reference = storage.reference.as_str();
    let mut deepen = 32_u32;
    loop {
        if git_has_commit(processes, repository, floor)?
            && git_is_ancestor(processes, repository, floor, head)?
        {
            return Ok(());
        }
        if !has_shallow_ancestor(processes, repository, head)? {
            return Err(format!(
                "configured Git reference {reference} at {head} does not contain pinned storage commit {floor} in its history; refusing to fetch profile artifacts"
            ));
        }
        let before = shallow_state(repository)?;
        let deepen_argument = format!("--deepen={deepen}");
        git(
            processes,
            repository,
            &[
                "fetch",
                "--quiet",
                "--no-tags",
                &deepen_argument,
                "--",
                source,
                reference,
            ],
        )?;
        let fetched_head = resolved_head(processes, repository)?;
        if fetched_head != head {
            return Err(format!(
                "configured Git reference {reference} moved from {head} to {fetched_head} while verifying pinned storage commit {floor}; retry the fetch"
            ));
        }
        if shallow_state(repository)? == before {
            return Err(format!(
                "configured Git reference {reference} cannot provide pinned storage commit {floor}; history stopped before the pinned snapshot"
            ));
        }
        deepen = deepen.checked_mul(2).ok_or_else(|| {
            format!(
                "cannot establish whether configured Git reference {reference} contains pinned storage commit {floor}; history exceeds the supported fetch depth"
            )
        })?;
    }
}

fn resolved_head(processes: &dyn ProcessRunner, repository: &Path) -> Result<String, String> {
    let commit = String::from_utf8(git(
        processes,
        repository,
        &["rev-parse", "--verify", "FETCH_HEAD^{commit}"],
    )?)
    .map_err(|_| "Git commit is not UTF-8")?
    .trim()
    .to_owned();
    // Shares the rule with the pin validators, which also require lowercase: an
    // uppercase SHA is the same commit, so accepting it would let the same
    // revision produce two spellings of one snapshot.
    if !isolock_core::is_full_commit(&commit) {
        return Err("invalid resolved Git commit".into());
    }
    Ok(commit)
}

fn git_has_commit(
    processes: &dyn ProcessRunner,
    repository: &Path,
    commit: &str,
) -> Result<bool, String> {
    let expression = format!("{commit}^{{commit}}");
    let output = git_command(
        processes,
        repository,
        &["rev-parse", "--verify", "--quiet", &expression],
    )?;
    match output.code {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(command_failure("cannot inspect pinned Git commit", &output)),
    }
}

fn git_is_ancestor(
    processes: &dyn ProcessRunner,
    repository: &Path,
    ancestor: &str,
    descendant: &str,
) -> Result<bool, String> {
    let output = git_command(
        processes,
        repository,
        &["merge-base", "--is-ancestor", ancestor, descendant],
    )?;
    match output.code {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(command_failure(
            "cannot verify Git snapshot ancestry",
            &output,
        )),
    }
}

fn has_shallow_ancestor(
    processes: &dyn ProcessRunner,
    repository: &Path,
    head: &str,
) -> Result<bool, String> {
    let state = shallow_state(repository)?;
    for boundary in state.lines() {
        if git_is_ancestor(processes, repository, boundary, head)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn shallow_state(repository: &Path) -> Result<String, String> {
    match fs::read_to_string(repository.join("shallow")) {
        Ok(state) => Ok(state),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(format!("cannot inspect Git shallow history: {error}")),
    }
}

fn git_command(
    processes: &dyn ProcessRunner,
    repository: &Path,
    arguments: &[&str],
) -> Result<ProcessOutput, String> {
    processes
        .run(
            &ProcessRequest::new("git")
                .argument("-C")
                .argument(repository.to_string_lossy())
                .arguments(arguments.iter().copied()),
        )
        .map_err(|failure| format!("cannot start Git transport: {failure}"))
}

fn command_failure(prefix: &str, output: &ProcessOutput) -> String {
    let detail = String::from_utf8_lossy(&output.stderr);
    let detail = detail.trim();
    if detail.is_empty() {
        prefix.into()
    } else {
        format!("{prefix}: {detail}")
    }
}

fn git(
    processes: &dyn ProcessRunner,
    repository: &Path,
    arguments: &[&str],
) -> Result<Vec<u8>, String> {
    let output = git_command(processes, repository, arguments)?;
    if !output.success {
        // Git's own message is the actionable part, for the same reason publication reports it:
        // a refused shallow fetch, a server that will not serve a commit by id, and a missing
        // repository all fail here and need different fixes. Without it the operator learns
        // only that a transport that works by hand failed inside the tool.
        return Err(command_failure(
            "Git transport failed; check the source, reference and repository access",
            &output,
        ));
    }
    Ok(output.stdout)
}

impl Snapshot {
    pub fn manifest(
        &self,
        processes: &dyn ProcessRunner,
        digest: &Sha256Digest,
    ) -> Result<ProfileManifest, String> {
        let relative = format!("plans/objects/{}.json", digest.as_str());
        let bytes = match self {
            Self::Directory(root) => fs::read(root.join(relative)).map_err(|_| {
                "selected manifest is not available from the directory source".to_owned()
            })?,
            Self::Git { repository, commit } => git(
                processes,
                repository,
                &["show", &format!("{commit}:{relative}")],
            )?,
        };
        profile_store::decode(&bytes, Some(digest))
    }
    pub fn copy_blob(
        &self,
        processes: &dyn ProcessRunner,
        store: &mut dyn BlobStore,
        digest: &Sha256Digest,
        channel: Channel,
    ) -> Result<bool, String> {
        if store.holds(digest).map_err(String::from)? {
            return Ok(false);
        }
        match self {
            Self::Directory(root) => {
                // A digest is stored in exactly one channel, so a miss in the owning
                // tree is a miss everywhere rather than a reason to search the other.
                // The bytes are re-hashed before they are trusted: a path name is not
                // evidence that the file there is the artifact.
                let source = directory_blob(root, digest, channel)
                    .filter(|path| {
                        isolock_cas::digest_file(path).is_ok_and(|found| found == *digest)
                    })
                    .ok_or_else(|| format!("source is missing artifact {}", digest.as_str()))?;
                store
                    .put_file(digest, &source)
                    .map(|()| true)
                    .map_err(String::from)
            }
            Self::Git { repository, commit } => {
                // The blob streams straight from Git into CAS, so a large artifact is
                // never buffered whole.
                //
                // An executable is read from its own channel, falling back to the
                // pre-split tree: generations published before the split keep every
                // blob under cas/ and are immutable. A reviewed artifact never falls
                // back, because nothing was ever stored anywhere else for it.
                let mut result = Ok(());
                let path = if channel == Channel::Tools
                    && !git_object(processes, repository, commit, &channel.path(digest))
                {
                    format!("cas/{}", digest.sharded_path())
                } else {
                    channel.path(digest)
                };
                // An artifact larger than one Git blob was published as parts plus a
                // manifest, so the single-blob path is absent and the shard set is the
                // real source. Trying the plain path first costs one `git show` on a
                // missing object and keeps every unsharded generation on its original
                // path.
                if git_object(
                    processes,
                    repository,
                    commit,
                    &format!(
                        "{path}{}",
                        crate::infrastructure::ingestion::manifest_suffix
                    ),
                ) {
                    return copy_sharded_blob(processes, store, digest, self, &path);
                }
                let output = processes
                    .run_streaming(
                        &ProcessRequest::new("git")
                            .argument("-C")
                            .argument(repository.to_string_lossy())
                            .arguments(["show".to_owned(), format!("{commit}:{path}")]),
                        &mut |stream| {
                            let stream = stream.ok_or("Git blob stream is unavailable")?;
                            result = store.put_reader(digest, stream).map_err(String::from);
                            result.clone()
                        },
                    )
                    .map_err(|_| "cannot start Git blob retrieval")?;
                if !output.success {
                    return Err(format!(
                        "Git source is missing or cannot read artifact {}",
                        digest.as_str()
                    ));
                }
                result.map(|()| true)
            }
        }
    }
}

/// Fetch and verify the manifest graph before copying any payload bytes.
///
/// # Errors
/// Returns a message when a manifest is missing, mismatched, or the graph is inconsistent.
pub fn fetch_graph(
    processes: &dyn ProcessRunner,
    workspace: &mut dyn BlobStore,
    source: &Snapshot,
    digest: &Sha256Digest,
) -> Result<BTreeMap<String, ProfileManifest>, String> {
    let mut queue = vec![digest.clone()];
    let mut seen = BTreeSet::new();
    let mut manifests = BTreeMap::new();
    while let Some(digest) = queue.pop() {
        if !seen.insert(digest.as_str().to_owned()) {
            continue;
        }
        let manifest = source.manifest(processes, &digest)?;
        for child in manifest.constituents.values() {
            queue.push(child.clone());
        }
        if manifests
            .insert(manifest.profile.clone(), manifest)
            .is_some()
        {
            return Err("conflicting profile manifests in source graph".into());
        }
    }
    for manifest in manifests.values() {
        for (name, digest) in &manifest.constituents {
            let child = manifests
                .get(name)
                .ok_or("source is missing a constituent manifest")?;
            if child.digest()? != *digest || child.platform != manifest.platform {
                return Err("constituent manifest identity mismatch".into());
            }
        }
        workspace.write_manifest(manifest).map_err(String::from)?;
    }
    Ok(manifests)
}

/// Copies every reachable payload into CAS.
///
/// # Errors
/// Returns a message when a payload is missing from the source or cannot be stored.
pub fn fetch_blobs(
    processes: &dyn ProcessRunner,
    workspace: &mut dyn BlobStore,
    source: &Snapshot,
    manifests: &BTreeMap<String, ProfileManifest>,
) -> Result<usize, String> {
    let mut count = 0;
    for (digest, channel) in profile_store::reachable_channels(manifests) {
        let sha = Sha256Digest::parse(&digest).map_err(str::to_owned)?;
        if source
            .copy_blob(processes, workspace, &sha, channel)
            .map_err(|error| name_missing(&error, &sha, manifests))?
        {
            count += 1;
        }
    }
    Ok(count)
}

/// Names the artifacts an unnamed payload failure is about.
///
/// A seed and a runtime are provisioned from `platform-tools` and are the two artifacts a
/// reviewer is most likely to have never seen published, so "cannot read artifact <digest>"
/// leaves them with nothing to act on: a digest identifies bytes, not the tool whose absence
/// stopped the restore. The transport knows only digests, so the names come from the
/// manifests it was already handed. A payload that names no artifact is reported unchanged,
/// because inventing a name would be worse than the digest.
fn name_missing(
    error: &str,
    digest: &Sha256Digest,
    manifests: &BTreeMap<String, ProfileManifest>,
) -> String {
    if !error.contains("missing") && !error.contains("cannot read") {
        return error.to_owned();
    }
    let names: BTreeSet<String> = manifests
        .values()
        .flat_map(|manifest| manifest.artifacts.iter())
        .filter(|artifact| &artifact.digest == digest)
        .map(|artifact| {
            let kind = match artifact.kind {
                isolock_plan::profile::ArtifactKind::Seed => "seed ",
                isolock_plan::profile::ArtifactKind::Runtime => "runtime ",
                _ => "",
            };
            format!("{kind}{} {}", artifact.name, artifact.version)
        })
        .collect();
    if names.is_empty() {
        return error.to_owned();
    }
    format!(
        "{error} ({}: {})",
        if names.len() == 1 {
            "artifact"
        } else {
            "artifacts"
        },
        names.into_iter().collect::<Vec<_>>().join(", ")
    )
}

/// Writes the selected graph as an offline directory snapshot.
///
/// # Errors
/// Returns a message when a blob is absent or a file cannot be written.
pub fn export(
    workspace: &mut dyn BlobStore,
    manifests: &BTreeMap<String, ProfileManifest>,
    output: &Path,
) -> Result<(), String> {
    // Each digest is written into the channel that owns it, so the exported tree
    // already has the layout a published generation has: reviewed artifacts under
    // cas/ and executables under cas/tools/.
    // The closure has two halves and a caller can only act if it is told which one is short:
    // an artifact is fetched from its registry, while an input is a project file published by
    // supplying it. Reporting both as "missing artifacts" sent the reader to the wrong remedy.
    let inputs: std::collections::BTreeSet<&str> = manifests
        .values()
        .flat_map(|manifest| manifest.inputs.values())
        .map(isolock_cas::Sha256Digest::as_str)
        .collect();
    for (digest, channel) in profile_store::reachable_channels(manifests) {
        let digest = Sha256Digest::parse(&digest).map_err(str::to_owned)?;
        if !workspace.holds(&digest).map_err(String::from)? {
            let missing = if inputs.contains(digest.as_str()) {
                format!(
                    "cannot export a profile without its lockfile input {}; publish it by supplying its bytes",
                    digest.as_str()
                )
            } else {
                format!(
                    "cannot export a profile: the artifact {} is not in CAS",
                    digest.as_str()
                )
            };
            return Err(missing);
        }
        let store = FileStore::new(output.join("cas").join(channel.directory()));
        store
            .put_file(&digest, &workspace.path_of(&digest).map_err(String::from)?)
            .map_err(|error| error.to_string())?;
    }
    for manifest in manifests.values() {
        profile_store::write_json(
            &output.join(format!(
                "plans/objects/{}.json",
                manifest.digest()?.as_str()
            )),
            manifest,
            true,
        )?;
        profile_store::write_json(
            &output.join(format!(
                "plans/{}-{}.lock",
                manifest.profile, manifest.platform
            )),
            manifest,
            false,
        )?;
    }
    Ok(())
}

/// The transport port's fallible operations, expressed for `ArtifactTransport` adapters.
///
/// # Errors
/// Propagates the first transport failure as a [`ConfigurationError`].
pub fn graph_for(
    processes: &dyn ProcessRunner,
    workspace: &mut dyn BlobStore,
    source: &Snapshot,
    digest: &Sha256Digest,
) -> UseCaseResult<BTreeMap<String, ProfileManifest>> {
    fetch_graph(processes, workspace, source, digest).map_err(ConfigurationError::new)
}

/// The path of a digest inside a directory source, whichever layout it uses.
///
/// A published generation keeps reviewed artifacts under `cas/` and executables
/// under `cas/tools/`. A bare CAS directory — what `profile export` writes and what
/// a local restore reads — has no naming layer at all and stores every digest under
/// `sha256/`, so both layouts are accepted and neither is guessed.
fn directory_blob(root: &Path, digest: &Sha256Digest, channel: Channel) -> Option<PathBuf> {
    [
        root.join(channel.path(digest)),
        root.join(digest.sharded_path()),
    ]
    .into_iter()
    .find(|path| path.is_file())
}

/// Copies a published shard set into CAS as the artifact it describes.
///
/// The manifest comes from the generation being restored, so the parts are checked
/// against the same digests the publisher recorded; a generation cannot describe its
/// own artifact differently from how it was published.
fn copy_sharded_blob(
    processes: &dyn ProcessRunner,
    store: &mut dyn BlobStore,
    digest: &Sha256Digest,
    source: &Snapshot,
    path: &str,
) -> Result<bool, String> {
    // The shard set is only ever read out of a Git generation: a directory source
    // hands its bytes over whole, so it has no parts to join.
    let Snapshot::Git { repository, commit } = source else {
        return Err("a shard set must come from a Git generation".into());
    };
    let staging = tempfile::tempdir().map_err(|_| "cannot stage sharded retrieval")?;
    let manifest_bytes = git_blob(
        processes,
        repository,
        commit,
        &format!(
            "{path}{}",
            crate::infrastructure::ingestion::manifest_suffix
        ),
    )?;
    fs::write(staging.path().join("shards.json"), &manifest_bytes)
        .map_err(|_| "cannot stage the published shard manifest")?;
    let manifest = isolock_cas::read_shard_manifest(staging.path().join("shards.json"))
        .map_err(|error| format!("published shard manifest is invalid: {error}"))?;
    // A manifest naming a different artifact than the digest being restored is a
    // generation describing two things at once.
    if manifest.original_sha256 != *digest {
        return Err(format!(
            "published shard manifest describes {} rather than the requested artifact",
            manifest.original_sha256.as_str()
        ));
    }
    let parts = staging.path().join("parts");
    fs::create_dir(&parts).map_err(|_| "cannot stage sharded retrieval")?;
    for part in &manifest.chunks {
        let suffix = manifest
            .part_suffix(part)
            .map_err(|error| format!("published shard part is named unexpectedly: {error}"))?;
        // Each part streams straight to disk: a 95 MiB part is not small enough to buffer
        // just because it is smaller than the artifact it belongs to.
        let destination = parts.join(&part.part_filename);
        let output = processes
            .run(
                &ProcessRequest::new("git")
                    .argument("-C")
                    .argument(repository.to_string_lossy())
                    .arguments(["show".to_owned(), format!("{commit}:{path}{}", suffix)])
                    .writing_stdout_to(destination),
            )
            .map_err(|_| "cannot start Git shard part retrieval")?;
        if !output.success {
            return Err(format!(
                "Git source is missing {path}.{}",
                part.part_filename
            ));
        }
    }
    let assembled = staging.path().join("assembled");
    isolock_cas::reassemble(&parts, &manifest, &assembled)
        .map_err(|error| format!("published shard set does not reassemble: {error}"))?;
    store
        .put_file(digest, &assembled)
        .map(|()| true)
        .map_err(String::from)
}

/// Reads one blob out of a pinned commit.
///
/// # Errors
/// Returns a message naming the path when Git cannot produce the blob.
fn git_blob(
    processes: &dyn ProcessRunner,
    repository: &Path,
    commit: &str,
    path: &str,
) -> Result<Vec<u8>, String> {
    let output = processes
        .run(
            &ProcessRequest::new("git")
                .argument("-C")
                .argument(repository.to_string_lossy())
                .arguments(["show".to_owned(), format!("{commit}:{path}")]),
        )
        .map_err(|_| "cannot start Git blob retrieval")?;
    if !output.success {
        return Err(format!("Git source is missing {path}"));
    }
    Ok(output.stdout)
}

/// Whether a path exists in a pinned commit.
///
/// Used only to choose between the owning tree and the pre-split one; the bytes are
/// streamed afterwards either way, so a wrong answer costs a retry and never a
/// silently different object.
fn git_object(processes: &dyn ProcessRunner, repository: &Path, commit: &str, path: &str) -> bool {
    processes
        .run(
            &ProcessRequest::new("git")
                .argument("-C")
                .argument(repository.to_string_lossy())
                .arguments(["cat-file", "-e", &format!("{commit}:{path}")]),
        )
        .is_ok_and(|output| output.code == Some(0))
}

#[cfg(test)]
mod tests {
    use super::{
        ensure_floor, git, git_has_commit, git_is_ancestor, name_missing, shallow_state, snapshot,
    };
    use crate::application::ports::fakes::FakeProcesses;
    use crate::configuration::{Storage, Transport};
    use isolock_cas::Sha256Digest;
    use isolock_plan::profile::{ProfileManifest, StorageIdentity};
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::Path;

    fn test_git_storage() -> Storage {
        Storage {
            transport: Transport::Git,
            source: Some("https://example.invalid/storage.git".into()),
            reference: "refs/heads/isolock/v1".into(),
            ..Storage::default()
        }
    }

    fn shallow_repository(boundary: &str) -> tempfile::TempDir {
        let repository = tempfile::tempdir().expect("temporary repository directory");
        fs::write(repository.path().join("shallow"), format!("{boundary}\n"))
            .expect("write shallow boundary");
        repository
    }

    #[test]
    fn locked_git_snapshot_rejects_changed_storage_identity_before_fetching() {
        let storage = test_git_storage();
        let locked = StorageIdentity {
            kind: "git".into(),
            repository: Some("https://example.invalid/old-storage.git".into()),
            reference: Some(storage.reference.clone()),
            commit: Some("a".repeat(40)),
        };
        let processes = FakeProcesses::new();

        let error = snapshot(&processes, Path::new("/unused"), &storage, Some(&locked))
            .expect_err("a changed repository cannot satisfy a locked snapshot");

        assert_eq!(
            error,
            "locked input changed: storage.repository or storage.reference"
        );
        assert!(processes.invocations().is_empty());
    }

    #[test]
    fn locked_git_snapshot_requires_a_full_pinned_commit() {
        let storage = test_git_storage();
        let locked = StorageIdentity {
            kind: "git".into(),
            repository: storage.source.clone(),
            reference: Some(storage.reference.clone()),
            commit: Some("not-a-commit".into()),
        };
        let processes = FakeProcesses::new();

        let error = snapshot(&processes, Path::new("/unused"), &storage, Some(&locked))
            .expect_err("a malformed lock cannot select a Git snapshot");

        assert_eq!(error, "invalid pinned Git storage commit");
        assert!(processes.invocations().is_empty());
    }

    #[test]
    fn ancestry_probes_report_unexpected_git_exit_codes() {
        let commit = "a".repeat(40);
        let error = git_has_commit(
            &FakeProcesses::new().failing_with(128, ""),
            Path::new("/unused"),
            &commit,
        )
        .expect_err("an unexpected rev-parse failure is not a missing commit");
        assert!(
            error.starts_with("cannot inspect pinned Git commit"),
            "{error}"
        );

        let error = git_is_ancestor(
            &FakeProcesses::new().failing_with(128, ""),
            Path::new("/unused"),
            &commit,
            &commit,
        )
        .expect_err("an unexpected merge-base failure is not a false ancestry result");
        assert!(
            error.starts_with("cannot verify Git snapshot ancestry"),
            "{error}"
        );
    }

    #[test]
    fn floor_check_rejects_a_ref_that_moves_while_history_is_deepened() {
        const HEAD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        const MOVED_HEAD: &str = "cccccccccccccccccccccccccccccccccccccccc";
        const FLOOR: &str = "dddddddddddddddddddddddddddddddddddddddd";
        let repository = shallow_repository("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        let processes = FakeProcesses::new()
            .failing_with(1, "")
            .succeeding()
            .succeeding()
            .printing(MOVED_HEAD.as_bytes().to_vec());

        let error = ensure_floor(
            &processes,
            repository.path(),
            &test_git_storage(),
            FLOOR,
            HEAD,
        )
        .expect_err("a changed ref head requires a fresh fetch");

        assert!(
            error.contains(&format!("moved from {HEAD} to {MOVED_HEAD}")),
            "{error}"
        );
    }

    #[test]
    fn floor_check_rejects_a_server_that_does_not_deepen_history() {
        const HEAD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        const FLOOR: &str = "dddddddddddddddddddddddddddddddddddddddd";
        let repository = shallow_repository("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        let processes = FakeProcesses::new()
            .failing_with(1, "")
            .succeeding()
            .succeeding()
            .printing(HEAD.as_bytes().to_vec());

        let error = ensure_floor(
            &processes,
            repository.path(),
            &test_git_storage(),
            FLOOR,
            HEAD,
        )
        .expect_err("a shallow server that makes no progress cannot verify the lock");

        assert!(
            error.contains("history stopped before the pinned snapshot"),
            "{error}"
        );
    }

    #[test]
    fn shallow_history_read_errors_are_reported() {
        let repository = tempfile::tempdir().expect("temporary repository directory");
        fs::create_dir(repository.path().join("shallow")).expect("make shallow path unreadable");

        let error = shallow_state(repository.path())
            .expect_err("a directory is not a readable shallow-boundary file");

        assert!(
            error.starts_with("cannot inspect Git shallow history"),
            "{error}"
        );
    }

    /// A Git failure carries Git's own sentence, not only the generic clause.
    ///
    /// A refused shallow fetch, a server that will not serve a commit by id, and a missing
    /// repository all fail here and need different fixes; without the reason they read
    /// identically and the operator checks credentials for an unrelated problem.
    #[test]
    fn a_failed_git_command_reports_the_reason_git_gave() {
        let processes = FakeProcesses::new().failing_because(128, "fatal: not a git repository");
        let error = git(&processes, Path::new("/source"), &["fetch"])
            .expect_err("a refused command is not success");
        assert!(
            error.starts_with(
                "Git transport failed; check the source, reference and repository access: "
            ),
            "{error}"
        );
        assert!(
            error.ends_with("fatal: not a git repository"),
            "the reason follows the clause: {error}"
        );
    }

    /// Silence after a failure does not become a dangling separator.
    #[test]
    fn a_silent_git_failure_reports_no_reason() {
        let processes = FakeProcesses::new().failing_with(1, "");
        let error = git(&processes, Path::new("/source"), &["fetch"])
            .expect_err("a refused command is not success");
        assert!(
            !error.ends_with(": "),
            "an empty reason leaves the clause unpunctuated: {error}"
        );
    }

    /// A spawn failure names the failure rather than saying the transport would not start.
    #[test]
    fn an_unstartable_git_command_reports_the_failure() {
        let processes = FakeProcesses::new().unavailable("no such program");
        let error = git(&processes, Path::new("/source"), &["fetch"])
            .expect_err("a spawn failure is reported");
        assert!(error.contains("cannot start Git transport"), "{error}");
    }

    /// A missing seed is named, because a digest is not something a reviewer can act on.
    ///
    /// A seed is the artifact an operator is most likely never to have seen published, and
    /// the transport knows only digests. The manifest is already in hand at that point, so
    /// the failure can say *which* tool the restore could not find.
    #[test]
    fn a_missing_seed_is_named_not_only_its_digest() {
        let digest = Sha256Digest::from_bytes(b"a seed that was never published");
        let manifests = profile_manifest(
            digest.clone(),
            "pixi",
            isolock_plan::profile::ArtifactKind::Seed,
        );
        let named = name_missing(
            &format!(
                "Git source is missing or cannot read artifact {}",
                digest.as_str()
            ),
            &digest,
            &manifests,
        );
        assert!(named.contains("seed pixi 0.86.0"), "{named}");
        assert!(
            named.contains(digest.as_str()),
            "the digest is kept: {named}"
        );
    }

    /// A failure that names no artifact is left alone rather than guessed at.
    #[test]
    fn an_unrelated_failure_is_not_annotated() {
        let digest = Sha256Digest::from_bytes(b"x");
        assert_eq!(
            name_missing("cannot start Git blob retrieval", &digest, &BTreeMap::new()),
            "cannot start Git blob retrieval"
        );
    }

    /// One manifest holding one artifact, so `name_missing` has a name to find.
    fn profile_manifest(
        digest: Sha256Digest,
        name: &str,
        kind: isolock_plan::profile::ArtifactKind,
    ) -> BTreeMap<String, ProfileManifest> {
        let artifact = isolock_plan::profile::Artifact {
            kind,
            name: name.into(),
            version: "0.86.0".into(),
            platform: "linux-64".into(),
            digest,
            filename: "pixi.tar.gz".into(),
            source: "https://example.invalid/pixi.tar.gz".into(),
            metadata: serde_json::Value::Null,
            integrity: None,
            destinations: Vec::new(),
        };
        let manifest = ProfileManifest {
            schema_version: 1,
            profile: "default".into(),
            platform: "linux-64".into(),
            configuration_digest: Sha256Digest::from_bytes(b"configuration"),
            specification: isolock_plan::profile::Profile::default(),
            storage: isolock_plan::profile::StorageIdentity::default(),
            inputs: BTreeMap::new(),
            artifacts: vec![artifact],
            cargo_payloads: BTreeMap::new(),
            constituents: BTreeMap::new(),
            materializers: BTreeMap::new(),
        };
        BTreeMap::from([("default".to_owned(), manifest)])
    }
}
