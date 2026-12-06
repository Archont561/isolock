//! Layered Isolock: configuration model, application use cases and ports, adapters, CLI surface.
//!
//! The layers are internal to the binary. Each one is exercised directly by tests in its own
//! module, which is what proves use cases run without clifacet: `cli` is the only module that
//! names it, and `main` only calls [`run`].

mod application;
mod cli;
mod configuration;
mod infrastructure;

pub use cli::run;

/// Test support that must be the production implementation, not a copy.
///
/// The bootstrap template is rendered here so a fixture executes the same script
/// the binary generates. A fixture that reimplements the substitution would keep
/// passing after the generator broke, which is how the template came to hardcode
/// its storage generation in the first place.
#[doc(hidden)]
pub mod fixture_support {
    pub use crate::infrastructure::materializer_adapter::render_bootstrap;
}
