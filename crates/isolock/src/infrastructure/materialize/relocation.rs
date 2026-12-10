//! Publish an installed prefix where tooling looks for it, by relocating it.
//!
//! Pixi refuses a prefix that was not created at the path it is asked about, because every
//! Conda environment records the directory it was built in. That refusal is correct and not
//! something to work around by installing a second time: the second install would cost
//! another prefix and would resolve independently of the first.
//!
//! The alternative, and the one this module implements, is what `pixi-sandbox` does at
//! restore time: materialise the prefix at its destination, then rewrite every textual
//! occurrence of the directory it was built in. A Conda prefix is relocatable in practice as
//! long as nothing keeps pointing at the old path, and the only files that do are text.

use std::fs;
use std::path::{Path, PathBuf};

/// Copies a Conda prefix, preserving its links and its permission bits.
///
/// `archive::copy_tree` is the wrong tool and says so: it is written for digest-sealed
/// payloads, where a link would make the seal ambiguous, and it refuses them. A Conda prefix
/// uses links legitimately -- `bin/python3` is one -- so a prefix copy has to reproduce them
/// rather than flatten them, or the copy is not the prefix.
pub fn copy_prefix(source: &Path, target: &Path) -> Result<(), String> {
    fs::create_dir_all(target).map_err(|error| error.to_string())?;
    for entry in fs::read_dir(source).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let destination = target.join(entry.file_name());
        let kind = entry.file_type().map_err(|error| error.to_string())?;
        if kind.is_dir() {
            copy_prefix(&entry.path(), &destination)?;
        } else if kind.is_symlink() {
            let link = fs::read_link(entry.path()).map_err(|error| error.to_string())?;
            symlink(&link, &destination)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), &destination).map_err(|error| error.to_string())?;
        } else {
            return Err(format!(
                "a Conda prefix must not contain special files: {}",
                entry.path().display()
            ));
        }
    }
    Ok(())
}

/// Recreates `link` at `at`, so a copied prefix keeps the links it was built with.
///
/// Windows draws the file/directory distinction at link creation time and does not report
/// which one a relocatable Conda prefix will need, so a prefix cannot be reproduced there.
/// Saying so is better than failing with a raw OS error the operator cannot act on; the
/// Unix path is the one every published profile uses.
#[cfg(unix)]
fn symlink(link: &Path, at: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(link, at).map_err(|error| error.to_string())
}

#[cfg(not(unix))]
fn symlink(link: &Path, _: &Path) -> Result<(), String> {
    Err(format!(
        "a Conda prefix containing the link {} cannot be republished on this host: \
         recreating it needs the link kind, which is not readable here",
        link.display()
    ))
}

/// Rewrites every textual reference to `recorded` inside the tree at `tree` to `final`.
///
/// Only files that contain no NUL byte are considered, which is the cheapest reliable way to
/// skip the binaries in a prefix: rewriting a path inside an ELF section would corrupt it.
/// Permissions are widened for the write and restored afterwards, because Conda marks much of
/// a prefix read-only and a read-only file that silently fails to relocate leaves the prefix
/// pointing at a directory that will not exist.
///
/// Returns the number of files changed.
pub fn relocate(tree: &Path, recorded: &Path, final_path: &Path) -> Result<usize, String> {
    // Canonical forms are what the prefix actually recorded. The staged copy lives under a
    // temporary directory, whose canonical form can differ from the path it was given (on a
    // host where the temporary root is itself a link), so searching for the uncanonicalised
    // spelling would find nothing and silently relocate zero files.
    // `recorded` is the directory the prefix names *inside its files*, which is where Pixi
    // built it -- not where the copy being rewritten happens to sit.
    let recorded = recorded
        .canonicalize()
        .map_err(|error| format!("cannot canonicalise recorded prefix: {error}"))?;
    let final_canonical = final_path
        .parent()
        .ok_or("destination prefix has no parent")?
        .canonicalize()
        .map_err(|error| format!("cannot canonicalise destination prefix: {error}"))?
        .join(
            final_path
                .file_name()
                .ok_or("destination prefix has no name")?,
        );
    let old = recorded
        .to_str()
        .ok_or("recorded prefix path is not valid UTF-8")?;
    let new = final_canonical
        .to_str()
        .ok_or("destination prefix path is not valid UTF-8")?;
    if old == new {
        return Ok(0);
    }
    let mut changed = 0;
    let files = files_under(tree)?;
    for path in files {
        if !relocatable(&path, old.as_bytes())? {
            continue;
        }
        let permissions = fs::metadata(&path)
            .map_err(|error| format!("metadata {}: {error}", path.display()))?
            .permissions();
        make_writable(&path, &permissions)?;
        let bytes = fs::read(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
        let relocated = replace(&bytes, old.as_bytes(), new.as_bytes());
        let write = fs::write(&path, &relocated);
        let restore = restore_permissions(&path, &permissions);
        write.map_err(|error| format!("relocating {}: {error}", path.display()))?;
        restore?;
        changed += 1;
    }
    Ok(changed)
}

/// Whether `published` is `source` with the recorded prefix path written as the final one.
///
/// This is the check that makes deleting the source safe. A published prefix differs from the
/// tree it was copied from in exactly one way: every file that named the old directory now
/// names the new one. Anything else being different means the copy is not the tree that was
/// verified, and treating it as a replacement would destroy the only good copy.
///
/// The comparison tolerates a rewrite instead of undoing one: a file passes when it is
/// byte-identical, or when it is the source with every occurrence of the old path replaced by
/// the new one. A binary that merely happens to contain the path is covered by the second
/// case, which is precisely what [`relocate`] did to it.
pub fn is_relocated_copy(
    source: &Path,
    published: &Path,
    recorded: &Path,
    final_path: &Path,
) -> Result<bool, String> {
    let old = prefix_bytes(recorded)?;
    let new = prefix_bytes(final_path)?;
    let original = inventory(source)?;
    let published_files = inventory(published)?;
    if original != published_files {
        return Ok(false);
    }
    for relative in &original {
        let source_entry = source.join(relative);
        let published_entry = published.join(relative);
        // A link is compared by the name it resolves to, not by content: `copy_prefix` copies
        // the link itself, and a conda prefix is mostly links into its own tree.
        if let Ok(target) = fs::read_link(&source_entry) {
            return Ok(fs::read_link(&published_entry).is_ok_and(|other| other == target));
        }
        let source_bytes = fs::read(&source_entry).map_err(|error| error.to_string())?;
        let published_bytes = fs::read(&published_entry).map_err(|error| error.to_string())?;
        let rewritten = replace(&source_bytes, &old, &new);
        if published_bytes != source_bytes && published_bytes != rewritten {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Every path under `root`, files and links alike, without following any of them.
fn inventory(root: &Path) -> Result<Vec<String>, String> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            let file_type = entry.file_type().map_err(|error| error.to_string())?;
            if file_type.is_dir() {
                pending.push(path);
                continue;
            }
            let relative = path
                .strip_prefix(root)
                .map_err(|error| error.to_string())?
                .to_string_lossy()
                .into_owned();
            found.push(relative);
        }
    }
    found.sort();
    Ok(found)
}

/// The canonical spelling a prefix records inside its own files.
fn prefix_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("cannot canonicalise {}: {error}", path.display()))?;
    Ok(canonical
        .to_str()
        .ok_or("prefix path is not valid UTF-8")?
        .as_bytes()
        .to_vec())
}

fn files_under(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            // `DirEntry::file_type` reports the link itself, not its target, so a symlink
            // is neither descended into nor rewritten. Descending would follow a link out of
            // the prefix, and rewriting one targets files outside the tree we were asked to
            // change.
            let file_type = entry.file_type().map_err(|error| error.to_string())?;
            if file_type.is_dir() {
                pending.push(path);
            } else if file_type.is_file() {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

/// Whether a file can be rewritten: it must be a regular file holding text that names `old`.
fn relocatable(path: &Path, old: &[u8]) -> Result<bool, String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    if bytes.contains(&0) {
        return Ok(false);
    }
    Ok(contains(&bytes, old))
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn replace(haystack: &[u8], needle: &[u8], substitute: &[u8]) -> Vec<u8> {
    if needle.is_empty() {
        return haystack.to_vec();
    }
    let mut out = Vec::with_capacity(haystack.len());
    let mut index = 0;
    while index < haystack.len() {
        if haystack[index..].starts_with(needle) {
            out.extend_from_slice(substitute);
            index += needle.len();
        } else {
            out.push(haystack[index]);
            index += 1;
        }
    }
    out
}

/// Sets the owner-write bit so a read-only file can be rewritten.
#[cfg(unix)]
fn make_writable(path: &Path, permissions: &fs::Permissions) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, fs::Permissions::from_mode(permissions.mode() | 0o200))
        .map_err(|error| error.to_string())
}

/// Puts the original permissions back, which is how the read-only state survives relocation.
#[cfg(unix)]
fn restore_permissions(path: &Path, permissions: &fs::Permissions) -> Result<(), String> {
    fs::set_permissions(path, permissions.clone()).map_err(|error| error.to_string())
}

#[cfg(not(unix))]
fn make_writable(path: &Path, permissions: &fs::Permissions) -> Result<(), String> {
    let mut updated = permissions.clone();
    updated.set_readonly(false);
    fs::set_permissions(path, updated).map_err(|error| error.to_string())
}

#[cfg(not(unix))]
fn restore_permissions(path: &Path, permissions: &fs::Permissions) -> Result<(), String> {
    fs::set_permissions(path, permissions.clone()).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(name: &str) -> tempfile::TempDir {
        tempfile::tempdir().expect(name)
    }

    fn write(root: &Path, relative: &str, contents: &str) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, contents).expect("write");
    }

    /// A prefix that records where it was built is rewritten to where it now lives.
    #[test]
    fn a_recorded_prefix_is_rewritten() {
        let recorded = tree("recorded");
        let staged = tree("staged");
        write(
            staged.path(),
            "conda-meta/marker",
            &recorded.path().display().to_string(),
        );
        let destination = staged.path().join("published");
        let changed = relocate(staged.path(), recorded.path(), &destination).expect("relocated");
        assert_eq!(changed, 1);
        let marker = fs::read_to_string(staged.path().join("conda-meta/marker")).expect("read");
        assert!(
            !marker.contains(&recorded.path().display().to_string()),
            "the recorded prefix survived relocation: {marker}"
        );
    }

    /// A binary is left alone even when its bytes happen to contain the path.
    ///
    /// Rewriting an ELF section would corrupt the tool, so the NUL test is load-bearing
    /// rather than a performance shortcut.
    #[test]
    fn a_binary_containing_the_path_is_not_rewritten() {
        let recorded = tree("recorded");
        let staged = tree("staged");
        let mut bytes = vec![0u8, 1, 2];
        bytes.extend_from_slice(recorded.path().display().to_string().as_bytes());
        fs::write(staged.path().join("tool"), &bytes).expect("write");
        let before = fs::read(staged.path().join("tool")).expect("read");
        let destination = staged.path().join("published");
        let changed = relocate(staged.path(), recorded.path(), &destination).expect("relocated");
        assert_eq!(changed, 0, "a binary must not be rewritten");
        assert_eq!(fs::read(staged.path().join("tool")).expect("read"), before);
    }

    /// A read-only file is still relocated, and keeps its mode.
    ///
    /// Conda marks much of a prefix read-only. A relocation that skipped those would leave
    /// the prefix naming a directory that no longer exists.
    #[test]
    #[cfg(unix)]
    fn a_read_only_file_is_relocated_and_keeps_its_mode() {
        use std::os::unix::fs::PermissionsExt as _;
        let recorded = tree("recorded");
        let staged = tree("staged");
        write(
            staged.path(),
            "lib/pkgconfig/x.pc",
            &recorded.path().display().to_string(),
        );
        let path = staged.path().join("lib/pkgconfig/x.pc");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).expect("chmod");
        let destination = staged.path().join("published");
        let changed = relocate(staged.path(), recorded.path(), &destination).expect("relocated");
        assert_eq!(changed, 1);
        assert_eq!(
            fs::metadata(&path).expect("metadata").permissions().mode() & 0o200,
            0,
            "the write permission must not survive"
        );
    }

    /// A tree whose links are not followed.
    ///
    /// Prefixes contain hundreds of links, some pointing outside themselves. Descending
    /// through one would rewrite files the caller never asked to change.
    #[test]
    #[cfg(unix)]
    fn a_symlink_is_neither_followed_nor_rewritten() {
        let recorded = tree("recorded");
        let staged = tree("staged");
        let outside = tree("outside");
        write(
            outside.path(),
            "shared.txt",
            &recorded.path().display().to_string(),
        );
        std::os::unix::fs::symlink(outside.path(), staged.path().join("shared")).expect("link");
        let destination = staged.path().join("published");
        let changed = relocate(staged.path(), recorded.path(), &destination).expect("relocated");
        assert_eq!(changed, 0);
        let untouched = fs::read_to_string(outside.path().join("shared.txt")).expect("read");
        assert!(untouched.contains(&recorded.path().display().to_string()));
    }

    /// A prefix that names nowhere it was built is a no-op, not an error.
    #[test]
    fn a_prefix_recording_nothing_is_unchanged() {
        let recorded = tree("recorded");
        let staged = tree("staged");
        write(staged.path(), "README.txt", "no prefix here");
        let destination = staged.path().join("published");
        assert_eq!(
            relocate(staged.path(), recorded.path(), &destination).expect("relocated"),
            0
        );
    }

    /// A prefix copy preserves links rather than flattening them.
    ///
    /// `bin/python3` is a link in every real prefix; copying it as a file would produce a
    /// tree that is not the prefix, and a seal over it would describe the wrong thing.
    #[test]
    #[cfg(unix)]
    fn copying_a_prefix_preserves_its_links() {
        let source = tree("source");
        write(source.path(), "bin/python3.15", "interpreter");
        std::os::unix::fs::symlink("python3.15", source.path().join("bin/python3")).expect("link");
        let target = tree("target");
        let destination = target.path().join("copy");
        copy_prefix(source.path(), &destination).expect("copied");
        assert!(
            fs::symlink_metadata(destination.join("bin/python3"))
                .expect("metadata")
                .file_type()
                .is_symlink(),
            "the link was flattened"
        );
    }

    /// The comparison that licenses deleting the source: a rewritten copy is recognised.
    #[test]
    fn a_relocated_copy_is_recognised() {
        let recorded = tree("recorded");
        let published = tree("published");
        let marker = recorded.path().join("conda-meta/path");
        fs::create_dir_all(marker.parent().expect("parent")).expect("dir");
        fs::write(&marker, recorded.path().to_string_lossy().as_bytes()).expect("write");
        let staged = published.path().join("prefix");
        copy_prefix(recorded.path(), &staged).expect("copy");
        relocate(&staged, recorded.path(), &staged).expect("relocate");
        assert!(
            is_relocated_copy(recorded.path(), &staged, recorded.path(), &staged).expect("checked"),
            "a copy whose only difference is the recorded path must be recognised"
        );
    }

    /// A copy that differs in anything else is not, and the source must survive.
    #[test]
    fn a_copy_with_an_extra_change_is_refused() {
        let recorded = tree("recorded");
        let published = tree("published");
        write(recorded.path(), "conda-meta/path", "original");
        let staged = published.path().join("prefix");
        copy_prefix(recorded.path(), &staged).expect("copy");
        fs::write(staged.join("conda-meta/path"), b"tampered").expect("tamper");
        assert!(
            !is_relocated_copy(recorded.path(), &staged, recorded.path(), &staged)
                .expect("checked"),
            "a differing file means the copy is not the verified tree"
        );
    }

    /// A file that only exists on one side is a difference too.
    #[test]
    fn a_copy_missing_a_file_is_refused() {
        let recorded = tree("recorded");
        let published = tree("published");
        write(recorded.path(), "bin/tool", "tool");
        write(recorded.path(), "bin/other", "other");
        let staged = published.path().join("prefix");
        copy_prefix(recorded.path(), &staged).expect("copy");
        fs::remove_file(staged.join("bin/other")).expect("remove");
        assert!(
            !is_relocated_copy(recorded.path(), &staged, recorded.path(), &staged)
                .expect("checked"),
            "a missing file must be refused"
        );
    }
}
