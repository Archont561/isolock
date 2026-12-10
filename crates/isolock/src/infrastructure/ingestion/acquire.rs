//! Local by default; connected acquisition is explicit and never resolves registries.

use super::git_dependency;
use super::manifest::Manifest;
use crate::application::ports::{ProcessRequest, ProcessRunner};
use isolock_cas::{digest_file, FileStore};
use isolock_core::MAX_ORIGINAL_BYTES;
use std::fs;
use std::path::Path;

/// The two temporary roots a reviewed batch stages into.
struct Staging<'a> {
    exports: &'a Path,
    store: &'a FileStore,
}

pub struct Staged {
    _directory: tempfile::TempDir,
    pub store: FileStore,
}

pub fn stage(
    processes: &dyn ProcessRunner,
    manifest: &Manifest,
    originals: &Path,
    download: bool,
) -> Result<Staged, String> {
    if !download
        && !fs::symlink_metadata(originals)
            .map_err(|_| "cannot read original artifact directory")?
            .file_type()
            .is_dir()
    {
        return Err("original artifacts must be in a regular directory".into());
    }
    let directory = tempfile::tempdir().map_err(|_| "cannot stage reviewed artifacts")?;
    let downloads = directory.path().join("downloads");
    fs::create_dir(&downloads).map_err(|_| "cannot stage reviewed downloads")?;
    let store = FileStore::new(directory.path().join("cas"));
    let exports = directory.path().join("exports");
    fs::create_dir(&exports).map_err(|_| "cannot stage reviewed commit exports")?;
    let staging = Staging {
        exports: &exports,
        store: &store,
    };
    for artifact in &manifest.artifacts {
        if let Some(pin) = &artifact.git {
            stage_git(processes, &staging, artifact, pin, download)?;
            continue;
        }
        // Local provenance is only admissible when the bytes are supplied: `curl`
        // cannot fetch a `file://` URL, so accepting one under `--download` would
        // fail later with a download error that never names the real mistake.
        if download && artifact.source.starts_with("file://") {
            return Err(
                "a local file:// source cannot be downloaded; supply its bytes with --artifacts"
                    .into(),
            );
        }
        let path = if download {
            download_one(processes, &downloads, artifact)?
        } else {
            originals.join(&artifact.filename)
        };
        let metadata =
            fs::symlink_metadata(&path).map_err(|_| missing_original(&path, &artifact.filename))?;
        if !metadata.file_type().is_file() {
            return Err("reviewed original artifact must be a regular file, not a symlink".into());
        }
        if metadata.len() > MAX_ORIGINAL_BYTES {
            // Not a publication limit: publication splits a large artifact into parts and
            // always could. This is an acquisition limit, because one verified download is
            // held and hashed as a single file, so the ceiling states what one acquisition
            // may hold rather than what one blob may be.
            return Err(format!(
                "reviewed ingestion holds one original per verified download, so its ingest \
                 ceiling is {}; this one is {}, which publication would split into parts once \
                 its bytes were in CAS",
                super::budget::bytes(MAX_ORIGINAL_BYTES),
                super::budget::exact_bytes(metadata.len())
            ));
        }
        // Check each supplied original, even when two review records intentionally
        // share a digest. FileStore deduplication otherwise skips its reader.
        if digest_file(&path).map_err(|error| error.to_string())? != artifact.sha256 {
            return Err("reviewed original SHA-256 mismatch".into());
        }
        store
            .put_file(&artifact.sha256, &path)
            .map_err(|error| error.to_string())?;
    }
    Ok(Staged {
        _directory: directory,
        store,
    })
}

/// Exports one pinned commit and stores it, verifying every reviewed field.
///
/// A git dependency is acquired as an exported commit tree, never as a
/// downloaded file: the pin is the digest of `git archive` output, so a supplied
/// original cannot stand in for it.
/// Explains a missing original by naming the path that was searched.
///
/// Ingestion addresses every artifact by basename inside one artifacts directory, so a pin
/// whose bytes live elsewhere -- which is what `init` writes, because the executable it pins
/// is wherever the operator ran it from -- fails here with no hint about where the bytes are.
/// Naming the searched path turns "cannot read" into something an operator can act on.
fn missing_original(path: &Path, filename: &str) -> String {
    format!(
        "cannot read reviewed original artifact {filename} at {}; pass --artifacts with the \
         directory that holds it",
        path.display()
    )
}

fn stage_git(
    processes: &dyn ProcessRunner,
    staging: &Staging<'_>,
    artifact: &super::manifest::Artifact,
    pin: &super::manifest::GitPin,
    download: bool,
) -> Result<(), String> {
    if download {
        return Err("Cargo git dependencies are acquired by revision, not by URL".into());
    }
    let exported = git_dependency::export(
        processes,
        staging.exports,
        &artifact.name,
        &pin.repository,
        &pin.revision,
    )
    .map_err(blame)?;
    // Every reviewed field is compared: a moved tag, an abbreviated revision, or
    // a rewrite between review and ingest fails here rather than in CAS.
    if exported.commit != pin.commit
        || exported.repository != pin.repository
        || exported.requested != pin.revision
        || exported.filename != artifact.filename
    {
        return Err("reviewed Cargo git revision resolved to a different commit".into());
    }
    git_dependency::store(staging.store, &artifact.sha256, &exported).map_err(blame)
}

/// Turns an acquisition failure into the sentence the operator should read.
///
/// This is what the typed error buys. As a `String`, every failure produced the same shape of
/// message and the only way to tell a rejected review from a broken machine was to read the
/// English. Matching the variant lets the same underlying failure say different things: a
/// rejection tells the operator to fix the manifest, while a failure that is not theirs says so
/// and names the environment.
fn blame(error: git_dependency::ValidationError) -> String {
    use git_dependency::ValidationError;
    match error {
        ValidationError::Rejected(rejection) => {
            format!("reviewed Cargo git dependency was rejected: {rejection}")
        }
        ValidationError::GitUnavailable => {
            "cannot start Git; install it or fix PATH, then retry ingesting".to_owned()
        }
        ValidationError::GitFailed(message) => format!(
            "{message} (if the reviewed pin is correct, check network access and Git credentials)"
        ),
        ValidationError::MalformedCommit(message) => {
            format!("reviewed Cargo git dependency resolved unexpectedly: {message}")
        }
        ValidationError::Io(message) => {
            format!("staging the Cargo git dependency failed: {message}")
        }
    }
}

/// The size the reviewer stated for this artifact, when the manifest states one.
///
/// Conda repodata states a size for every package, and it reaches the manifest inside
/// `registry_metadata` — as the record itself, or wrapped as `package_record`. Both shapes
/// are read because both occur in manifests already written; absent metadata means no
/// reviewed size, which is not an error.
fn reviewed_size(artifact: &super::manifest::Artifact) -> Option<u64> {
    let metadata = &artifact.metadata.registry_metadata;
    let record = metadata
        .as_ref()
        .and_then(|value| value.get("package_record"))
        .unwrap_or(metadata.as_ref()?);
    record.get("size")?.as_u64()
}

/// Acquires one reviewed HTTPS source into `downloads`.
///
/// Explicitly connected acquisition; the source was already validated as a
/// credential-free public HTTPS URL by the manifest.
fn download_one(
    processes: &dyn ProcessRunner,
    downloads: &Path,
    artifact: &super::manifest::Artifact,
) -> Result<std::path::PathBuf, String> {
    let reviewed = reviewed_size(artifact);
    let path = downloads.join(&artifact.filename);
    let success = processes
        .run_discarding_output(
            &ProcessRequest::new("curl")
                .arguments([
                    "--disable",
                    "--globoff",
                    "--fail",
                    "--location",
                    "--silent",
                    "--show-error",
                    "--proto",
                    "=https",
                    "--proto-redir",
                    "=https",
                    "--max-time",
                    "300",
                    "--max-filesize",
                ])
                // A reviewed size is a tighter bound than the ceiling and, more to the
                // point, is the bytes the reviewer actually read: curl refuses a longer
                // transfer instead of letting the digest check refuse the whole batch
                // after the bytes have already been transferred.
                .argument(reviewed.map_or_else(
                    || MAX_ORIGINAL_BYTES.to_string(),
                    |size| size.min(MAX_ORIGINAL_BYTES).to_string(),
                ))
                .argument("--output")
                .argument(path.to_string_lossy())
                .argument("--")
                .argument(artifact.source.clone()),
        )
        .map_err(|_| "cannot start curl for explicitly connected ingestion")?;
    if !success.success {
        return Err("reviewed artifact download failed; no CAS batch was accepted".into());
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::ports::fakes::FakeProcesses;
    use isolock_cas::Sha256Digest;

    fn artifact(metadata: serde_json::Value) -> super::super::manifest::Artifact {
        serde_json::from_value(serde_json::json!({
            "registry": "generic",
            "name": "big",
            "version": "1",
            "sha256": Sha256Digest::from_bytes(b"reviewed").as_str(),
            "filename": "big.bin",
            "source": "https://example.test/big.bin",
            "metadata": { "registry_metadata": metadata },
        }))
        .unwrap()
    }

    /// The transfer is bounded by the reviewed size, which is tighter than the ceiling.
    #[test]
    fn a_reviewed_size_bounds_the_download() {
        let processes = FakeProcesses::new().succeeding();
        let downloads = tempfile::tempdir().unwrap();
        download_one(
            &processes,
            downloads.path(),
            &artifact(serde_json::json!({ "size": 8 })),
        )
        .unwrap();
        let calls = processes.invocations();
        let arguments = calls[0].arguments();
        assert!(
            arguments.contains("--max-filesize 8 "),
            "the reviewed size is the bound: {arguments}"
        );
    }

    /// Without a reviewed size the ceiling still applies, so curl is bounded either way.
    #[test]
    fn an_unstated_size_falls_back_to_the_ceiling() {
        let processes = FakeProcesses::new().succeeding();
        let downloads = tempfile::tempdir().unwrap();
        download_one(
            &processes,
            downloads.path(),
            &artifact(serde_json::Value::Null),
        )
        .unwrap();
        let arguments = processes.invocations()[0].arguments();
        assert!(
            arguments.contains(&format!("--max-filesize {MAX_ORIGINAL_BYTES} ")),
            "the ceiling is the fallback bound: {arguments}"
        );
    }

    /// A size above the ceiling cannot raise the bound above what one acquisition holds.
    #[test]
    fn a_reviewed_size_cannot_exceed_the_ceiling() {
        let processes = FakeProcesses::new().succeeding();
        let downloads = tempfile::tempdir().unwrap();
        download_one(
            &processes,
            downloads.path(),
            &artifact(serde_json::json!({ "size": MAX_ORIGINAL_BYTES + 1 })),
        )
        .unwrap();
        let arguments = processes.invocations()[0].arguments();
        assert!(
            arguments.contains(&format!("--max-filesize {MAX_ORIGINAL_BYTES} ")),
            "the ceiling wins over a larger reviewed size: {arguments}"
        );
    }

    /// Conda records reach the manifest wrapped, so both shapes state a size.
    #[test]
    fn a_wrapped_package_record_states_its_size() {
        let wrapped = artifact(serde_json::json!({ "package_record": { "size": 7 } }));
        let flat = artifact(serde_json::json!({ "size": 7 }));
        assert_eq!(reviewed_size(&wrapped), Some(7));
        assert_eq!(reviewed_size(&flat), Some(7));
        assert_eq!(reviewed_size(&artifact(serde_json::Value::Null)), None);
    }
}
