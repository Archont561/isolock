//! The `init` controller: scaffolding arguments only, no behaviour.

#[clifacet::group]
#[command(display_name = "isolock")]
pub struct Init {
    /// Profile name the generated configuration declares.
    #[clifacet(long, default_value = "default")]
    pub(crate) profile: String,
    /// Platform the generated profile targets.
    #[clifacet(long, default_value = "linux-64")]
    pub(crate) platform: String,
    /// Replace files that already exist.
    #[clifacet(long)]
    pub(crate) force: bool,
    /// Address the seed's bytes can be fetched from by another machine.
    ///
    /// The digest `init` writes is always computed over the running binary, so it is truthful
    /// anywhere. Where those bytes may be *fetched from* is not something the generating
    /// machine can know: its own filesystem is the one place that definitely is not portable,
    /// so no `file://` locator is ever written into a scaffold.
    #[clifacet(long)]
    pub(crate) seed_source: Option<String>,
}
