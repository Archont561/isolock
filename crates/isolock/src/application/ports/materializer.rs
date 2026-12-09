//! Installing a locked profile on this host is infrastructure; deciding to is policy.

use super::profile_store::ProfileGraph;
use super::UseCaseResult;
use isolock_plan::profile::ProfileManifest;
use std::path::{Path, PathBuf};

/// What materializing a profile produced.
///
/// The warnings are for conditions that leave the profile correctly built but will not behave
/// as its name suggests — a restored Python with no pip, for instance. They are reported at
/// the point of preparation, because the alternative is an operator discovering them when the
/// install they were promised finally fails.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Installed {
    /// The selected profile's activation prefix.
    pub prefix: PathBuf,
    /// Reasons the profile cannot do something it appears to offer.
    pub warnings: Vec<String>,
}

/// Writes materialized prefixes and POSIX seed files for a reviewed graph.
pub trait Materializer {
    /// Installs every constituent and returns the selected profile's prefix and warnings.
    ///
    /// # Errors
    /// Returns a [`crate::configuration::ConfigurationError`] when a payload is missing, unsafe, or cannot
    /// be written.
    fn install(&self, manifests: &ProfileGraph, selected: &str) -> UseCaseResult<Installed>;

    /// Renders the reviewed POSIX bootstrap manifest for one selected profile.
    ///
    /// # Errors
    /// Returns a [`crate::configuration::ConfigurationError`] when the manifest cannot be rendered.
    fn bootstrap_manifest(&self, manifest: &ProfileManifest) -> UseCaseResult<String>;

    /// Writes the seed manifest and the reviewed bootstrap script.
    ///
    /// `reference` is the storage generation the selected plan locked. The script
    /// fetches that generation rather than the default, so a project pinned to a
    /// later epoch restores from its own remote.
    ///
    /// # Errors
    /// Returns a [`crate::configuration::ConfigurationError`] when the reference is not a storage
    /// generation or either file cannot be written.
    fn write_seed(
        &self,
        manifest_path: &Path,
        contents: &str,
        reference: &str,
    ) -> UseCaseResult<()>;

    /// The reviewed seed manifest path for one profile and platform.
    fn seed_path(&self, profile: &str, platform: &str) -> UseCaseResult<PathBuf>;

    /// The host platform this process can materialize, if it is supported.
    fn host_platform(&self) -> Option<String>;
}
