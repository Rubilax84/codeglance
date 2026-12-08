//! `grammars.json`, compiled in: the grammars codeglance may load, and for
//! each platform the one library it trusts, by its SHA-256.
//! `scripts/build-grammars.sh` builds a library and writes its sum here.

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::collections::BTreeMap;

const BUILTIN: &str = include_str!("../../grammars.json");

/// The platform this binary was built for, as the manifest names it; `None`
/// where no grammar is ever built.
pub const PLATFORM: Option<&str> = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some("aarch64-apple-darwin")
} else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
    Some("x86_64-apple-darwin")
} else if cfg!(all(
    target_os = "linux",
    target_env = "gnu",
    target_arch = "x86_64"
)) {
    Some("x86_64-unknown-linux-gnu")
} else if cfg!(all(
    target_os = "linux",
    target_env = "gnu",
    target_arch = "aarch64"
)) {
    Some("aarch64-unknown-linux-gnu")
} else {
    None
};

/// What a shared library ends in here.
pub const LIBRARY_EXTENSION: &str = if cfg!(target_os = "macos") {
    "dylib"
} else {
    "so"
};

const SHA256_HEX_LEN: usize = 64;
const HTTPS: &str = "https://";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub grammars: Vec<Entry>,
}

/// One language whose grammar is a shared library.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// Its id: `codeglance grammar add <language>`, the file's name and
    /// `Outline::parsed_as`. Lowercase letters and digits only.
    pub language: String,
    /// As a person writes it: `C#`.
    pub name: String,
    /// The crate whose `parser.c` (and `scanner.c`) the library is built from.
    pub source: String,
    pub version: String,
    /// The C function that returns the grammar.
    pub symbol: String,
    /// The tree-sitter ABI its parser was generated for.
    pub abi: u32,
    /// Without the dot.
    pub extensions: Vec<String>,
    pub platforms: BTreeMap<String, Build>,
}

/// A library built for one platform; without a sum it is not built yet.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    pub url: String,
    #[serde(default)]
    pub sha256: Option<String>,
}

impl Manifest {
    /// The manifest compiled into this binary.
    pub fn builtin() -> Manifest {
        Manifest::parse(BUILTIN).expect("grammars.json is checked by the tests")
    }

    /// Every entry checked: a name that could leave the grammar folder, a
    /// symbol that is no C name, a download that is not HTTPS or a sum
    /// that is not 64 hex digits refuses the whole manifest.
    pub fn parse(json: &str) -> Result<Manifest> {
        let manifest: Manifest = serde_json::from_str(json).context("grammars.json")?;
        for entry in &manifest.grammars {
            entry
                .check()
                .with_context(|| format!("grammars.json: `{}`", entry.language))?;
        }
        Ok(manifest)
    }

    pub fn entry(&self, language: &str) -> Option<&Entry> {
        self.grammars
            .iter()
            .find(|entry| entry.language == language)
    }
}

impl Entry {
    /// The library this platform trusts, when one was built for it.
    pub fn build(&self, platform: Option<&str>) -> Option<(&str, &str)> {
        let build = self.platforms.get(platform?)?;
        Some((build.url.as_str(), build.sha256.as_deref()?))
    }

    /// The installed library's name: by language and ABI, so a grammar
    /// generated for another ABI never takes its place.
    pub fn file_name(&self) -> String {
        format!(
            "tree-sitter-{}.abi{}.{LIBRARY_EXTENSION}",
            self.language, self.abi
        )
    }

    /// Whether `extension` (lowercase, no dot) is one of this language's.
    pub fn claims(&self, extension: &str) -> bool {
        self.extensions.iter().any(|own| own == extension)
    }

    fn check(&self) -> Result<()> {
        if self.language.is_empty()
            || !self
                .language
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        {
            bail!("a language is lowercase letters and digits");
        }
        if !is_c_name(&self.symbol) {
            bail!("`{}` is no C function name", self.symbol);
        }
        for (platform, build) in &self.platforms {
            if !build.url.starts_with(HTTPS) {
                bail!("{platform}: the library is downloaded over HTTPS only");
            }
            if let Some(sum) = &build.sha256
                && !(sum.len() == SHA256_HEX_LEN
                    && sum
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
            {
                bail!("{platform}: a sum is 64 lowercase hex digits");
            }
        }
        Ok(())
    }
}

fn is_c_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUM: &str = "5ee4436041cd51f720f557428006fa996d03369b309a79d9bad275514227ae41";

    fn one(language: &str, symbol: &str, url: &str, sum: Option<&str>) -> String {
        let sum = sum.map_or(String::new(), |s| format!(r#", "sha256": "{s}""#));
        format!(
            r#"{{"grammars": [{{"language": "{language}", "name": "X", "source": "tree-sitter-x",
            "version": "1.0.0", "symbol": "{symbol}", "abi": 15, "extensions": ["x"],
            "platforms": {{"aarch64-apple-darwin": {{"url": "{url}"{sum}}}}}}}]}}"#
        )
    }

    #[test]
    fn the_builtin_manifest_parses_and_names_csharp() {
        let manifest = Manifest::builtin();
        let csharp = manifest.entry("csharp").unwrap();
        assert_eq!(csharp.symbol, "tree_sitter_c_sharp");
        assert!(csharp.claims("cs") && !csharp.claims("css"));
        assert_eq!(csharp.platforms.len(), 4);
        assert!(csharp.file_name().starts_with("tree-sitter-csharp.abi15."));
    }

    #[test]
    fn a_platform_without_a_sum_or_absent_has_no_build() {
        let built = Manifest::parse(&one("x", "f", "https://h/x", Some(SUM))).unwrap();
        let entry = &built.grammars[0];
        assert_eq!(
            entry.build(Some("aarch64-apple-darwin")),
            Some(("https://h/x", SUM))
        );
        assert_eq!(entry.build(Some("x86_64-unknown-linux-gnu")), None);
        assert_eq!(entry.build(None), None);
        let unbuilt = Manifest::parse(&one("x", "f", "https://h/x", None)).unwrap();
        assert_eq!(
            unbuilt.grammars[0].build(Some("aarch64-apple-darwin")),
            None
        );
    }

    #[test]
    fn an_unsafe_entry_refuses_the_manifest() {
        let https = "https://h/x";
        for (json, why) in [
            (one("../x", "f", https, None), "a path in the language"),
            (one("X", "f", https, None), "uppercase language"),
            (one("", "f", https, None), "empty language"),
            (one("x", "f()", https, None), "symbol not a C name"),
            (one("x", "1f", https, None), "symbol starting with a digit"),
            (one("x", "f", "http://h/x", None), "plain HTTP"),
            (one("x", "f", https, Some("abc")), "short sum"),
            (
                one("x", "f", https, Some(&SUM.to_uppercase())),
                "uppercase sum",
            ),
        ] {
            assert!(Manifest::parse(&json).is_err(), "{why}");
        }
        assert!(Manifest::parse(r#"{"grammars": [], "extra": 1}"#).is_err());
        assert!(Manifest::parse(&one("x2", "_f", https, Some(SUM))).is_ok());
    }
}
