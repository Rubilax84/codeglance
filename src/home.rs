//! The user's home directory, under which every cache, the board, the
//! orientation, the grammars and the model are kept. Only an absolute
//! `$HOME` is one: an empty or relative value would be read against the
//! current directory, usually a repository, and write the caches into it.

use std::ffi::OsString;
use std::path::PathBuf;

const HOME_ENV: &str = "HOME";

/// `$HOME` when it is set, non-empty and absolute; `None` otherwise, and
/// then nothing is kept.
pub fn home() -> Option<PathBuf> {
    usable(std::env::var_os(HOME_ENV))
}

/// `value` as a home directory, when it is an absolute path.
fn usable(value: Option<OsString>) -> Option<PathBuf> {
    value.map(PathBuf::from).filter(|path| path.is_absolute())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(value: &str) -> Option<PathBuf> {
        usable(Some(OsString::from(value)))
    }

    #[test]
    fn an_absolute_home_is_the_home() {
        assert_eq!(of("/home/someone"), Some(PathBuf::from("/home/someone")));
    }

    #[test]
    fn an_unset_empty_or_relative_home_is_none() {
        assert_eq!(usable(None), None);
        for value in ["", ".", "rel/home", "./home", "../home", "~"] {
            assert_eq!(of(value), None, "{value:?}");
        }
    }
}
