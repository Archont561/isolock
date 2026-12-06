//! The public error contract for CAS operations.
//!
//! These variants are matched outside this crate, so they live in a module named for the
//! contract rather than inside the shard layout that first needed them. `sharding.rs` keeps the
//! layout types and the read and write functions.
//!
//! This module exists because the error is *public*. `CasError` is re-exported from `lib.rs` and
//! matched in 55 places across four crates, so it is a contract, and a contract should not be
//! shipped from a file named for a storage layout. The other error enums in this workspace stay
//! where they are used, and that is correct rather than an oversight: `CargoConfigError`,
//! `PixiConfigError`, and `SessionError` live under `crates/isolock/src/infrastructure/`, whose
//! modules are all private in `lib.rs`, so those types are unreachable from outside the crate no
//! matter how they are declared. A private contract needs no public home. Moving them would add
//! files without changing what any caller can see.

use crate::Sha256Digest;
use std::error::Error;
use std::fmt;
use std::io;
use std::path::PathBuf;

/// Errors from CAS file operations, manifest parsing, and integrity validation.
#[derive(Debug)]
pub enum CasError {
    /// An operating-system file or stream error.
    Io(io::Error),
    /// Invalid or malformed JSON manifest data.
    Json(serde_json::Error),
    /// The artifact filename cannot be represented as a safe portable basename.
    InvalidFilename(String),
    /// The source is not a regular file.
    InvalidSource(PathBuf),
    /// A manifest violates its schema or sequence invariants.
    InvalidManifest(String),
    /// The source changed while it was being sharded.
    SourceChanged {
        path: PathBuf,
        expected: u64,
        actual: u64,
    },
    /// A stored part or reconstructed artifact has the wrong size.
    SizeMismatch {
        artifact: String,
        expected: u64,
        actual: u64,
    },
    /// A stored part or reconstructed artifact has the wrong digest.
    DigestMismatch {
        artifact: String,
        expected: Sha256Digest,
        actual: Sha256Digest,
    },
}

impl fmt::Display for CasError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "CAS I/O error: {error}"),
            Self::Json(error) => write!(formatter, "invalid shard manifest JSON: {error}"),
            Self::InvalidFilename(filename) => {
                write!(
                    formatter,
                    "artifact filename is not a safe basename: {filename:?}"
                )
            }
            Self::InvalidSource(path) => {
                write!(formatter, "source {} is not a regular file", path.display())
            }
            Self::InvalidManifest(reason) => write!(formatter, "invalid shard manifest: {reason}"),
            Self::SourceChanged {
                path,
                expected,
                actual,
            } => write!(
                formatter,
                "source {} changed while sharding (expected {expected} bytes, read {actual})",
                path.display()
            ),
            Self::SizeMismatch {
                artifact,
                expected,
                actual,
            } => write!(
                formatter,
                "size mismatch for {artifact}: expected {expected} bytes, found {actual}"
            ),
            Self::DigestMismatch {
                artifact,
                expected,
                actual,
            } => write!(
                formatter,
                "SHA-256 mismatch for {artifact}: expected {}, found {}",
                expected.as_str(),
                actual.as_str()
            ),
        }
    }
}

impl Error for CasError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Json(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for CasError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for CasError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}
