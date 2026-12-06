//! The `isolock/vN` storage reference grammar, shared by every reader and writer.
//!
//! Publication rejects anything that is not a storage generation, and the bootstrap
//! script a project generates must fetch the same reference a plan locked. Two copies
//! of that rule would drift, so it lives here and both sides call it.

/// Parses a storage reference and returns the generation it names.
///
/// Only `isolock/vN` is accepted, with `N` a positive decimal integer without a
/// leading zero. Code branches and tags are refused because publication would
/// otherwise overwrite history a consumer may have pinned.
///
/// # Errors
/// Returns a message naming the offending value when the reference is not a
/// storage generation or its number is out of range.
pub fn storage_generation(reference: &str) -> Result<u64, String> {
    let generation = reference.strip_prefix("isolock/v").unwrap_or_default();
    if generation.starts_with('0')
        || generation.is_empty()
        || !generation.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(
            "publication requires a storage reference isolock/vN; code branches and tags are forbidden"
                .into(),
        );
    }
    generation
        .parse()
        .map_err(|_| "storage generation exceeds the supported integer range".into())
}

/// The platform this host can materialize, if it is a supported target.
///
/// One mapping, used by the CLI context and the materializer. A second copy would
/// drift, which is how the bootstrap template came to hardcode its generation.
#[must_use]
pub fn host_platform() -> Option<String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("linux-64".into()),
        ("linux", "aarch64") => Some("linux-aarch64".into()),
        ("macos", "x86_64") => Some("osx-64".into()),
        ("macos", "aarch64") => Some("osx-arm64".into()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_a_positive_generation() {
        assert_eq!(storage_generation("isolock/v1"), Ok(1));
        assert_eq!(storage_generation("isolock/v42"), Ok(42));
    }

    #[test]
    fn rejects_code_branches_tags_and_non_generations() {
        for reference in ["", "main", "v1", "isolock/v", "isolock/v0", "isolock/v01"] {
            assert!(
                storage_generation(reference).is_err(),
                "{reference} must be rejected"
            );
        }
    }

    #[test]
    fn rejects_a_generation_that_overflows() {
        assert!(storage_generation("isolock/v18446744073709551616").is_err());
    }
}
