//! One RAII owner for a live proxy, generated Pixi file, and child environment.

mod cargo;
mod environment;
pub mod inputs;
mod pixi;
pub mod profile_session;

use crate::application::ports::{ChildCommand, SessionSettings};
use crate::application::ports::{ChildOutcome, ProcessRequest, ProcessRunner};
use crate::infrastructure::process::SystemProcesses;
use cargo::CargoConfigError;
use environment::{
    CargoEnvironment, ChildEnvironment, InstallEnvironment, NpmEnvironment, PixiEnvironment,
    ProfileEnvironment, ProxyEnvironment, PypiEnvironment,
};
use isolock_proxy::{ProxyHandle, ProxyServer};
use pixi::{PixiConfig, PixiConfigError};
use std::error::Error;
use std::fmt;
use std::io;

/// Points a `pixi` child at the locked workspace instead of the project root.
///
/// A profile's environment is materialized under `.isolock/workspaces/<digest>/.pixi/envs`,
/// and the project root holds a symlink to it. Pixi resolves an environment relative to the
/// manifest it finds, so at the root it sees the symlink as a relocated — non-relocatable —
/// environment and refuses. The workspace directory is the project Pixi actually materialized,
/// so naming its manifest is what makes `pixi run` and `pixi install` work inside `exec`.
mod pixi_workspace {
    use crate::application::ports::ProfileSession;
    use std::path::{Path, PathBuf};

    /// Subcommands that accept `--manifest-path`.
    ///
    /// The flag is per subcommand rather than global, so it is inserted after the subcommand.
    /// `exec` and `global` are absent on purpose: neither reads a workspace manifest.
    const WORKSPACE_COMMANDS: [&str; 13] = [
        "add",
        "clean",
        "import",
        "info",
        "install",
        "list",
        "lock",
        "reinstall",
        "remove",
        "run",
        "shell",
        "task",
        "tree",
    ];

    /// Where the locked workspace lives, given a materialized profile.
    ///
    /// The prefix ends in `.isolock/profiles/<profile>/<platform>/<digest>`, and the workspace
    /// beside it is `.isolock/workspaces/<digest>`, so the profile names its own workspace.
    #[must_use]
    pub fn root(profile: &ProfileSession) -> Option<PathBuf> {
        let digest = profile.prefix.file_name()?;
        let isolock = profile.prefix.parent()?.parent()?.parent()?.parent()?;
        let workspace = isolock.join("workspaces").join(digest);
        workspace.join("pixi.toml").is_file().then_some(workspace)
    }

    /// Rewrites `pixi <cmd> …` into `pixi <cmd> --manifest-path <workspace>/pixi.toml …`.
    ///
    /// Only a leading `pixi` and a known workspace subcommand are touched, and an explicit
    /// `-m`/`--manifest-path` is left alone: the operator naming a manifest outranks this.
    #[must_use]
    pub fn rewrite(program: &str, arguments: &[String], workspace: &Path) -> Option<Vec<String>> {
        if !is_pixi(program) {
            return None;
        }
        let (command, rest) = arguments.split_first()?;
        if !WORKSPACE_COMMANDS.contains(&command.as_str())
            || rest.iter().any(|argument| {
                argument == "-m"
                    || argument == "--manifest-path"
                    || argument.starts_with("--manifest-path=")
            })
        {
            return None;
        }
        let manifest = workspace.join("pixi.toml");
        let mut rewritten = vec![command.clone(), "--manifest-path".into()];
        rewritten.push(manifest.to_string_lossy().into_owned());
        rewritten.extend_from_slice(rest);
        Some(rewritten)
    }

    fn is_pixi(program: &str) -> bool {
        Path::new(program)
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name == "pixi" || name == "pixi.exe")
    }
}

#[derive(Debug)]
pub enum SessionError {
    Inputs(String),
    Proxy(io::Error),
    Cargo(CargoConfigError),
    Pixi(PixiConfigError),
    Child { program: String, source: io::Error },
}
impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inputs(message) => write!(f, "cannot load airlock data: {message}"),
            Self::Proxy(error) => write!(f, "cannot start local proxy: {error}"),
            Self::Cargo(error) => write!(f, "cannot configure Cargo: {error}"),
            Self::Pixi(error) => write!(f, "cannot configure Pixi: {error}"),
            Self::Child { program, source } => write!(f, "cannot start {program:?}: {source}"),
        }
    }
}
impl Error for SessionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Inputs(_) => None,
            Self::Proxy(error) | Self::Child { source: error, .. } => Some(error),
            Self::Cargo(error) => Some(error),
            Self::Pixi(error) => Some(error),
        }
    }
}

pub struct ExecutionSession {
    // Field drop order stops the proxy before removing the temporary Pixi file.
    processes: SystemProcesses,
    proxy: Option<ProxyHandle>,
    pixi: Option<PixiConfig>,
    environment: ChildEnvironment,
    profile: Option<crate::application::ports::ProfileSession>,
}

impl ExecutionSession {
    pub fn start(config: &SessionSettings) -> Result<Self, SessionError> {
        let (plan, cas) = profile_session::load(config).map_err(SessionError::Inputs)?;
        let proxy = ProxyServer::bind(config.proxy.clone(), plan, cas)
            .and_then(ProxyServer::spawn)
            .map_err(SessionError::Proxy)?;
        let origin = proxy.base_url();
        // Establish the session owner before any later setup can fail.
        let mut session = Self {
            processes: SystemProcesses::new(),
            proxy: Some(proxy),
            pixi: None,
            environment: ChildEnvironment::default(),
            profile: config.profile.clone(),
        };
        // A profile session keeps the profile's own Cargo home: it already carries the
        // vendor replacement, and rewriting it would replace the reviewed sources with a
        // live proxy registry.
        match &config.profile {
            Some(profile) => {
                std::fs::create_dir_all(&profile.cargo_home).map_err(|source| {
                    SessionError::Cargo(CargoConfigError::CreateHome {
                        path: profile.cargo_home.clone(),
                        source,
                    })
                })?;
            }
            None => cargo::prepare(&config.cargo_home, &origin).map_err(SessionError::Cargo)?,
        }
        let pixi = PixiConfig::prepare(
            &origin,
            config.pixi_config.as_deref(),
            &config.temporary_dir,
        )
        .map_err(SessionError::Pixi)?;
        session.environment.include(&CargoEnvironment {
            home: config
                .profile
                .as_ref()
                .map_or(&config.cargo_home, |profile| &profile.cargo_home),
            origin: &origin,
        });
        session.environment.include(&PixiEnvironment {
            config: pixi.path(),
            origin: &origin,
        });
        session.environment.include(&PypiEnvironment(&origin));
        session.environment.include(&NpmEnvironment(&origin));
        session.environment.include(&ProxyEnvironment {
            origin: &origin,
            inherited_no_proxy: &config.inherited_no_proxy,
        });
        if let Some(profile) = &config.profile {
            // The verified prefix comes first, so a child resolves the profile's own
            // toolchain. Nothing below ever falls back to the host's.
            session.environment.include(&ProfileEnvironment {
                bin: profile_session::prefix_bin(profile),
            });
            // Installs land beside the profile rather than inside its sealed prefix, and their
            // `bin` is appended after it, so an installed program cannot shadow a verified one.
            session
                .environment
                .include(&InstallEnvironment::appended_to(
                    profile_session::install_root(profile),
                    &session.environment,
                ));
        }
        session.pixi = Some(pixi);
        Ok(session)
    }

    pub fn run(&self, command: &ChildCommand) -> Result<ChildOutcome, SessionError> {
        // Run without capturing either stream, so the child's own output reaches the
        // operator exactly as if it had been invoked directly.
        // A `pixi` child is aimed at the locked workspace, when a profile is selected and that
        // workspace exists. Everything else runs exactly as given.
        let arguments = self
            .profile
            .as_ref()
            .and_then(pixi_workspace::root)
            .and_then(|workspace| {
                pixi_workspace::rewrite(&command.program, &command.arguments, &workspace)
            })
            .unwrap_or_else(|| command.arguments.to_vec());
        let request = self
            .environment
            .project(ProcessRequest::new(&command.program).arguments(arguments));
        let output = self
            .processes
            .run_inheriting_output(&request)
            .map_err(|failure| SessionError::Child {
                program: command.program.clone(),
                source: io::Error::other(failure.message),
            })?;
        Ok(ChildOutcome {
            code: output.code,
            signal: output.signal,
        })
    }

    pub fn close(mut self) -> io::Result<()> {
        // Taking the handle prevents duplicate shutdown; Self still drops the Pixi file on error.
        self.proxy.take().map_or(Ok(()), ProxyHandle::shutdown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpStream;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::time::Duration;

    #[test]
    fn dropping_or_unwinding_a_session_owns_all_live_cleanup() {
        let temp = tempfile::tempdir().unwrap();
        let config = SessionSettings {
            plan: temp.path().join("absent-default-plan"),
            require_plan: false,
            cas_dir: temp.path().join("cas"),
            cargo_home: temp.path().join("cargo-home"),
            pixi_config: None,
            temporary_dir: temp.path().into(),
            inherited_no_proxy: String::new(),
            proxy: isolock_proxy::ProxyConfig::default(),
            profile: None,
        };
        for unwind in [false, true] {
            let session = ExecutionSession::start(&config).unwrap();
            let proxy = session.proxy.as_ref().unwrap();
            let address = proxy.local_addr();
            let monitor = proxy.monitor();
            let pixi_path = session.pixi.as_ref().unwrap().path().to_owned();
            assert!(pixi_path.exists());
            if unwind {
                assert!(catch_unwind(AssertUnwindSafe(|| {
                    let _owner = session;
                    panic!("exercise RAII unwinding");
                }))
                .is_err());
            } else {
                drop(session);
            }
            assert!(!pixi_path.exists());
            assert!(TcpStream::connect_timeout(&address, Duration::from_millis(100)).is_err());
            assert_eq!(monitor.stats().active, 0);
            assert_eq!(monitor.stats().detached, 0);
        }
    }
}

#[cfg(test)]
mod pixi_workspace_tests {
    use super::pixi_workspace::{rewrite, root};
    use crate::application::ports::ProfileSession;
    use std::fs;
    use std::path::PathBuf;

    fn profile(prefix: PathBuf) -> ProfileSession {
        ProfileSession {
            profile: "dev".into(),
            platform: "linux-64".into(),
            prefix,
            cargo_home: PathBuf::new(),
            plan: isolock_plan::AirlockPlan::default(),
        }
    }

    #[test]
    fn a_run_is_pointed_at_the_locked_workspace() {
        let args: Vec<String> = ["run", "cargo", "--version"]
            .iter()
            .map(ToString::to_string)
            .collect();
        let rewritten = rewrite("pixi", &args, std::path::Path::new("/w")).unwrap();
        assert_eq!(
            rewritten,
            vec![
                "run",
                "--manifest-path",
                "/w/pixi.toml",
                "cargo",
                "--version"
            ]
        );
    }

    #[test]
    fn an_explicit_manifest_outranks_the_workspace() {
        for arguments in [
            vec!["run", "-m", "/x/pixi.toml", "cargo"],
            vec!["run", "--manifest-path", "/x/pixi.toml", "cargo"],
            vec!["run", "--manifest-path=/x/pixi.toml", "cargo"],
        ] {
            let args: Vec<String> = arguments.iter().map(ToString::to_string).collect();
            assert!(
                rewrite("pixi", &args, std::path::Path::new("/w")).is_none(),
                "an operator naming a manifest must not be second-guessed: {arguments:?}"
            );
        }
    }

    #[test]
    fn only_workspace_subcommands_and_only_pixi_are_touched() {
        let args = |values: &[&str]| values.iter().map(ToString::to_string).collect::<Vec<_>>();
        // `exec` and `global` read no workspace manifest, so rewriting them would be noise.
        assert!(rewrite(
            "pixi",
            &args(&["exec", "cargo"]),
            std::path::Path::new("/w")
        )
        .is_none());
        assert!(rewrite(
            "pixi",
            &args(&["global", "install", "x"]),
            std::path::Path::new("/w")
        )
        .is_none());
        // Another tool that happens to take `run` is not Pixi.
        assert!(rewrite("cargo", &args(&["run"]), std::path::Path::new("/w")).is_none());
        assert!(rewrite(
            "/usr/bin/pixi",
            &args(&["run", "x"]),
            std::path::Path::new("/w")
        )
        .is_some());
        assert!(rewrite("pixi", &[], std::path::Path::new("/w")).is_none());
    }

    #[test]
    fn the_workspace_is_found_from_the_prefix_and_must_exist() {
        let scratch = tempfile::tempdir().unwrap();
        let digest = "233cd092f1720fd40920b9d6d643d98db59601f0bce894cde61a889fa1bbf34b";
        let prefix = scratch
            .path()
            .join(".isolock/profiles/dev/linux-64")
            .join(digest);
        fs::create_dir_all(&prefix).unwrap();
        // The prefix names its own workspace; without one there is nothing to point at.
        assert_eq!(root(&profile(prefix.clone())), None);
        let workspace = scratch.path().join(".isolock/workspaces").join(digest);
        fs::create_dir_all(&workspace).unwrap();
        fs::write(workspace.join("pixi.toml"), "version = 6").unwrap();
        assert_eq!(root(&profile(prefix)), Some(workspace));
    }
}
