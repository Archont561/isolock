//! Publish an existing verified profile export after checking its Git history floor.

use super::git::Publisher;
use crate::application::ports::{ProcessRunner, ProfileSnapshot};
use crate::infrastructure::profile_store;
use isolock_plan::profile::Channel;
use std::collections::{BTreeMap, BTreeSet};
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
    let head = publisher
        .parent
        .as_deref()
        .ok_or("configured storage reference is missing; cannot publish a profile")?;
    if !publisher.is_ancestor(commit, head)? {
        return Err(format!(
            "configured storage reference {reference} at {head} does not contain pinned storage commit {commit} in its history; refusing profile publication"
        ));
    }
    let files = files(&directory, &directory)?;
    let published = verify_pinned_payloads(&publisher, head, &files)?;
    let sharded = tempfile::tempdir().map_err(|_| "cannot stage sharded profile publication")?;
    for (relative, path) in files {
        // An alias is republished even when it already exists: it is the mutable pointer
        // this publication advances. A payload is not, because one payload has one
        // published name and republishing it under a second or an older one is how a
        // generation ends up charging the same bytes twice.
        let alias = relative.starts_with("plans/")
            && Path::new(&relative)
                .extension()
                .is_some_and(|extension| extension == "lock");
        if !alias && published.contains(relative.as_str()) {
            continue;
        }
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
    // A profile publication is the other path that writes a generation, so it reports the
    // same measurement. What it verifies is the alias, and what the next publication will be
    // able to add is the headroom, which is invisible without this line.
    let measured = super::budget::Report::measure(&publisher, None)?;
    let published = publisher.finish(&format!("chore(deps): add profile/{profile}-{platform}"))?;
    Ok(format!("{published}\n{}", measured.lines().join("\n")))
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

/// Verifies every exported payload against the current ref head, and returns the ones the
/// head already carries.
///
/// The plan's commit is checked separately as a history floor. A profile publication cannot
/// repair a head that lacks one of its payloads, so every original behind it must already be
/// present at the current head. That head is also the authority on where: a generation is
/// copied as it is currently published, not as this build would lay it out today, which is
/// why the answer is a set of paths rather than a yes.
///
/// # Errors
/// Returns a message naming the path it looked for when a payload is in none of them.
fn verify_pinned_payloads(
    publisher: &Publisher<'_>,
    commit: &str,
    files: &BTreeMap<String, PathBuf>,
) -> Result<BTreeSet<String>, String> {
    let mut published = BTreeSet::new();
    let mut missing: Vec<(&String, &PathBuf)> = Vec::new();
    for (relative, path) in files {
        if !relative.starts_with("cas/") {
            continue;
        }
        let digest = isolock_cas::digest_file(path).map_err(|error| error.to_string())?;
        // The current head decides where these bytes live, so every tree that could hold
        // them is tried: the one the export chose, both channel trees, and the pre-split
        // path an older generation used for an executable. The export and the generation
        // can disagree legitimately — a digest is reviewed as an artifact and also locked
        // as a seed, and the review is what published it — so finding it anywhere is what
        // matters. Each candidate is tried as one blob or as the shard set that replaces a
        // blob too large to publish, in one expression so no candidate is probed twice.
        // Every tree these bytes could legitimately be in, in both directions. A digest is
        // published where its *review* put it, and the export groups it by the channel its
        // kind belongs to, so the two disagree whenever one payload is both a reviewed
        // original and a seed: publication stores it under `cas/` because a review record
        // published it, and the export asks for `cas/tools/` because a seed is executable.
        // Looking only one way round made that legitimate generation unmigratable.
        let mut candidates = [
            relative.clone(),
            Channel::Artifacts.path(&digest),
            Channel::Tools.path(&digest),
        ]
        .into_iter()
        .chain(other_channels(relative.as_str()))
        .collect::<Vec<_>>();
        candidates.dedup();
        match candidates
            .into_iter()
            .any(|candidate| verify_pinned(publisher, commit, &candidate, path, &digest))
        {
            true => {
                published.insert(relative.clone());
            }
            false => missing.push((relative, path)),
        }
    }
    // Report the whole-blob check for the first payload that is nowhere: it names the
    // path it looked for, which is the error an operator sees when nothing was published.
    if let Some((relative, path)) = missing.first() {
        // Name the payload. The underlying `rev-parse` failure says "Needed a single
        // revision" and nothing about which of several hundred payloads it could not find,
        // which is the difference between a one-line fix and an afternoon.
        publisher
            .verify_pinned_blob(commit, relative.as_str(), path)
            .map_err(|error| format!("{relative}: {error}"))?;
    }
    Ok(published)
}

/// Whether a pinned payload is present at `candidate`, as one blob or as a shard set.
///
/// A blob that is absent or different may still be present as a shard set, which is how a
/// payload too large for one blob is published.
fn verify_pinned(
    publisher: &Publisher<'_>,
    commit: &str,
    candidate: &str,
    path: &Path,
    digest: &isolock_cas::Sha256Digest,
) -> bool {
    match publisher.verify_pinned_blob(commit, candidate, path) {
        Ok(()) => true,
        Err(_) => publisher
            .verify_pinned_shard_set(commit, candidate, digest)
            .unwrap_or(false),
    }
}

/// The same payload's paths in the other channel, plus the pre-split executable path.
///
/// Three shapes matter, and each is a real tree rather than a guess: the executable tree a
/// seed is exported into (`cas/tools/`), the reviewed-artifact tree its review published it
/// into (`cas/`), and the pre-split tree older generations wrote every executable to.
fn other_channels(relative: &str) -> Vec<String> {
    if let Some(rest) = relative.strip_prefix("cas/tools/") {
        vec![format!("cas/{rest}")]
    } else if let Some(rest) = relative.strip_prefix("cas/") {
        // A seed published as a reviewed original is under `cas/`, but the export placed it
        // under `cas/tools/`; both name the same verified bytes.
        vec![
            format!("cas/tools/{rest}"),
            format!("cas/tools/sha256/{rest}"),
        ]
    } else {
        Vec::new()
    }
}
