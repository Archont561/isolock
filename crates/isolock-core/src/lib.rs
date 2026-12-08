#![forbid(unsafe_code)]
//! Core types, errors, and operational contracts for Isolock.

use serde::{Deserialize, Serialize};

/// The largest original `ingest` will acquire, per artifact.
///
/// Separate from `isolock_cas::SHARD_SIZE_BYTES` on purpose. That constant answers "when
/// does publication split this blob into parts"; this one answers "how large a download is
/// one process willing to hold and hash". They were the same number, and the consequence
/// was that a producer could publish bytes it could not acquire: `rust-1.100.0` is
/// 194.8 MiB and is the toolchain this project's own profile exists to provide.
///
/// The ceiling is returned rather than removed because one download is held and hashed as a
/// single file, so there is a real limit — it just has to be above any real toolchain
/// package rather than accidentally equal to a Git blob's practical size.
pub const MAX_ORIGINAL_BYTES: u64 = 512 * 1024 * 1024;

/// Exported version constant synchronized with Cargo package version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Returns the static version string.
#[must_use]
pub const fn version() -> &'static str {
    VERSION
}

/// Operational modes for dependency airlock resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AirlockMode {
    /// Workstation with full upstream network access.
    #[default]
    Connected,
    /// Read-only CI mode: verifies hermeticity without publishing.
    Ci,
    /// Air-gapped / sealed workstation: fails closed on any cache miss.
    LocalAirlock,
}

/// Supported package registry ecosystems.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Registry {
    Conda,
    Pypi,
    Npm,
    Cargo,
}

impl Registry {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Conda => "conda",
            Self::Pypi => "pypi",
            Self::Npm => "npm",
            Self::Cargo => "cargo",
        }
    }

    /// Recognizes one registry name, case-sensitively.
    ///
    /// # Errors
    /// Returns the names a caller may use when `value` is not one of them.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "conda" => Ok(Self::Conda),
            "pypi" => Ok(Self::Pypi),
            "npm" => Ok(Self::Npm),
            "cargo" => Ok(Self::Cargo),
            other => Err(format!(
                "unsupported registry {other}; expected conda, pypi, npm, or cargo"
            )),
        }
    }
}

/// Recognized package archive suffixes; filenames and URLs are case-sensitive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistryArchive {
    Conda,
    CondaLegacy,
    Wheel,
    Npm,
    Cargo,
}

impl RegistryArchive {
    /// Recognizes exact lowercase suffixes without normalizing any part of the filename.
    /// Callers must independently validate path safety and locked filename equality.
    #[must_use]
    #[allow(
        clippy::case_sensitive_file_extension_comparisons,
        reason = "Registry filenames are byte-exact locked inputs, not case-insensitive filesystem guesses"
    )]
    pub fn from_filename(filename: &str) -> Option<Self> {
        if filename.ends_with(".conda") {
            Some(Self::Conda)
        } else if filename.ends_with(".tar.bz2") {
            Some(Self::CondaLegacy)
        } else if filename.ends_with(".whl") {
            Some(Self::Wheel)
        } else if filename.ends_with(".tgz") {
            Some(Self::Npm)
        } else if filename.ends_with(".crate") {
            Some(Self::Cargo)
        } else {
            None
        }
    }
}

/// Parsed semantic version components (major.minor.patch).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Semver {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Semver {
    /// Parses a semantic version string in "X.Y.Z" format.
    ///
    /// # Errors
    /// Returns an error unless there are exactly three unsigned integer components.
    pub fn parse(s: &str) -> Result<Self, &'static str> {
        let parts: Vec<&str> = s.split('.').collect();
        if parts.len() != 3 {
            return Err("version must have exactly major, minor, and patch components");
        }
        let major = parts[0].parse().map_err(|_| "invalid major version")?;
        let minor = parts[1].parse().map_err(|_| "invalid minor version")?;
        let patch = parts[2].parse().map_err(|_| "invalid patch version")?;
        Ok(Self {
            major,
            minor,
            patch,
        })
    }
}

/// Operational bounds for the loopback proxy; none of these affects artifact or plan
/// identity, so they are configuration rather than a reviewed value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct ProxyLimits {
    /// Concurrent request workers (1–256); overload has no queue or extra worker.
    pub max_concurrency: usize,
    /// Absolute HTTP header deadline, including trickled bytes (1–60000 ms).
    pub header_timeout_ms: u64,
    /// Absolute wire-write deadline, including partial progress (1–60000 ms).
    pub write_timeout_ms: u64,
    /// Grace period after interrupting worker sockets (1–60000 ms).
    pub shutdown_grace_ms: u64,
}

impl Default for ProxyLimits {
    fn default() -> Self {
        Self {
            max_concurrency: 32,
            header_timeout_ms: 5000,
            write_timeout_ms: 5000,
            shutdown_grace_ms: 2000,
        }
    }
}

impl ProxyLimits {
    /// Validate resource bounds before binding a listener or starting workers.
    ///
    /// # Errors
    /// Returns `InvalidInput` for zero/excessive concurrency or deadlines outside 1–60000 ms.
    pub fn validate(&self) -> std::io::Result<()> {
        if !(1..=256).contains(&self.max_concurrency)
            || [
                self.header_timeout_ms,
                self.write_timeout_ms,
                self.shutdown_grace_ms,
            ]
            .iter()
            .any(|value| !(1..=60000).contains(value))
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid proxy concurrency or deadline limits",
            ));
        }
        Ok(())
    }
}

/// Validates whether a given version string conforms to valid semver.
#[must_use]
pub fn is_valid_semver(v: &str) -> bool {
    Semver::parse(v).is_ok()
}

/// Whether `value` is already a full lowercase commit SHA.
///
/// A revision may be abbreviated or symbolic; a *pin* may not, because a pin
/// that has to be resolved before it can be compared is not a pin. The rule
/// lives here so the two crates that pin commits enforce the same one. Each
/// caller supplies its own diagnostic, because the audience differs: a lockfile
/// planner is explaining a remedy to a reviewer, an ingestion manifest is
/// rejecting a submitted artifact.
#[must_use]
pub fn is_full_commit(value: &str) -> bool {
    matches!(value.len(), 40 | 64)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_core_version_and_registry() {
        assert!(!VERSION.is_empty());
        assert_eq!(version(), VERSION);
        assert!(is_valid_semver(VERSION));
        assert_eq!(Registry::Cargo.as_str(), "cargo");
    }

    #[test]
    fn a_registry_round_trips_through_its_name_and_rejects_anything_else() {
        for registry in [
            Registry::Conda,
            Registry::Pypi,
            Registry::Npm,
            Registry::Cargo,
        ] {
            assert_eq!(Registry::parse(registry.as_str()), Ok(registry));
        }
        // `generic` is a manifest registry that no plan artifact yields, so it is not a
        // name `parse` accepts; a filter for it could never match.
        for rejected in ["generic", "Cargo", "", "maven"] {
            assert!(Registry::parse(rejected).is_err(), "{rejected}");
        }
    }

    #[test]
    fn a_full_commit_is_exactly_40_or_64_lowercase_hex() {
        assert!(is_full_commit("0123456789abcdef0123456789abcdef01234567"));
        assert!(is_full_commit(&"a".repeat(64)));
        // Abbreviated, uppercase, non-hex, empty, and oversized are all rejected.
        for invalid in [
            "0123456",
            "0123456789ABCDEF0123456789ABCDEF01234567",
            "0123456789abcdef0123456789abcdef0123456g",
            "",
            &"a".repeat(65),
        ] {
            assert!(!is_full_commit(invalid), "accepted {invalid:?}");
        }
    }
}

#[cfg(test)]
mod proxy_limit_tests {
    use super::ProxyLimits;

    #[test]
    fn default_bounds_are_valid_and_bounded() {
        let limits = ProxyLimits::default();
        assert_eq!(
            limits,
            ProxyLimits {
                max_concurrency: 32,
                header_timeout_ms: 5000,
                write_timeout_ms: 5000,
                shutdown_grace_ms: 2000,
            }
        );
        assert!(limits.validate().is_ok());
    }

    #[test]
    fn validate_rejects_out_of_range_bounds() {
        let invalid = [
            ProxyLimits {
                max_concurrency: 0,
                ..ProxyLimits::default()
            },
            ProxyLimits {
                max_concurrency: 257,
                ..ProxyLimits::default()
            },
            ProxyLimits {
                header_timeout_ms: 0,
                ..ProxyLimits::default()
            },
            ProxyLimits {
                write_timeout_ms: 60_001,
                ..ProxyLimits::default()
            },
            ProxyLimits {
                shutdown_grace_ms: 0,
                ..ProxyLimits::default()
            },
        ];
        for limits in invalid {
            let error = limits
                .validate()
                .expect_err("out-of-range bounds must be rejected");
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn validate_accepts_the_closed_boundary_values() {
        for limits in [
            ProxyLimits {
                max_concurrency: 1,
                header_timeout_ms: 1,
                write_timeout_ms: 1,
                shutdown_grace_ms: 1,
            },
            ProxyLimits {
                max_concurrency: 256,
                header_timeout_ms: 60_000,
                write_timeout_ms: 60_000,
                shutdown_grace_ms: 60_000,
            },
        ] {
            assert!(
                limits.validate().is_ok(),
                "boundary bounds {limits:?} must be accepted"
            );
        }
    }
}

#[cfg(test)]
mod archive_tests {
    use super::RegistryArchive;

    #[test]
    fn registry_suffix_policy_is_exact_while_basename_case_is_preserved() {
        for (filename, kind) in [
            ("Project.conda", RegistryArchive::Conda),
            ("Project.tar.bz2", RegistryArchive::CondaLegacy),
            ("Project.whl", RegistryArchive::Wheel),
            ("Project.tgz", RegistryArchive::Npm),
            ("Project.crate", RegistryArchive::Cargo),
        ] {
            assert_eq!(RegistryArchive::from_filename(filename), Some(kind));
            assert_eq!(
                RegistryArchive::from_filename(&filename.to_uppercase()),
                None
            );
        }
        for invalid in ["x.wHl", "x.tar.Bz2", "x.whl?download=1", "x.whl.exe", "x"] {
            assert_eq!(RegistryArchive::from_filename(invalid), None);
        }
    }
}
