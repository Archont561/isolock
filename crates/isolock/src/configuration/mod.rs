//! The reviewed workspace configuration model: what configuration *means*, independent of
//! where it came from.
//!
//! This module is named for what it holds. It is not a domain layer: the product's executable
//! domain types live in `isolock-core`, `isolock-plan`, `isolock-cas`, and `isolock-proxy`.
//! What remains here are the value types that describe a *reviewed workspace* and the
//! invariants over them, deserialized by `infrastructure::config` and consumed by use cases
//! through `application::ports::ConfigurationProvider`. Nothing here reads files, argv,
//! processes, or the current directory.

pub mod error;
pub mod model;

pub use error::ConfigurationError;
pub use model::{ProxyMode, ProxySettings, Settings, Storage, Transport};
