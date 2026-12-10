//! Argument groups for the profile workflows; clifacet owns parsing and aliases.

use std::path::PathBuf;

#[clifacet::group]
#[command(display_name = "isolock")]
pub struct NoArguments {}

#[clifacet::group]
#[command(display_name = "isolock")]
pub struct Plan {
    /// Check locked inputs and fail on drift.
    #[clifacet(long)]
    pub(crate) ci: bool,
    #[clifacet(long)]
    pub(crate) locked: bool,
    #[clifacet(long)]
    pub(crate) check: bool,
}

/// Derive reviewed seed and runtime pins from the locked plan.
#[clifacet::group]
#[command(display_name = "isolock")]
pub struct SeedPins {
    /// Emit only these artifact names; the default is every seed the plan holds.
    #[clifacet(long, value_delimiter = ',')]
    pub(crate) adapter: Vec<String>,
    /// Apply the derived block to the configuration instead of printing it.
    ///
    /// A seed the profile already declares beside its own settings is moved into
    /// `platform-tools`, because declaring it in both places is the same key twice.
    #[clifacet(long)]
    pub(crate) write: bool,
}

/// Derive the reviewed ingestion manifest from the locked plan.
#[clifacet::group]
#[command(display_name = "isolock")]
pub struct IngestPins {
    /// Restrict the manifest to one provenance: cargo, conda, pypi, npm, or generic.
    ///
    /// `generic` is how a seed or runtime is recorded: its bytes come from a reviewed
    /// release URL rather than an ecosystem, and no registry proxy serves them.
    #[clifacet(long)]
    pub(crate) registry: Option<String>,
    /// Also emit the lockfile inputs the profile closure requires, as `file://` records.
    ///
    /// Those records are published by supplying their bytes, not by downloading them, so
    /// this is for the reviewed-original route. A dispatch that downloads would refuse them.
    #[clifacet(long)]
    pub(crate) inputs: bool,
    /// Write only the manifest to stdout, so `> pins.json` produces a file `ingest` accepts.
    ///
    /// The report is genuinely useful to a person reading a terminal, and it is genuinely
    /// ruinous to a redirect: a heading and a footer around the JSON make the file invalid,
    /// and the reader who has already redirected does not see the tool complain. The prose
    /// moves to stderr rather than being deleted, because the destination differs, not the
    /// information in it.
    #[clifacet(long)]
    pub(crate) manifest_only: bool,
}

#[clifacet::group]
#[command(display_name = "isolock")]
pub struct Fetch {
    #[clifacet(long)]
    pub(crate) manifest: Option<String>,
}

/// Materializes a locked profile into runnable tools.
///
/// The `bootstrap` alias is the same action, not a different one, and the generated
/// `.isolock/bootstrap.sh` is a shell wrapper that provisions the verified Isolock seed and
/// then runs exactly this command. Three names for one step is how a reader concludes the
/// script is optional; the help text and the script's usage text both say they are aliases.
#[clifacet::group]
#[command(display_name = "isolock", visible_alias = "bootstrap")]
pub struct Sync {
    #[clifacet(long)]
    pub(crate) locked: bool,
    #[clifacet(long)]
    pub(crate) offline: bool,
    #[clifacet(long)]
    pub(crate) manifest: Option<String>,
}

#[clifacet::group]
#[command(display_name = "isolock")]
pub struct Export {
    #[clifacet(long)]
    pub(crate) output: PathBuf,
}

#[clifacet::group]
#[command(display_name = "isolock")]
pub struct Gc {
    #[clifacet(long)]
    pub(crate) apply: bool,
    #[clifacet(long)]
    pub(crate) root: Vec<String>,
}
