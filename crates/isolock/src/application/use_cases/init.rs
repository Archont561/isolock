//! Scaffold a minimal, valid starting point: typed configuration and a reviewed manifest.
//!
//! Nothing here invents a pin. A digest identifies bytes a reviewer holds, so a generated
//! digest would be a placeholder, and ISO-32 exists precisely so that placeholders cannot
//! pass the gates. The one artifact `init` can name truthfully is the running executable,
//! because its digest is computed over bytes that are on disk right now.
//!
//! That seed record appears in both reviewed files, and it must, because each states a
//! different fact about the same bytes: the configuration says what the profile is seeded
//! with, and the manifest says which originals `ingest` may import. Writing only the first
//! left a project that could not complete `init` -> `ingest` without hand-editing a
//! generated file, which is the step M-11 exists to remove.

use isolock_cas::Sha256Digest;
use std::fmt::Write as _;
use std::path::Path;

/// The configuration file a project is expected to carry.
pub(crate) const CONFIG_FILE: &str = "isolock.toml";
/// The reviewed manifest `ingest` reads by default.
pub(crate) const MANIFEST_FILE: &str = "isolock.ingest.json";

/// What `init` wrote, in the operator's terms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitOutcome {
    /// Project-relative paths, in the order they were written.
    pub written: Vec<String>,
    /// Paths that already existed and were therefore left untouched.
    pub existing: Vec<String>,
    /// Files this run had nothing truthful to put in, and did not create.
    pub skipped: Vec<String>,
}

/// The running binary, which is the one artifact a project always has real bytes for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeedPin {
    /// The digest of this executable.
    pub digest: Sha256Digest,
    /// A `file://` locator for the same bytes, so the pin names where they came from.
    ///
    /// Not written into a scaffolded configuration: it names this machine's filesystem, so it
    /// cannot resolve anywhere else. `--seed-source` replaces it with an address a second
    /// machine can read.
    pub source: String,
    /// The basename the artifact is addressed by.
    pub filename: String,
    /// The size of the bytes that were pinned.
    pub size: u64,
}

impl SeedPin {
    /// Whether `ingest` can import these bytes at all.
    ///
    /// A debug build is several times the size of a release one, so it can exceed the
    /// acquisition limit and produce a manifest that `ingest` is guaranteed to refuse. The
    /// pin is still truthful — the bytes are on disk and it names them — but a project that
    /// cannot complete its first loop is a bad first run, so the caller is told.
    #[must_use]
    pub fn exceeds_acquisition_limit(&self) -> bool {
        self.size > isolock_core::MAX_ORIGINAL_BYTES
    }
}

impl SeedPin {
    /// Pins the executable that is running, if its bytes are reachable.
    ///
    /// # Errors
    /// Returns a message when the executable path or its bytes are unavailable.
    pub fn current() -> Result<Self, String> {
        let executable = std::env::current_exe()
            .map_err(|error| format!("cannot locate the running isolock executable: {error}"))?;
        Self::from_path(&executable)
    }

    /// Pins the executable at `path`.
    ///
    /// # Errors
    /// Returns a message when the file has no basename or its bytes are unreadable.
    pub fn from_path(path: &Path) -> Result<Self, String> {
        let filename = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .ok_or_else(|| "the running isolock executable has no filename".to_owned())?;
        let bytes = std::fs::read(path)
            .map_err(|error| format!("cannot read the running isolock executable: {error}"))?;
        Ok(Self {
            digest: Sha256Digest::from_bytes(&bytes),
            source: format!("file://{}", path.display()),
            filename,
            size: bytes.len() as u64,
        })
    }
}

/// Where the scaffolded seed's bytes are said to come from.
///
/// `init` can compute a digest over the binary that is running, so the *digest* is always
/// truthful. The *source* is a claim about where a second machine can find those bytes, and
/// the machine running `init` cannot answer that: its own filesystem is the one place that
/// definitely is not portable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeedSource {
    /// The operator named an address, so the scaffold states it as given.
    Supplied(String),
    /// Nothing was named. The scaffold carries no seed pin, and says what to add.
    Absent,
}

/// Everything `init` needs to scaffold one profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitRequest<'a> {
    /// The project directory to write into.
    pub root: &'a Path,
    /// Replace files that already exist.
    pub force: bool,
    /// Profile name the generated configuration declares.
    pub profile: &'a str,
    /// Platform the generated profile targets.
    pub platform: &'a str,
    /// The bytes the scaffold may name, if any.
    pub seed: &'a SeedPin,
    /// Where those bytes may be fetched from, which `init` cannot infer.
    pub source: &'a SeedSource,
}

/// Writes the starting configuration and the reviewed manifest for the running executable.
///
/// # Errors
/// Returns a message when the project directory is unusable, a target exists and `force`
/// is not set, or a file cannot be written.
pub fn init_project(request: &InitRequest<'_>) -> Result<InitOutcome, String> {
    let InitRequest {
        root,
        force,
        profile,
        platform,
        seed,
        source,
    } = request;
    let (root, force) = (*root, *force);
    let targets = [
        (
            CONFIG_FILE,
            Some(configuration(profile, platform, seed, source)),
        ),
        (MANIFEST_FILE, manifest(seed, source)),
    ];
    let mut outcome = InitOutcome {
        written: Vec::new(),
        existing: Vec::new(),
        skipped: Vec::new(),
    };
    for (name, contents) in targets {
        let Some(contents) = contents else {
            // Nothing truthful to write. Removing a stale file would destroy a review the
            // operator may have already done, so it is left alone and listed as skipped.
            outcome.skipped.push(name.to_owned());
            continue;
        };
        let path = root.join(name);
        if path.exists() && !force {
            outcome.existing.push(name.to_owned());
            continue;
        }
        std::fs::write(&path, contents).map_err(|error| format!("cannot write {name}: {error}"))?;
        outcome.written.push(name.to_owned());
    }
    // Refusing is a decision, not a crash: report every conflicting path at once so the
    // operator does not discover them one flag at a time.
    if !outcome.existing.is_empty() {
        return Err(format!(
            "refusing to overwrite existing {} (pass --force to replace)",
            outcome.existing.join(", ")
        ));
    }
    Ok(outcome)
}

/// A minimal configuration that validates immediately and fails only for missing pins.
///
/// The seed carries a real digest for *this binary*, which `init` can compute because the
/// bytes are on disk. Every other pin is absent rather than guessed.
fn configuration(profile: &str, platform: &str, seed: &SeedPin, source: &SeedSource) -> String {
    let mut text = String::new();
    let _ = writeln!(
        text,
        "# Generated by Isolock. Review every pin before relying on it.\n\
         schema-version = 1\n\n\
         [storage]\n\
         cas-dir = \".isolock/cas\"\n\n\
         [profiles.{profile}]\n\
         provider = \"standalone\"\n\
         platforms = [\"{platform}\"]\n"
    );
    // The digest below is always computed over this binary's own bytes, so it is truthful
    // wherever it is written. The source is the part that cannot be inferred, and a
    // `file://` locator in it describes this machine and no other, so it is omitted rather
    // than written and a leaf profile without it cannot restore.
    let SeedSource::Supplied(source) = source else {
        let _ = writeln!(
            text,
            "\n# No seed pin: this profile cannot restore until one is added.\n\
             # Copy the block below, replacing the address with somewhere this profile's seed\n\
             # can be fetched from, or derive it: `sh tools/run release derive-seeds`.\n\
             #\n\
             # [profiles.{profile}.platform-tools.{platform}.seeds.isolock]\n\
             # version = \"{version}\"\n\
             # platform = \"{platform}\"\n\
             # digest = \"{digest}\"\n\
             # filename = \"{filename}\"\n\
             # source = \"https://…\"\n\
             # format = \"raw\"\n",
            version = env!("CARGO_PKG_VERSION"),
            digest = seed.digest.as_str(),
            filename = seed.filename,
        );
        return text;
    };
    let _ = writeln!(
        text,
        "\n[profiles.{profile}.platform-tools.{platform}.seeds.isolock]\n\
         version = \"{}\"\n\
         platform = \"{platform}\"\n\
         digest = \"{}\"\n\
         filename = \"{}\"\n\
         source = \"{source}\"\n\
         # A plain executable needs no archive entry; an archive pin names its entry.\n\
         format = \"raw\"\n",
        env!("CARGO_PKG_VERSION"),
        seed.digest.as_str(),
        seed.filename,
    );
    text
}

/// The reviewed manifest: the running executable, which is the one pin backed by bytes
/// the project already has. It is stated rather than guessed, and it is the same record
/// the configuration seeds from, so `ingest` can import the bytes `init` pinned.
fn manifest(seed: &SeedPin, source: &SeedSource) -> Option<String> {
    // An empty manifest is rejected by `ingest`, and a record naming `file://` names this
    // machine. Neither is a useful starting point, so nothing is written and the operator is
    // told why: the manifest is a list of *reviewed originals*, and no original has been
    // reviewed yet.
    let SeedSource::Supplied(source) = source else {
        return None;
    };
    // Rendered by hand for the same reason the configuration is: the output must be
    // stable and reviewable, and a pretty-printer that changed its mind between serde
    // versions would silently rewrite a reviewed file. Every interpolated value is a
    // digest, a version, or a path `init` computed itself; the filename is the only one
    // that could carry a quote, so it is escaped as JSON requires.
    Some(format!(
        "{{\n  \"schema-version\": 1,\n  \"artifacts\": [\n    {{\n      \"registry\": \"generic\",\n      \"name\": \"isolock\",\n      \"version\": \"{version}\",\n      \"sha256\": \"{digest}\",\n      \"filename\": \"{filename}\",\n      \"source\": \"{source}\"\n    }}\n  ]\n}}\n",
        version = env!("CARGO_PKG_VERSION"),
        digest = seed.digest.as_str(),
        filename = seed.filename.replace('"', "\\\""),
        source = source.replace('"', "\\\""),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_pin_describes_the_bytes_at_its_path() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("isolock");
        std::fs::write(&path, b"reviewed bytes").unwrap();
        let pin = SeedPin::from_path(&path).unwrap();
        assert_eq!(pin.digest, Sha256Digest::from_bytes(b"reviewed bytes"));
        assert_eq!(pin.filename, "isolock");
        assert_eq!(pin.source, format!("file://{}", path.display()));
    }

    #[test]
    fn a_path_without_a_basename_is_refused() {
        let error = SeedPin::from_path(Path::new("/")).unwrap_err();
        assert!(error.contains("has no filename"), "{error}");
    }

    #[test]
    fn an_unreadable_executable_is_reported_rather_than_guessed() {
        let temp = tempfile::tempdir().unwrap();
        let missing = temp.path().join("absent");
        let error = SeedPin::from_path(&missing).unwrap_err();
        assert!(
            error.contains("cannot read the running isolock executable"),
            "{error}"
        );
    }
}
