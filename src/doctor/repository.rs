//! Which repository the server would answer about from here: found by
//! `Root::find`, the code `serve` itself starts with, and its projects
//! counted by `nx::discover`, what list_projects lists.

use super::shown_path::shown_path;
use super::{Check, Probe};
use crate::nx;
use crate::repo::Root;
use std::path::{Path, PathBuf};

const NAME: &str = "repository";
const START_IN_ONE: &str =
    "start the agent (or run this) inside a git repository, or in a folder of them";

pub struct RepositoryProbe {
    start: PathBuf,
    root: Option<Root>,
    home: Option<PathBuf>,
}

impl RepositoryProbe {
    /// `root` is what `Root::find(start)` found.
    pub fn new(start: &Path, root: Option<Root>, home: Option<PathBuf>) -> RepositoryProbe {
        RepositoryProbe {
            start: start.to_path_buf(),
            root,
            home,
        }
    }

    fn shown(&self, path: &Path) -> String {
        shown_path(path, self.home.as_deref())
    }
}

impl Probe for RepositoryProbe {
    fn check(&self) -> Check {
        let Some(root) = &self.root else {
            let detail = format!(
                "{} is not inside a git repository, and no directory right under it is one: \
                 every tool answers that it has nothing to look at",
                self.shown(&self.start)
            );
            return Check::fail(NAME, detail, START_IN_ONE);
        };
        let kind = match root {
            Root::Repository(_) => "git repository",
            Root::Folder(_) => "folder of repositories",
        };
        let at = format!("{} ({kind})", self.shown(root.dir()));
        match root.source().scan() {
            Ok(repo) => Check::ok(NAME, with_projects(at, nx::discover(&repo).len())),
            Err(error) => Check::warn(
                NAME,
                format!("{at}: its files could not be listed: {error:#}"),
                "check that `git ls-files` works there",
            ),
        }
    }
}

/// `at`, and the number of projects when it is a monorepo.
fn with_projects(at: String, projects: usize) -> String {
    match projects {
        0 => at,
        1 => format!("{at}, 1 project (list_projects)"),
        n => format!("{at}, {n} projects (list_projects)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doctor::State;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn probe(start: &Path) -> Check {
        RepositoryProbe::new(start, Root::find(start).ok(), None).check()
    }

    #[test]
    fn a_repository_is_named_with_its_projects_counted() {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q"]);
        let plain = probe(dir.path());
        assert_eq!(plain.state, State::Ok, "{plain:?}");
        assert!(
            plain.detail.ends_with("(git repository)"),
            "{}",
            plain.detail
        );
        for app in ["apps/a", "apps/b"] {
            std::fs::create_dir_all(dir.path().join(app)).unwrap();
            std::fs::write(dir.path().join(app).join("project.json"), "{}").unwrap();
        }
        git(dir.path(), &["add", "."]);
        let mono = probe(dir.path());
        assert!(
            mono.detail.ends_with(", 2 projects (list_projects)"),
            "{}",
            mono.detail
        );
    }

    #[test]
    fn a_folder_of_repositories_is_one_root() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("api")).unwrap();
        git(&dir.path().join("api"), &["init", "-q"]);
        let check = probe(dir.path());
        assert_eq!(check.state, State::Ok, "{check:?}");
        assert!(
            check.detail.contains("(folder of repositories)"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn no_repository_is_a_failure_that_says_where_to_start() {
        let dir = tempfile::tempdir().unwrap();
        let check = probe(dir.path());
        assert_eq!(check.state, State::Fail);
        assert_eq!(check.hint.as_deref(), Some(START_IN_ONE));
    }

    #[test]
    fn a_repository_whose_files_cannot_be_listed_is_a_warning() {
        let dir = tempfile::tempdir().unwrap();
        let gone = Root::Repository(dir.path().join("gone"));
        let check = RepositoryProbe::new(dir.path(), Some(gone), None).check();
        assert_eq!(check.state, State::Warn, "{check:?}");
        assert!(
            check.detail.contains(": its files could not be listed: "),
            "{}",
            check.detail
        );
    }

    #[test]
    fn one_project_is_said_in_the_singular() {
        assert_eq!(with_projects("r".into(), 0), "r");
        assert_eq!(with_projects("r".into(), 1), "r, 1 project (list_projects)");
    }
}
