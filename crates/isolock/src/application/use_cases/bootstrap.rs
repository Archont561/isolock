//! Fetch, sync/bootstrap, export, seed-manifest, and garbage collection workflows.

use crate::application::ports::{
    ArtifactTransport, BlobStore, CollectionReport, GarbageCollector, Materializer, PlanStore,
    ProfileGraph, Progress, UseCaseResult, WorkspaceSelection,
};
use crate::application::use_cases::plan::{locked_graph, require_present};
use crate::configuration::{ConfigurationError, Settings, Transport};
use isolock_cas::Sha256Digest;
use isolock_plan::profile::changed_input;
use std::path::{Path, PathBuf};

/// The reviewed context every bootstrap workflow needs.
pub struct Workspace<'a, S: PlanStore, T: ArtifactTransport> {
    /// Locked plans, manifest objects, and CAS.
    pub store: &'a S,
    /// The configured artifact source.
    pub transport: &'a T,
    /// Validated settings for the project.
    pub settings: &'a Settings,
    /// The explicit profile and platform selection.
    pub selection: &'a WorkspaceSelection,
    /// Where progress lines are reported.
    pub progress: &'a mut dyn Progress,
}

/// What a fetch decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchOutcome {
    pub profile: String,
    pub platform: String,
    /// How many payloads were transferred into CAS.
    pub transferred: usize,
}

/// What a sync decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncOutcome {
    pub profile: String,
    pub platform: String,
    /// The activation prefix, as the operator sees it.
    pub prefix: String,
    pub transferred: usize,
    /// What the profile cannot do despite having been built. Empty is the ordinary case.
    pub warnings: Vec<String>,
}

/// What a seed-manifest run wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeedOutcome {
    pub manifest: String,
    pub bootstrap: String,
}

/// Which artifacts a pin derivation should emit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeedPinsRequest {
    /// Explicit artifact names; empty means every seed the plan holds.
    pub adapters: Vec<String>,
    /// Apply the derived block to the reviewed configuration instead of printing it.
    ///
    /// Printing was the whole gap ISO-66 names: the pins were derived correctly and
    /// reached nobody, because acting on them was a copy-and-paste into a file that the
    /// same key already occupied.
    pub write: bool,
}

/// The provenance an ingestion record may claim for one artifact.
///
/// The ingestion manifest's `registry` is a *provenance* concept — where the bytes came
/// from — and its own contract already accepts a `generic` entry for a source that belongs
/// to no ecosystem. The core `Registry` is a different concept: the closed set of
/// ecosystems the registry proxy can answer for. A seed comes from a release URL and can
/// never be served by that proxy, so naming it here rather than in the core enum keeps the
/// proxy's closed set closed while letting the ingestion contract describe the bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provenance {
    /// One ecosystem a registry proxy serves.
    Registry(isolock_core::Registry),
    /// An artifact obtained from a reviewed URL that belongs to no ecosystem: a seed or a
    /// runtime.
    Generic,
}

impl Provenance {
    /// The name the reviewed ingestion manifest records.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Registry(registry) => registry.as_str(),
            Self::Generic => "generic",
        }
    }

    /// Recognizes one provenance name, for a `--registry` selection.
    ///
    /// # Errors
    /// Returns the names a caller may use when `value` is not one of them.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "generic" => Ok(Self::Generic),
            other => isolock_core::Registry::parse(other).map(Self::Registry),
        }
    }
}

/// Which artifacts an ingestion-pin derivation should emit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IngestPinsRequest {
    /// One provenance to restrict the manifest to; `None` emits every importable artifact.
    pub registry: Option<Provenance>,
    /// Also emit the lockfile inputs the locked profile closure requires.
    ///
    /// Off by default: an input record is a `file://` source, which `ingest --download`
    /// refuses by design, so emitting one into a manifest a dispatch would use unchanged
    /// makes that dispatch fail. The flag is what says the caller holds the bytes.
    pub inputs: bool,
}

/// One reviewed artifact, as the ingestion contract records it.
///
/// The fields are the contract's, not the plan's: a plan artifact carries a platform and
/// a materialization kind, and neither belongs in a review of where bytes came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestPin {
    /// The provenance this record claims. A seed has none of its own, so it is `Generic`.
    pub registry: Provenance,
    pub name: String,
    pub version: String,
    pub digest: isolock_cas::Sha256Digest,
    pub filename: String,
    /// Provenance for a reviewer; never the transport.
    pub source: String,
    /// Present only for a Cargo git dependency.
    pub git: Option<GitPin>,
}

/// The reviewed commit pin for a Cargo git dependency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitPin {
    pub repository: String,
    pub revision: String,
    pub commit: String,
}

/// What an ingestion-pin derivation produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngestPinsOutcome {
    pub profile: String,
    pub platform: String,
    /// Planned artifacts left out of the manifest, by name.
    ///
    /// Reported rather than silently dropped: a manifest that quietly omitted half the
    /// plan would look complete.
    pub skipped: Vec<String>,
    /// The reviewed records, in plan order.
    pub pins: Vec<IngestPin>,
}

/// What a seed-pin derivation produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeedPinsOutcome {
    pub profile: String,
    pub platform: String,
    /// How many pins the text contains.
    pub pins: usize,
    /// The configuration block, ready to paste and review.
    pub text: String,
    /// The file the block was applied to, when `write` was requested.
    pub written: Option<String>,
    /// Seed declarations the block superseded, as `section.name`.
    ///
    /// A profile that already declares a seed beside its own settings would collide with
    /// the derived key rather than merge with it, so the move is reported rather than
    /// done silently.
    pub moved: Vec<String>,
}

/// Retrieves the selected manifest graph and its missing blobs.
///
/// # Errors
/// Returns a [`crate::configuration::ConfigurationError`] when no plan is locked, the graph cannot be
/// fetched, or any artifact is still missing afterwards.
pub fn fetch_profile<S: PlanStore, T: ArtifactTransport>(
    workspace: Workspace<'_, S, T>,
    manifest: Option<&str>,
) -> UseCaseResult<FetchOutcome> {
    let profile = workspace.selection.require_profile()?;
    let platform = workspace.selection.require_platform()?;
    let mut workspace = workspace;
    let (graph, transferred) = retrieve(&mut workspace, profile, platform, manifest)?;
    require_present(workspace.store, &graph, profile)?;
    Ok(FetchOutcome {
        profile: profile.into(),
        platform: platform.into(),
        transferred,
    })
}

/// Materializes the selected locked profile on this host.
///
/// # Errors
/// Returns a [`crate::configuration::ConfigurationError`] when the platform does not match the host, an
/// input changed, an artifact is missing, or materialization fails.
pub fn sync_profile<S: PlanStore, T: ArtifactTransport, M: Materializer>(
    workspace: Workspace<'_, S, T>,
    materializer: &M,
    offline: bool,
    manifest: Option<&str>,
) -> UseCaseResult<SyncOutcome> {
    let profile = workspace.selection.require_profile()?;
    let platform = workspace.selection.require_platform()?;
    let host = materializer.host_platform().ok_or_else(|| {
        ConfigurationError::new("profile materialization currently requires a supported POSIX host")
    })?;
    if platform != host {
        return Err(ConfigurationError::new(
            "selected seed platform does not match this host; host fallback is forbidden",
        ));
    }
    let mut workspace = workspace;
    let (graph, transferred) = if offline {
        let graph = locked_graph(workspace.store, workspace.settings, profile, platform)?;
        if let Some(expected) = manifest {
            let expected = Sha256Digest::parse(expected).map_err(ConfigurationError::new)?;
            if graph
                .get(profile)
                .ok_or_else(|| ConfigurationError::new("profile is missing"))?
                .digest()?
                != expected
            {
                return Err(ConfigurationError::new("selected manifest digest mismatch"));
            }
        }
        (graph, 0)
    } else {
        retrieve(&mut workspace, profile, platform, manifest)?
    };
    require_present(workspace.store, &graph, profile)?;
    verify_inputs(workspace.store.root(), &graph)?;
    let installed = materializer.install(&graph, profile)?;
    Ok(SyncOutcome {
        profile: profile.into(),
        platform: platform.into(),
        prefix: installed.prefix.display().to_string(),
        transferred,
        warnings: installed.warnings,
    })
}

/// Exports the selected locked profile to an offline directory snapshot.
///
/// # Errors
/// Returns a [`crate::configuration::ConfigurationError`] when the plan is not locked, an artifact is
/// missing, or the snapshot cannot be written.
pub fn export_profile<S: PlanStore, T: ArtifactTransport>(
    store: &S,
    transport: &T,
    settings: &Settings,
    selection: &WorkspaceSelection,
    output: &Path,
) -> UseCaseResult<()> {
    let profile = selection.require_profile()?;
    let platform = selection.require_platform()?;
    let graph = locked_graph(store, settings, profile, platform)?;
    let mut blobs = StoreBlobs { store };
    transport.export(&mut blobs, &graph, output)
}

/// Writes the reviewed POSIX seed manifest and bootstrap script.
///
/// # Errors
/// Returns a [`crate::configuration::ConfigurationError`] when the plan is not locked or a file cannot be
/// written.
pub fn seed_manifest<S: PlanStore, M: Materializer>(
    store: &S,
    materializer: &M,
    settings: &Settings,
    selection: &WorkspaceSelection,
) -> UseCaseResult<SeedOutcome> {
    let profile = selection.require_profile()?;
    let platform = selection.require_platform()?;
    let graph = locked_graph(store, settings, profile, platform)?;
    let manifest = crate::application::use_cases::plan::selected(&graph, profile)?;
    let contents = materializer.bootstrap_manifest(manifest)?;
    let path = materializer.seed_path(profile, platform)?;
    // The script fetches the generation the plan locked, not the configured default:
    // a plan may deliberately name an earlier or later epoch than the current setting.
    let reference = manifest
        .storage
        .reference
        .as_deref()
        .ok_or_else(|| ConfigurationError::new("locked plan names no storage reference"))?;
    let contents = format!("{contents}reference {reference} -\n");
    materializer.write_seed(&path, &contents, reference)?;
    Ok(SeedOutcome {
        manifest: path.display().to_string(),
        bootstrap: store
            .root()
            .join(".isolock/bootstrap.sh")
            .display()
            .to_string(),
    })
}

/// Saves a locked plan's manifests when the store lacks them.
///
/// A profile can be locked here before its own manifest object exists in storage: locking plans
/// against a generation, and publishing the profile into that same generation, is the ordinary
/// order — the object only appears once the profile is published. Fetching the graph from the
/// source would then fail on the very object publication is about to create, and the payloads
/// that need verifying would never be fetched. The graph is already assembled from the lock, so
/// it is written locally instead; every blob it names is still verified against the pinned
/// commit before it enters CAS, which is what the fetch exists to establish.
///
/// The graph's own consistency is not re-checked here: it was produced by the store's `graph`,
/// which already refuses a mismatched, conflicting, or cyclic constituent.
fn hydrate_locked_graph<S: PlanStore>(store: &S, graph: &ProfileGraph) -> UseCaseResult<()> {
    for manifest in graph.values() {
        if store.load_object(&manifest.digest()?).is_err() {
            store.save_object(manifest)?;
        }
    }
    Ok(())
}

fn retrieve<S: PlanStore, T: ArtifactTransport>(
    workspace: &mut Workspace<'_, S, T>,
    profile: &str,
    platform: &str,
    manifest: Option<&str>,
) -> UseCaseResult<(ProfileGraph, usize)> {
    let store = workspace.store;
    let transport = workspace.transport;
    let settings = workspace.settings;
    let mut transferred = 0;
    let graph = if let Some(digest) = manifest {
        let digest = Sha256Digest::parse(digest).map_err(ConfigurationError::new)?;
        let manifests = if settings.storage.source.is_none() {
            // A reviewed local bootstrap needs no remote merely because it pins its
            // already-available manifest explicitly.
            store.graph(store.load_object(&digest)?)?
        } else {
            let source = transport.snapshot(None)?;
            let mut blobs = StoreBlobs { store };
            transport.fetch_graph(&mut blobs, &source, &digest)?
        };
        let selected = manifests.get(profile).ok_or_else(|| {
            ConfigurationError::new("source does not contain the selected profile")
        })?;
        if selected.platform != platform || selected.digest()? != digest {
            return Err(ConfigurationError::new(
                "selected manifest identity mismatch",
            ));
        }
        crate::application::use_cases::plan::preflight(settings, &manifests)?;
        // Lock trust boundary before payload retrieval, even on the first restore.
        let identity = store.storage_identity(Some(&selected.storage))?;
        let actual = isolock_plan::profile::build_profiles(&isolock_plan::profile::PlanRequest {
            root: store.root(),
            profile,
            platform,
            profiles: &settings.profiles,
            storage: identity,
        })?;
        if let Some(path) = changed_input(
            selected,
            actual
                .get(profile)
                .ok_or_else(|| ConfigurationError::new("profile is missing"))?,
        )? {
            return Err(ConfigurationError::new(format!(
                "Profile {profile}/{platform}: locked input changed: {path}"
            )));
        }
        store.save(&manifests, false)?;
        manifests
    } else {
        locked_graph(store, settings, profile, platform)?
    };
    let selected = graph
        .get(profile)
        .ok_or_else(|| ConfigurationError::new("selected profile is missing"))?;
    if !store.missing(&graph)?.is_empty() {
        // A source must supply the reviewed manifest before it supplies any blob. A directory
        // snapshot is expected to be complete, so a missing manifest there still stops the
        // fetch before a byte is copied.
        //
        // A Git generation is different, and cannot be read here yet: a profile is locked
        // against a generation and published into that generation, so the manifest object does
        // not exist in the source until that publication runs. Reading it first fails on the
        // very object publication creates, and the payloads are never fetched. The locked graph
        // is used instead, checked the way the source read checks it, and every blob is still
        // verified against a ref-head snapshot whose history contains the plan's pinned floor.
        let source = transport.snapshot(Some(&selected.storage))?;
        let mut blobs = StoreBlobs { store };
        let fetched = if settings.storage.transport == Transport::Git {
            hydrate_locked_graph(store, &graph)?;
            graph.clone()
        } else {
            transport.fetch_graph(&mut blobs, &transport.snapshot(None)?, &selected.digest()?)?
        };
        transferred = transport.fetch_blobs(&mut blobs, &source, &fetched)?;
        workspace.progress.line(&format!(
            "Fetched {transferred} selected blob(s); unrelated profiles were not copied into CAS"
        ));
    }
    Ok((graph, transferred))
}

fn verify_inputs(root: &Path, manifests: &ProfileGraph) -> UseCaseResult<()> {
    for manifest in manifests.values() {
        for (path, digest) in &manifest.inputs {
            if isolock_cas::digest_file(&root.join(Path::new(path)))
                .map_err(|_| ConfigurationError::new("cannot verify local locked input"))?
                != *digest
            {
                return Err(ConfigurationError::new(format!(
                    "locked input changed before materialization: {path}"
                )));
            }
        }
    }
    Ok(())
}

/// The project store seen through the transport's blob port.
struct StoreBlobs<'a, S: PlanStore> {
    store: &'a S,
}

impl<S: PlanStore> BlobStore for StoreBlobs<'_, S> {
    fn write_manifest(
        &mut self,
        manifest: &isolock_plan::profile::ProfileManifest,
    ) -> UseCaseResult<()> {
        self.store.save_object(manifest)
    }

    fn holds(&self, digest: &Sha256Digest) -> UseCaseResult<bool> {
        self.store.verified(digest)
    }

    fn path_of(&self, digest: &Sha256Digest) -> UseCaseResult<PathBuf> {
        Ok(self.store.blob_path(digest))
    }

    fn put_file(&mut self, digest: &Sha256Digest, path: &Path) -> UseCaseResult<()> {
        self.store.put_file(digest, path)
    }

    fn put_reader(
        &mut self,
        digest: &Sha256Digest,
        reader: &mut dyn std::io::Read,
    ) -> UseCaseResult<()> {
        self.store.put_reader(digest, reader)
    }
}

/// Reports unreachable CAS blobs; deletion requires an explicit apply.
///
/// # Errors
/// Returns a [`crate::configuration::ConfigurationError`] when no root can be discovered or the shared CAS
/// registration is unsafe.
pub fn garbage_collect<G: GarbageCollector>(
    collector: &G,
    roots: &[String],
    apply: bool,
) -> UseCaseResult<CollectionReport> {
    collector.collect(roots, apply)
}
