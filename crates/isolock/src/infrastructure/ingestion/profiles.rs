//! Publish an existing verified profile export, pinned to an earlier payload commit.

use super::git::Publisher;
use crate::application::ports::{ProcessRunner, ProfileSnapshot};
use crate::infrastructure::profile_store;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub fn publish_profile(
    processes: &dyn ProcessRunner,
    root: &Path,
    snapshot_runner: &dyn ProfileSnapshot,
    reference: &str,
    remote: &str,
) -> Result<String, String> {
    let (profile, platform) = snapshot_runner.selection();
    if profile.is_empty() {
        return Err("profile publication requires --profile".into());
    }
    if platform.is_empty() {
        return Err("profile publication requires --platform".into());
    }
    let staging = tempfile::tempdir().map_err(|_| "cannot stage profile publication")?;
    let directory = staging.path().join("snapshot");
    // Reuse the locked configuration/input checks and CAS lease at the public
    // profile operation boundary; never synthesize or silently replan a lock here.
    snapshot_runner.snapshot(&directory)?;
    let bytes = fs::read(directory.join(format!("plans/{profile}-{platform}.lock")))
        .map_err(|_| "cannot read exported profile")?;
    let manifest = profile_store::decode(&bytes, None)?;
    if manifest.storage.kind != "git" {
        return Err("profile publication requires a plan locked to Git payload storage".into());
    }
    let commit = manifest
        .storage
        .commit
        .as_deref()
        .ok_or("profile has no locked payload commit")?;
    let source = manifest
        .storage
        .repository
        .as_deref()
        .ok_or("profile has no locked storage source")?;
    let mut publisher = Publisher::open(processes, root, remote, reference)?;
    super::epoch::review(&mut publisher, None, None)?;
    publisher.pinned_source(source, commit)?;
    let files = files(&directory, &directory)?;
    // Every original, including reviewed profile input files, must already exist
    // in the pinned commit. Publishing a manifest cannot repair its locked history.
    for (relative, path) in &files {
        if !relative.starts_with("cas/") {
            continue;
        }
        // An executable is published into cas/tools/, but a generation published
        // before that split keeps every blob under cas/ and is immutable. Try the
        // owning tree, then the pre-split one, and verify whichever is used against
        // the pinned commit, so the older layout still resolves and a missing byte
        // still fails.
        let digest = isolock_cas::digest_file(path).map_err(|error| error.to_string())?;
        // Each payload is looked up at its owning path and then at the pre-split one, and
        // in each place either as one blob or as the shard set that replaces a blob too
        // large to publish. The attempts fail closed: the last one reports the missing
        // payload, naming the path it looked for.
        let candidates = if relative.starts_with("cas/tools/") {
            vec![relative.clone(), legacy_path(relative.as_str())]
        } else {
            vec![relative.clone()]
        };
        let verified = candidates.iter().any(|candidate| {
            match publisher.verify_pinned_blob(commit, candidate, path) {
                Ok(()) => true,
                // A blob that is absent or different may still be present as a shard
                // set, which is how a payload too large for one blob is published.
                Err(_) => publisher
                    .verify_pinned_shard_set(commit, candidate, &digest)
                    .unwrap_or(false),
            }
        });
        // Report the whole-blob check, which names the path it looked for: that is the
        // error an operator sees when a payload was never published at all.
        if !verified {
            publisher.verify_pinned_blob(commit, relative.as_str(), path)?;
        }
    }
    let sharded = tempfile::tempdir().map_err(|_| "cannot stage sharded profile publication")?;
    for (relative, path) in files {
        let alias = relative.starts_with("plans/")
            && Path::new(&relative)
                .extension()
                .is_some_and(|extension| extension == "lock");
        // A payload above one Git blob was verified above as a shard set, so it is
        // republished the same way; writing it as one blob would fail the ceiling that
        // made it a shard set in the first place.
        let size = fs::metadata(&path)
            .map_err(|_| "cannot inspect an exported profile payload")?
            .len();
        if relative.starts_with("cas/") && size > isolock_cas::SHARD_SIZE_BYTES {
            publisher.put_sharded_file(&relative, &path, sharded.path())?;
        } else {
            publisher.put_file(&relative, &path, alias)?;
        }
    }
    publisher.finish(&format!("chore(deps): add profile/{profile}-{platform}"))
}

fn files(root: &Path, directory: &Path) -> Result<BTreeMap<String, PathBuf>, String> {
    let mut result = BTreeMap::new();
    for entry in fs::read_dir(directory).map_err(|_| "cannot enumerate profile export")? {
        let entry = entry.map_err(|_| "cannot enumerate profile export")?;
        let kind = entry
            .file_type()
            .map_err(|_| "cannot inspect profile export")?;
        let path = entry.path();
        if kind.is_dir() {
            result.extend(files(root, &path)?);
        } else if kind.is_file() {
            let relative = path
                .strip_prefix(root)
                .map_err(|_| "invalid profile export path")?
                .to_str()
                .ok_or("profile export path is not UTF-8")?
                .replace(std::path::MAIN_SEPARATOR, "/");
            result.insert(relative, path);
        } else {
            return Err("profile export contains an unsafe file type".into());
        }
    }
    Ok(result)
}

/// The pre-split path for an executable: the same sharded path without `tools/`.
fn legacy_path(relative: &str) -> String {
    match relative.strip_prefix("cas/tools/") {
        Some(rest) => format!("cas/{rest}"),
        None => relative.to_owned(),
    }
}
