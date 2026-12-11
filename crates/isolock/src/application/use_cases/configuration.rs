//! `config check`, `config show`, and `config explain` as one validated-load workflow.

use crate::application::ports::{ConfigProvenance, ConfigurationProvider, UseCaseResult};
use std::fmt::Write as _;

/// The rendered result of a configuration command, exactly as the operator sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigurationOutcome {
    /// The single line (or document) the CLI prints on standard output.
    pub text: String,
}

/// Validates the layered configuration and confirms the schema version.
///
/// # Errors
/// Returns a [`crate::configuration::ConfigurationError`] when any layer is invalid.
pub fn check_configuration<P: ConfigurationProvider>(
    provider: &P,
    root: &std::path::Path,
) -> UseCaseResult<ConfigurationOutcome> {
    let loaded = provider.load(root)?;
    let mut text = format!(
        "Configuration is valid (schema {}).",
        loaded.settings.schema_version
    );
    // A field the provider never reads is not invalid, but it is not a pin either. Reporting
    // it here means a reviewer learns the distinction from the command that says "valid"
    // rather than from discovering that changing the value changed nothing.
    let decorations: Vec<String> = loaded
        .settings
        .profiles
        .iter()
        .flat_map(|(name, profile)| {
            profile
                .unread_fields()
                .into_iter()
                .map(move |field| format!("{name}: {field}"))
        })
        .collect();
    if !decorations.is_empty() {
        let _ = write!(
            text,
            "\nNot read by this profile's provider, and hashed into the plan anyway: {}.",
            decorations.join(", ")
        );
    }
    Ok(ConfigurationOutcome { text })
}

/// Renders the effective configuration as the reviewed settings document.
///
/// # Errors
/// Returns a [`crate::configuration::ConfigurationError`] when any layer is invalid or cannot be rendered.
pub fn show_configuration<P: ConfigurationProvider>(
    provider: &P,
    root: &std::path::Path,
) -> UseCaseResult<ConfigurationOutcome> {
    let loaded = provider.load(root)?;
    Ok(ConfigurationOutcome {
        text: loaded.provenance.render()?,
    })
}

/// Renders one configuration path together with the layer that supplied it.
///
/// # Errors
/// Returns a [`crate::configuration::ConfigurationError`] when the layer is invalid, the path is unknown,
/// or the value has no provenance.
pub fn explain_configuration<P: ConfigurationProvider>(
    provider: &P,
    root: &std::path::Path,
    path: &str,
) -> UseCaseResult<ConfigurationOutcome> {
    let loaded = provider.load(root)?;
    Ok(ConfigurationOutcome {
        text: loaded.provenance.explain(path)?,
    })
}
