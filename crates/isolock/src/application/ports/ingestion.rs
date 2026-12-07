//! Reviewed ingestion and publication, expressed without any clap or Figment coupling.

use super::UseCaseResult;
use std::path::Path;

/// The reviewed NAME==VERSION selection within one ecosystem.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Selection<'a> {
    /// One ecosystem, or every ecosystem when absent.
    pub registry: Option<&'a str>,
    /// The reviewed package selections.
    pub packages: &'a [String],
}

/// One reviewed publication request.
pub struct Publication<'a> {
    /// The exported snapshot of the currently locked profile.
    pub snapshot: &'a dyn ProfileSnapshot,
    /// Reviewed JSON pins already verified in CAS.
    pub manifest: &'a std::path::Path,
    /// Git remote name, local repository directory, or HTTPS URL.
    pub remote: &'a str,
    /// Reviewed epoch policy, when publication rolls over.
    pub epoch_policy: Option<&'a std::path::Path>,
    /// The reviewed ecosystem/package selection.
    pub selection: Selection<'a>,
    /// Measure the publication and report its budgets without writing to the reference.
    pub dry_run: bool,
}

/// Explicitly importing reviewed original bytes into CAS.
pub trait Ingestion {
    /// Verifies and imports the selected batch, returning the operator-facing summary.
    ///
    /// # Errors
    /// Returns a [`crate::configuration::ConfigurationError`] when the manifest is invalid, a blob does not
    /// match its pin, or the store cannot be updated.
    fn ingest(
        &self,
        manifest: &Path,
        artifacts: &Path,
        selection: Selection<'_>,
        download: bool,
    ) -> UseCaseResult<String>;

    /// Publishes already-verified reviewed artifacts to storage.
    ///
    /// A dry run measures the same staged tree and reports the same budgets, then discards
    /// the staging generation instead of committing it. It is the only way to learn what a
    /// publication costs before choosing a successor policy, which is why it is part of this
    /// operation rather than a projection a caller assembles.
    ///
    /// # Errors
    /// Returns a [`crate::configuration::ConfigurationError`] when the batch is unverified, the storage tip
    /// moved, a budget is already exceeded, or publication fails.
    fn publish(&self, request: Publication<'_>) -> UseCaseResult<String>;
}

/// A profile publication needs an exported snapshot of the currently locked profile.
pub trait ProfileSnapshot {
    /// The selected profile and platform, reported by the publication itself.
    fn selection(&self) -> (String, String);

    /// Writes the verified offline snapshot of the selected profile to `output`.
    ///
    /// # Errors
    /// Returns a message when the locked profile cannot be exported.
    fn snapshot(&self, output: &Path) -> Result<(), String>;
}
