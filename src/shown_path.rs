//! A path as the report shows it: under the home directory as `~/...`, so
//! a pasted report names no account, and every character that would act
//! on a terminal replaced.

use crate::shown::shown;
use std::path::Path;

const HOME_MARK: &str = "~";

/// `path`, `~/...` when it is under `home`.
pub fn shown_path(path: &Path, home: Option<&Path>) -> String {
    let under = home.and_then(|home| path.strip_prefix(home).ok());
    let text = match under {
        Some(rest) if rest.as_os_str().is_empty() => HOME_MARK.to_owned(),
        Some(rest) => format!("{HOME_MARK}/{}", rest.display()),
        None => path.display().to_string(),
    };
    shown(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_under_home_is_shown_from_the_tilde_and_others_as_they_are() {
        let home = Some(Path::new("/h/me"));
        assert_eq!(shown_path(Path::new("/h/me/.codex/x"), home), "~/.codex/x");
        assert_eq!(shown_path(Path::new("/h/me"), home), "~");
        assert_eq!(shown_path(Path::new("/h/meow/x"), home), "/h/meow/x");
        assert_eq!(shown_path(Path::new("/opt/x"), None), "/opt/x");
        assert!(!shown_path(Path::new("/a\u{1b}[2Jb"), None).contains('\u{1b}'));
    }
}
