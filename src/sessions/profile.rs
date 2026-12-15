//! Which Claude Code profile (configuration folder) `stats` reads: the one
//! the agent in the folder would get, so the sessions counted are the ones
//! that ran there. `--config-dir` first, then `CLAUDE_CONFIG_DIR`, then the
//! profile envai starts in the folder, else `~/.claude`.

use super::project::config_dir_of;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Why a profile was picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Option,
    Variable,
    Envai,
    Default,
}

impl Source {
    /// What the `profile:` line says of it; nothing for the default.
    pub fn why(self) -> Option<&'static str> {
        match self {
            Source::Option => Some("from --config-dir"),
            Source::Variable => Some("from CLAUDE_CONFIG_DIR"),
            Source::Envai => Some("from envai"),
            Source::Default => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub dir: PathBuf,
    pub source: Source,
}

/// The profile `given` names, else the variable's `variable`, else what
/// `envai` answers, else the default one under `home`; `None` with none of
/// them. `envai` is asked only when the two before it give nothing.
pub fn pick(
    given: Option<&Path>,
    variable: Option<OsString>,
    envai: impl FnOnce() -> Option<PathBuf>,
    home: Option<PathBuf>,
) -> Option<Profile> {
    let found = |source| move |dir| Profile { dir, source };
    given
        .map(Path::to_path_buf)
        .map(found(Source::Option))
        .or_else(|| config_dir_of(variable, None).map(found(Source::Variable)))
        .or_else(|| envai().map(found(Source::Envai)))
        .or_else(|| config_dir_of(None, home).map(found(Source::Default)))
}

/// The other profiles in `home` but `picked`: its folders named `.claude*`
/// (as Claude Code's launchers name them, `.claude-work`), by name.
pub fn others(home: &Path, picked: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(home) else {
        return Vec::new();
    };
    let picked = std::fs::canonicalize(picked).unwrap_or_else(|_| picked.to_path_buf());
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .filter(|dir| crate::transcript::is_config_dir(dir))
        .filter(|dir| std::fs::canonicalize(dir).ok().as_deref() != Some(picked.as_path()))
        .collect();
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(path: &str) -> Option<PathBuf> {
        Some(PathBuf::from(path))
    }

    fn picked(given: Option<&str>, variable: Option<&str>, envai: Option<&str>) -> Option<Profile> {
        pick(
            given.map(Path::new),
            variable.map(OsString::from),
            || at(envai?),
            at("/home/me"),
        )
    }

    fn profile(dir: &str, source: Source) -> Option<Profile> {
        Some(Profile {
            dir: PathBuf::from(dir),
            source,
        })
    }

    #[test]
    fn the_option_wins_over_everything() {
        assert_eq!(
            picked(Some("/c/opt"), Some("/c/var"), Some("/c/envai")),
            profile("/c/opt", Source::Option)
        );
    }

    #[test]
    fn the_variable_wins_over_envai_and_the_default() {
        assert_eq!(
            picked(None, Some("/c/var"), Some("/c/envai")),
            profile("/c/var", Source::Variable)
        );
    }

    #[test]
    fn envai_s_answer_wins_over_the_default_and_an_empty_variable_is_none() {
        assert_eq!(
            picked(None, None, Some("/c/envai")),
            profile("/c/envai", Source::Envai)
        );
        assert_eq!(
            picked(None, Some(""), Some("/c/envai")),
            profile("/c/envai", Source::Envai)
        );
    }

    #[test]
    fn without_an_answer_the_default_under_home_and_without_home_none() {
        assert_eq!(
            picked(None, None, None),
            profile("/home/me/.claude", Source::Default)
        );
        assert_eq!(pick(None, None, || None, None), None);
    }

    #[test]
    fn envai_is_not_asked_when_a_profile_is_named() {
        let asked = std::cell::Cell::new(false);
        let ask = || {
            asked.set(true);
            None
        };
        pick(Some(Path::new("/c/opt")), None, ask, None);
        assert!(!asked.get());
        pick(None, Some(OsString::from("/c/var")), ask, None);
        assert!(!asked.get());
        pick(None, None, ask, None);
        assert!(asked.get());
    }

    #[test]
    fn only_the_default_says_nothing_of_why() {
        assert_eq!(Source::Default.why(), None);
        assert_eq!(Source::Envai.why(), Some("from envai"));
        assert_eq!(Source::Variable.why(), Some("from CLAUDE_CONFIG_DIR"));
        assert_eq!(Source::Option.why(), Some("from --config-dir"));
    }

    #[test]
    fn the_other_profiles_are_the_claude_folders_but_the_picked_one() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        for dir in [".claude", ".claude-work", ".claude-b", ".config", "claude"] {
            std::fs::create_dir(home.join(dir)).unwrap();
        }
        std::fs::write(home.join(".claude.json"), "{}").unwrap();
        assert_eq!(
            others(home, &home.join(".claude")),
            [home.join(".claude-b"), home.join(".claude-work")]
        );
        assert_eq!(
            others(&home.join("none"), &home.join(".claude")),
            Vec::<PathBuf>::new()
        );
    }
}
