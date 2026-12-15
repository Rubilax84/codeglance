//! What an embedder needs to know of a model besides its weights and
//! tokenizer: the name of its vector space, the length of a vector and how
//! a question is worded for it. `scripts/coreml/convert.py` writes it beside
//! the package as `<name>.json`; a package without one is CodeRankEmbed,
//! the model `codeglance model` installs.

use anyhow::{Context, Result};
use serde::Deserialize;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

const EXTENSION: &str = "json";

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
    pub fn of(package: &Path) -> Result<Description> {
        let path = package.with_extension(EXTENSION);
        let text = match fs::read_to_string(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(Description::coderankembed());
            }
            read => read.with_context(|| format!("reading {}", path.display()))?,
        };
        let description: Description = serde_json::from_str(&text)
            .with_context(|| format!("{} is not a model description", path.display()))?;
        anyhow::ensure!(
            description.dims > 0 && !description.id.is_empty(),
            "{} names no model or no dimensions",
            path.display()
        );
        Ok(description)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
