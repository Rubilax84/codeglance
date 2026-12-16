//! What an embedder needs to know of a model besides its weights and
//! tokenizer: the name of its vector space, the length of a vector and how
//! a question is worded for it. `scripts/coreml/convert.py` writes it beside
//! the package as `<name>.json`; a package without one is CodeRankEmbed,
//! the model `codeglance model` installs.

use crate::regular_file::{Capped, Links, read_capped};
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const EXTENSION: &str = ".json";
/// The suffix of a package, replaced by `EXTENSION`; a name without it
/// keeps every dot it has (`qwen3-0.6b` -> `qwen3-0.6b.json`).
const PACKAGE_EXTENSION: &str = ".mlpackage";
/// The most a description is read: three short fields take well under a
/// kilobyte, so anything past this is not one.
const MAX_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Description {
    /// Names the vector space: model and revision, part of every cache key.
    pub id: String,
    pub dims: usize,
    /// Put before a question; code is embedded as it is.
    pub query_prefix: String,
}

impl Description {
    pub fn coderankembed() -> Description {
        Description {
            id: "coderankembed-3c4b608".into(),
            dims: 768,
            query_prefix: "Represent this query for searching relevant code: ".into(),
        }
    }

    /// The description beside `package`, CodeRankEmbed's when there is
    /// none; one that cannot be read or parsed is an error, never a
    /// fallback, so vectors of two models never share a cache key.
    /// Only a regular file of at most `MAX_BYTES` is read: a FIFO there
    /// would hang serve, search and doctor, a link to `/dev/zero` would
    /// fill memory.
    pub fn of(package: &Path) -> Result<Description> {
        let path = path_beside(package);
        let bytes = match read_capped(&path, MAX_BYTES, Links::Follow) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(Description::coderankembed());
            }
            Ok(Capped::Bytes(bytes)) => bytes,
            Ok(Capped::Larger(length)) => bail!(
                "reading {}: {length} bytes, past the {MAX_BYTES} a model description may take",
                path.display()
            ),
            Err(error) => {
                return Err(error).with_context(|| format!("reading {}", path.display()));
            }
        };
        let description: Description = serde_json::from_slice(&bytes)
            .with_context(|| format!("{} is not a model description", path.display()))?;
        anyhow::ensure!(
            description.dims > 0 && !description.id.is_empty(),
            "{} names no model or no dimensions",
            path.display()
        );
        Ok(description)
    }
}

/// `<name>.json` beside `package`: its file name without `.mlpackage`, and
/// whole when it has another or none, so no dot of a model's own name is
/// taken for an extension.
fn path_beside(package: &Path) -> PathBuf {
    let name = package.file_name().unwrap_or_default().to_string_lossy();
    let stem = name.strip_suffix(PACKAGE_EXTENSION).unwrap_or(&name);
    package.with_file_name(format!("{stem}{EXTENSION}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn package_with(description: Option<&str>) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let package = dir.path().join("m.mlpackage");
        fs::create_dir(&package).unwrap();
        if let Some(text) = description {
            fs::write(dir.path().join("m.json"), text).unwrap();
        }
        (dir, package)
    }

    #[test]
    fn a_package_without_a_description_is_coderankembed() {
        let (_dir, package) = package_with(None);
        assert_eq!(
            Description::of(&package).unwrap(),
            Description::coderankembed()
        );
    }

    #[test]
    fn the_description_beside_the_package_is_read() {
        let (_dir, package) = package_with(Some(
            r#"{"id": "qwen3-x", "dims": 1024, "query_prefix": "Instruct: find\nQuery:"}"#,
        ));
        assert_eq!(
            Description::of(&package).unwrap(),
            Description {
                id: "qwen3-x".into(),
                dims: 1024,
                query_prefix: "Instruct: find\nQuery:".into(),
            }
        );
    }

    #[test]
    fn a_broken_description_is_an_error_not_coderankembed() {
        for text in [
            "not json",
            r#"{"id": "x", "dims": 1024}"#,
            r#"{"id": "x", "dims": 1024, "query_prefix": "", "pooling": "cls"}"#,
            r#"{"id": "", "dims": 1024, "query_prefix": ""}"#,
            r#"{"id": "x", "dims": 0, "query_prefix": ""}"#,
        ] {
            let (_dir, package) = package_with(Some(text));
            assert!(Description::of(&package).is_err(), "{text}");
        }
    }

    #[test]
    fn an_unreadable_description_is_an_error() {
        let (dir, package) = package_with(None);
        fs::create_dir(dir.path().join("m.json")).unwrap();
        let error = Description::of(&package).unwrap_err();
        assert!(format!("{error:#}").starts_with("reading "), "{error:#}");
    }

    #[test]
    fn a_dotted_package_name_without_an_extension_keeps_its_dots() {
        let dir = tempfile::tempdir().unwrap();
        let package = dir.path().join("qwen3-0.6b");
        fs::create_dir(&package).unwrap();
        fs::write(
            dir.path().join("qwen3-0.6b.json"),
            r#"{"id": "qwen3-0.6b", "dims": 1024, "query_prefix": "Q: "}"#,
        )
        .unwrap();
        assert_eq!(Description::of(&package).unwrap().id, "qwen3-0.6b");
        assert_eq!(path_beside(&package), dir.path().join("qwen3-0.6b.json"));
    }

    #[test]
    fn the_description_path_drops_only_the_package_extension() {
        let dir = Path::new("/models");
        assert_eq!(
            path_beside(&dir.join("qwen3-0.6b.mlpackage")),
            dir.join("qwen3-0.6b.json")
        );
        assert_eq!(path_beside(&dir.join("m.mlpackage")), dir.join("m.json"));
        assert_eq!(path_beside(&dir.join("m.other")), dir.join("m.other.json"));
    }

    #[test]
    fn a_description_past_the_cap_is_an_error_not_read() {
        let too_long = format!(
            r#"{{"id": "x", "dims": 1, "query_prefix": "{}"}}"#,
            "q".repeat(MAX_BYTES as usize)
        );
        let (_dir, package) = package_with(Some(&too_long));
        let error = format!("{:#}", Description::of(&package).unwrap_err());
        assert!(error.contains("past the"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_fifo_description_is_a_clear_error_not_a_hang() {
        let (dir, package) = package_with(None);
        crate::regular_file::tests::fifo(dir.path(), "m.json");
        let error = within_bound_error(package);
        assert!(error.starts_with("reading "), "{error}");
        assert!(error.contains("not a regular file"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_an_endless_device_is_an_error_not_read() {
        let (dir, package) = package_with(None);
        std::os::unix::fs::symlink("/dev/zero", dir.path().join("m.json")).unwrap();
        let error = within_bound_error(package);
        assert!(error.contains("not a regular file"), "{error}");
    }

    #[cfg(unix)]
    fn within_bound_error(package: PathBuf) -> String {
        crate::regular_file::tests::within_bound(move || {
            format!("{:#}", Description::of(&package).unwrap_err())
        })
    }
}
