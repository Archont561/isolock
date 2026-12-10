//! Derives `platform-tools.<platform>.seeds.*` pins from bytes already in CAS.
//!
//! A provider is rejected without the seeds it requires, and no command wrote
//! them: a reviewer transcribed digests by hand from a release page, which is the
//! step that produced the loop's gaps. This module emits the reviewed block from
//! the locked manifest, so the digest in the file is the digest of the bytes the
//! plan already verified.
//!
//! Nothing is fetched here. A pin is derived from a verified CAS object, and a
//! missing object is an error rather than a guess, because a digest that does not
//! name bytes you hold is exactly what the reviewed boundary forbids.

use super::{SeedPinsOutcome, SeedPinsRequest};
use crate::application::ports::{PlanStore, UseCaseResult, WorkspaceSelection};
use crate::configuration::ConfigurationError;
use isolock_plan::profile::{ArchiveFormat, ArtifactKind, ProfileManifest};
use std::fmt::Write as _;

/// Formats one pin block for every seed and runtime in the locked manifest.
///
/// # Errors
/// Returns a [`ConfigurationError`] when no plan is locked for the selection, an
/// artifact's bytes are absent from CAS, or the artifact's metadata cannot be
/// represented in the emitted block.
pub fn derive_pins<S: PlanStore, P: crate::application::ports::ConfigProvenance>(
    store: &S,
    settings: &crate::configuration::Settings,
    provenance: &P,
    selection: &WorkspaceSelection,
    request: &SeedPinsRequest,
) -> UseCaseResult<SeedPinsOutcome> {
    let profile = selection.require_profile()?;
    let platform = selection.require_platform()?;
    let graph = super::plan::locked_graph(store, settings, profile, platform)?;
    let manifest = super::plan::selected(&graph, profile)?;

    let names = requested_names(request, manifest)?;
    let mut emitted = 0;
    // No bare `platform-tools.<platform>` header: the merged table has no values of its
    // own, and a header with nothing under it is noise in a file a reviewer reads.
    let mut text = String::new();
    for (section, kind) in [
        ("seeds", ArtifactKind::Seed),
        ("runtimes", ArtifactKind::Runtime),
    ] {
        for name in &names {
            let Some(artifact) = manifest
                .artifacts
                .iter()
                .find(|artifact| artifact.kind == kind && &artifact.name == name)
            else {
                continue;
            };
            // The digest must name bytes in CAS. Re-emitting the manifest's own
            // digest would copy a pin that no verified object backs.
            if !store.verified(&artifact.digest)? {
                return Err(ConfigurationError::new(format!(
                    "cannot derive a pin for {section}.{name}: its bytes are not in CAS; run isolock fetch first"
                )));
            }
            text.push_str(&pin_block(profile, section, &manifest.platform, artifact)?);
            emitted += 1;
        }
    }
    if emitted == 0 {
        return Err(ConfigurationError::new(
            "the locked plan holds no seed or runtime for the requested names",
        ));
    }
    let (written, moved) = if request.write {
        apply(provenance, profile, &text)?
    } else {
        (None, Vec::new())
    };
    Ok(SeedPinsOutcome {
        profile: profile.into(),
        platform: platform.into(),
        pins: emitted,
        text,
        written,
        moved,
    })
}

/// Writes the derived block into the reviewed configuration.
///
/// The block cannot simply be appended. `Profile::resolve` extends a profile's own seeds
/// with the ones `platform-tools` adds, so a seed declared in both places is the same key
/// twice and the merge reports a conflict rather than a pin. A profile that already names
/// the seed beside its settings is therefore *moved* into `platform-tools`, which is where
/// the plan says a seed belongs, and the move is returned so the report can name it.
///
/// The edit is textual rather than a re-serialization. `init` renders configuration by hand
/// for the same reason: a pretty-printer rewrites the comments and ordering a reviewer put
/// in the file, and neither is recoverable from the parsed document.
fn apply<P: crate::application::ports::ConfigProvenance>(
    provenance: &P,
    profile: &str,
    block: &str,
) -> UseCaseResult<(Option<String>, Vec<String>)> {
    let path = provenance.project_file();
    let Some(current) = provenance.read_project()? else {
        return Err(ConfigurationError::new(format!(
            "cannot write platform-tools: {} does not exist; run isolock init first",
            path.display()
        )));
    };
    let derived: toml::Value = block.parse().map_err(|error| {
        ConfigurationError::new(format!("derived block is not valid TOML: {error}"))
    })?;
    let names = pinned_names(&derived, profile);
    let mut lines: Vec<String> = current.lines().map(str::to_owned).collect();
    // Re-deriving must be a no-op, so a block this command already wrote is replaced
    // rather than appended: two copies of one header is not a second pin, it is a file
    // that no longer parses.
    remove_block(&mut lines, &format!("[profiles.{profile}.platform-tools."));
    let mut moved = Vec::new();
    for name in &names {
        if remove_section(&mut lines, &format!("[profiles.{profile}.seeds.{name}]")) {
            moved.push(format!("seeds.{name}"));
        }
    }
    tidy(&mut lines);
    let mut rendered = lines.join("\n");
    rendered.push('\n');
    rendered.push('\n');
    // Each pin block is emitted with a leading blank line so it reads well on stdout;
    // the separator is already written above, so it is trimmed here or the file gains two.
    rendered.push_str(block.trim());
    rendered.push('\n');
    // A file that will not load is worse than one that was not written. The edit is
    // parsed as the same typed document every other command reads before it is saved.
    rendered.parse::<toml::Value>().map_err(|error| {
        ConfigurationError::new(format!("refusing to write invalid TOML: {error}"))
    })?;
    std::fs::write(path, &rendered).map_err(|error| {
        ConfigurationError::new(format!("cannot write {}: {error}", path.display()))
    })?;
    Ok((Some(path.display().to_string()), moved))
}

/// The seed names a derived block pins for one profile.
fn pinned_names(derived: &toml::Value, profile: &str) -> Vec<String> {
    derived
        .get("profiles")
        .and_then(|profiles| profiles.get(profile))
        .and_then(|identity| identity.get("platform-tools"))
        .and_then(|platforms| platforms.as_table())
        .map(|platforms| {
            platforms
                .values()
                .filter_map(|tools| tools.get("seeds"))
                .filter_map(toml::Value::as_table)
                .flat_map(|seeds| seeds.keys().cloned())
                .collect()
        })
        .unwrap_or_default()
}

/// Deletes one `[header]` section, from its line up to the next section header.
///
/// A TOML table owns every key beneath its header until the next one, and `init` never emits
/// inline or dotted keys, so a line range is the whole section. The header is matched
/// exactly: a `[profiles.p.seeds.x]` header is a different table from `[profiles.p]`.
fn remove_section(lines: &mut Vec<String>, header: &str) -> bool {
    let Some(start) = lines.iter().position(|line| line.trim_end() == header) else {
        return false;
    };
    let mut end = start + 1;
    while end < lines.len() && !lines[end].starts_with('[') {
        end += 1;
    }
    lines.drain(start..end);
    true
}

/// Deletes every section whose header starts with `prefix`, up to the next unrelated header.
///
/// `platform-tools` is emitted as one section per platform, and a re-derivation replaces all
/// of them: the command was asked for one platform, but a stale block for another platform
/// in the same table would survive a section-by-section rewrite and quietly keep its pins.
fn remove_block(lines: &mut Vec<String>, prefix: &str) {
    while let Some(start) = lines
        .iter()
        .position(|line| line.trim_end().starts_with(prefix))
    {
        let mut end = start + 1;
        while end < lines.len() && !lines[end].starts_with('[') {
            end += 1;
        }
        lines.drain(start..end);
    }
}

/// Collapses the blank runs a removal leaves behind and trims the file's trailing blanks.
fn tidy(lines: &mut Vec<String>) {
    let mut result: Vec<String> = Vec::with_capacity(lines.len());
    for line in lines.drain(..) {
        if line.trim().is_empty()
            && result
                .last()
                .is_some_and(|last: &String| last.trim().is_empty())
        {
            continue;
        }
        result.push(line);
    }
    while result.last().is_some_and(|last| last.trim().is_empty()) {
        result.pop();
    }
    *lines = result;
}

/// The artifact names to emit: the explicit list, or every seed the plan holds.
fn requested_names(
    request: &SeedPinsRequest,
    manifest: &ProfileManifest,
) -> UseCaseResult<Vec<String>> {
    if !request.adapters.is_empty() {
        for name in &request.adapters {
            isolock_plan::profile::identifier(name)
                .map_err(|error| ConfigurationError::new(error.to_string()))?;
        }
        return Ok(request.adapters.clone());
    }
    let seeds: Vec<String> = manifest
        .artifacts
        .iter()
        .filter(|artifact| artifact.kind == ArtifactKind::Seed)
        .map(|artifact| artifact.name.clone())
        .collect();
    if seeds.is_empty() {
        return Err(ConfigurationError::new(
            "the locked plan holds no seeds to derive pins from",
        ));
    }
    Ok(seeds)
}

/// One `[profiles.<profile>.platform-tools.<platform>.{seeds,runtimes}.<name>]` block.
fn pin_block(
    profile: &str,
    section: &str,
    platform: &str,
    artifact: &isolock_plan::profile::Artifact,
) -> UseCaseResult<String> {
    let format = match artifact
        .metadata
        .get("format")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("raw")
    {
        "raw" => ArchiveFormat::Raw,
        "tar" => ArchiveFormat::Tar,
        "tar-gz" => ArchiveFormat::TarGz,
        other => {
            return Err(ConfigurationError::new(format!(
                "unsupported archived format {other} for {}",
                artifact.name
            )))
        }
    };
    let entry = artifact
        .metadata
        .get("entry")
        .and_then(serde_json::Value::as_str);
    // The same rule `validate_tools` enforces, reported here so a reader learns it
    // from the generator rather than from a rejected configuration file.
    if format == ArchiveFormat::Raw && entry.is_some() {
        return Err(ConfigurationError::new(format!(
            "raw artifact {} cannot select an archive entry",
            artifact.name
        )));
    }
    if section == "runtimes" && artifact.name == "rust" && format == ArchiveFormat::Raw {
        return Err(ConfigurationError::new(
            "a Rust runtime requires a relocatable prefix containing bin/cargo and bin/rustc; a raw artifact cannot provide it",
        ));
    }
    if format != ArchiveFormat::Raw && entry.is_none() {
        return Err(ConfigurationError::new(format!(
            "archived artifact {} requires an executable entry path",
            artifact.name
        )));
    }
    let mut block = format!(
        "\n[profiles.{profile}.platform-tools.{platform}.{section}.{name}]\n\
         version = \"{version}\"\n\
         platform = \"{platform}\"\n\
         digest = \"{digest}\"\n\
         filename = \"{filename}\"\n\
         source = \"{source}\"\n",
        name = artifact.name,
        version = artifact.version,
        digest = artifact.digest.as_str(),
        filename = artifact.filename,
        source = artifact.source,
    );
    let _ = writeln!(
        block,
        "format = \"{}\"",
        match format {
            ArchiveFormat::Raw => "raw",
            ArchiveFormat::Tar => "tar",
            ArchiveFormat::TarGz => "tar-gz",
        }
    );
    if let Some(entry) = entry {
        let _ = writeln!(block, "entry = \"{entry}\"");
    }
    Ok(block)
}

#[cfg(test)]
mod tests {
    use super::*;
    use isolock_cas::Sha256Digest;
    use serde_json::json;

    fn artifact(name: &str, metadata: serde_json::Value) -> isolock_plan::profile::Artifact {
        isolock_plan::profile::Artifact {
            kind: ArtifactKind::Seed,
            name: name.into(),
            version: "1.0.0".into(),
            platform: "linux-64".into(),
            digest: Sha256Digest::from_bytes(b"seed bytes"),
            filename: format!("{name}.tar"),
            source: "https://example.invalid/seed".into(),
            metadata,
            integrity: None,
            destinations: Vec::new(),
        }
    }

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_owned).collect()
    }

    #[test]
    fn a_section_is_removed_up_to_the_next_header_only() {
        let mut doc = lines(
            "[profiles.p]\n\
             provider = \"pixi\"\n\
             \n\
             [profiles.p.seeds.isolock]\n\
             version = \"1.0.0\"\n\
             \n\
             [profiles.p.seeds.pixi]\n\
             version = \"2.0.0\"\n",
        );
        assert!(remove_section(&mut doc, "[profiles.p.seeds.isolock]"));
        let text = doc.join("\n");
        // The neighbouring seed is a different table and must survive: deleting it would
        // silently unpin a tool the operator declared.
        assert!(!text.contains("isolock"), "{text}");
        assert!(text.contains("[profiles.p.seeds.pixi]"), "{text}");
        assert!(text.contains("[profiles.p]"), "{text}");
    }

    #[test]
    fn a_header_that_is_a_prefix_of_a_table_is_not_a_section_match() {
        let mut doc = lines(
            "[profiles.p.seeds]\n\
             isolock = {}\n\
             [profiles.p.seeds.pixi]\n\
             version = \"2.0.0\"\n",
        );
        // `[profiles.p.seeds]` is not `[profiles.p.seeds.isolock]`; matching by prefix
        // would take the whole table with it.
        assert!(!remove_section(&mut doc, "[profiles.p.seeds.isolock]"));
        assert_eq!(doc.len(), 4);
    }

    #[test]
    fn every_platform_block_is_replaced_not_just_the_selected_one() {
        let mut doc = lines(
            "[profiles.p]\n\
             provider = \"pixi\"\n\
             [profiles.p.platform-tools.linux-64.seeds.isolock]\n\
             version = \"1.0.0\"\n\
             [profiles.p.cargo]\n\
             cargo-version = \"1.0.0\"\n\
             [profiles.p.platform-tools.osx-arm64.seeds.isolock]\n\
             version = \"0.9.0\"\n",
        );
        remove_block(&mut doc, "[profiles.p.platform-tools.");
        let text = doc.join("\n");
        // A stale block for another platform would keep pins the recomputed plan may no
        // longer name, and nothing else would ever look at them.
        assert!(!text.contains("platform-tools"), "{text}");
        assert!(text.contains("[profiles.p.cargo]"), "{text}");
    }

    #[test]
    fn a_raw_artifact_emits_no_entry() {
        let block = pin_block("dev", "seeds", "linux-64", &artifact("isolock", json!({}))).unwrap();
        assert!(block.contains("format = \"raw\""), "{block}");
        assert!(!block.contains("entry ="), "{block}");
        assert!(
            block.contains("[profiles.dev.platform-tools.linux-64.seeds.isolock]"),
            "{block}"
        );
    }

    #[test]
    fn an_archived_artifact_emits_its_entry() {
        let block = pin_block(
            "dev",
            "seeds",
            "linux-64",
            &artifact("pixi", json!({"format": "tar-gz", "entry": "bin/pixi"})),
        )
        .unwrap();
        assert!(block.contains("format = \"tar-gz\""), "{block}");
        assert!(block.contains("entry = \"bin/pixi\""), "{block}");
    }

    #[test]
    fn a_raw_artifact_cannot_name_an_entry() {
        let error = pin_block(
            "dev",
            "seeds",
            "linux-64",
            &artifact("isolock", json!({"entry": "bin/isolock"})),
        )
        .unwrap_err();
        assert!(error.to_string().contains("cannot select an archive entry"));
    }

    #[test]
    fn an_archived_artifact_needs_an_entry() {
        let error = pin_block(
            "dev",
            "seeds",
            "linux-64",
            &artifact("pixi", json!({"format": "tar"})),
        )
        .unwrap_err();
        assert!(error
            .to_string()
            .contains("requires an executable entry path"));
    }

    #[test]
    fn a_rust_runtime_cannot_be_raw() {
        let error =
            pin_block("dev", "runtimes", "linux-64", &artifact("rust", json!({}))).unwrap_err();
        assert!(error.to_string().contains("bin/cargo"), "{error}");
    }

    #[test]
    fn an_unknown_format_is_refused() {
        let error = pin_block(
            "dev",
            "seeds",
            "linux-64",
            &artifact("pixi", json!({"format": "zip"})),
        )
        .unwrap_err();
        assert!(error.to_string().contains("unsupported archived format"));
    }

    #[test]
    fn a_rust_runtime_with_a_prefix_emits() {
        let block = pin_block(
            "dev",
            "runtimes",
            "linux-64",
            &artifact("rust", json!({"format": "tar", "entry": "bin/cargo"})),
        )
        .unwrap();
        assert!(
            block.contains("[profiles.dev.platform-tools.linux-64.runtimes.rust]"),
            "{block}"
        );
    }
}
