//! Git plumbing in a disposable repository and private index, never the code checkout.

use super::manifest::MAX_MANIFEST_BYTES;
use crate::application::ports::{ProcessOutput, ProcessRequest, ProcessRunner};
use isolock_cas::{Sha256Digest, SHARD_SIZE_BYTES};
use isolock_plan::profile::{identifier, public_source, Channel};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub(super) const MARKER_PATH: &str = "isolock-storage.json";
pub(super) const MARKER: &[u8] = b"{\"schema-version\":1,\"format\":\"reviewed-artifacts\"}\n";
pub(super) const MAX_TREE_BYTES: u64 = 1500 * 1024 * 1024;
/// Variables that would redirect Git away from the repository this publisher owns.
const CLEAN_GIT: [&str; 7] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_SHALLOW_FILE",
];

const MIGRATION: &str = "reviewed epoch migration requires a marked, verified-raw reviewed-artifact snapshot; re-ingest original files using a reviewed manifest into an empty isolock/vN (use directory transport for sharded originals)";

#[derive(Clone)]
pub(super) struct Blob {
    pub object: String,
    pub size: u64,
}

pub struct Publisher<'a> {
    processes: &'a dyn ProcessRunner,
    root: PathBuf,
    staging: tempfile::TempDir,
    hooks: PathBuf,
    remote: String,
    pub(super) reference: String,
    pub(super) parent: Option<String>,
    pub(super) entries: BTreeMap<String, Blob>,
}

impl<'a> Publisher<'a> {
    pub fn open(
        processes: &'a dyn ProcessRunner,
        root: &Path,
        remote: &str,
        reference: &str,
    ) -> Result<Self, String> {
        generation(reference)?;
        let common = code_git(
            processes,
            root,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?;
        let hooks = code_git(
            processes,
            root,
            &["rev-parse", "--path-format=absolute", "--git-path", "hooks"],
        )?;
        let format = code_git(processes, root, &["rev-parse", "--show-object-format"])?;
        let mut publisher = Self {
            processes,
            root: root.into(),
            staging: tempfile::tempdir().map_err(|_| "cannot create a private Git index")?,
            hooks: text(&hooks)?.into(),
            remote: String::new(),
            reference: format!("refs/heads/{reference}"),
            parent: None,
            entries: BTreeMap::new(),
        };
        // Preserve repository-local author, credential and hook configuration, but
        // isolate objects, refs, FETCH_HEAD and shallow state as well as the index.
        let output = publisher
            .processes
            .run(
                &publisher
                    .code(&["init", "--bare", "--quiet"])
                    .argument(format!("--object-format={}", text(&format)?))
                    .argument(publisher.staging.path().join("git").to_string_lossy()),
            )
            .map_err(|_| "cannot start Git publication")?;
        checked(output, "private repository initialization")?;
        let output = publisher
            .processes
            .run(
                &publisher
                    .code(&["config", "--file"])
                    .argument(
                        publisher
                            .staging
                            .path()
                            .join("git/config")
                            .to_string_lossy(),
                    )
                    .arguments(["--add", "include.path"])
                    .argument(Path::new(text(&common)?).join("config").to_string_lossy()),
            )
            .map_err(|_| "cannot configure private Git repository")?;
        checked(output, "private repository configuration")?;
        carried_conditional_includes(
            processes,
            &publisher.staging.path().join("git/config"),
            &publisher.hooks,
            Path::new(text(&common)?),
        )?;
        publisher.remote = publisher.remote(remote)?;
        publisher.parent = publisher.fetch_ref(&publisher.reference)?;
        if let Some(parent) = publisher.parent.as_deref() {
            publisher.entries = publisher.snapshot(parent)?;
            if publisher.read(MARKER_PATH)?.as_deref() != Some(MARKER) {
                return Err(format!("storage reference is not an initialized reviewed-artifact snapshot; {MIGRATION}"));
            }
            publisher.run(&["read-tree", parent], "private index initialization")?;
        } else {
            publisher.run(&["read-tree", "--empty"], "private index initialization")?;
        }
        publisher.put_bytes(MARKER_PATH, MARKER, false)?;
        Ok(publisher)
    }

    /// Starts a publication command against the private index and object store.
    fn command(&self, arguments: &[&str]) -> ProcessRequest {
        ProcessRequest::new("git")
            .without_variables(CLEAN_GIT)
            .with_variable("GIT_TERMINAL_PROMPT", "0")
            .with_variable("GIT_DIR", self.staging.path().join("git").to_string_lossy())
            .with_variable("GIT_WORK_TREE", self.root.to_string_lossy())
            .with_variable(
                "GIT_INDEX_FILE",
                self.staging.path().join("index").to_string_lossy(),
            )
            .argument("-C")
            .argument(self.root.to_string_lossy())
            .argument("-c")
            .argument(format!("core.hooksPath={}", self.hooks.display()))
            .arguments(arguments.iter().copied())
    }

    /// Starts a code-repository command with only the isolation applied.
    fn code(&self, arguments: &[&str]) -> ProcessRequest {
        ProcessRequest::new("git")
            .without_variables(CLEAN_GIT)
            .with_variable("GIT_TERMINAL_PROMPT", "0")
            .argument("-C")
            .argument(self.root.to_string_lossy())
            .arguments(arguments.iter().copied())
    }

    fn output(&self, arguments: &[&str]) -> Result<ProcessOutput, String> {
        self.processes
            .run(&self.command(arguments))
            .map_err(|_| "cannot start Git publication".into())
    }

    pub fn run(&self, arguments: &[&str], operation: &str) -> Result<Vec<u8>, String> {
        checked(self.output(arguments)?, operation)
    }

    fn remote(&self, remote: &str) -> Result<String, String> {
        if let Some(source) = self.local_or_https(remote)? {
            return Ok(source);
        }
        identifier(remote).map_err(|_| "invalid publication remote")?;
        if remote.starts_with('-') {
            return Err("invalid publication remote".into());
        }
        let bytes = self.run(&["remote", "get-url", "--push", remote], "remote lookup")?;
        let source = text(&bytes)?;
        self.local_or_https(source)?.ok_or_else(|| {
            "publication remote must be a local directory or public HTTPS URL".into()
        })
    }

    fn local_or_https(&self, source: &str) -> Result<Option<String>, String> {
        public_source(source)?;
        if source.starts_with('-') || source.contains(['\\', '\t']) {
            return Err("invalid publication remote".into());
        }
        if source.starts_with("https://") {
            if source
                .bytes()
                .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
            {
                return Err("invalid publication remote".into());
            }
            return Ok(Some(source.into()));
        }
        let path = self.root.join(source);
        if path.is_dir() {
            let path =
                fs::canonicalize(path).map_err(|_| "cannot resolve publication directory")?;
            return Ok(Some(
                path.to_str()
                    .ok_or("publication directory is not UTF-8")?
                    .into(),
            ));
        }
        Ok(None)
    }

    pub(super) fn fetch_ref(&self, reference: &str) -> Result<Option<String>, String> {
        let output = self.output(&[
            "ls-remote",
            "--exit-code",
            "--heads",
            "--",
            &self.remote,
            reference,
        ])?;
        if output.code == Some(2) {
            return Ok(None);
        }
        if !output.success {
            // Git's own reason, for the same purpose as `checked`: a failed lookup during
            // publication must say whether the remote refused, the network failed, or the
            // repository could not read its own configuration.
            let detail = String::from_utf8_lossy(&output.stderr);
            let detail = detail.trim();
            let reason = if detail.is_empty() {
                String::new()
            } else {
                format!(": {detail}")
            };
            return Err(format!(
                "cannot inspect storage remote; a failed lookup is not an empty branch{reason}"
            ));
        }
        self.run(
            &[
                "fetch",
                "--quiet",
                "--no-tags",
                "--no-recurse-submodules",
                "--update-shallow",
                "--",
                &self.remote,
                reference,
            ],
            "complete storage history fetch",
        )?;
        if text(&self.run(
            &["rev-parse", "--is-shallow-repository"],
            "history completeness inspection",
        )?)? != "false"
        {
            return Err("storage history is shallow; cumulative-history accounting requires a complete remote history".into());
        }
        Ok(Some(object_id(&self.run(
            &["rev-parse", "--verify", "FETCH_HEAD^{commit}"],
            "storage commit lookup",
        )?)?))
    }

    pub(super) fn read_at(&self, commit: &str, path: &str) -> Result<Vec<u8>, String> {
        let object = format!("{commit}:{path}");
        let size = self.run(&["cat-file", "-s", &object], "storage object inspection")?;
        if text(&size)?
            .parse::<u64>()
            .ok()
            .is_none_or(|size| size > MAX_MANIFEST_BYTES)
        {
            return Err("storage metadata exceeds 4 MiB".into());
        }
        self.run(&["show", &object], "storage metadata retrieval")
    }

    pub fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        let Some(blob) = self.entries.get(path) else {
            return Ok(None);
        };
        if blob.size > MAX_MANIFEST_BYTES {
            return Err("storage metadata exceeds 4 MiB".into());
        }
        self.run(
            &["cat-file", "blob", &blob.object],
            "storage metadata retrieval",
        )
        .map(Some)
    }

    /// The published path this snapshot holds a payload at, in either channel.
    ///
    /// A payload is published once, into the tree that owns it, so a caller that holds a
    /// digest and nothing else has to ask both trees rather than assume one. The reviewed
    /// tree is tried first because that is where every lock input and registry artifact is.
    pub(super) fn payload_path(&self, digest: &Sha256Digest) -> Option<String> {
        [Channel::Artifacts, Channel::Tools]
            .into_iter()
            .map(|channel| channel.path(digest))
            .find(|path| self.entries.contains_key(path))
    }

    pub(super) fn verify_cas(&self, digest: &Sha256Digest) -> Result<(), String> {
        let path = self.payload_path(digest).ok_or("retained closure is missing an original/input CAS blob; re-ingest the reviewed original before migration")?;
        let blob = self
            .entries
            .get(&path)
            .ok_or("retained closure is missing an original/input CAS blob; re-ingest the reviewed original before migration")?;
        let temporary = self.staging.path().join("retained-original");
        let output = self
            .processes
            .run(
                &self
                    .command(&["cat-file", "blob", &blob.object])
                    .writing_stdout_to(&temporary),
            )
            .map_err(|_| "cannot start retained original verification")?;
        checked(output, "retained original retrieval")?;
        if isolock_cas::digest_file(&temporary).map_err(|error| error.to_string())? != *digest {
            return Err(
                "retained original/input SHA-256 mismatch; refusing epoch migration".into(),
            );
        }
        Ok(())
    }

    pub(super) fn is_ancestor(&self, ancestor: &str, descendant: &str) -> Result<bool, String> {
        let output = self.output(&["merge-base", "--is-ancestor", ancestor, descendant])?;
        match output.code {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err("cannot verify retained storage ancestry".into()),
        }
    }

    pub fn put_bytes(&mut self, path: &str, bytes: &[u8], mutable: bool) -> Result<(), String> {
        if bytes.len() as u64 > MAX_MANIFEST_BYTES {
            return Err("storage metadata exceeds 4 MiB".into());
        }
        let temporary = self.staging.path().join("metadata");
        fs::write(&temporary, bytes).map_err(|_| "cannot stage storage metadata")?;
        self.put_file(path, &temporary, mutable)
    }

    pub fn put_file(&mut self, path: &str, source: &Path, mutable: bool) -> Result<(), String> {
        if !allowed_path(path) {
            return Err("invalid storage snapshot path".into());
        }
        let metadata =
            fs::symlink_metadata(source).map_err(|_| "cannot inspect publication input")?;
        if !metadata.file_type().is_file() || metadata.len() > SHARD_SIZE_BYTES {
            return Err("Git publication requires regular originals no larger than 95 MiB; put a larger artifact with put_sharded_file".into());
        }
        let source = source
            .to_str()
            .ok_or("publication input path is not UTF-8")?;
        let object = object_id(&self.run(
            &["hash-object", "-w", "--no-filters", "--", source],
            "blob staging",
        )?)?;
        if self
            .entries
            .get(path)
            .is_some_and(|existing| existing.object != object)
            && !mutable
        {
            return Err(
                "refusing to change an immutable published artifact or review record".into(),
            );
        }
        self.stage(
            path,
            Blob {
                object,
                size: metadata.len(),
            },
        )
    }

    /// Stages an artifact larger than one shard as parts plus a manifest.
    ///
    /// A single Git blob cannot carry an artifact above the shard ceiling, so the bytes
    /// travel as `<path>.partNNN` with a `<path>.shards.json` beside them. The parts are
    /// split and recorded by `isolock_cas::shard_file`, and the manifest the consumer
    /// verifies against is therefore the same one the producer wrote rather than a
    /// second description of the same bytes.
    ///
    /// Each part is staged as its own immutable blob, so a part cannot be rewritten
    /// without publishing a different generation.
    ///
    /// # Errors
    /// Returns an error when the source is not a regular file, the split or verification
    /// fails, or a part conflicts with an immutable published part.
    pub(super) fn put_sharded_file(
        &mut self,
        path: &str,
        source: &Path,
        staging: &Path,
    ) -> Result<(), String> {
        if !allowed_path(path) {
            return Err("invalid storage snapshot path".into());
        }
        let metadata =
            fs::symlink_metadata(source).map_err(|_| "cannot inspect publication input")?;
        if !metadata.file_type().is_file() {
            return Err("Git publication requires a regular file, not a symlink".into());
        }
        if metadata.len() <= SHARD_SIZE_BYTES {
            return Err("put_sharded_file is only for artifacts above the shard ceiling".into());
        }
        let directory = staging.join("sharded");
        fs::create_dir_all(&directory).map_err(|_| "cannot stage sharded publication")?;
        let manifest = isolock_cas::shard_file(source, &directory)
            .map_err(|error| format!("cannot split a large artifact for publication: {error}"))?
            .ok_or("artifact larger than the shard ceiling did not split")?;
        // Verification before publication, so a part that changed while it was being read
        // fails here rather than after the generation is published.
        isolock_cas::verify_shards(&directory, &manifest)
            .map_err(|error| format!("cannot verify sharded artifact parts: {error}"))?;
        for part in &manifest.chunks {
            // The part filename is the artifact basename plus its suffix, and `path`
            // already is that basename, so only the suffix is appended.
            let suffix = manifest
                .part_suffix(part)
                .map_err(|error| format!("cannot name a published shard part: {error}"))?;
            self.put_file(
                &format!("{path}{suffix}"),
                &directory.join(&part.part_filename),
                false,
            )?;
        }
        let manifest_path = directory.join(manifest.manifest_filename());
        let bytes =
            fs::read(&manifest_path).map_err(|_| "cannot read the staged shard manifest")?;
        self.put_bytes(
            &format!("{path}{}", manifest.manifest_suffix()),
            &bytes,
            false,
        )
    }

    fn stage(&mut self, path: &str, blob: Blob) -> Result<(), String> {
        self.run(
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                "100644",
                &blob.object,
                path,
            ],
            "private index staging",
        )?;
        self.entries.insert(path.into(), blob);
        Ok(())
    }

    /// The object a would-be metadata file would become, without writing anything.
    ///
    /// `put_bytes` writes, stages, and records; a publication that only wants to know what
    /// its tree would cost must not do any of those. This hashes the same bytes the same way
    /// `put_file` does, so a preview and the write it previews agree on the object.
    pub(super) fn preview_bytes(&self, bytes: &[u8]) -> Result<Blob, String> {
        if bytes.len() as u64 > MAX_MANIFEST_BYTES {
            return Err("storage metadata exceeds 4 MiB".into());
        }
        let temporary = self.staging.path().join("preview-metadata");
        fs::write(&temporary, bytes).map_err(|_| "cannot stage storage metadata")?;
        let source = temporary
            .to_str()
            .ok_or("publication input path is not UTF-8")?;
        Ok(Blob {
            object: object_id(&self.run(
                &["hash-object", "-w", "--no-filters", "--", source],
                "metadata preview",
            )?)?,
            size: bytes.len() as u64,
        })
    }

    /// The entry set a retain of `paths` would produce, without rewriting the index.
    ///
    /// `retain` rebuilds the index from the source tree and re-stages every retained path,
    /// which is the expensive part of a rollover. Whether the result fits is decided from
    /// this view first, so a budget refusal costs a read-only preview instead of a rewritten
    /// index that is thrown away.
    pub(super) fn retained_preview(
        &self,
        paths: &BTreeSet<String>,
    ) -> Result<BTreeMap<String, Blob>, String> {
        paths
            .iter()
            .map(|path| {
                let blob = self
                    .entries
                    .get(path)
                    .ok_or("retained snapshot path is missing")?;
                Ok((path.clone(), blob.clone()))
            })
            .collect()
    }

    /// Rebuilds the index as the orphan tree holding exactly `paths`.
    ///
    /// A successor is an orphan, so this is the one place the whole tree changes shape: every
    /// retained path has to be written into a fresh index, and nothing from the source index
    /// survives. It used to cost one `update-index` per path, which at the sizes a rollover
    /// exists for is thousands of subprocesses; `--index-info` takes the whole tree in one.
    pub(super) fn retain(&mut self, paths: &BTreeSet<String>) -> Result<(), String> {
        self.run(&["read-tree", "--empty"], "new orphan index initialization")?;
        // The index is emptied first, so if the batched write fails the index no longer
        // matches `entries`; the caller discards the publisher either way, but the entries
        // are left alone until the index write has succeeded.
        let mut input = Vec::new();
        for path in paths {
            let blob = self
                .entries
                .get(path)
                .ok_or("retained snapshot path is missing")?;
            input.extend_from_slice(format!("100644 {} 0\t{path}\0", blob.object).as_bytes());
        }
        let staging = self.staging.path().join("retained-tree");
        fs::write(&staging, &input).map_err(|_| "cannot stage the retained snapshot tree")?;
        let output = self
            .processes
            .run(
                &self
                    .command(&["update-index", "-z", "--index-info"])
                    .reading_stdin_from(&staging),
            )
            .map_err(|_| "cannot start orphan index staging")?;
        checked(output, "orphan index staging")?;
        let retained = std::mem::take(&mut self.entries);
        self.entries = paths
            .iter()
            .map(|path| {
                let blob = retained
                    .get(path)
                    .ok_or("retained snapshot path is missing")?;
                Ok((path.clone(), blob.clone()))
            })
            .collect::<Result<_, String>>()?;
        Ok(())
    }

    pub fn pinned_source(&self, source: &str, commit: &str) -> Result<(), String> {
        let commit = object_id(commit.as_bytes())?;
        let locked = self.local_or_https(source)?;
        // Two spellings of one repository compare equal: the plan records the source as it was
        // written into configuration, and a checkout records the remote it was cloned with.
        let same = match locked.as_deref() {
            Some(locked)
                if self.remote.starts_with("https://") && locked.starts_with("https://") =>
            {
                isolock_plan::profile::same_repository(locked, &self.remote)
            }
            other => other == Some(self.remote.as_str()),
        };
        if !same {
            // Both sides are named: the remedy depends on which one is wrong, and "another
            // source" alone leaves the reader comparing two values it cannot see.
            return Err(format!(
                "selected profile is locked to {}, but this publication targets {}",
                locked.as_deref().unwrap_or(source),
                self.remote
            ));
        }
        self.run(
            &["fetch", "--quiet", "--no-tags", "--", &self.remote, &commit],
            "locked payload commit fetch",
        )?;
        Ok(())
    }

    pub fn verify_pinned_blob(
        &self,
        commit: &str,
        relative: &str,
        source: &Path,
    ) -> Result<(), String> {
        let source = source
            .to_str()
            .ok_or("publication input path is not UTF-8")?;
        let expected = object_id(&self.run(
            &["hash-object", "--no-filters", "--", source],
            "payload verification",
        )?)?;
        self.verify_object(commit, relative, &expected)
    }

    pub(super) fn verify_object(
        &self,
        commit: &str,
        path: &str,
        expected: &str,
    ) -> Result<(), String> {
        // Named rather than left to `rev-parse`, which reports a missing path and a bad
        // revision identically ("fatal: invalid object name"). A stale pin and an
        // unpublished payload need opposite remedies, so the error states both values the
        // reader would otherwise have to go and find: the commit that was read, and the
        // path that was not there.
        let lookup = checked(
            self.output(&["rev-parse", "--verify", &format!("{commit}:{path}")])?,
            "locked payload lookup",
        );
        let Ok(lookup) = lookup else {
            return Err(format!(
                "locked payload lookup failed: commit {commit} does not carry {path}; publish \
                 these bytes to that commit, or re-lock the profile against a generation that \
                 already holds them"
            ));
        };
        let actual = object_id(&lookup)?;
        if actual != expected {
            // Keeps "selected verified payload bytes" because the BDD features are the
            // specification of this diagnostic and assert it; the commit and both object ids
            // are added so the reader does not have to go and look up which bytes drifted.
            return Err(format!(
                "locked storage commit {commit} does not contain the selected verified payload \
                 bytes at {path}: expected {expected}, found {actual}"
            ));
        }
        Ok(())
    }

    /// Whether a path exists in a pinned commit.
    fn pinned_path_exists(&self, commit: &str, path: &str) -> bool {
        self.run(
            &["cat-file", "-e", &format!("{commit}:{path}")],
            "locked payload lookup",
        )
        .is_ok()
    }

    /// Verifies that a payload above one blob is published as a complete shard set.
    ///
    /// The whole-artifact path is absent by design for such a payload, so the evidence
    /// that it was published is the manifest plus every part it names. The manifest must
    /// describe the artifact being verified, every part must be present at its recorded
    /// size, and the manifest itself must be canonical. Byte-level integrity is not
    /// re-established here: it is checked when the parts are reassembled on restore, by
    /// the same digest this loop is verifying.
    ///
    /// # Errors
    /// Returns a message when the manifest is missing, invalid, describes another
    /// artifact, a part is missing, or a part's size disagrees with the manifest.
    pub(super) fn verify_pinned_shard_set(
        &self,
        commit: &str,
        path: &str,
        expected: &Sha256Digest,
    ) -> Result<bool, String> {
        let manifest_path = format!("{path}{}", super::manifest_suffix);
        if !self.pinned_path_exists(commit, &manifest_path) {
            return Ok(false);
        }
        let bytes = self.run(
            &["show", &format!("{commit}:{manifest_path}")],
            "locked payload shard manifest lookup (publish reviewed originals before locking a profile)",
        )?;
        let manifest: isolock_cas::ShardManifest = serde_json::from_slice(&bytes)
            .map_err(|_| "published shard manifest is not valid JSON".to_owned())?;
        manifest
            .validate()
            .map_err(|error| format!("published shard manifest is invalid: {error}"))?;
        if manifest.original_sha256 != *expected {
            return Err(
                "published shard manifest describes a different artifact than the locked digest"
                    .into(),
            );
        }
        for part in &manifest.chunks {
            let suffix = manifest
                .part_suffix(part)
                .map_err(|error| format!("published shard part is named unexpectedly: {error}"))?;
            let size = self.run(
                &["cat-file", "-s", &format!("{commit}:{path}{suffix}")],
                "locked payload shard part lookup",
            )?;
            let size = std::str::from_utf8(&size)
                .map_err(|_| "published shard part size is not UTF-8")?
                .trim()
                .parse::<u64>()
                .map_err(|_| "published shard part size is not a number")?;
            if size != part.size_bytes {
                return Err(format!(
                    "published shard part {} has {size} bytes, not {}",
                    part.index, part.size_bytes
                ));
            }
        }
        Ok(true)
    }

    pub(super) fn tree(&self) -> Result<String, String> {
        object_id(&self.run(&["write-tree"], "storage tree creation")?)
    }

    pub(super) fn snapshot(&self, tree: &str) -> Result<BTreeMap<String, Blob>, String> {
        parse_tree(&self.run(&["ls-tree", "-rlz", tree], "storage tree inspection")?)
    }

    /// The bytes a snapshot occupies, counted once per distinct Git object.
    ///
    /// A path is a name, not a copy: a manifest and its alias are two paths to one blob,
    /// so summing per path charges the same bytes twice and would make the budget depend on
    /// how many names a layout happens to give one payload. What the budget bounds is the
    /// storage the tree occupies, which is what Git stores.
    pub(super) fn live_bytes(&self) -> u64 {
        let mut sizes: BTreeMap<&str, u64> = BTreeMap::new();
        for blob in self.entries.values() {
            sizes.entry(blob.object.as_str()).or_insert(blob.size);
        }
        sizes.values().sum()
    }

    pub(super) fn history_bytes(&self) -> Result<u64, String> {
        let mut blobs: BTreeMap<String, u64> = self
            .entries
            .values()
            .map(|blob| (blob.object.clone(), blob.size))
            .collect();
        if let Some(parent) = &self.parent {
            let names = self.run(
                &["rev-list", "--objects", "--no-object-names", parent],
                "complete history enumeration",
            )?;
            let input = self.staging.path().join("history-objects");
            fs::write(&input, names).map_err(|_| "cannot stage history accounting")?;
            let output = self
                .processes
                .run(
                    &self
                        .command(&[
                            "cat-file",
                            "--batch-check=%(objectname) %(objecttype) %(objectsize)",
                        ])
                        .reading_stdin_from(&input),
                )
                .map_err(|_| "cannot start history accounting")?;
            let objects = checked(output, "history blob accounting")?;
            for line in text(&objects)?.lines() {
                let fields = line.split_whitespace().collect::<Vec<_>>();
                if fields.len() != 3 {
                    return Err(
                        "incomplete storage history; cannot account for reachable objects".into(),
                    );
                }
                if fields[1] == "blob" {
                    blobs.insert(
                        object_id(fields[0].as_bytes())?,
                        fields[2].parse().map_err(|_| "invalid history blob size")?,
                    );
                }
            }
        }
        blobs.values().try_fold(0_u64, |total, size| {
            total
                .checked_add(*size)
                .ok_or_else(|| "history byte count overflow".into())
        })
    }

    pub(super) fn commit(
        &self,
        tree: &str,
        parent: Option<&str>,
        message: &str,
    ) -> Result<String, String> {
        let mut arguments = vec!["commit-tree", tree];
        if let Some(parent) = parent {
            arguments.extend(["-p", parent]);
        }
        arguments.extend(["-m", message]);
        object_id(&self.run(&arguments, "audit commit creation")?)
    }

    pub(super) fn atomic_epoch(
        &self,
        seal: &str,
        target: &str,
        reference: &str,
    ) -> Result<(), String> {
        self.run(&["push", "--porcelain", "--atomic", "--", &self.remote, &format!("{seal}:{}", self.reference), &format!("{target}:refs/heads/{reference}")],
            "atomic non-force epoch publication (atomic support required; outcome may be unknown after connection failure; inspect refs and retry the same reviewed policy)")?;
        Ok(())
    }

    pub fn finish(self, message: &str) -> Result<String, String> {
        let live = self.live_bytes();
        if live > MAX_TREE_BYTES {
            return Err(format!(
                "storage snapshot exceeds publication limits: live tree is {} of {} (over by {}); use directory transport or an explicitly reviewed new epoch",
                super::budget::bytes(live),
                super::budget::bytes(MAX_TREE_BYTES),
                super::budget::bytes(live - MAX_TREE_BYTES),
            ));
        }
        let tree = self.tree()?;
        if let Some(parent) = self.parent.as_deref() {
            if object_id(&self.run(
                &["rev-parse", &format!("{parent}^{{tree}}")],
                "parent tree lookup",
            )?)? == tree
            {
                return Ok(format!("Storage is up to date: {parent}"));
            }
        }
        let commit = self.commit(&tree, self.parent.as_deref(), message)?;
        self.run(
            &[
                "push",
                "--porcelain",
                "--",
                &self.remote,
                &format!("{commit}:{}", self.reference),
            ],
            "non-force publication (remote may have advanced; retry from its new tip)",
        )?;
        Ok(format!("Published {commit} to {}", self.reference))
    }
}

/// Copies the code repository's `includeIf.gitdir:` includes into the private repository.
///
/// `actions/checkout` writes its token to a separate file and names it with
/// `includeIf.gitdir:<checkout>/.git.path`, not a plain include. The private repository lives
/// in a staging directory, so that condition is false there and the credential is silently
/// absent: a publish then fails with "could not read Username" on a runner while passing
/// anywhere the host authenticates out of band. The condition is dropped so the file applies,
/// because for a credential the private repository stands in for the code repository.
fn carried_conditional_includes(
    processes: &dyn ProcessRunner,
    private: &Path,
    hooks: &Path,
    common: &Path,
) -> Result<(), String> {
    let isolation = |arguments: &[&str]| {
        ProcessRequest::new("git")
            .without_variables(CLEAN_GIT)
            .with_variable("GIT_TERMINAL_PROMPT", "0")
            .argument("-C")
            .argument(common.to_string_lossy())
            .argument("-c")
            .argument(format!("core.hooksPath={}", hooks.display()))
            .arguments(arguments.iter().copied())
    };
    let source = common.join("config");
    let output = processes
        .run(
            &isolation(&["config", "--file"])
                .argument(source.to_string_lossy())
                .arguments(["--get-regexp", "^includeif\\.gitdir"]),
        )
        .map_err(|_| "cannot read the code repository configuration")?;
    if !output.success {
        // Nothing conditional to carry; an absent setting is not an error.
        return Ok(());
    }
    // The action writes several conditions (the checkout, the workspace, and each worktree)
    // that name the same file. Carrying a file twice duplicates its settings, and a duplicated
    // `http.<url>.extraheader` is a duplicate Authorization header, which the remote rejects
    // with 400 rather than honouring.
    let mut carried = std::collections::BTreeSet::new();
    for setting in String::from_utf8_lossy(&output.stdout).lines() {
        // `--get-regexp` prints "<key> <value>". The key cannot contain a space and the value
        // can, so the first space is the boundary.
        let Some((_, included)) = setting.split_once(' ') else {
            continue;
        };
        if included.trim().is_empty() || !carried.insert(included.trim().to_owned()) {
            continue;
        }
        let copied = processes
            .run(
                &isolation(&["config", "--file"])
                    .argument(private.to_string_lossy())
                    .arguments(["--add", "include.path"])
                    .argument(included.trim().to_owned()),
            )
            .map_err(|_| "cannot configure private Git repository")?;
        checked(copied, "private repository configuration")?;
    }
    Ok(())
}

fn checked(output: ProcessOutput, operation: &str) -> Result<Vec<u8>, String> {
    if !output.success {
        // Git's own message is the actionable part: a rejected non-fast-forward, an
        // unauthenticated remote, and a refusing pre-push hook all fail the same way and
        // need different fixes. Reporting only the generic clause made a failed publish
        // indistinguishable from a broken credential without reading a job log.
        let detail = String::from_utf8_lossy(&output.stderr);
        let detail = detail.trim();
        let reason = if detail.is_empty() {
            ""
        } else {
            &format!(": {detail}")
        };
        return Err(format!(
            "Git {operation} failed; check repository access, author configuration, and storage history{reason}"
        ));
    }
    Ok(output.stdout)
}

fn code_git(
    processes: &dyn ProcessRunner,
    root: &Path,
    arguments: &[&str],
) -> Result<Vec<u8>, String> {
    checked(
        processes
            .run(
                &ProcessRequest::new("git")
                    .without_variables(CLEAN_GIT)
                    .with_variable("GIT_TERMINAL_PROMPT", "0")
                    .argument("-C")
                    .argument(root.to_string_lossy())
                    .arguments(arguments.iter().copied()),
            )
            .map_err(|_| "cannot start Git publication")?,
        "repository discovery",
    )
}

pub(super) fn text(bytes: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(bytes)
        .map(str::trim)
        .map_err(|_| "Git metadata is not UTF-8".into())
}

pub(super) fn object_id(bytes: &[u8]) -> Result<String, String> {
    let value = text(bytes)?;
    if !isolock_core::is_full_commit(value) {
        return Err("invalid Git object ID".into());
    }
    Ok(value.into())
}

pub(super) fn generation(reference: &str) -> Result<u64, String> {
    crate::infrastructure::generation::storage_generation(reference)
}

fn parse_tree(bytes: &[u8]) -> Result<BTreeMap<String, Blob>, String> {
    let mut entries = BTreeMap::new();
    for entry in bytes
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
    {
        let entry = std::str::from_utf8(entry).map_err(|_| "storage tree is not UTF-8")?;
        let (metadata, path) = entry.split_once('\t').ok_or("invalid storage tree entry")?;
        let fields = metadata.split_whitespace().collect::<Vec<_>>();
        if fields.len() != 4 || fields[0] != "100644" || fields[1] != "blob" || !allowed_path(path)
        {
            return Err(format!(
                "storage reference contains non-snapshot paths or unsafe modes; {MIGRATION}"
            ));
        }
        let size = fields[3]
            .parse::<u64>()
            .map_err(|_| "invalid storage blob size")?;
        if size > SHARD_SIZE_BYTES {
            return Err(format!(
                "storage snapshot exceeds publication limits; {MIGRATION}"
            ));
        }
        entries.insert(
            path.into(),
            Blob {
                object: object_id(fields[2].as_bytes())?,
                size,
            },
        );
    }
    Ok(entries)
}

/// Whether a `cas/`-relative path is exactly a digest's sharded path.
fn cas_path_names_digest(relative: &str) -> bool {
    relative
        .rsplit('/')
        .next()
        .and_then(|name| Sha256Digest::parse(name).ok())
        .is_some_and(|digest| digest.sharded_path() == relative)
}

/// Whether a `cas/`-relative path is one part, or the manifest, of a digest's shard set.
///
/// A large artifact is published as `<digest path>.partNNN` beside
/// `<digest path>.shards.json`, so the suffix is allowed only when the prefix is a path
/// this publisher would accept on its own. Nothing else becomes addressable.
fn names_shard_set_of_digest(relative: &str) -> bool {
    // The manifest suffix has its own dot, so it is stripped first; a part suffix never
    // contains one, and a digest never contains a dot at all.
    let base = if let Some(base) = relative.strip_suffix(".shards.json") {
        base
    } else if let Some((base, part)) = relative.rsplit_once(".part") {
        if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return false;
        }
        base
    } else {
        return false;
    };
    cas_path_names_digest(base)
}

fn allowed_path(path: &str) -> bool {
    if matches!(path, MARKER_PATH | "plan.json" | "epoch.json") {
        return true;
    }
    if let Some(relative) = path.strip_prefix("cas/") {
        // Executables live one level down, under cas/tools/, so either prefix is a
        // valid sharded path and anything deeper is not.
        let relative = relative.strip_prefix("tools/").unwrap_or(relative);
        return cas_path_names_digest(relative) || names_shard_set_of_digest(relative);
    }
    for prefix in ["ingestion/objects/", "ingestion/records/", "plans/objects/"] {
        if let Some(name) = path
            .strip_prefix(prefix)
            .and_then(|name| name.strip_suffix(".json"))
        {
            return Sha256Digest::parse(name).is_ok_and(|digest| digest.as_str() == name);
        }
    }
    path.strip_prefix("plans/")
        .and_then(|name| name.strip_suffix(".lock"))
        .is_some_and(|name| identifier(name).is_ok())
}

#[cfg(test)]
mod lookup_tests {
    use super::Publisher;
    use crate::application::ports::fakes::FakeProcesses;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    fn publisher(processes: &FakeProcesses) -> Publisher<'_> {
        Publisher {
            processes,
            root: PathBuf::from("/code"),
            staging: tempfile::TempDir::new().expect("private index"),
            hooks: PathBuf::from("/hooks"),
            remote: "https://example.test/project.git".into(),
            reference: "refs/heads/isolock/v1".into(),
            parent: None,
            entries: BTreeMap::new(),
        }
    }

    /// `rev-parse` rejects a missing path and a bad revision with the same one-line message,
    /// so a caller reading only Git's stderr cannot tell an unpublished payload from a pin
    /// that points at the wrong commit -- and the remedies are opposite. The message must
    /// name both values.
    #[test]
    fn a_missing_payload_names_the_commit_and_the_path() {
        let processes = FakeProcesses::new().failing_because(128, "fatal: invalid object name");
        let commit = "a".repeat(40);
        let path = format!(
            "cas/tools/sha256/{}/{}/{}",
            "b".repeat(2),
            "c".repeat(2),
            "b".repeat(32)
        );
        let error = publisher(&processes)
            .verify_object(&commit, &path, &"d".repeat(40))
            .expect_err("a missing path is an error");
        assert!(
            error.contains(&commit),
            "the pinned commit is named: {error}"
        );
        assert!(error.contains(&path), "the missing path is named: {error}");
        assert!(
            error.contains("re-lock"),
            "the two remedies are distinguished: {error}"
        );
    }

    /// A path that exists with other bytes is a different failure from one that is absent,
    /// and only the second is a publication problem. Reporting the same sentence for both
    /// is what made a stale pin read as a corrupt download.
    #[test]
    fn a_payload_with_other_bytes_is_not_reported_as_unpublished() {
        let found = "e".repeat(40);
        let processes = FakeProcesses::new().printing(format!("{found}\n"));
        let commit = "a".repeat(40);
        let error = publisher(&processes)
            .verify_object(&commit, "cas/sha256/bb/cc/payload", &"d".repeat(40))
            .expect_err("differing bytes are an error");
        assert!(error.contains(&found), "the found object is named: {error}");
        assert!(
            !error.contains("does not carry"),
            "an existing path with other bytes is not called missing: {error}"
        );
    }
}

#[cfg(test)]
mod path_tests {
    use super::{allowed_path, carried_conditional_includes, checked, names_shard_set_of_digest};
    use crate::application::ports::fakes::FakeProcesses;
    use crate::application::ports::ProcessOutput;
    use std::path::Path;

    fn digest_path() -> String {
        let digest = "a".repeat(64);
        format!("sha256/{}/{}/{}", &digest[0..2], &digest[2..4], digest)
    }

    /// A configuration that cannot be read or spawned still carries nothing, and says why.
    #[test]
    fn an_unreadable_configuration_carries_no_includes() {
        let unspawnable = FakeProcesses::new().unavailable("git is not installed");
        let refused = carried_conditional_includes(
            &unspawnable,
            Path::new("/private/config"),
            Path::new("/hooks"),
            Path::new("/code"),
        );
        assert_eq!(
            refused,
            Err("cannot read the code repository configuration".to_owned()),
            "a spawn failure is reported, not silently treated as absent"
        );
        assert_eq!(
            unspawnable.invocations().len(),
            1,
            "nothing is written when the configuration cannot be read"
        );
        // A configuration with no conditional includes is not an error.
        let unconditional = FakeProcesses::new().failing_with(1, "");
        assert!(
            carried_conditional_includes(
                &unconditional,
                Path::new("/private/config"),
                Path::new("/hooks"),
                Path::new("/code")
            )
            .is_ok(),
            "an absent setting is not a failure"
        );
    }

    /// Only real settings are carried: a valueless line, an empty value and a repeated file
    /// are all skipped.
    #[test]
    fn only_distinct_non_empty_conditional_includes_are_carried() {
        let processes = FakeProcesses::new()
            .printing(concat!(
                "includeif.gitdir:no-value.path\n",
                "includeif.gitdir:blank.path \n",
                "includeif.gitdir:one.path /one\n",
                "includeif.gitdir:same.path /one\n",
                "includeif.gitdir:two.path /two\n",
            ))
            .succeeding()
            .succeeding();
        assert!(carried_conditional_includes(
            &processes,
            Path::new("/private/config"),
            Path::new("/hooks"),
            Path::new("/code")
        )
        .is_ok());
        let carried: Vec<String> = processes
            .invocations()
            .iter()
            .filter(|invocation| invocation.arguments().contains("include.path"))
            .map(|invocation| {
                invocation
                    .arguments()
                    .split_whitespace()
                    .last()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect();
        assert_eq!(
            carried,
            ["/one", "/two"],
            "a valueless line and an empty value are skipped, and /one is carried once"
        );
    }

    #[test]
    fn a_shard_set_is_addressable_only_beneath_a_digest_path() {
        let base = digest_path();
        // The three shapes a published shard set produces.
        assert!(allowed_path(&format!("cas/{base}.part000")));
        assert!(allowed_path(&format!("cas/{base}.part010")));
        assert!(allowed_path(&format!("cas/{base}.shards.json")));
        // An executable's shard set keeps the tools prefix.
        assert!(allowed_path(&format!("cas/tools/{base}.part000")));
        // The whole artifact stays addressable for every unsharded generation.
        assert!(allowed_path(&format!("cas/{base}")));
    }

    #[test]
    fn nothing_else_becomes_addressable() {
        let base = digest_path();
        // A part of something that is not a digest path is not addressable, so the
        // suffix cannot be used to reach an arbitrary name.
        assert!(!allowed_path("cas/notes/important.txt.part000"));
        assert!(!allowed_path("cas/plans/foo.lock.part000"));
        assert!(!allowed_path(&format!("cas/{base}.part")));
        assert!(!allowed_path(&format!("cas/{base}.partxyz")));
        assert!(!allowed_path(&format!("cas/{base}.shards")));
        assert!(!allowed_path(&format!("cas/{base}.part000/extra")));
        assert!(!names_shard_set_of_digest(&format!("{base}.part000/extra")));
    }

    /// A rejected push must say why. Git's reason is on stderr and the exit status alone
    /// cannot distinguish a non-fast-forward from an unauthenticated remote.
    #[test]
    fn a_failed_git_command_reports_gits_own_reason() {
        let output = ProcessOutput {
            success: false,
            code: Some(1),
            signal: None,
            stdout: Vec::new(),
            stderr: b"! [rejected] (non-fast-forward)\n".to_vec(),
        };
        let message = checked(output, "publication").expect_err("a failed command is an error");
        assert!(
            message.contains("non-fast-forward"),
            "git's reason is reported: {message}"
        );
    }

    /// A silent failure still reports the generic clause rather than a dangling colon.
    #[test]
    fn a_silent_git_failure_reports_no_dangling_reason() {
        let output = ProcessOutput {
            success: false,
            code: Some(1),
            signal: None,
            stdout: Vec::new(),
            stderr: b"   \n".to_vec(),
        };
        let message = checked(output, "publication").expect_err("a failed command is an error");
        assert!(
            message.ends_with("storage history"),
            "an empty stderr adds no clause: {message}"
        );
    }
}
