//! Streaming file sharding and integrity verification for large artifacts.

use crate::{CasError, Sha256Digest};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};

/// Maximum size of a single stored blob shard: 95 MiB.
pub const SHARD_SIZE_BYTES: u64 = 95 * 1024 * 1024;

/// Schema version written in each shard manifest.
pub const SHARD_MANIFEST_SCHEMA_VERSION: u32 = 1;

const IO_BUFFER_SIZE: usize = 64 * 1024;

/// A manifest describing a large artifact and its sequential shard files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShardManifest {
    /// Manifest format version.
    pub schema_version: u32,
    /// Basename of the original artifact.
    pub original_filename: String,
    /// Size of the original artifact in bytes.
    pub original_size_bytes: u64,
    /// SHA-256 digest of the original artifact.
    pub original_sha256: Sha256Digest,
    /// Maximum size of each part in bytes.
    pub chunk_size_bytes: u64,
    /// Parts in concatenation order.
    pub chunks: Vec<ShardPart>,
}

impl ShardManifest {
    /// Returns the manifest filename for this artifact.
    #[must_use]
    pub fn manifest_filename(&self) -> String {
        format!("{}.shards.json", self.original_filename)
    }

    /// The suffix one part contributes to the artifact's path.
    ///
    /// `part_filename` is the artifact basename followed by `.partNNN`. A transport that
    /// already names the artifact by an address needs only the suffix, so the basename is
    /// stripped here rather than re-derived by each caller.
    ///
    /// # Errors
    /// Returns an invalid-manifest error when the part name does not carry the basename.
    pub fn part_suffix<'a>(&self, part: &'a ShardPart) -> Result<&'a str, CasError> {
        part.part_filename
            .strip_prefix(&self.original_filename)
            .ok_or_else(|| {
                CasError::InvalidManifest(format!(
                    "part {} is not named after {}",
                    part.index, self.original_filename
                ))
            })
    }

    /// The suffix a transport appends to the artifact's path for this manifest.
    ///
    /// The manifest keeps its own filename for the directory form; a transport that
    /// splits a path into object names only needs the suffix.
    #[must_use]
    pub const fn manifest_suffix(&self) -> &'static str {
        ".shards.json"
    }

    /// Checks that the manifest describes a canonical, complete shard sequence.
    ///
    /// # Errors
    /// Returns invalid-filename or invalid-manifest errors for noncanonical schemas, names,
    /// part ordering/counts, sizes, or checked-arithmetic failures.
    pub fn validate(&self) -> Result<(), CasError> {
        validate_filename(&self.original_filename)?;
        if self.schema_version != SHARD_MANIFEST_SCHEMA_VERSION {
            return Err(CasError::InvalidManifest(format!(
                "unsupported schema version {}",
                self.schema_version
            )));
        }
        if self.original_size_bytes <= SHARD_SIZE_BYTES {
            return Err(CasError::InvalidManifest(
                "manifest is only valid for artifacts larger than the shard ceiling".into(),
            ));
        }
        if self.chunk_size_bytes != SHARD_SIZE_BYTES {
            return Err(CasError::InvalidManifest(format!(
                "chunk size must be {SHARD_SIZE_BYTES} bytes"
            )));
        }

        let expected_count = chunk_count(self.original_size_bytes, self.chunk_size_bytes);
        let actual_count = u64::try_from(self.chunks.len()).map_err(|_| {
            CasError::InvalidManifest("part count does not fit in a 64-bit index".into())
        })?;
        if actual_count != expected_count {
            return Err(CasError::InvalidManifest(format!(
                "expected {expected_count} parts but found {actual_count}"
            )));
        }

        let mut verified_size = 0_u64;
        for (position, part) in self.chunks.iter().enumerate() {
            let expected_index = u64::try_from(position).map_err(|_| {
                CasError::InvalidManifest("part index does not fit in a 64-bit index".into())
            })?;
            if part.index != expected_index {
                return Err(CasError::InvalidManifest(format!(
                    "part at position {position} has index {}",
                    part.index
                )));
            }
            let expected_filename =
                part_filename(&self.original_filename, part.index, expected_count);
            if part.part_filename != expected_filename {
                return Err(CasError::InvalidManifest(format!(
                    "part {} must be named {expected_filename}",
                    part.index
                )));
            }
            let remaining = self.original_size_bytes - verified_size;
            let expected_size = remaining.min(self.chunk_size_bytes);
            if part.size_bytes != expected_size {
                return Err(CasError::InvalidManifest(format!(
                    "part {} must contain {expected_size} bytes, not {}",
                    part.index, part.size_bytes
                )));
            }
            verified_size = verified_size.checked_add(part.size_bytes).ok_or_else(|| {
                CasError::InvalidManifest("sum of part sizes overflows u64".into())
            })?;
        }
        if verified_size != self.original_size_bytes {
            return Err(CasError::InvalidManifest(format!(
                "parts total {verified_size} bytes but original size is {}",
                self.original_size_bytes
            )));
        }
        Ok(())
    }
}

/// Metadata for one sequential part in a [`ShardManifest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShardPart {
    /// Zero-based position in the concatenation order.
    pub index: u64,
    /// Safe basename of the corresponding part file.
    pub part_filename: String,
    /// Part size in bytes.
    pub size_bytes: u64,
    /// SHA-256 digest of this part.
    pub sha256: Sha256Digest,
}

/// Splits `source_path` into `.partNNN` files when it exceeds 95 MiB.
///
/// Parts and a `<filename>.shards.json` manifest are written to `shards_directory`.
/// The source is streamed using a fixed-size buffer; artifacts at or below the limit
/// return `Ok(None)` and do not create the destination directory.
///
/// # Errors
/// Returns file I/O, invalid-source/filename, source-change, or manifest errors.
/// Files created by this call are removed on failure; pre-existing files are never clobbered.
pub fn shard_file(
    source_path: impl AsRef<Path>,
    shards_directory: impl AsRef<Path>,
) -> Result<Option<ShardManifest>, CasError> {
    let source_path = source_path.as_ref();
    let mut source = File::open(source_path)?;
    let metadata = source.metadata()?;
    if !metadata.is_file() {
        return Err(CasError::InvalidSource(source_path.to_path_buf()));
    }
    let original_size_bytes = metadata.len();
    if original_size_bytes <= SHARD_SIZE_BYTES {
        return Ok(None);
    }

    let original_filename = source_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| CasError::InvalidFilename(source_path.display().to_string()))?
        .to_owned();
    validate_filename(&original_filename)?;

    let shards_directory = shards_directory.as_ref();
    fs::create_dir_all(shards_directory)?;
    let mut created_files = Vec::new();
    let result = write_shard_set(
        ShardWriteContext {
            source: &mut source,
            source_path,
            original_size_bytes,
            total_read: 0,
            original_hasher: Sha256::new(),
            created_files: &mut created_files,
        },
        shards_directory,
        original_filename,
    );

    if result.is_err() {
        for path in created_files.into_iter().rev() {
            let _ = fs::remove_file(path);
        }
    }
    result.map(Some)
}

struct ShardWriteContext<'a> {
    source: &'a mut File,
    source_path: &'a Path,
    original_size_bytes: u64,
    total_read: u64,
    original_hasher: Sha256,
    created_files: &'a mut Vec<PathBuf>,
}

fn write_shard_set(
    mut context: ShardWriteContext<'_>,
    shards_directory: &Path,
    original_filename: String,
) -> Result<ShardManifest, CasError> {
    let original_size_bytes = context.original_size_bytes;
    let count = chunk_count(original_size_bytes, SHARD_SIZE_BYTES);
    let mut chunks = Vec::new();

    for index in 0..count {
        let chunk_size = (original_size_bytes - context.total_read).min(SHARD_SIZE_BYTES);
        let filename = part_filename(&original_filename, index, count);
        chunks.push(write_shard_part(
            &mut context,
            shards_directory,
            index,
            filename,
            chunk_size,
        )?);
    }

    verify_source_unchanged(context.source, context.source_path, original_size_bytes)?;
    let manifest = ShardManifest {
        schema_version: SHARD_MANIFEST_SCHEMA_VERSION,
        original_filename,
        original_size_bytes,
        original_sha256: Sha256Digest::from_hash_output(context.original_hasher.finalize()),
        chunk_size_bytes: SHARD_SIZE_BYTES,
        chunks,
    };
    manifest.validate()?;
    write_manifest(shards_directory, &manifest, context.created_files)?;
    Ok(manifest)
}

fn write_shard_part(
    context: &mut ShardWriteContext<'_>,
    shards_directory: &Path,
    index: u64,
    filename: String,
    chunk_size: u64,
) -> Result<ShardPart, CasError> {
    let path = shards_directory.join(&filename);
    let mut part_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    context.created_files.push(path);

    let mut part_hasher = Sha256::new();
    let mut part_read = 0_u64;
    let mut buffer = vec![0_u8; IO_BUFFER_SIZE].into_boxed_slice();
    while part_read < chunk_size {
        let read_limit = bounded_read_length(chunk_size - part_read, buffer.len())?;
        let read = context.source.read(&mut buffer[..read_limit])?;
        if read == 0 {
            return Err(CasError::SourceChanged {
                path: context.source_path.to_path_buf(),
                expected: context.original_size_bytes,
                actual: context.total_read,
            });
        }
        part_file.write_all(&buffer[..read])?;
        part_hasher.update(&buffer[..read]);
        context.original_hasher.update(&buffer[..read]);
        part_read = add_read_count(part_read, read)?;
        context.total_read = add_read_count(context.total_read, read)?;
    }
    part_file.flush()?;
    part_file.sync_all()?;

    Ok(ShardPart {
        index,
        part_filename: filename,
        size_bytes: part_read,
        sha256: Sha256Digest::from_hash_output(part_hasher.finalize()),
    })
}

fn verify_source_unchanged(
    source: &mut File,
    source_path: &Path,
    expected_size: u64,
) -> Result<(), CasError> {
    let mut extra_byte = [0_u8; 1];
    if source.read(&mut extra_byte)? != 0 {
        return Err(CasError::SourceChanged {
            path: source_path.to_path_buf(),
            expected: expected_size,
            actual: expected_size.saturating_add(1),
        });
    }
    let actual_size = source.metadata()?.len();
    if actual_size != expected_size {
        return Err(CasError::SourceChanged {
            path: source_path.to_path_buf(),
            expected: expected_size,
            actual: actual_size,
        });
    }
    Ok(())
}

fn write_manifest(
    shards_directory: &Path,
    manifest: &ShardManifest,
    created_files: &mut Vec<PathBuf>,
) -> Result<(), CasError> {
    let path = shards_directory.join(manifest.manifest_filename());
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    created_files.push(path);
    serde_json::to_writer_pretty(&mut file, manifest)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    Ok(())
}

/// Reassembles a published artifact from its parts into `destination`.
///
/// `shard_file` splits, `verify_shards` checks, and this joins: the consumer's half of
/// the format. Every part is verified against the manifest while it is copied, and the
/// finished file is hashed again, so a part that changed after verification cannot
/// produce a plausible-looking artifact.
///
/// The bytes are streamed, so reassembling an artifact larger than the shard ceiling does
/// not buffer it in memory.
///
/// # Errors
/// Returns I/O, invalid-manifest, size/digest mismatch, or checked-count errors. A failure
/// removes `destination`, so a partial artifact is never left where a caller might use it.
pub fn reassemble(
    shards_directory: impl AsRef<Path>,
    manifest: &ShardManifest,
    destination: impl AsRef<Path>,
) -> Result<(), CasError> {
    manifest.validate()?;
    let shards_directory = shards_directory.as_ref();
    let destination = destination.as_ref();
    let mut output = File::create(destination)?;
    let mut original_hasher = Sha256::new();
    let mut total_size = 0_u64;

    for part in &manifest.chunks {
        let path = shards_directory.join(&part.part_filename);
        let mut file = File::open(&path)?;
        let mut part_hasher = Sha256::new();
        let mut read_total = 0_u64;
        let read_limit = part.size_bytes.saturating_add(1);
        let mut buffer = vec![0_u8; IO_BUFFER_SIZE].into_boxed_slice();
        while read_total < read_limit {
            let length = bounded_read_length(read_limit - read_total, buffer.len())?;
            let read = file.read(&mut buffer[..length])?;
            if read == 0 {
                break;
            }
            part_hasher.update(&buffer[..read]);
            original_hasher.update(&buffer[..read]);
            output.write_all(&buffer[..read])?;
            read_total = add_read_count(read_total, read)?;
        }
        if read_total != part.size_bytes {
            drop(output);
            let _ = fs::remove_file(destination);
            return Err(CasError::SizeMismatch {
                artifact: part.part_filename.clone(),
                expected: part.size_bytes,
                actual: read_total,
            });
        }
        let actual_part_digest = Sha256Digest::from_hash_output(part_hasher.finalize());
        if actual_part_digest != part.sha256 {
            drop(output);
            let _ = fs::remove_file(destination);
            return Err(CasError::DigestMismatch {
                artifact: part.part_filename.clone(),
                expected: part.sha256.clone(),
                actual: actual_part_digest,
            });
        }
        total_size = total_size.checked_add(read_total).ok_or_else(|| {
            CasError::InvalidManifest("sum of reassembled part sizes overflows u64".into())
        })?;
    }
    output.flush()?;
    output.sync_all()?;
    drop(output);

    if total_size != manifest.original_size_bytes {
        let _ = fs::remove_file(destination);
        return Err(CasError::SizeMismatch {
            artifact: manifest.original_filename.clone(),
            expected: manifest.original_size_bytes,
            actual: total_size,
        });
    }
    let actual_original_digest = Sha256Digest::from_hash_output(original_hasher.finalize());
    if actual_original_digest != manifest.original_sha256 {
        let _ = fs::remove_file(destination);
        return Err(CasError::DigestMismatch {
            artifact: manifest.original_filename.clone(),
            expected: manifest.original_sha256.clone(),
            actual: actual_original_digest,
        });
    }
    Ok(())
}

/// Reads and validates a shard manifest from JSON.
///
/// # Errors
/// Returns I/O, malformed-JSON, or manifest validation errors.
pub fn read_shard_manifest(path: impl AsRef<Path>) -> Result<ShardManifest, CasError> {
    let file = File::open(path)?;
    let manifest: ShardManifest = serde_json::from_reader(BufReader::new(file))?;
    manifest.validate()?;
    Ok(manifest)
}

/// Whether a payload directory holds these bytes, as one blob or as a complete shard set.
///
/// A payload larger than one Git blob is stored as parts plus a manifest, so a consumer that
/// only knows how to read a whole blob reports a correctly stored artifact as absent. That
/// is what made a published generation look incomplete to an audit: `rust-1.100.0` was split
/// into three parts and every other artifact — 471 of 472 — verified fine.
///
/// The whole-blob form is tried first, because that is what every payload below the ceiling
/// looks like and it must keep working exactly as before. A shard set is verified with
/// [`verify_shards`], which streams every part and checks the digest of their ordered
/// concatenation, so a truncated or reordered set is a failure rather than a pass.
///
/// # Errors
/// Returns I/O or integrity errors for a payload that is present but wrong. A payload that is
/// absent in both forms is `Ok(false)`.
pub fn verified_payload(directory: &Path, digest: &Sha256Digest) -> Result<bool, CasError> {
    let blob = directory.join(digest.sharded_path());
    match crate::digest_file(&blob) {
        Ok(actual) if &actual == digest => return Ok(true),
        Ok(actual) => {
            return Err(CasError::DigestMismatch {
                artifact: blob.display().to_string(),
                expected: digest.clone(),
                actual,
            })
        }
        Err(CasError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    // The parts and their manifest sit beside the whole blob's path, in the same sharded
    // directory: the payload basename is the digest, so the shard set is the digest plus a
    // suffix rather than a tree of its own.
    let shards = blob
        .parent()
        .ok_or_else(|| CasError::InvalidSource(blob.clone()))?;
    let manifest_path = shards.join(format!("{}{}", digest.as_str(), SHARD_MANIFEST_SUFFIX));
    match read_shard_manifest(&manifest_path) {
        Ok(manifest) => {
            if manifest.original_sha256 != *digest {
                return Err(CasError::InvalidManifest(format!(
                    "shard manifest for {} describes {}",
                    digest.as_str(),
                    manifest.original_sha256.as_str()
                )));
            }
            verify_shards(shards, &manifest).map(|()| true)
        }
        Err(CasError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// The manifest suffix for a payload stored as a shard set.
pub const SHARD_MANIFEST_SUFFIX: &str = ".shards.json";

/// Verifies every part and the digest of their ordered concatenation.
///
/// Consumers can reassemble the payload with POSIX `cat` over the part filenames
/// in the manifest; this function checks the same ordered byte stream without
/// buffering the complete artifact in memory.
///
/// # Errors
/// Returns I/O, invalid-manifest, size/digest mismatch, or checked-count errors.
pub fn verify_shards(
    shards_directory: impl AsRef<Path>,
    manifest: &ShardManifest,
) -> Result<(), CasError> {
    manifest.validate()?;
    let shards_directory = shards_directory.as_ref();
    let mut original_hasher = Sha256::new();
    let mut total_size = 0_u64;

    for part in &manifest.chunks {
        let path = shards_directory.join(&part.part_filename);
        // Name the part. A bare I/O error says only "No such file or directory", which does
        // not say whether a part, the manifest, or a whole generation is missing.
        let mut file = File::open(&path).map_err(|error| {
            CasError::Io(io::Error::new(
                error.kind(),
                format!("{}: {error}", path.display()),
            ))
        })?;
        let actual_file_size = file.metadata()?.len();
        if actual_file_size != part.size_bytes {
            return Err(CasError::SizeMismatch {
                artifact: part.part_filename.clone(),
                expected: part.size_bytes,
                actual: actual_file_size,
            });
        }
        let (actual_size, actual_digest) =
            hash_part(&mut file, part.size_bytes, &mut original_hasher)?;
        if actual_size != part.size_bytes {
            return Err(CasError::SizeMismatch {
                artifact: part.part_filename.clone(),
                expected: part.size_bytes,
                actual: actual_size,
            });
        }
        if actual_digest != part.sha256 {
            return Err(CasError::DigestMismatch {
                artifact: part.part_filename.clone(),
                expected: part.sha256.clone(),
                actual: actual_digest,
            });
        }
        total_size = total_size.checked_add(actual_size).ok_or_else(|| {
            CasError::InvalidManifest("sum of verified part sizes overflows u64".into())
        })?;
    }

    if total_size != manifest.original_size_bytes {
        return Err(CasError::SizeMismatch {
            artifact: manifest.original_filename.clone(),
            expected: manifest.original_size_bytes,
            actual: total_size,
        });
    }
    let actual_original_digest = Sha256Digest::from_hash_output(original_hasher.finalize());
    if actual_original_digest != manifest.original_sha256 {
        return Err(CasError::DigestMismatch {
            artifact: manifest.original_filename.clone(),
            expected: manifest.original_sha256.clone(),
            actual: actual_original_digest,
        });
    }
    Ok(())
}

fn hash_part<R: Read>(
    reader: &mut R,
    expected_size: u64,
    original_hasher: &mut Sha256,
) -> Result<(u64, Sha256Digest), CasError> {
    let mut part_hasher = Sha256::new();
    let mut size = 0_u64;
    let read_limit = expected_size.saturating_add(1);
    let mut buffer = vec![0_u8; IO_BUFFER_SIZE].into_boxed_slice();
    while size < read_limit {
        let length = bounded_read_length(read_limit - size, buffer.len())?;
        let read = reader.read(&mut buffer[..length])?;
        if read == 0 {
            break;
        }
        part_hasher.update(&buffer[..read]);
        original_hasher.update(&buffer[..read]);
        size = add_read_count(size, read)?;
    }
    Ok((size, Sha256Digest::from_hash_output(part_hasher.finalize())))
}

fn bounded_read_length(remaining: u64, capacity: usize) -> Result<usize, CasError> {
    let capacity = u64::try_from(capacity)
        .map_err(|_| CasError::InvalidManifest("I/O buffer capacity exceeds u64".into()))?;
    usize::try_from(remaining.min(capacity)).map_err(|_| {
        CasError::InvalidManifest("bounded read length exceeds the target address space".into())
    })
}

fn add_read_count(total: u64, read: usize) -> Result<u64, CasError> {
    let read = u64::try_from(read)
        .map_err(|_| CasError::InvalidManifest("read count exceeds u64".into()))?;
    total
        .checked_add(read)
        .ok_or_else(|| CasError::InvalidManifest("read byte count overflows u64".into()))
}

fn chunk_count(total_size: u64, chunk_size: u64) -> u64 {
    total_size.div_ceil(chunk_size)
}

fn part_filename(original_filename: &str, index: u64, part_count: u64) -> String {
    let width = part_count.saturating_sub(1).to_string().len().max(3);
    format!("{original_filename}.part{:0width$}", index, width = width)
}

fn validate_filename(filename: &str) -> Result<(), CasError> {
    if filename.is_empty()
        || filename == "."
        || filename == ".."
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains('\0')
    {
        return Err(CasError::InvalidFilename(filename.to_owned()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// A real sharded payload, built by the same function production uses.
    ///
    /// The ceiling is 95 MiB and a manifest is only valid above it, so a meaningful fixture
    /// has to be that big. It is built once per test rather than committed, and the payload
    /// is one byte over the chunk size so there are exactly two parts.
    fn sharded_payload() -> (tempfile::TempDir, Sha256Digest) {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mut bytes = vec![0_u8; usize::try_from(SHARD_SIZE_BYTES).expect("fits in memory")];
        bytes.push(b'!');
        let digest = Sha256Digest::from_bytes(&bytes);
        // A CAS tree names a payload by its digest, and the shard set inherits that name, so
        // the source is written as `<digest>` rather than as a filename a human chose. That is
        // the layout `verified_payload` reads, and the one a published generation has.
        let source = directory.path().join(digest.as_str());
        std::fs::write(&source, &bytes).expect("write the payload");
        // The parts and their manifest go in the payload's own sharded directory, beside
        // where the whole blob would be: that is the layout a published CAS tree has.
        let shards = directory
            .path()
            .join(digest.sharded_path())
            .parent()
            .expect("sharded path has a parent")
            .to_path_buf();
        std::fs::create_dir_all(&shards).expect("create the shard directory");
        shard_file(&source, &shards)
            .expect("sharding succeeds")
            .expect("a payload above the ceiling is sharded");
        (directory, digest)
    }

    /// The directory a payload's shard set lives in.
    fn shard_directory(directory: &tempfile::TempDir, digest: &Sha256Digest) -> std::path::PathBuf {
        directory
            .path()
            .join(digest.sharded_path())
            .parent()
            .expect("sharded path has a parent")
            .to_path_buf()
    }

    /// A payload stored as parts is present, not missing — and a damaged set is not.
    ///
    /// This is the defect the audit hit: `rust-1.100.0` was published correctly as three
    /// parts and every whole-blob lookup reported it absent, so a healthy generation failed
    /// its own guard. The negative cases share one fixture because a shard set has to exceed
    /// the 95 MiB ceiling to exist at all, and building it once per assertion would spend
    /// hundreds of megabytes to prove the same reading.
    #[test]
    fn a_shard_set_is_present_only_when_it_is_complete_and_intact() {
        let (directory, digest) = sharded_payload();
        let root = directory.path();
        let shards = shard_directory(&directory, &digest);
        assert!(
            !root.join(digest.sharded_path()).exists(),
            "the fixture is a shard set, not a whole blob"
        );
        assert!(
            verified_payload(root, &digest).expect("a complete set verifies"),
            "a payload stored as parts is present"
        );

        // A missing part is named, so an operator knows which one to restore.
        let second = shards.join(format!("{}.part001", digest.as_str()));
        std::fs::rename(&second, root.join("part001.offline")).expect("set the part aside");
        let error = verified_payload(root, &digest).expect_err("an incomplete set is refused");
        assert!(error.to_string().contains("part001"), "{error}");
        std::fs::rename(root.join("part001.offline"), &second).expect("restore the part");
        assert!(verified_payload(root, &digest).expect("the restored set verifies again"));

        // A truncated part is a failure, never a pass.
        let first = shards.join(format!("{}.part000", digest.as_str()));
        let length = std::fs::metadata(&first).expect("part metadata").len();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&first)
            .expect("open the part")
            .set_len(length / 2)
            .expect("truncate the part");
        let error = verified_payload(root, &digest).expect_err("a short part is refused");
        assert!(error.to_string().contains("part000"), "{error}");
    }

    /// Absence in both forms is absence, not an error.
    #[test]
    fn a_payload_that_was_never_stored_is_reported_missing() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let digest = Sha256Digest::from_bytes(b"never stored");
        assert!(!verified_payload(directory.path(), &digest).expect("absent"));
    }

    /// A whole blob keeps working, because every payload below the ceiling looks like that.
    #[test]
    fn a_whole_blob_still_counts_as_a_present_payload() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let digest = Sha256Digest::from_bytes(b"a small payload");
        let path = directory.path().join(digest.sharded_path());
        std::fs::create_dir_all(path.parent().expect("sharded path has a parent"))
            .expect("create the tree");
        std::fs::write(&path, b"a small payload").expect("write the blob");
        assert!(verified_payload(directory.path(), &digest).expect("verified"));
    }

    #[test]
    fn read_lengths_and_counters_do_not_narrow_large_sizes() {
        for remaining in [0, 1, 65535, 65536, 65537, u64::from(u32::MAX), u64::MAX] {
            assert_eq!(
                bounded_read_length(remaining, IO_BUFFER_SIZE).unwrap(),
                usize::try_from(remaining.min(65536)).unwrap()
            );
        }
        assert_eq!(bounded_read_length(u64::MAX, 0).unwrap(), 0);
        assert_eq!(
            bounded_read_length(u64::MAX, usize::MAX).unwrap(),
            usize::MAX
        );
        assert_eq!(add_read_count(u64::MAX - 1, 1).unwrap(), u64::MAX);
        assert!(matches!(
            add_read_count(u64::MAX, 1),
            Err(CasError::InvalidManifest(_))
        ));
        assert_eq!(
            chunk_count(u64::MAX, SHARD_SIZE_BYTES),
            u64::MAX / SHARD_SIZE_BYTES + 1
        );
        for size in [SHARD_SIZE_BYTES - 1, SHARD_SIZE_BYTES, SHARD_SIZE_BYTES + 1] {
            assert_eq!(
                chunk_count(size, SHARD_SIZE_BYTES),
                if size > SHARD_SIZE_BYTES { 2 } else { 1 }
            );
        }
    }

    #[test]
    fn heap_buffer_streaming_preserves_exact_bytes_around_buffer_boundary() {
        for size in [
            0,
            1,
            IO_BUFFER_SIZE - 1,
            IO_BUFFER_SIZE,
            IO_BUFFER_SIZE + 1,
            IO_BUFFER_SIZE * 2 + 1,
        ] {
            let temp = tempfile::tempdir().unwrap();
            let source_path = temp.path().join("source");
            let bytes = vec![0xAB; size];
            fs::write(&source_path, &bytes).unwrap();
            let mut source = File::open(&source_path).unwrap();
            let mut created = Vec::new();
            let size = u64::try_from(size).unwrap();
            let mut context = ShardWriteContext {
                source: &mut source,
                source_path: &source_path,
                original_size_bytes: size,
                total_read: 0,
                original_hasher: Sha256::new(),
                created_files: &mut created,
            };
            let part =
                write_shard_part(&mut context, temp.path(), 0, "part000".into(), size).unwrap();
            assert_eq!(part.size_bytes, size);
            assert_eq!(part.sha256, Sha256Digest::from_bytes(&bytes));
            assert_eq!(context.total_read, size);
            assert_eq!(fs::read(temp.path().join("part000")).unwrap(), bytes);
            assert_eq!(
                hash_part(&mut Cursor::new(&bytes), size, &mut Sha256::new()).unwrap(),
                (size, part.sha256)
            );
        }
    }

    #[test]
    fn verifier_detects_short_and_extra_data_at_the_read_boundary() {
        let bytes = vec![7; IO_BUFFER_SIZE + 1];
        let expected = u64::try_from(IO_BUFFER_SIZE).unwrap();
        assert_eq!(
            hash_part(&mut Cursor::new(&bytes), expected, &mut Sha256::new())
                .unwrap()
                .0,
            expected + 1
        );
        assert_eq!(
            hash_part(
                &mut Cursor::new(&bytes[..IO_BUFFER_SIZE - 1]),
                expected,
                &mut Sha256::new()
            )
            .unwrap()
            .0,
            expected - 1
        );
        assert_eq!(
            hash_part(&mut Cursor::new([]), u64::MAX, &mut Sha256::new())
                .unwrap()
                .0,
            0
        );
    }
}
