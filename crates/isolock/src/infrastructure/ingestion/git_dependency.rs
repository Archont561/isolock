//! Commit-tree acquisition for Cargo git dependencies.
//!
//! A Cargo git dependency has no `checksum` in `Cargo.lock`, so the reviewed
//! pin is the SHA-256 of `git archive` output for one resolved commit. That is
//! the mechanism the design note settled on: the digest identifies bytes we
//! hold, and the commit SHA is provenance for a reviewer.
//!
//! `git archive` output is reproducible. It stamps every entry with the
//! commit's own timestamp, not the wall clock, so re-exporting the same commit
//! on any machine and any day yields the same bytes. That is what makes a
//! digest reviewable before ingestion: a reviewer who trusts a commit SHA can
//! predict the pin.
//!
//! Fetching is a shallow, single-commit `fetch` into a disposable bare
//! repository, mirroring `infrastructure::transport`. The user's checkout and
//! `CARGO_HOME` are never touched.

use crate::application::ports::{ProcessRequest, ProcessRunner};
use isolock_cas::{digest_file, FileStore, Sha256Digest};
use std::fs;
use std::path::{Path, PathBuf};

/// Variables that would redirect Git away from the repository this module owns.
const CLEAN_GIT: [&str; 7] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_SHALLOW_FILE",
];

/// One reviewed commit export: where it came from, what it resolved to, the bytes, and their digest.
#[derive(Debug)]
pub struct Exported {
    /// The credential-free repository URL, as reviewed.
    pub repository: String,
    /// The full commit the reviewed revision resolved to.
    pub commit: String,
    /// The reviewed revision as supplied, which may be a tag, branch, or prefix.
    pub requested: String,
    /// SHA-256 of the exported archive, which becomes the artifact digest.
    pub digest: Sha256Digest,
    /// The exported archive basename, safe to record in a manifest.
    pub filename: String,
    /// The exported archive, retained inside the staging directory.
    pub archive: PathBuf,
}

impl Exported {
    /// The archive filename recorded in the reviewed manifest.
    ///
    /// Derived from the reviewed crate name, not the resolved commit, so the
    /// filename a reviewer writes in the manifest is known before ingestion.
    /// Commit identity travels in `metadata`, not in the path.
    #[must_use]
    pub fn filename(name: &str) -> String {
        format!("{name}-git.tar")
    }
}

/// Fetches `repository`, exports the resolved commit, and digests the archive.
///
/// `name` is the reviewed crate name and only shapes the archive basename. The
/// returned [`Exported`] carries everything the manifest record needs.
///
/// # Errors
/// Returns a message when the source or revision is unsafe, the fetch or export
/// fails, or the resolved commit is not a full SHA.
pub fn export(
    processes: &dyn ProcessRunner,
    staging: &Path,
    name: &str,
    repository: &str,
    revision: &str,
) -> Result<Exported, ValidationError> {
    validate(repository, revision)?;
    isolock_plan::profile::filename(&Exported::filename(name))
        .map_err(Rejection::Filename)
        .map_err(ValidationError::from)?;
    let bare = staging.join("git-import");
    if bare.exists() {
        fs::remove_dir_all(&bare).map_err(|error| ValidationError::Io(error.to_string()))?;
    }
    fs::create_dir_all(&bare).map_err(|error| ValidationError::Io(error.to_string()))?;
    git(processes, &bare, &["init", "--bare", "--quiet"])?;
    // Shallow, single-commit, no tags: this repository exists only long enough
    // to export one tree, so it must not accumulate history.
    git(
        processes,
        &bare,
        &[
            "fetch",
            "--quiet",
            "--depth=1",
            "--no-tags",
            "--",
            repository,
            revision,
        ],
    )?;
    let commit = resolved(processes, &bare)?;
    let filename = Exported::filename(name);
    let archive = staging.join(&filename);
    git(
        processes,
        &bare,
        &[
            "archive",
            "--format=tar",
            "--output",
            archive.to_str().ok_or(Rejection::StagingNotUtf8)?,
            &commit,
        ],
    )?;
    let digest = digest_file(&archive).map_err(|error| ValidationError::Io(error.to_string()))?;
    Ok(Exported {
        repository: repository.to_owned(),
        commit,
        requested: revision.to_owned(),
        digest,
        filename,
        archive,
    })
}

/// Verifies the exported archive against its reviewed pin and stores it in CAS.
///
/// The pin, not the commit, is what the CAS entry is keyed by. A commit SHA is
/// not a hash of the bytes we ship, so only this digest can detect a changed
/// tree.
///
/// # Errors
/// Returns a message when the archive is missing, is not a regular file,
/// changed after review, or does not match the reviewed digest.
pub fn store(
    store: &FileStore,
    reviewed: &Sha256Digest,
    exported: &Exported,
) -> Result<(), ValidationError> {
    let metadata = fs::symlink_metadata(&exported.archive)
        .map_err(|_| ValidationError::Io("cannot read exported commit archive".into()))?;
    if !metadata.file_type().is_file() {
        return Err(Rejection::NotARegularFile.into());
    }
    if digest_file(&exported.archive).map_err(|error| ValidationError::Io(error.to_string()))?
        != *reviewed
        || exported.digest != *reviewed
    {
        return Err(Rejection::DigestMismatch.into());
    }
    store
        .put_file(reviewed, &exported.archive)
        .map(|_| ())
        .map_err(|error| ValidationError::Io(error.to_string()))
}

/// Rejects a source or revision that could steer `git` somewhere unintended.
///
/// This mirrors `infrastructure::transport`: a leading `-` would be parsed as an
/// option, and a revision is interpolated into a fetch refspec, so control
/// characters and the refspec separator are refused before any process starts.
pub fn validate(repository: &str, revision: &str) -> Result<(), Rejection> {
    if !(repository.starts_with("https://") || repository.starts_with("file://")) {
        return Err(Rejection::Source(
            "Cargo git dependency sources must be public HTTPS URLs".into(),
        ));
    }
    // `public_source` returns the same `String` shape; carrying it as a rejection keeps the
    // caller's question answerable, since a credential-bearing URL is a review defect.
    isolock_plan::profile::public_source(repository).map_err(Rejection::Source)?;
    if repository.starts_with('-')
        || revision.starts_with('-')
        || revision.is_empty()
        || revision.contains(['\0', '\n', '\r', ':', '\\', ' '])
    {
        return Err(Rejection::Revision(
            "invalid Cargo git dependency revision".into(),
        ));
    }
    if repository.contains(['\\', ' '])
        || repository
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace())
    {
        return Err(Rejection::Source(
            "invalid Cargo git dependency source".into(),
        ));
    }
    Ok(())
}

/// Why acquiring a Cargo git dependency failed.
///
/// The distinction is the point. Before this enum, [`ValidationError`] was a newtype over
/// `String` whose doc comment claimed it was "distinguishable from an operational failure"
/// while nine call sites -- four of them IO or process failures -- all produced the same
/// type. Every message survives unchanged; what is new is that a caller can now tell a
/// rejected review from a broken machine without reading English.
#[derive(Debug, thiserror::Error)]
pub enum ValidationError {
    /// The reviewed source or revision would steer `git` somewhere unintended.
    #[error("{0}")]
    Rejected(#[from] Rejection),
    /// `git` ran but reported failure, which may be the reviewed input or the environment.
    #[error("{0}")]
    GitFailed(String),
    /// `git` could not be started at all.
    #[error("cannot start Git for Cargo git dependency export")]
    GitUnavailable,
    /// `git` succeeded but printed something this code cannot use as a commit.
    #[error("{0}")]
    MalformedCommit(String),
    /// A filesystem operation failed.
    #[error("{0}")]
    Io(String),
}

/// A reviewed-input rejection: the manifest or the caller is wrong, not the machine.
///
/// Each variant keeps the exact text its tests assert, so this split changes no diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Rejection {
    /// The source is not a credential-free public `https://` or `file://` location.
    #[error("{0}")]
    Source(String),
    /// The revision contains characters that would be read as a refspec or an option.
    #[error("{0}")]
    Revision(String),
    /// The crate name does not yield a filename safe to record in a manifest.
    #[error("{0}")]
    Filename(String),
    /// The exported archive does not match the reviewed digest.
    #[error("reviewed Cargo git dependency does not match its pinned digest")]
    DigestMismatch,
    /// The exported archive is not a regular file.
    #[error("exported commit archive must be a regular file")]
    NotARegularFile,
    /// The archive path has no UTF-8 representation to pass to `git archive`.
    #[error("staging path is not UTF-8")]
    StagingNotUtf8,
}

impl From<ValidationError> for String {
    fn from(error: ValidationError) -> Self {
        error.to_string()
    }
}

impl ValidationError {
    /// Whether the reviewer supplied something wrong, as opposed to the environment failing.
    ///
    /// This is the question callers actually ask, and the one a `String` could not answer. A
    /// `GitFailed` is deliberately not a rejection: the reviewed pin may be correct and the
    /// network may simply be down, so it must not be reported as a review problem.
    #[must_use]
    pub const fn is_rejection(&self) -> bool {
        matches!(self, Self::Rejected(_))
    }
}

/// Runs one `git` command inside `repository`, returning stdout.
///
/// Fetch failures and export failures need different operator messages, so the
/// operation is named by the caller rather than derived here.
fn git(
    processes: &dyn ProcessRunner,
    repository: &Path,
    arguments: &[&str],
) -> Result<Vec<u8>, ValidationError> {
    let output = processes
        .run(
            &ProcessRequest::new("git")
                .without_variables(CLEAN_GIT)
                .with_variable("GIT_TERMINAL_PROMPT", "0")
                .argument("-C")
                .argument(repository.to_string_lossy())
                .arguments(arguments.iter().copied()),
        )
        .map_err(|_| ValidationError::GitUnavailable)?;
    if !output.success {
        return Err(ValidationError::GitFailed(format!(
            "Cargo git dependency {} failed; check the reviewed source and revision",
            arguments.first().copied().unwrap_or("command")
        )));
    }
    Ok(output.stdout)
}

/// The full commit `FETCH_HEAD` resolved to, refusing anything but a full lowercase SHA.
fn resolved(processes: &dyn ProcessRunner, repository: &Path) -> Result<String, ValidationError> {
    let bytes = git(
        processes,
        repository,
        &["rev-parse", "--verify", "FETCH_HEAD^{commit}"],
    )?;
    let commit = String::from_utf8(bytes).map_err(|_| {
        ValidationError::MalformedCommit("Cargo git dependency commit is not UTF-8".into())
    })?;
    let commit = commit.trim().to_owned();
    if !isolock_core::is_full_commit(&commit) {
        return Err(ValidationError::MalformedCommit(
            "Cargo git dependency did not resolve to a full commit".into(),
        ));
    }
    Ok(commit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::ports::fakes::FakeProcesses;

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn unsafe_sources_and_revisions_are_rejected_before_any_process() {
        for (repository, revision) in [
            ("-oProxyCommand=x", COMMIT),
            ("https://example.test/a.git", "--upload-pack=x"),
            ("https://example.test/a.git", ""),
            ("https://example.test/a.git", "main:refs/heads/x"),
            ("https://user:token@example.test/a.git", COMMIT),
            ("http://example.test/a.git", COMMIT),
            ("https://example.test/a b.git", COMMIT),
            ("https://example.test/a.git", "rev\n"),
        ] {
            assert!(
                validate(repository, revision).is_err(),
                "{repository} {revision}"
            );
        }
    }

    #[test]
    fn public_https_and_file_sources_are_accepted() {
        assert!(validate("https://example.test/org/lib.git", COMMIT).is_ok());
        assert!(validate("https://example.test/org/lib.git", "v1.2.3").is_ok());
        assert!(validate("file:///tmp/lib", COMMIT).is_ok());
    }

    #[test]
    fn a_revision_that_does_not_resolve_to_a_full_commit_is_rejected() {
        for stdout in [
            b"abc\n".to_vec(),
            COMMIT.to_uppercase().into_bytes(),
            b"0123456789abcdef0123456789abcdef0123456g\n".to_vec(),
            b"0123456789abcdef0123456789abcdef01234567 extra\n".to_vec(),
        ] {
            let fake = FakeProcesses::new().printing(stdout);
            let error = resolved(&fake, Path::new("/tmp")).unwrap_err();
            // Matching the variant is the gain: the test no longer depends on the wording.
            assert!(
                matches!(&error, ValidationError::MalformedCommit(text) if text.contains("full commit")),
                "{error}"
            );
        }
    }

    #[test]
    fn a_rejected_review_is_distinguishable_from_a_broken_environment() {
        // The distinction the newtype could not make. Both of these used to be one type whose
        // only difference was the wording, so a caller wanting to know whether to fix its
        // manifest or its machine had to read English.
        let rejected = export(
            &FakeProcesses::new(),
            Path::new("/tmp"),
            "lib",
            "http://example.test/a.git",
            COMMIT,
        )
        .unwrap_err();
        assert!(rejected.is_rejection(), "{rejected}");

        // `git` could not start: nothing about the reviewed input is wrong.
        let unavailable = export(
            &FakeProcesses::new().unavailable("no git"),
            Path::new("/tmp"),
            "lib",
            "https://example.test/a.git",
            COMMIT,
        )
        .unwrap_err();
        assert!(!unavailable.is_rejection(), "{unavailable}");
        assert!(matches!(unavailable, ValidationError::GitUnavailable));
    }

    #[test]
    fn a_git_run_that_fails_is_not_blamed_on_the_review() {
        // A fetch can fail on a correct pin because the network is down. Reporting that as a
        // review defect sends the operator to edit a manifest that is already right.
        let error = export(
            &FakeProcesses::new().failing_with(1, ""),
            Path::new("/tmp"),
            "lib",
            "https://example.test/a.git",
            COMMIT,
        )
        .unwrap_err();
        assert!(!error.is_rejection(), "{error}");
        assert!(matches!(error, ValidationError::GitFailed(_)));
        // The message still names the operation, which the old string also did.
        assert!(error.to_string().contains("failed"), "{error}");
    }

    #[test]
    fn every_rejection_keeps_the_text_it_always_reported() {
        // AC #3: a split of types must not silently rewrite diagnostics.
        let cases = [
            (
                "http://example.test/a.git",
                COMMIT,
                Rejection::Source("Cargo git dependency sources must be public HTTPS URLs".into()),
            ),
            (
                "https://example.test/a.git",
                "",
                Rejection::Revision("invalid Cargo git dependency revision".into()),
            ),
            (
                "https://example.test/a.git",
                "--upload-pack=x",
                Rejection::Revision("invalid Cargo git dependency revision".into()),
            ),
            // Delegated to `isolock_plan::profile::public_source`, whose wording is preserved
            // verbatim: the reason a credential-bearing URL is refused belongs to the planner.
            (
                "https://user:token@example.test/a.git",
                COMMIT,
                Rejection::Source(
                    "artifact/storage sources must not contain credentials or query parameters"
                        .into(),
                ),
            ),
        ];
        for (repository, revision, expected) in cases {
            let actual = validate(repository, revision).unwrap_err();
            assert_eq!(actual, expected, "{repository} {revision}");
            // The typed error and the rejection render identically, so nothing downstream moved.
            let typed = ValidationError::from(actual.clone());
            assert_eq!(typed.to_string(), actual.to_string());
            assert!(typed.is_rejection());
        }
    }

    #[test]
    fn fetch_is_shallow_single_commit_and_never_prompting() {
        let fake = FakeProcesses::new()
            .succeeding()
            .succeeding()
            .printing(format!("{COMMIT}\n"))
            .succeeding();
        let staging = tempfile::tempdir().unwrap();
        let exported = export(
            &fake,
            staging.path(),
            "lib",
            "https://example.test/org/lib.git",
            "v1.2.3",
        )
        .unwrap_err();
        // The scripted `git archive` wrote no file, so digesting fails closed. Before the typed
        // error this could only assert substrings, because an IO failure and a rejected review
        // were the same type; now the condition has a name.
        assert!(
            matches!(&exported, ValidationError::Io(message) if message.contains("No such file")),
            "{exported}"
        );
        let invocations = fake.invocations();
        assert_eq!(invocations.len(), 4);
        assert!(invocations[0]
            .arguments()
            .ends_with("git-import init --bare --quiet"));
        assert_eq!(
            invocations[1].arguments(),
            format!(
                "-C {} fetch --quiet --depth=1 --no-tags -- https://example.test/org/lib.git v1.2.3",
                staging.path().join("git-import").display()
            )
        );
        assert_eq!(
            invocations[1].environment("GIT_TERMINAL_PROMPT").as_deref(),
            Some("0")
        );
        assert!(invocations[1].removed("GIT_DIR"));
        assert_eq!(
            invocations[2].arguments(),
            format!(
                "-C {} rev-parse --verify FETCH_HEAD^{{commit}}",
                staging.path().join("git-import").display()
            )
        );
        assert_eq!(
            invocations[3].arguments(),
            format!(
                "-C {} archive --format=tar --output {} {COMMIT}",
                staging.path().join("git-import").display(),
                staging.path().join("lib-git.tar").display()
            )
        );
    }

    #[test]
    fn the_archive_name_is_a_safe_basename() {
        assert_eq!(Exported::filename("lib"), "lib-git.tar");
        assert!(isolock_plan::profile::filename(&Exported::filename("lib")).is_ok());
        assert!(isolock_plan::profile::filename(&Exported::filename("../x")).is_err());
    }
}
