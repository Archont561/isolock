//! Canonical lockfile adapters. No solver or network access occurs here.

use super::model::*;
use isolock_cas::Sha256Digest;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub(super) fn input(
    root: &Path,
    path: &str,
    inputs: &mut BTreeMap<String, Sha256Digest>,
) -> Result<String, String> {
    relative_path(path)?;
    let resolved = root
        .join(path)
        .canonicalize()
        .map_err(|_| format!("cannot read locked input {path}"))?;
    let project = root
        .canonicalize()
        .map_err(|_| "cannot resolve project root")?;
    if !resolved.starts_with(project) {
        return Err("locked input symlink escapes project root".into());
    }
    let bytes = fs::read(&resolved)
        .map_err(|error| format!("cannot read locked input {path}: {}", error.kind()))?;
    inputs.insert(path.into(), Sha256Digest::from_bytes(&bytes));
    String::from_utf8(bytes).map_err(|_| format!("locked input {path} is not UTF-8"))
}

pub(super) fn pixi(
    root: &Path,
    profile: &Profile,
    platform: &str,
    inputs: &mut BTreeMap<String, Sha256Digest>,
) -> Result<Vec<Artifact>, String> {
    let path = profile.pixi_lock.as_deref().ok_or("missing pixi-lock")?;
    let source = input(root, path, inputs)?;
    let manifest = profile
        .pixi_manifest
        .as_deref()
        .ok_or("missing pixi-manifest")?;
    input(root, manifest, inputs)?;
    let lock = rattler_lock::LockFile::from_str_with_base_directory(&source, Some(root))
        .map_err(|_| "invalid Pixi lockfile".to_owned())?;
    let selected_platform = lock
        .platform(platform)
        .ok_or("Pixi lockfile does not contain selected platform")?;
    let environment = lock
        .environment(
            profile
                .environment
                .as_deref()
                .ok_or("missing Pixi environment")?,
        )
        .ok_or("Pixi lockfile does not contain selected environment")?;
    let packages = environment
        .packages(selected_platform)
        .ok_or("Pixi environment does not contain selected platform")?;
    let mut artifacts = Vec::new();
    for package in packages {
        match pixi_artifact(package, platform) {
            Ok(artifact) => artifacts.push(artifact),
            // The only refusal that a declaration can answer. Anything else — a wheel without
            // SHA-256, a non-public source — stays fatal for what it actually is.
            Err(PackageRefusal::SourcePackage { name }) => {
                if profile.omitted_workspace_packages.contains(&name) {
                    continue;
                }
                return Err(format!(
                    "source packages are not permitted in a locked Pixi profile: {name} \
                     has no digest to verify; declare it under \
                     omitted-workspace-packages to plan this lock without it"
                ));
            }
            Err(PackageRefusal::Other(message)) => return Err(message),
        }
    }
    Ok(artifacts)
}

/// Why one locked package could not become a verified artifact.
enum PackageRefusal {
    /// A source package: named, digestless, and excludable by declaration.
    SourcePackage { name: String },
    /// Anything else, which no declaration can excuse.
    Other(String),
}

fn pixi_artifact(
    package: &rattler_lock::LockedPackage,
    platform: &str,
) -> Result<Artifact, PackageRefusal> {
    let source = package.location().to_string();
    public_source(&source).map_err(PackageRefusal::Other)?;
    if let Some(binary) = package.as_binary_conda() {
        let record = &binary.package_record;
        let sha = record
            .sha256
            .as_ref()
            .ok_or_else(|| PackageRefusal::Other("locked Conda packages require SHA-256".into()))?;
        return Ok(Artifact {
            kind: ArtifactKind::Conda,
            name: record.name.as_normalized().into(),
            version: record.version.to_string(),
            platform: platform.into(),
            digest: parse_hex(&hex::encode(sha)).map_err(PackageRefusal::Other)?,
            filename: binary.file_name.to_string(),
            source,
            metadata: serde_json::to_value(record)
                .map_err(|error| PackageRefusal::Other(error.to_string()))?,
            integrity: None,
            destinations: Vec::new(),
        });
    }
    let wheel = package.as_pypi().and_then(|package| package.as_wheel());
    let Some(wheel) = wheel else {
        // A source package names itself through the PyPI record, so a declaration can match it.
        let name = package
            .as_pypi()
            .map(|pypi| pypi.name().to_string())
            .unwrap_or_default();
        return Err(PackageRefusal::SourcePackage { name });
    };
    let sha = wheel
        .hash
        .as_ref()
        .and_then(|hash| hash.sha256())
        .ok_or_else(|| PackageRefusal::Other("locked wheels require SHA-256".into()))?;
    let filename = source
        .rsplit('/')
        .next()
        .ok_or_else(|| PackageRefusal::Other("wheel source has no filename".into()))?
        .to_owned();
    Ok(Artifact {
        kind: ArtifactKind::Wheel,
        name: wheel.name.to_string(),
        version: wheel.version.to_string(),
        platform: platform.into(),
        digest: parse_hex(&hex::encode(sha)).map_err(PackageRefusal::Other)?,
        filename,
        source,
        metadata: serde_json::json!({"requires-python": wheel.requires_python.as_ref().map(ToString::to_string)}),
        integrity: None,
        destinations: Vec::new(),
    })
}

pub(super) fn cargo(
    source: &str,
    platform: &str,
    pins: &[CargoGitPin],
) -> Result<Vec<Artifact>, String> {
    let lock: cargo_lock::Lockfile = source
        .parse()
        .map_err(|_| "invalid Cargo.lock".to_owned())?;
    let mut artifacts = Vec::new();
    let mut used = BTreeSet::new();
    for package in lock.packages {
        let Some(origin) = package.source else {
            continue;
        };
        let name = package.name.to_string();
        let version = package.version.to_string();
        if !origin.is_registry() {
            let pin = git_pin(&origin, &name, &version, pins)?;
            used.insert(pin.name.clone());
            artifacts.push(git_artifact(pin, &origin, platform)?);
            continue;
        }
        let checksum = package
            .checksum
            .ok_or("registry Cargo packages require checksums")?;
        // Registry identity stays in provenance; transport retrieves by digest, never this URL.
        let source = origin.to_string();
        public_source(&source)?;
        artifacts.push(Artifact {
            kind: ArtifactKind::Cargo,
            filename: format!("{name}-{version}.crate"),
            name,
            version,
            platform: platform.into(),
            digest: parse_hex(&checksum.to_string())?,
            source,
            metadata: serde_json::Value::Null,
            integrity: None,
            destinations: Vec::new(),
        });
    }
    if let Some(unused) = pins.iter().find(|pin| !used.contains(&pin.name)) {
        return Err(format!(
            "reviewed Cargo git pin for {} is not a git dependency of this lockfile",
            unused.name
        ));
    }
    Ok(artifacts)
}

/// Finds the reviewed pin that matches one lockfile git package, fail-closed.
///
/// The commit and repository must both agree with the lockfile: a pin for a
/// different commit would ship different bytes than the lockfile describes.
fn git_pin<'a>(
    origin: &cargo_lock::SourceId,
    name: &str,
    version: &str,
    pins: &'a [CargoGitPin],
) -> Result<&'a CargoGitPin, String> {
    let reference = origin
        .precise()
        .ok_or_else(|| unresolved_reference(origin, name, version))?;
    let commit =
        full_commit(reference).map_err(|_| unpinned_reference(origin, name, version, reference))?;
    let repository = origin.url().as_str().trim_end_matches('/');
    let candidates = pins
        .iter()
        .filter(|pin| pin.name == name && pin.version == version)
        .collect::<Vec<_>>();
    let [pin] = candidates.as_slice() else {
        // Naming the repository matters for nested git dependencies: the reviewer
        // already pinned one repository and needs to know which other one is missing.
        return Err(format!(
            "Cargo git dependency {name} {version} from {} requires exactly one reviewed pin, \
             found {}",
            origin.url().as_str().trim_end_matches('/'),
            candidates.len()
        ));
    };
    if pin.commit != commit {
        return Err(format!(
            "reviewed Cargo git pin for {name} does not match the lockfile commit"
        ));
    }
    if pin.repository.trim_end_matches('/') != repository {
        return Err(format!(
            "reviewed Cargo git pin for {name} does not match the lockfile repository"
        ));
    }
    Ok(pin)
}

/// Builds the artifact for one reviewed git pin.
///
/// `source` is the bare repository URL. Cargo's own source key is
/// `git+<repository>?rev=<commit>`, but `public_source` — which exists to reject
/// embedded credentials — refuses `?` and `#` outright, and the same check runs
/// again over every artifact when a manifest is validated. The reference and
/// commit live in `metadata`, and every `?`/`#` value is rejected as a lockfile
/// reference below, so the query could never carry anything the metadata omits.
fn git_artifact(
    pin: &CargoGitPin,
    origin: &cargo_lock::SourceId,
    platform: &str,
) -> Result<Artifact, String> {
    let reference = origin
        .git_reference()
        .and_then(|reference| reference.pretty_ref(true))
        .map(|reference| reference.to_string())
        .ok_or("Cargo git dependencies require a reviewed lockfile reference")?;
    if reference.contains(['?', '#']) {
        return Err("Cargo git dependencies require a resolvable lockfile reference".into());
    }
    let source = pin.repository.trim_end_matches('/').to_owned();
    public_source(&source)?;
    Ok(Artifact {
        kind: ArtifactKind::Cargo,
        filename: pin.filename(),
        name: pin.name.clone(),
        version: pin.version.clone(),
        platform: platform.into(),
        digest: pin.digest.clone(),
        source,
        metadata: serde_json::json!({
            "origin": "git",
            "name": pin.name,
            "repository": pin.repository,
            "revision": pin.commit,
            "reference": reference,
        }),
        integrity: None,
        destinations: Vec::new(),
    })
}

/// Explains a lockfile entry that recorded a reference rather than a commit.
///
/// A pin that has to be resolved before it can be compared is not a pin, so the
/// reference is never resolved. The message names the remedy instead.
fn unresolved_reference(origin: &cargo_lock::SourceId, name: &str, version: &str) -> String {
    format!(
        "Cargo git dependency {name} {version} from {} has no resolved commit in Cargo.lock: {}. \
         isolock never resolves a tag or branch, because a reference that moves is not a \
         reviewed pin. Run `{}` to record the exact commit, then pin it in the profile",
        repository_of(origin),
        remedy(name),
        remedy(name),
    )
}

/// Explains a lockfile entry whose reference is a tag, branch, or abbreviated commit.
fn unpinned_reference(
    origin: &cargo_lock::SourceId,
    name: &str,
    version: &str,
    reference: &str,
) -> String {
    format!(
        "Cargo git dependency {name} {version} from {} is pinned to {reference}, which is not a \
         full lowercase commit. isolock does not resolve tags or branches, because a reference \
         that moves is not a reviewed pin. Run `{}` to record the exact commit, then pin it in \
         the profile",
        repository_of(origin),
        remedy(name),
    )
}

fn repository_of(origin: &cargo_lock::SourceId) -> String {
    origin.url().as_str().trim_end_matches('/').to_owned()
}

fn remedy(name: &str) -> String {
    format!("cargo update -p {name} --precise <sha>")
}

/// Rejects anything that is not already a full lowercase commit SHA.
///
/// The rule is shared with ingestion; the message is local because a planner is
/// explaining a remedy to a reviewer.
fn full_commit(value: &str) -> Result<String, String> {
    if !isolock_core::is_full_commit(value) {
        return Err(
            "Cargo git dependencies require a full lowercase commit, not a tag or branch".into(),
        );
    }
    Ok(value.to_owned())
}

fn catalog(
    root: &Path,
    profile: &Profile,
    inputs: &mut BTreeMap<String, Sha256Digest>,
) -> Result<Vec<CatalogEntry>, String> {
    let path = profile
        .catalog
        .as_deref()
        .ok_or("this lockfile requires an explicit artifact catalog")?;
    let source = input(root, path, inputs)?;
    let entries: Vec<CatalogEntry> =
        serde_json::from_str(&source).map_err(|_| "invalid artifact catalog")?;
    for entry in &entries {
        filename(&entry.filename)?;
        public_source(&entry.source)?;
    }
    Ok(entries)
}

fn catalog_artifact(entry: &CatalogEntry, kind: ArtifactKind) -> Result<Artifact, String> {
    filename(&entry.filename)?;
    public_source(&entry.source)?;
    Ok(Artifact {
        kind,
        name: entry.name.clone(),
        version: entry.version.clone(),
        platform: entry.platform.clone(),
        digest: entry.digest.clone(),
        filename: entry.filename.clone(),
        source: entry.source.clone(),
        metadata: serde_json::Value::Null,
        integrity: entry.integrity.clone(),
        destinations: Vec::new(),
    })
}

pub(super) fn pypi(
    root: &Path,
    profile: &Profile,
    platform: &str,
    inputs: &mut BTreeMap<String, Sha256Digest>,
) -> Result<Vec<Artifact>, String> {
    let source = input(
        root,
        profile.pypi_lock.as_deref().ok_or("missing pypi-lock")?,
        inputs,
    )?;
    let entries = catalog(root, profile, inputs)?;
    let source = source.replace("\\\n", " ");
    let mut artifacts = Vec::new();
    for line in source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        artifacts.push(pinned_wheel(line, &entries, platform)?);
    }
    Ok(artifacts)
}

fn pinned_wheel(line: &str, entries: &[CatalogEntry], platform: &str) -> Result<Artifact, String> {
    let mut fields = line.split_whitespace();
    let requirement = fields.next().ok_or("empty locked requirement")?;
    let (name, version) = requirement
        .split_once("==")
        .ok_or("PyPI locks require exact name==version pins")?;
    identifier(name)?;
    if version.is_empty() || version.contains([';', '*', '@']) {
        return Err("PyPI locks must be platform-resolved, exact pins without markers".into());
    }
    let hashes = fields
        .map(|field| {
            field
                .strip_prefix("--hash=sha256:")
                .ok_or_else(|| "PyPI locks accept only SHA-256 hashes after a pin".to_owned())
                .and_then(parse_hex)
        })
        .collect::<Result<Vec<_>, _>>()?;
    if hashes.is_empty() {
        return Err("PyPI locks require SHA-256 hashes".into());
    }
    let matches = entries
        .iter()
        .filter(|entry| {
            entry.name == name
                && entry.version == version
                && entry.platform == platform
                && hashes.contains(&entry.digest)
        })
        .collect::<Vec<_>>();
    if matches.len() != 1 {
        return Err(format!(
            "expected exactly one catalog wheel for {name}=={version} on {platform}"
        ));
    }
    let artifact = catalog_artifact(matches[0], ArtifactKind::Wheel)?;
    if isolock_core::RegistryArchive::from_filename(&artifact.filename)
        != Some(isolock_core::RegistryArchive::Wheel)
    {
        return Err("offline PyPI profiles require built wheels, not source distributions".into());
    }
    Ok(artifact)
}

pub(super) fn javascript(
    root: &Path,
    profile: &Profile,
    platform: &str,
    inputs: &mut BTreeMap<String, Sha256Digest>,
) -> Result<Vec<Artifact>, String> {
    let path = profile
        .javascript_lock
        .as_deref()
        .ok_or("missing javascript-lock")?;
    let source = input(root, path, inputs)?;
    let lock_path = root.join(path);
    let directory = lock_path
        .parent()
        .ok_or("JavaScript lockfile has no parent")?;
    let package_json = directory.join("package.json");
    if package_json.exists() {
        input(
            root,
            package_json
                .strip_prefix(root)
                .map_err(|_| "package manifest escapes project")?
                .to_str()
                .ok_or("package manifest path is not UTF-8")?,
            inputs,
        )?;
    }
    let name = lock_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("invalid JavaScript lockfile name")?;
    let (lock, bun_installations) = javascript_lock(directory, name, &source)?;
    let entries = catalog(root, profile, inputs)?;
    let mut artifacts = Vec::new();
    let mut selected = std::collections::HashSet::new();
    selected.insert(lock.root_package_id());
    for dependency in lock.recursive_package_dependencies(lock.root_package_id()) {
        selected.insert(dependency.on);
    }
    for id in selected {
        let package = lock.package(id);
        if package.source().is_none() {
            capture_workspace(root, directory, &lock, id, inputs)?;
            continue;
        }
        let mut artifact = javascript_artifact(&lock, id, &entries, platform)?;
        if let Some(installations) = &bun_installations {
            let integrity = artifact
                .integrity
                .as_deref()
                .ok_or("Bun package has no locked integrity")?;
            let identity = (
                artifact.name.clone(),
                artifact.version.clone(),
                integrity.to_owned(),
            );
            let destinations = installations.get(&identity).ok_or_else(|| {
                format!(
                    "Bun lockfile has no installation path for {}@{}",
                    artifact.name, artifact.version
                )
            })?;
            artifact.destinations = destinations.iter().cloned().collect();
        }
        artifacts.push(artifact);
    }
    Ok(artifacts)
}

type BunIdentity = (String, String, String);
type BunInstallations = BTreeMap<BunIdentity, BTreeSet<String>>;

fn javascript_lock(
    directory: &Path,
    name: &str,
    source: &str,
) -> Result<(chaste::Chastefile, Option<BunInstallations>), String> {
    match name {
        "bun.lock" => {
            let (lock, installations) = bun_lock(source)?;
            Ok((lock, Some(installations)))
        }
        "package-lock.json" | "npm-shrinkwrap.json" => {
            if name == "package-lock.json" && directory.join("npm-shrinkwrap.json").exists() {
                return Err("npm-shrinkwrap.json shadows the selected package-lock.json".into());
            }
            chaste::npm::parse(directory)
                .map(|lock| (lock, None))
                .map_err(|_| "invalid npm lockfile".into())
        }
        "pnpm-lock.yaml" => chaste::pnpm::parse(directory)
            .map(|lock| (lock, None))
            .map_err(|_| "invalid pnpm lockfile".into()),
        "yarn.lock" => chaste::yarn::parse(directory)
            .map(|lock| (lock, None))
            .map_err(|_| "invalid Yarn lockfile".into()),
        _ => Err("unsupported JavaScript lockfile name".into()),
    }
}

fn bun_lock(source: &str) -> Result<(chaste::Chastefile, BunInstallations), String> {
    let normalized = normalize_bun_jsonc(source)
        .map_err(|error| format!("invalid Bun lockfile JSONC: {error}"))?;
    let mut value: serde_json::Value = serde_json::from_str(&normalized)
        .map_err(|error| format!("invalid Bun lockfile JSONC: {error}"))?;
    let version = bun_lockfile_version(&value)?;
    let installations = bun_installations(&value)?;
    let lock = parse_bun_lock(source, &mut value, version)?;
    Ok((lock, installations))
}

/// Converts Bun's JSONC text representation into strict JSON for `serde_json`.
///
/// Bun writes quoted JSON keys and strings with comments and trailing commas. Stripping those
/// two JSONC extensions before deserializing keeps the parser fail-closed without adding a
/// second lockfile dependency to the Rust toolchain's own pinned Cargo.lock.
fn normalize_bun_jsonc(source: &str) -> Result<String, String> {
    let without_comments = strip_jsonc_comments(source)?;
    strip_jsonc_trailing_commas(&without_comments)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum JsoncCommentState {
    Code,
    String { escaped: bool },
    Line,
    Block,
}

fn strip_jsonc_comments(source: &str) -> Result<String, String> {
    let bytes = source.as_bytes();
    let mut result = Vec::with_capacity(bytes.len());
    let mut state = JsoncCommentState::Code;
    let mut index = 0;
    while index < bytes.len() {
        index += jsonc_comment_step(bytes, index, &mut state, &mut result);
    }
    if state == JsoncCommentState::Block {
        return Err("unterminated block comment".into());
    }
    String::from_utf8(result).map_err(|_| "normalizing comments produced invalid UTF-8".into())
}

fn jsonc_comment_step(
    bytes: &[u8],
    index: usize,
    state: &mut JsoncCommentState,
    output: &mut Vec<u8>,
) -> usize {
    let byte = bytes[index];
    match *state {
        JsoncCommentState::Code => match (byte, bytes.get(index + 1).copied()) {
            (b'"', _) => {
                *state = JsoncCommentState::String { escaped: false };
                output.push(byte);
                1
            }
            (b'/', Some(b'/')) => {
                *state = JsoncCommentState::Line;
                output.extend_from_slice(b"  ");
                2
            }
            (b'/', Some(b'*')) => {
                *state = JsoncCommentState::Block;
                output.extend_from_slice(b"  ");
                2
            }
            _ => {
                output.push(byte);
                1
            }
        },
        JsoncCommentState::String { escaped } => {
            output.push(byte);
            *state = match (escaped, byte) {
                (true, _) => JsoncCommentState::String { escaped: false },
                (false, b'\\') => JsoncCommentState::String { escaped: true },
                (false, b'"') => JsoncCommentState::Code,
                (false, _) => JsoncCommentState::String { escaped: false },
            };
            1
        }
        JsoncCommentState::Line => {
            if matches!(byte, b'\n' | b'\r') {
                *state = JsoncCommentState::Code;
                output.push(byte);
            } else {
                output.push(b' ');
            }
            1
        }
        JsoncCommentState::Block if byte == b'*' && bytes.get(index + 1) == Some(&b'/') => {
            *state = JsoncCommentState::Code;
            output.extend_from_slice(b"  ");
            2
        }
        JsoncCommentState::Block => {
            output.push(if matches!(byte, b'\n' | b'\r') {
                byte
            } else {
                b' '
            });
            1
        }
    }
}

fn strip_jsonc_trailing_commas(source: &str) -> Result<String, String> {
    let bytes = source.as_bytes();
    let mut result = Vec::with_capacity(bytes.len());
    let (mut in_string, mut escaped) = (false, false);
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if in_string {
            result.push(byte);
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            index += 1;
        } else if byte == b'"' {
            in_string = true;
            result.push(byte);
            index += 1;
        } else if byte == b',' && jsonc_comma_precedes_close(bytes, index) {
            index += 1;
        } else {
            result.push(byte);
            index += 1;
        }
    }
    String::from_utf8(result)
        .map_err(|_| "normalizing trailing commas produced invalid UTF-8".into())
}

fn jsonc_comma_precedes_close(bytes: &[u8], index: usize) -> bool {
    let mut next = index + 1;
    while next < bytes.len() && matches!(bytes[next], b' ' | b'\t' | b'\n' | b'\r') {
        next += 1;
    }
    next < bytes.len() && matches!(bytes[next], b']' | b'}')
}

fn bun_lockfile_version(value: &serde_json::Value) -> Result<u64, String> {
    let object = value
        .as_object()
        .ok_or("invalid Bun lockfile: top-level value must be an object")?;
    let version = object
        .get("lockfileVersion")
        .and_then(serde_json::Value::as_u64)
        .ok_or("invalid Bun lockfile: lockfileVersion must be a non-negative integer")?;
    if version > 2 {
        return Err(format!(
            "unsupported Bun lockfile version {version}; supported versions are 0, 1, and 2"
        ));
    }
    if version == 2
        && object
            .get("configVersion")
            .and_then(serde_json::Value::as_u64)
            != Some(1)
    {
        return Err("unsupported Bun lockfile v2 configVersion; expected 1".into());
    }
    Ok(version)
}

fn parse_bun_lock(
    source: &str,
    value: &mut serde_json::Value,
    version: u64,
) -> Result<chaste::Chastefile, String> {
    let directory = tempfile::tempdir()
        .map_err(|error| format!("cannot prepare Bun parser input: {}", error.kind()))?;
    let lock_path = directory.path().join(chaste::bun::LOCKFILE_NAME);
    if version == 2 {
        value
            .as_object_mut()
            .ok_or("invalid Bun lockfile: top-level value must be an object")?
            .insert("lockfileVersion".into(), serde_json::Value::from(1));
        let normalized = serde_json::to_vec(value)
            .map_err(|_| "cannot normalize Bun lockfile v2 for the parser".to_owned())?;
        fs::write(&lock_path, normalized)
            .map_err(|error| format!("cannot prepare Bun parser input: {}", error.kind()))?;
    } else {
        fs::write(&lock_path, source)
            .map_err(|error| format!("cannot prepare Bun parser input: {}", error.kind()))?;
    }
    chaste::bun::parse(directory.path()).map_err(|error| format!("invalid Bun lockfile: {error}"))
}

fn bun_installations(value: &serde_json::Value) -> Result<BunInstallations, String> {
    let packages = value
        .get("packages")
        .and_then(serde_json::Value::as_object)
        .ok_or("invalid Bun lockfile: packages must be an object")?;
    let mut descriptors = BTreeMap::<&str, &serde_json::Value>::new();
    let mut installations = BunInstallations::new();
    for (key, package) in packages {
        let tuple = package
            .as_array()
            .ok_or_else(|| format!("invalid Bun lockfile: package {key:?} must be an array"))?;
        let descriptor = tuple
            .first()
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| format!("invalid Bun lockfile: package {key:?} has no descriptor"))?;
        if let Some(previous) = descriptors.get(descriptor) {
            if *previous != package {
                return Err(format!(
                    "Bun lockfile repeats descriptor {descriptor:?} with conflicting metadata"
                ));
            }
        } else {
            descriptors.insert(descriptor, package);
        }
        let (name, version) = bun_descriptor_identity(descriptor)?;
        let path = bun_installation_path(key)?;
        let Some(integrity) = tuple.get(3).and_then(serde_json::Value::as_str) else {
            continue;
        };
        let integrity = integrity
            .parse::<chaste::types::Integrity>()
            .map_err(|_| {
                format!("invalid Bun lockfile: package {descriptor:?} has invalid integrity")
            })?
            .to_string();
        installations
            .entry((name, version, integrity))
            .or_default()
            .insert(path);
    }
    Ok(installations)
}

fn bun_descriptor_identity(descriptor: &str) -> Result<(String, String), String> {
    let separator = if descriptor.starts_with('@') {
        let scope_end = descriptor
            .find('/')
            .ok_or_else(|| format!("invalid Bun package descriptor {descriptor:?}"))?;
        descriptor[scope_end + 1..]
            .find('@')
            .map(|offset| scope_end + 1 + offset)
    } else {
        descriptor.find('@')
    }
    .ok_or_else(|| format!("invalid Bun package descriptor {descriptor:?}"))?;
    let name = chaste::types::PackageName::new(descriptor[..separator].to_owned())
        .map_err(|_| format!("invalid Bun package descriptor {descriptor:?}"))?;
    let version = &descriptor[separator + 1..];
    if version.is_empty() {
        return Err(format!("invalid Bun package descriptor {descriptor:?}"));
    }
    Ok((name.to_string(), version.to_owned()))
}

fn bun_installation_path(key: &str) -> Result<String, String> {
    let segments = key.split('/').collect::<Vec<_>>();
    if segments.iter().any(|segment| segment.is_empty()) {
        return Err(format!("invalid Bun package key {key:?}"));
    }
    let mut names = Vec::new();
    let mut index = 0;
    while index < segments.len() {
        let (name, next) = if segments[index].starts_with('@') {
            let package = segments
                .get(index + 1)
                .ok_or_else(|| format!("invalid Bun package key {key:?}"))?;
            (format!("{}/{}", segments[index], package), index + 2)
        } else {
            (segments[index].to_owned(), index + 1)
        };
        let name = chaste::types::PackageName::new(name)
            .map_err(|_| format!("invalid Bun package key {key:?}"))?;
        names.push(name.to_string());
        index = next;
    }
    let (installation, parents) = names
        .split_last()
        .ok_or_else(|| format!("invalid Bun package key {key:?}"))?;
    let mut path = String::from("node_modules");
    for parent in parents {
        path.push('/');
        path.push_str(parent);
        path.push_str("/node_modules");
    }
    path.push('/');
    path.push_str(installation);
    chaste::types::ModulePath::new(path.clone())
        .map_err(|_| format!("invalid Bun installation path for package key {key:?}"))?;
    Ok(path)
}

fn capture_workspace(
    root: &Path,
    directory: &Path,
    lock: &chaste::Chastefile,
    id: chaste::PackageID,
    inputs: &mut BTreeMap<String, Sha256Digest>,
) -> Result<(), String> {
    for installation in lock.package_installations(id) {
        let relative = directory
            .join(installation.path().as_ref())
            .join("package.json");
        let relative = relative
            .strip_prefix(root)
            .map_err(|_| "workspace escapes project root")?;
        if relative.exists() || root.join(relative).exists() {
            input(
                root,
                relative.to_str().ok_or("workspace path is not UTF-8")?,
                inputs,
            )?;
        }
    }
    Ok(())
}

fn javascript_artifact(
    lock: &chaste::Chastefile,
    id: chaste::PackageID,
    entries: &[CatalogEntry],
    platform: &str,
) -> Result<Artifact, String> {
    let package = lock.package(id);
    let name = package
        .name()
        .ok_or("JavaScript package has no name")?
        .to_string();
    let version = package
        .version()
        .ok_or("JavaScript package has no version")?
        .to_string();
    let checksums = package
        .checksums()
        .ok_or("JavaScript dependencies require locked archive integrity")?;
    if !matches!(checksums, chaste::types::Checksums::Tarball(_)) {
        return Err(
            "Yarn repacked zip checksums require a reviewed tarball lock before planning".into(),
        );
    }
    let integrity = checksums.integrity().to_string();
    let matches = entries
        .iter()
        .filter(|entry| {
            entry.name == name
                && entry.version == version
                && entry.platform == platform
                && entry.integrity.as_deref() == Some(&integrity)
        })
        .collect::<Vec<_>>();
    if matches.len() != 1 {
        return Err(format!(
            "expected one integrity-matching catalog artifact for {name}@{version}"
        ));
    }
    let mut artifact = catalog_artifact(matches[0], ArtifactKind::Javascript)?;
    artifact.destinations = lock
        .package_installations(id)
        .iter()
        .map(|installation| installation.path().as_ref().to_owned())
        .collect();
    artifact.destinations.sort();
    artifact.destinations.dedup();
    if artifact.destinations.is_empty() {
        return Err("JavaScript package has no locked installation path".into());
    }
    Ok(artifact)
}

/// Verify recorded artifact integrity in addition to the canonical CAS SHA-256.
///
/// # Errors
/// Returns an error for invalid/unsupported integrity algorithms or a digest mismatch.
pub fn verify_integrity(artifact: &Artifact, bytes: &[u8]) -> Result<(), String> {
    if Sha256Digest::from_bytes(bytes) != artifact.digest {
        return Err("artifact SHA-256 mismatch".into());
    }
    if let Some(integrity) = &artifact.integrity {
        let integrity: chaste::types::Integrity = integrity
            .parse()
            .map_err(|_| "invalid locked SRI integrity")?;
        integrity
            .check(bytes)
            .map_err(|_| "JavaScript lockfile integrity mismatch")?;
    }
    Ok(())
}

fn parse_hex(value: &str) -> Result<Sha256Digest, String> {
    Sha256Digest::parse(value).map_err(str::to_owned)
}

#[cfg(test)]
mod bun_installation_tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use super::{bun_installation_path, normalize_bun_jsonc};

    #[test]
    fn bun_jsonc_normalization_preserves_strings_and_removes_comments_and_trailing_commas() {
        let source = r#"{
            // line comment
            "url": "https://registry.example.invalid/pkg//file",
            "items": [1, 2,],
            /* block comment with a comma, */
            "nested": {"value": "closing braces }],",},
        }"#;
        let normalized = normalize_bun_jsonc(source).expect("valid Bun JSONC should normalize");
        let value: serde_json::Value =
            serde_json::from_str(&normalized).expect("normalized JSONC should be strict JSON");
        assert_eq!(value["url"], "https://registry.example.invalid/pkg//file");
        assert_eq!(value["items"], serde_json::json!([1, 2]));
        assert_eq!(value["nested"]["value"], "closing braces }],");
    }

    #[test]
    fn bun_jsonc_normalization_rejects_unterminated_block_comments() {
        assert_eq!(
            normalize_bun_jsonc("{ /* comment"),
            Err("unterminated block comment".into())
        );
    }

    #[test]
    fn bun_lock_keys_map_to_nested_node_modules_paths() {
        for (key, expected) in [
            ("string-width", "node_modules/string-width"),
            ("@types/node", "node_modules/@types/node"),
            (
                "parent/@types/node",
                "node_modules/parent/node_modules/@types/node",
            ),
            (
                "socket.io/debug/ms",
                "node_modules/socket.io/node_modules/debug/node_modules/ms",
            ),
            (
                "@scope/parent/child",
                "node_modules/@scope/parent/node_modules/child",
            ),
        ] {
            assert_eq!(bun_installation_path(key).as_deref(), Ok(expected));
        }
        assert!(bun_installation_path("../escape").is_err());
    }
}
