//! Loading layered configuration is an adapter concern; use cases receive typed values.

use super::UseCaseResult;
use crate::configuration::Settings;

/// The overrides an adapter extracted from argv, env, and defaults.
///
/// It is deliberately plain data: application code never parses arguments, and the CLI
/// adapter never knows how a layer is merged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayeredOverrides {
    /// The project configuration path named by `--config`.
    pub project_config: std::path::PathBuf,
    /// The user configuration path named by `--user-config`.
    pub user_config: Option<std::path::PathBuf>,
    /// The `--profile` selection.
    pub profile: Option<String>,
    /// The `--platform` selection.
    pub platform: Option<String>,
    /// The `--cas-dir` override.
    pub cas_dir: Option<std::path::PathBuf>,
    /// The `--pixi-environment` override.
    pub pixi_environment: Option<String>,
    /// The `--pixi-version` override.
    pub pixi_version: Option<String>,
    /// The `--storage-ref` override.
    pub storage_ref: Option<String>,
    /// The `--port` override.
    pub proxy_port: Option<u16>,
    /// The `--mode` override, already parsed by the adapter's value parser.
    pub proxy_mode: Option<crate::configuration::ProxyMode>,
    /// The `--max-concurrency` override.
    pub proxy_max_concurrency: Option<usize>,
}

impl LayeredOverrides {
    /// The default override set: no flags, only the documented project default.
    #[must_use]
    pub fn new() -> Self {
        Self {
            project_config: std::path::PathBuf::from("isolock.toml"),
            user_config: None,
            profile: None,
            platform: None,
            cas_dir: None,
            pixi_environment: None,
            pixi_version: None,
            storage_ref: None,
            proxy_port: None,
            proxy_mode: None,
            proxy_max_concurrency: None,
        }
    }
}

impl Default for LayeredOverrides {
    fn default() -> Self {
        Self::new()
    }
}

/// The configuration provenance the `config explain` view needs, owned by the adapter.
pub trait ConfigProvenance {
    /// Renders `path = value` plus the layer that supplied it.
    ///
    /// # Errors
    /// Returns a [`crate::configuration::ConfigurationError`] when the path is unknown or unsourced.
    fn explain(&self, path: &str) -> UseCaseResult<String>;

    /// Renders the effective settings as the exact document the CLI prints.
    ///
    /// # Errors
    /// Returns a [`crate::configuration::ConfigurationError`] when the settings cannot be serialized.
    fn render(&self) -> UseCaseResult<String>;

    /// The reviewed project file a derived block is written into.
    ///
    /// Seeding reports the block it derived and can only be acted on by editing a file, so
    /// the path the operator edits has to come from the layer that actually supplied the
    /// settings rather than from a default the caller re-invents.
    fn project_file(&self) -> &std::path::Path;

    /// Reads the project file's current text, or `None` when it does not exist yet.
    ///
    /// # Errors
    /// Returns a [`crate::configuration::ConfigurationError`] when the file exists but is unreadable.
    fn read_project(&self) -> UseCaseResult<Option<String>>;
}

/// The validated settings plus the provenance a source-aware view needs.
#[derive(Debug)]
pub struct LoadedConfiguration<P> {
    pub settings: Settings,
    pub provenance: P,
}

/// Loads every configuration layer for one project directory.
pub trait ConfigurationProvider {
    /// Provenance handle returned alongside the settings.
    type Provenance: ConfigProvenance;

    /// Loads layers in reviewed precedence order.
    ///
    /// # Errors
    /// Returns a [`crate::configuration::ConfigurationError`] when a layer is unreadable, an explicit
    /// project file is missing, or the merged values violate the reviewed schema.
    fn load(&self, root: &std::path::Path) -> UseCaseResult<LoadedConfiguration<Self::Provenance>>;
}

/// The projection of a configuration into the paths an execution session needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSettings {
    /// Absolute plan path.
    pub plan: std::path::PathBuf,
    /// Whether configuration, not compiled defaults, supplied the plan path.
    pub require_plan: bool,
    /// Absolute CAS directory.
    pub cas_dir: std::path::PathBuf,
    /// Absolute Cargo home the session prepares.
    pub cargo_home: std::path::PathBuf,
    /// Absolute Pixi configuration file, when the environment names one.
    pub pixi_config: Option<std::path::PathBuf>,
    /// Temporary directory Pixi files are staged in.
    pub temporary_dir: std::path::PathBuf,
    /// The inherited `NO_PROXY` value the session must preserve.
    pub inherited_no_proxy: String,
    /// The resolved proxy configuration.
    pub proxy: isolock_proxy::ProxyConfig,
    /// A selected profile the session must run inside, when one was chosen.
    ///
    /// `None` keeps the legacy airlock-plan behaviour exactly: the plan file is
    /// read, the caller's `PATH` is inherited, and no prefix is required.
    pub profile: Option<ProfileSession>,
}

/// What a session needs to run a child inside a materialized profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileSession {
    /// The profile name, used in messages.
    pub profile: String,
    /// The platform name, used in messages and in the prefix path.
    pub platform: String,
    /// The digest-addressed materialized prefix holding `bin/`.
    pub prefix: std::path::PathBuf,
    /// The profile's own Cargo home, so `cargo add` writes inside the profile.
    pub cargo_home: std::path::PathBuf,
    /// Registry artifacts the proxy may serve, already projected.
    pub plan: isolock_plan::AirlockPlan,
}

/// Which selectors were filled from configuration and host rather than a flag.
///
/// Reported separately so a message never presents an explicit value as an
/// inferred one: a caller that passed `--platform` must not be told the platform
/// was chosen for it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Inferred {
    /// A sole declared profile supplied `--profile`.
    pub profile: bool,
    /// The host platform supplied `--platform`.
    pub platform: bool,
}

impl Inferred {
    /// A sentence naming only what was actually filled, with its reason.
    #[must_use]
    pub fn describe(&self, selection: &WorkspaceSelection) -> String {
        let profile = selection.profile.as_deref().unwrap_or("-");
        let platform = selection.platform.as_deref().unwrap_or("-");
        match (self.profile, self.platform) {
            (true, true) => format!(
                "inferred profile {profile} from the single declared profile, and platform {platform} from this host"
            ),
            (true, false) => {
                format!("inferred profile {profile} from the single declared profile")
            }
            (false, true) => format!("inferred platform {platform} from this host"),
            (false, false) => String::new(),
        }
    }
}

/// The explicit profile selection a command-line invocation asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceSelection {
    /// The `--profile` selection.
    pub profile: Option<String>,
    /// The `--platform` selection.
    pub platform: Option<String>,
    /// Every profile the configuration declares, sorted.
    ///
    /// Carried so a refusal can name the candidates instead of telling a reader
    /// only that a flag is missing.
    pub declared: Vec<String>,
    /// Which selectors inference filled rather than a flag.
    ///
    /// A command that branches on "was a profile asked for" must consult this,
    /// because an inferred platform is not an instruction to publish a profile.
    pub inferred: Inferred,
}

impl WorkspaceSelection {
    /// The reviewed profile name, or the message every profile use case reports.
    ///
    /// # Errors
    /// Returns a [`crate::configuration::ConfigurationError`] when `--profile` was not supplied.
    pub fn require_profile(&self) -> UseCaseResult<&str> {
        if let Some(profile) = self.profile.as_deref() {
            return Ok(profile);
        }
        Err(crate::configuration::ConfigurationError::new(
            match self.declared.as_slice() {
                [] => "explicit --profile is required".to_owned(),
                [only] => format!("profile {only} is declared; pass --profile {only}"),
                many => format!(
                    "several profiles are declared ({}); pass --profile NAME",
                    many.join(", ")
                ),
            },
        ))
    }

    /// The reviewed platform name, or the message every profile use case reports.
    ///
    /// Every supported host infers its own platform, so after `inferred` this only
    /// yields `None` where the host cannot materialize anything. Windows runs the
    /// CLI without being a target, and there the message names the actual cause
    /// instead of asking for a flag with no explanation.
    ///
    /// # Errors
    /// Returns a [`crate::configuration::ConfigurationError`] when `--platform` was not supplied
    /// and this host is not a supported materialization target.
    pub fn require_platform(&self) -> UseCaseResult<&str> {
        self.platform.as_deref().ok_or_else(|| {
            crate::configuration::ConfigurationError::new(
                "no --platform was given, and this host is not a supported materialization target; pass --platform NAME",
            )
        })
    }

    /// Fills the selectors the configuration and host can answer, and nothing else.
    ///
    /// The platform is ambient: the host can only materialize the platform it
    /// runs on, so naming it is not a decision. The profile is a decision even
    /// when only one is declared, because several profiles may share a provider
    /// and nothing in the schema links an adapter name to one, so a profile is
    /// only inferred from a single declared candidate and always reported.
    ///
    /// Deliberately not fatal. A command that needs no profile, such as `config
    /// check`, must still run on a project that declares several, so an
    /// unresolved or ambiguous profile is reported by the command that needs it
    /// rather than at context construction. Ambiguity is never resolved by
    /// picking one.
    ///
    /// The platform is treated the same way: an unsupported host leaves it empty
    /// so unrelated commands still run, and `require_platform` reports it where a
    /// platform is actually needed.
    pub fn inferred(&self, host_platform: Option<&str>) -> UseCaseResult<(Self, Inferred)> {
        let mut resolved = self.clone();
        let mut noticed = Inferred::default();
        if resolved.platform.is_none() {
            // A host that is not a supported target leaves the platform empty
            // rather than failing here. Windows runs the CLI without being a
            // materialization target, and every command must still work there;
            // the command that actually needs a platform reports it.
            if let Some(host) = host_platform {
                resolved.platform = Some(host.to_owned());
                noticed.platform = true;
            }
        }
        if resolved.profile.is_none() && resolved.declared.len() == 1 {
            resolved.profile = Some(resolved.declared[0].clone());
            noticed.profile = true;
        }
        resolved.inferred = noticed;
        Ok((resolved, noticed))
    }
}

#[cfg(test)]
mod inference_tests {
    use super::*;

    fn selection(
        profile: Option<&str>,
        platform: Option<&str>,
        declared: &[&str],
    ) -> WorkspaceSelection {
        WorkspaceSelection {
            profile: profile.map(str::to_owned),
            platform: platform.map(str::to_owned),
            declared: declared.iter().map(|name| (*name).to_owned()).collect(),
            inferred: Inferred::default(),
        }
    }

    #[test]
    fn a_sole_profile_and_the_host_platform_are_inferred() {
        let (resolved, noticed) = selection(None, None, &["only"])
            .inferred(Some("linux-64"))
            .unwrap();
        assert_eq!(resolved.profile.as_deref(), Some("only"));
        assert_eq!(resolved.platform.as_deref(), Some("linux-64"));
        // The inference is reported, never silent.
        assert!(noticed.profile && noticed.platform);
    }

    #[test]
    fn an_explicit_selector_is_never_overwritten() {
        let (resolved, noticed) = selection(Some("chosen"), Some("osx-arm64"), &["other"])
            .inferred(Some("linux-64"))
            .unwrap();
        assert_eq!(resolved.profile.as_deref(), Some("chosen"));
        assert_eq!(resolved.platform.as_deref(), Some("osx-arm64"));
        assert!(!noticed.profile && !noticed.platform);
    }

    #[test]
    fn several_profiles_are_not_resolved_by_picking_one() {
        // Inference leaves the profile empty rather than choosing. The refusal
        // belongs to the use case, so a command that needs no profile still runs.
        let (resolved, noticed) = selection(None, None, &["alpha", "beta"])
            .inferred(Some("linux-64"))
            .unwrap();
        assert!(resolved.profile.is_none());
        assert!(!noticed.profile);
        let error = resolved.require_profile().unwrap_err().to_string();
        assert!(error.contains("alpha") && error.contains("beta"), "{error}");
    }

    #[test]
    fn an_unsupported_host_leaves_the_platform_empty_without_failing() {
        // Windows runs the CLI without being a materialization target. Failing
        // here made every command unusable there, so the platform stays empty and
        // only the command that needs one reports it.
        let (resolved, noticed) = selection(Some("only"), None, &["only"])
            .inferred(None)
            .unwrap();
        assert!(resolved.platform.is_none());
        assert!(!noticed.platform);
        let error = resolved.require_platform().unwrap_err().to_string();
        assert!(error.contains("pass --platform"), "{error}");
        // Naming the real cause matters: on Windows the flag alone explains nothing.
        assert!(
            error.contains("not a supported materialization target"),
            "{error}"
        );
    }

    #[test]
    fn a_project_with_no_profiles_says_so() {
        let (resolved, _) = selection(None, Some("linux-64"), &[])
            .inferred(Some("linux-64"))
            .unwrap();
        let error = resolved.require_profile().unwrap_err().to_string();
        assert!(error.contains("--profile"), "{error}");
    }

    #[test]
    fn a_partial_inference_reports_what_it_filled() {
        // A profile was given, so only the platform is inferred.
        let (_, noticed) = selection(Some("only"), None, &["only"])
            .inferred(Some("linux-64"))
            .unwrap();
        assert!(noticed.platform && !noticed.profile);
    }
}
