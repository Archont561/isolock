//! Declarative proxy argument groups; clifacet owns parsing and separators.

#[clifacet::group]
#[command(display_name = "isolock")]
pub struct Exec {
    /// Restore the reviewed profile first: fetch what CAS lacks from configured storage,
    /// verify it, materialize it, then run the child.
    #[arg(long)]
    pub(crate) restore: bool,
    /// Perform a `--restore` without contacting configured storage. Fails, naming what is
    /// missing, rather than attempting a transfer.
    ///
    /// Requires `--restore`: without it the flag would promise a guarantee about a fetch that
    /// never happens, so the parser rejects the combination instead of ignoring half of it.
    #[arg(long, requires = "restore")]
    pub(crate) offline: bool,
    /// Require the locked plan to carry exactly this manifest digest.
    #[arg(long)]
    pub(crate) manifest: Option<String>,
    /// The child command and its arguments; everything after COMMAND is passed through.
    #[arg(
        required = true,
        trailing_var_arg = true,
        allow_hyphen_values = true,
        value_name = "COMMAND"
    )]
    pub(crate) arguments: Vec<String>,
}
