//! Where Claude Code keeps the sessions of a project: one folder per
//! directory it was started in, under its configuration's `projects/`,
//! named after the directory's path with every character but a letter or
//! a digit made `-`; `stats` counts the latest of them.

use crate::transcript;
use anyhow::{Context, Result, bail, ensure};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Set by Claude Code's launchers to a configuration other than the
/// default one; its sessions are the ones to count.
pub const CONFIG_ENV: &str = "CLAUDE_CONFIG_DIR";
/// The configuration's folder under the home directory when no variable
/// moves it.
pub const DEFAULT_CONFIG: &str = ".claude";
const PROJECTS_DIR: &str = "projects";
const TRANSCRIPT_EXTENSION: &str = "jsonl";

/// `$CLAUDE_CONFIG_DIR`, else `$HOME/.claude` (an absolute `$HOME`); `None`
/// with neither.
pub fn config_dir() -> Option<PathBuf> {
    config_dir_of(std::env::var_os(CONFIG_ENV), crate::home::home())
}

/// `config_dir` for the variable's value `env` and the home directory `home`.
pub fn config_dir_of(env: Option<std::ffi::OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    match env.filter(|value| !value.is_empty()) {
        Some(config) => Some(PathBuf::from(config)),
        None => home.map(|home| home.join(DEFAULT_CONFIG)),
    }
}

/// The transcripts of the project Claude Code ran in at `dir`, or at the
/// nearest directory above it that has sessions (a shell that went into a
/// subfolder is still in the project), newest first, at most `limit`.
pub fn latest_transcripts(config: &Path, dir: &Path, limit: usize) -> Result<Vec<PathBuf>> {
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let projects = config.join(PROJECTS_DIR);
    for at in dir.ancestors() {
        let mut found = transcripts(&projects.join(slug(at)));
        if !found.is_empty() {
            found.sort_by_key(|(written, _)| std::cmp::Reverse(*written));
            return Ok(found
                .into_iter()
                .take(limit)
                .map(|(_, path)| path)
                .collect());
        }
    }
    bail!(
        "no Claude Code sessions for {} or a folder above it under {}: run it in a project's \
         folder, or pass --repo <dir> for another, or --config-dir <dir> for every project of \
         a configuration",
        dir.display(),
        projects.display()
    )
}

/// The transcripts of every project in `config` written since `since`,
/// newest first. Neither a project folder nor a transcript that is a link
/// is followed, so nothing outside `config` is read. The cost is one
/// listing per project folder and one stat per transcript; none is opened
/// here, and the caller opens only those in the window.
pub fn transcripts_since(config: &Path, since: SystemTime) -> Result<Vec<PathBuf>> {
    let config = std::fs::canonicalize(config)
        .ok()
        .filter(|dir| dir.is_dir())
        .with_context(|| format!("{} is not a directory", config.display()))?;
    ensure!(
        transcript::is_config_dir(&config),
        "{} is not a Claude Code configuration: its name starts with .claude",
        config.display()
    );
    let Ok(projects) = std::fs::read_dir(config.join(PROJECTS_DIR)) else {
        return Ok(Vec::new());
    };
    let mut found: Vec<(SystemTime, PathBuf)> = projects
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .flat_map(|entry| transcripts(&entry.path()))
        .filter(|(written, _)| *written >= since)
        .collect();
    found.sort_by_key(|(written, _)| std::cmp::Reverse(*written));
    Ok(found.into_iter().map(|(_, path)| path).collect())
}

/// `/Users/me/work/api` as `-Users-me-work-api`.
fn slug(dir: &Path) -> String {
    dir.to_string_lossy()
        .chars()
        .map(|c| match c.is_ascii_alphanumeric() {
            true => c,
            false => '-',
        })
        .collect()
}

/// The `.jsonl` files right in `folder` with when each was last written;
/// a session's own subfolder (its subagents) is not one.
pub fn transcripts(folder: &Path) -> Vec<(SystemTime, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext == TRANSCRIPT_EXTENSION)
        })
        .filter_map(|path| {
            let written = std::fs::metadata(&path).and_then(|meta| meta.modified());
            Some((written.ok()?, path))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::time::Duration;

    /// A configuration and a project directory, both real, canonical.
    struct Setup {
        _dir: tempfile::TempDir,
        config: PathBuf,
        project: PathBuf,
    }

    impl Setup {
        fn new() -> Setup {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().canonicalize().unwrap();
            let project = root.join("work/api");
            fs::create_dir_all(project.join("src/deep")).unwrap();
            Setup {
                config: root.join(".claude"),
                project,
                _dir: dir,
            }
        }

        fn sessions_of(&self, dir: &Path) -> PathBuf {
            let folder = self.config.join(PROJECTS_DIR).join(slug(dir));
            fs::create_dir_all(&folder).unwrap();
            folder
        }

        /// A transcript written `age` seconds ago.
        fn transcript(&self, dir: &Path, name: &str, age: u64) -> PathBuf {
            let path = self.sessions_of(dir).join(name);
            fs::write(&path, "{}\n").unwrap();
            let written = SystemTime::now() - Duration::from_secs(age);
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(written)
                .unwrap();
            path
        }

        fn latest(&self, dir: &Path, limit: usize) -> Result<Vec<String>> {
            Ok(latest_transcripts(&self.config, dir, limit)?
                .iter()
                .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
                .collect())
        }
    }

    #[test]
    fn the_project_s_transcripts_come_newest_first_up_to_the_limit() {
        let setup = Setup::new();
        let project = setup.project.clone();
        setup.transcript(&project, "old.jsonl", 300);
        setup.transcript(&project, "newest.jsonl", 10);
        setup.transcript(&project, "middle.jsonl", 100);
        let folder = setup.sessions_of(&project);
        fs::write(folder.join("notes.txt"), "not a transcript").unwrap();
        fs::create_dir_all(folder.join("folder.jsonl")).unwrap();
        std::os::unix::fs::symlink(folder.join("old.jsonl"), folder.join("link.jsonl")).unwrap();
        assert_eq!(
            setup.latest(&project, 10).unwrap(),
            ["newest.jsonl", "middle.jsonl", "old.jsonl"],
            "neither a folder, a link nor another extension is a transcript"
        );
        assert_eq!(
            setup.latest(&project, 2).unwrap(),
            ["newest.jsonl", "middle.jsonl"]
        );
    }

    #[test]
    fn from_a_subfolder_the_nearest_folder_with_sessions_is_the_project() {
        let setup = Setup::new();
        let work = setup.project.parent().unwrap().to_path_buf();
        setup.transcript(&work, "work.jsonl", 10);
        let deep = setup.project.join("src/deep");
        assert_eq!(setup.latest(&deep, 10).unwrap(), ["work.jsonl"]);

        setup.sessions_of(&setup.project);
        assert_eq!(
            setup.latest(&deep, 10).unwrap(),
            ["work.jsonl"],
            "a project folder with no transcript in it is passed by"
        );
        setup.transcript(&setup.project, "api.jsonl", 20);
        assert_eq!(
            setup.latest(&deep, 10).unwrap(),
            ["api.jsonl"],
            "the nearest wins"
        );
    }

    #[test]
    fn a_path_through_a_link_is_looked_up_where_it_leads() {
        let setup = Setup::new();
        setup.transcript(&setup.project, "s.jsonl", 10);
        let link = setup.project.parent().unwrap().join("link");
        std::os::unix::fs::symlink(&setup.project, &link).unwrap();
        assert_eq!(setup.latest(&link, 10).unwrap(), ["s.jsonl"]);
    }

    #[test]
    fn a_directory_that_is_gone_is_looked_up_as_it_was_given() {
        let setup = Setup::new();
        let gone = setup.project.join("removed");
        setup.transcript(&gone, "s.jsonl", 10);
        assert_eq!(setup.latest(&gone, 10).unwrap(), ["s.jsonl"]);
    }

    #[test]
    fn with_no_sessions_anywhere_up_the_tree_it_names_the_flags_stats_has() {
        let setup = Setup::new();
        let error = setup.latest(&setup.project, 10).unwrap_err().to_string();
        assert!(error.contains("pass --repo <dir>"), "{error}");
        assert!(error.contains("--config-dir <dir>"), "{error}");
        assert!(
            !error.contains("--transcript"),
            "stats has no such flag: {error}"
        );
        assert!(
            error.contains(&setup.project.display().to_string()),
            "{error}"
        );
    }

    #[test]
    fn a_path_becomes_its_folder_s_name_as_claude_code_names_it() {
        assert_eq!(slug(Path::new("/Users/me/work/api")), "-Users-me-work-api");
        assert_eq!(
            slug(Path::new("/tmp/a.b_c d/my-app")),
            "-tmp-a-b-c-d-my-app"
        );
    }
}
