//! Adapts profile materialization to the [`Materializer`] port.

use crate::application::ports::{Materializer, ProcessRunner, ProfileGraph, UseCaseResult};
use crate::configuration::ConfigurationError;
use crate::infrastructure::generation::storage_generation;
use crate::infrastructure::materialize;
use crate::infrastructure::process::SystemProcesses;
use crate::infrastructure::profile_store::{self, Workspace};
use isolock_plan::profile::ProfileManifest;
use std::path::{Path, PathBuf};

/// The placeholder the generator replaces with the locked storage generation.
///
/// Keeping the value out of the template means a reviewer reads one assignment at
/// the top of the generated script instead of inferring it from a fetch command.
const STORAGE_MARKER: &str = "@STORAGE_GENERATION@";

/// The template every generated bootstrap script is rendered from.
const BOOTSTRAP_TEMPLATE: &str = include_str!("../../../../templates/bootstrap.sh");

/// Renders the bootstrap script for one storage generation.
///
/// # Errors
/// Returns a message when `reference` is not a storage generation, so a script is
/// never emitted that would fetch something other than what the plan locked.
pub fn render_bootstrap(reference: &str) -> Result<String, String> {
    storage_generation(reference)?;
    if !BOOTSTRAP_TEMPLATE.contains(STORAGE_MARKER) {
        return Err("bootstrap template has no storage generation marker".into());
    }
    Ok(BOOTSTRAP_TEMPLATE.replace(STORAGE_MARKER, reference))
}

/// Materializes reviewed graphs into `.isolock` prefixes on this host.
pub struct FileMaterializer {
    processes: Box<dyn ProcessRunner>,
    workspace: Workspace,
}

impl FileMaterializer {
    /// Binds materialization to the store of one project.
    #[must_use]
    pub fn new(workspace: Workspace) -> Self {
        Self {
            processes: Box::new(SystemProcesses::new()),
            workspace,
        }
    }

    /// Replaces the process boundary, for tests that must not spawn programs.
    #[cfg(test)]
    #[must_use]
    pub fn with_processes(mut self, processes: Box<dyn ProcessRunner>) -> Self {
        self.processes = processes;
        self
    }

    /// The default seed manifest path for one profile and platform.
    #[must_use]
    pub fn seed_path(&self, profile: &str, platform: &str) -> PathBuf {
        self.workspace
            .root
            .join(".isolock/seeds")
            .join(format!("{profile}-{platform}.manifest"))
    }
}

impl Materializer for FileMaterializer {
    fn install(&self, manifests: &ProfileGraph, selected: &str) -> UseCaseResult<PathBuf> {
        materialize::install(
            self.processes.as_ref(),
            &self.workspace,
            manifests,
            selected,
        )
        .map_err(ConfigurationError::new)
    }

    fn bootstrap_manifest(&self, manifest: &ProfileManifest) -> UseCaseResult<String> {
        materialize::bootstrap_manifest(manifest).map_err(ConfigurationError::new)
    }

    fn write_seed(
        &self,
        manifest_path: &Path,
        contents: &str,
        reference: &str,
    ) -> UseCaseResult<()> {
        let script = render_bootstrap(reference).map_err(ConfigurationError::new)?;
        profile_store::write_file(manifest_path, contents.as_bytes(), false)
            .map_err(ConfigurationError::new)?;
        profile_store::write_file(
            &self.workspace.root.join(".isolock/bootstrap.sh"),
            script.as_bytes(),
            false,
        )
        .map_err(ConfigurationError::new)
    }

    fn seed_path(&self, profile: &str, platform: &str) -> UseCaseResult<PathBuf> {
        Ok(FileMaterializer::seed_path(self, profile, platform))
    }

    fn host_platform(&self) -> Option<String> {
        match (std::env::consts::OS, std::env::consts::ARCH) {
            ("linux", "x86_64") => Some("linux-64".into()),
            ("linux", "aarch64") => Some("linux-aarch64".into()),
            ("macos", "x86_64") => Some("osx-64".into()),
            ("macos", "aarch64") => Some("osx-arm64".into()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rendering_substitutes_the_locked_generation() {
        let script = render_bootstrap("isolock/v2").unwrap();
        assert!(script.contains("storage_generation=isolock/v2"));
        assert!(!script.contains(STORAGE_MARKER));
        assert!(!script.contains("refs/heads/isolock/v1"));
    }

    #[test]
    fn rendering_rejects_a_code_branch() {
        for reference in ["main", "isolock/v0", ""] {
            assert!(render_bootstrap(reference).is_err(), "{reference}");
        }
    }
}
