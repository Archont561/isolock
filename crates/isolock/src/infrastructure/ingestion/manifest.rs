//! The reviewed, versioned input contract. No registry resolution or network access.

use isolock_cas::Sha256Digest;
use isolock_core::{Registry, RegistryArchive};
use isolock_plan::profile::{canonical_digest, filename, public_source, Channel};
use isolock_plan::PlannedArtifactMetadata;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub(super) const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;

/// The suffix a published shard manifest carries after the artifact's path.
///
/// A payload above one Git blob is published as `<path>.partNNN` plus this manifest, so
/// the producer, the verifier, and the restoring transport all append the same suffix.
pub(crate) const SHARD_MANIFEST_SUFFIX: &str = ".shards.json";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Manifest {
    pub schema_version: u32,
    pub artifacts: Vec<Artifact>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Artifact {
    pub registry: String,
    pub name: String,
    pub version: String,
    pub sha256: Sha256Digest,
    pub filename: String,
    pub source: String,
    #[serde(default)]
    pub metadata: PlannedArtifactMetadata,
    /// For a Cargo git dependency, the reviewed commit pin.
    ///
    /// Absent for every registry artifact, and serialised only when present so
    /// existing manifests keep their exact bytes and digest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git: Option<GitPin>,
}

/// The reviewed pin for one Cargo git dependency.
///
/// `revision` is what the reviewer wrote and is re-resolved on every ingest;
/// `commit` is the full commit that revision must resolve to. Requiring both
/// means a moving tag cannot silently change which tree is ingested.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct GitPin {
    /// Credential-free `https://` (or `file://` in tests) repository URL.
    pub repository: String,
    /// The reviewed revision, as written: a full or abbreviated commit, tag, or branch.
    pub revision: String,
    /// The full commit `revision` must resolve to.
    pub commit: String,
}

impl Manifest {
    /// The reviewed text of this manifest, checked against the same size limit `read`
    /// enforces.
    ///
    /// `ingest` binds itself to the 4 MiB read limit; a generator that emitted a larger
    /// file would produce a manifest its own consumer rejects, so the limit is applied
    /// where the bytes are produced as well as where they are read.
    ///
    /// # Errors
    /// Returns an error when the manifest cannot be encoded or exceeds 4 MiB.
    pub(crate) fn encode(&self) -> Result<String, String> {
        let encoded = serde_json::to_string_pretty(self)
            .map_err(|_| "cannot encode reviewed ingestion manifest")?;
        if encoded.len() as u64 + 1 > MAX_MANIFEST_BYTES {
            return Err("encoded reviewed ingestion manifest exceeds 4 MiB".into());
        }
        Ok(encoded)
    }

    /// Build the reviewed manifest from pins derived from the locked plan.
    ///
    /// # Errors
    /// Returns the validation error that [`Manifest::read`] would return for the same
    /// content, including the 4 MiB limit on the encoded audit object.
    pub fn derive(pins: &[crate::application::use_cases::IngestPin]) -> Result<String, String> {
        let artifacts = pins
            .iter()
            .map(|pin| Artifact {
                registry: pin.registry.as_str().to_owned(),
                name: pin.name.clone(),
                version: pin.version.clone(),
                sha256: pin.digest.clone(),
                filename: pin.filename.clone(),
                source: pin.source.clone(),
                // The manifest's `metadata` records registry shape, not provenance, and
                // `validate` only compares its filename against the artifact's.
                metadata: PlannedArtifactMetadata::default(),
                git: pin.git.as_ref().map(|git| GitPin {
                    repository: git.repository.clone(),
                    revision: git.revision.clone(),
                    commit: git.commit.clone(),
                }),
            })
            .collect();
        Self::from_artifacts(artifacts)?.encode()
    }

    /// Assemble a schema-1 manifest from already-derived records and check it.
    ///
    /// `ingest-pins` derives records from the locked plan instead of reading them from a
    /// file, and the last thing it must do is pass the same validation `ingest` applies
    /// on read. Validating here rather than in the generator means a derived manifest
    /// cannot be more permissive than a hand-written one: duplicate identities, unsafe
    /// names, invented filenames, and credential-bearing sources all fail the same way.
    ///
    /// # Errors
    /// Returns the same messages [`Manifest::read`] would return for the same content.
    pub(crate) fn from_artifacts(artifacts: Vec<Artifact>) -> Result<Self, String> {
        let manifest = Self {
            schema_version: 1,
            artifacts,
        };
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let mut bytes = Vec::new();
        File::open(path)
            .map_err(|_| "cannot read reviewed ingestion manifest")?
            .take(MAX_MANIFEST_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "cannot read reviewed ingestion manifest")?;
        if bytes.len() as u64 > MAX_MANIFEST_BYTES {
            return Err("reviewed ingestion manifest exceeds 4 MiB".into());
        }
        let manifest: Self = serde_json::from_slice(&bytes)
            .map_err(|_| "invalid reviewed ingestion manifest schema")?;
        manifest.validate()?;
        // The immutable, pretty-printed audit object must fit the same read limit.
        manifest.encode()?;
        Ok(manifest)
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if self.schema_version != 1 {
            return Err("unsupported ingestion schema-version".into());
        }
        if self.artifacts.is_empty() {
            return Err("reviewed ingestion manifest contains no artifacts".into());
        }
        let mut identities = BTreeSet::new();
        let mut filenames = BTreeSet::new();
        for artifact in &self.artifacts {
            artifact.validate()?;
            if !identities.insert(artifact.key()?.as_str().to_owned())
                || !filenames.insert(&artifact.filename)
            {
                return Err("duplicate artifact identity or filename in reviewed manifest".into());
            }
        }
        Ok(())
    }

    pub fn select(self, registry: Option<&str>, packages: &[String]) -> Result<Self, String> {
        if !packages.is_empty() && registry.is_none() {
            return Err("package selection requires --registry".into());
        }
        let mut selected = BTreeSet::new();
        let mut selected_conda_archives = BTreeSet::new();
        for package in packages {
            if registry == Some("conda")
                && matches!(
                    RegistryArchive::from_filename(package),
                    Some(RegistryArchive::Conda | RegistryArchive::CondaLegacy)
                )
            {
                filename(package)?;
                selected_conda_archives.insert(package.clone());
                continue;
            }
            let selection_error = if registry == Some("conda") {
                "expected NAME==VERSION or an exact Conda archive filename"
            } else {
                "expected a reviewed package selection NAME==VERSION"
            };
            let (name, version) = package.split_once("==").ok_or(selection_error)?;
            validate_name(registry.unwrap_or_default(), name)?;
            validate_version(version)?;
            selected.insert(package.clone());
        }
        let artifacts = self
            .artifacts
            .into_iter()
            .filter(|artifact| {
                registry.is_none_or(|value| value == artifact.registry)
                    && (selected.is_empty() && selected_conda_archives.is_empty()
                        || selected.contains(&format!("{}=={}", artifact.name, artifact.version))
                        || selected_conda_archives.contains(&artifact.filename))
            })
            .collect::<Vec<_>>();
        if artifacts.is_empty()
            || selected.iter().any(|package| {
                !artifacts
                    .iter()
                    .any(|artifact| *package == format!("{}=={}", artifact.name, artifact.version))
            })
            || selected_conda_archives.iter().any(|filename| {
                !artifacts
                    .iter()
                    .any(|artifact| &artifact.filename == filename)
            })
        {
            return Err(
                "requested artifact is not pinned in the reviewed ingestion manifest".into(),
            );
        }
        Ok(Self {
            schema_version: self.schema_version,
            artifacts,
        })
    }

    pub fn digest(&self) -> Result<Sha256Digest, String> {
        canonical_digest(self)
    }
}

impl Artifact {
    fn validate(&self) -> Result<(), String> {
        if !matches!(
            self.registry.as_str(),
            "cargo" | "conda" | "pypi" | "npm" | "generic"
        ) {
            return Err("unsupported ingestion registry".into());
        }
        validate_name(&self.registry, &self.name)?;
        validate_version(&self.version)?;
        filename(&self.filename)?;
        public_source(&self.source)?;
        if let Some(pin) = &self.git {
            return self.validate_git(pin);
        }
        // `source` records provenance for a reviewer; it is not the transport. A
        // `file://` source is admissible only when the bytes are supplied from the
        // original artifact directory, which `acquire::stage` enforces by refusing
        // local provenance under `--download`. Checking the prefix here would admit
        // `file://` exactly where nothing verifies the local copy and forbid it
        // where the supplied file is digested anyway.
        let remote = self
            .source
            .strip_prefix("https://")
            .and_then(|rest| rest.split('/').next())
            .unwrap_or_default();
        let local = self.source.strip_prefix("file://").unwrap_or_default();
        let malformed = self
            .source
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control() || byte == b'\\');
        if (remote.is_empty() && local.is_empty()) || malformed {
            return Err(
                "reviewed artifact sources must be public HTTPS URLs or local file URLs".into(),
            );
        }
        if self
            .metadata
            .filename
            .as_ref()
            .is_some_and(|name| name != &self.filename)
        {
            return Err("reviewed filename conflicts with registry metadata".into());
        }
        Ok(())
    }

    /// Validates a Cargo git dependency against its reviewed pin.
    ///
    /// A git artifact is fetched by `git`, not downloaded by URL, so the
    /// public-HTTPS download rules do not apply. What must hold instead is that
    /// the pin is a full lowercase commit, that the filename is derived from the
    /// crate name so a reviewer can predict it, and that `source` names the same
    /// repository the pin does.
    fn validate_git(&self, pin: &GitPin) -> Result<(), String> {
        if self.registry != "cargo" {
            return Err("reviewed git pins are only supported for Cargo artifacts".into());
        }
        super::git_dependency::validate(&pin.repository, &pin.revision)
            .map_err(|error| error.to_string())?;
        full_commit(&pin.commit)?;
        if self.filename != format!("{}-git.tar", self.name) {
            return Err("reviewed Cargo git dependency filename must be its crate name".into());
        }
        if self.source != pin.repository {
            return Err("reviewed Cargo git dependency source must be its repository".into());
        }
        Ok(())
    }

    pub fn key(&self) -> Result<Sha256Digest, String> {
        canonical_digest(&(&self.registry, &self.name, &self.version, &self.filename))
    }

    /// The storage path this artifact's bytes are published under.
    ///
    /// A reviewed artifact is always a reviewed-artifact payload, even when the same
    /// digest is also a seed: the review record is what published it, and a projection
    /// pinned into a profile does not move its bytes. One payload therefore keeps one
    /// published name, and the profile export publishes an executable under `cas/tools/`
    /// only when no reviewed record already published it.
    pub fn channel_path(&self) -> String {
        Channel::Artifacts.path(&self.sha256)
    }

    pub fn registry(&self) -> Option<Registry> {
        match self.registry.as_str() {
            "cargo" => Some(Registry::Cargo),
            "conda" => Some(Registry::Conda),
            "pypi" => Some(Registry::Pypi),
            "npm" => Some(Registry::Npm),
            _ => None,
        }
    }
}

/// Rejects anything that is not already a full lowercase commit SHA.
///
/// The rule itself is shared; only the diagnostic is local, because an ingested
/// manifest is rejecting a submitted artifact rather than explaining a lockfile
/// remedy.
pub fn full_commit(value: &str) -> Result<String, String> {
    if !isolock_core::is_full_commit(value) {
        return Err("invalid resolved Git commit".into());
    }
    Ok(value.to_owned())
}

fn validate_name(registry: &str, name: &str) -> Result<(), String> {
    let valid = if registry == "npm" && name.starts_with('@') {
        name[1..]
            .split_once('/')
            .is_some_and(|(scope, name)| identifier(scope) && identifier(name))
    } else {
        identifier(name)
    };
    if !valid {
        return Err("invalid reviewed package name".into());
    }
    Ok(())
}

fn identifier(value: &str) -> bool {
    // Conda names legitimately begin with an underscore: conda-forge ships
    // `_openmp_mutex` and `_libgcc_mutex` in every Linux solve, so requiring an
    // alphanumeric first byte rejected the metadata every real conda profile carries.
    // The remaining rule is unchanged: only an ASCII letter, digit, or `._-`.
    value
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

fn validate_version(value: &str) -> Result<(), String> {
    if !value
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_alphanumeric())
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._+-".contains(&byte))
    {
        return Err("invalid reviewed package version".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::use_cases::{IngestPin, Provenance};
    use isolock_core::Registry;

    fn pin(name: &str, filename: &str, source: &str) -> IngestPin {
        IngestPin {
            registry: Provenance::Registry(Registry::Conda),
            name: name.into(),
            version: "1.0.0".into(),
            // Keyed by the filename too, so two records are distinguishable by digest
            // whenever they are distinguishable at all.
            digest: Sha256Digest::from_bytes(format!("{name}\0{filename}").as_bytes()),
            filename: filename.into(),
            source: source.into(),
            git: None,
        }
    }

    #[test]
    fn a_derived_manifest_is_checked_like_a_written_one() {
        // A credential-bearing source is exactly what a reviewer must catch, and a
        // generator must not launder it into a valid-looking file.
        let error =
            Manifest::derive(&[pin("demo", "demo-1.0.0.conda", "https://u:p@host/x")]).unwrap_err();
        assert!(!error.is_empty(), "a rejected source must say why");
        assert!(Manifest::derive(&[pin("demo", "demo-1.0.0.conda", "https://host/x")]).is_ok());
    }

    #[test]
    fn a_duplicate_identity_fails_rather_than_being_emitted_twice() {
        // `key` is (registry, name, version, filename), so two records are the same
        // identity only when all four match: one package must not be reviewed twice.
        let pins = [
            pin("demo", "demo-1.0.0.conda", "https://host/a"),
            pin("demo", "demo-1.0.0.conda", "https://host/b"),
        ];
        assert!(Manifest::derive(&pins).is_err());
    }

    fn conda_artifact(filename: &str, build: &str) -> Artifact {
        Artifact {
            registry: "conda".into(),
            name: "fastar".into(),
            version: "0.12.0".into(),
            sha256: Sha256Digest::from_bytes(build.as_bytes()),
            filename: filename.into(),
            source: format!("https://conda.example/{filename}"),
            metadata: PlannedArtifactMetadata {
                filename: Some(filename.into()),
                subdir: Some("linux-64".into()),
                ..PlannedArtifactMetadata::default()
            },
            git: None,
        }
    }

    #[test]
    fn conda_selection_can_target_one_archive_or_all_builds_of_a_version() {
        let build_three = conda_artifact("fastar-0.12.0-h12345678_3.conda", "build 3");
        let build_four = conda_artifact("fastar-0.12.0-h12345678_4.conda", "build 4");
        let archives = [build_three.filename.clone(), build_four.filename.clone()];
        let artifacts = vec![build_three, build_four];

        let exact = Manifest::from_artifacts(artifacts.clone())
            .unwrap()
            .select(Some("conda"), &[archives[1].clone()])
            .unwrap();
        assert_eq!(exact.artifacts.len(), 1);
        assert_eq!(exact.artifacts[0].filename, archives[1]);

        let version = Manifest::from_artifacts(artifacts.clone())
            .unwrap()
            .select(Some("conda"), &["fastar==0.12.0".into()])
            .unwrap();
        assert_eq!(version.artifacts.len(), 2);

        let missing = Manifest::from_artifacts(artifacts)
            .unwrap()
            .select(Some("conda"), &["fastar-0.12.0-h12345678_5.conda".into()])
            .unwrap_err();
        assert!(missing.contains("not pinned"));
    }

    #[test]
    fn an_unsafe_filename_fails_rather_than_being_emitted() {
        // A source the plan accepted is no excuse to write a filename `ingest` refuses.
        let pins = [pin("demo", "../escape.conda", "https://host/a")];
        assert!(Manifest::derive(&pins).is_err());
    }

    #[test]
    fn an_oversized_manifest_is_refused_at_generation() {
        // The limit binds `read`, so a generator that ignored it would emit a file its
        // own consumer rejects. Roughly 120 bytes per record means this many exceeds it.
        let pins = (0..40_000)
            .map(|index| {
                pin(
                    &format!("package-{index}"),
                    "artifact-1.0.0.conda",
                    "https://host/a",
                )
            })
            .collect::<Vec<_>>();
        assert!(Manifest::derive(&pins).is_err());
    }
}
