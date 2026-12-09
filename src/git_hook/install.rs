//! `codeglance hook install-git`: the pre-commit hook in the repository's
//! hooks folder (where `core.hooksPath` points, the one every worktree
//! shares otherwise). A hook already there that is not codeglance's is
//! never replaced without `--force`, and then kept beside it. Only a hook
//! that is word for word the one codeglance writes counts as its own: one
//! with lines a user added to it is another hook.

use crate::process;
use crate::repo::HOOK_LIMIT;
use anyhow::{Context, Result, bail};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The line that tells codeglance's hook from any other.
pub const HOOK_MARK: &str = "# codeglance pre-commit hook";
const HOOK_FILE: &str = "pre-commit";
/// Where `--force` keeps the hook it replaces.
const KEPT_FILE: &str = "pre-commit.before-codeglance";
/// The status `codeglance hook pre-commit` exits with when it refuses a
/// commit, and the only one the script blocks on: a codeglance too old to
/// know the hook exits 2, a panic 101, and those let the commit go.
pub const REFUSED_STATUS: i32 = 3;
/// Without codeglance on the path, or with one that fails rather than
/// refuses, the commit goes, as the gate fails open. Its status is
/// `REFUSED_STATUS`, which a test holds.
const SCRIPT: &str = "#!/bin/sh\n\
# codeglance pre-commit hook: refuses a commit that stages changes in what\n\
# another agent claimed on the board. Installed by `codeglance hook install-git`.\n\
command -v codeglance >/dev/null 2>&1 || exit 0\n\
codeglance hook pre-commit\n\
status=$?\n\
[ \"$status\" -eq 3 ] && exit 1\n\
[ \"$status\" -ne 0 ] && echo \"codeglance: the pre-commit hook failed (status $status), the commit goes\" >&2\n\
exit 0\n";
/// The scripts earlier releases installed, written again without asking.
/// None: 0.5.0 is the first release with the hook.
const EARLIER_SCRIPTS: &[&str] = &[];
const EXECUTABLE: u32 = 0o755;

/// What the install did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Installed {
    /// The hook was written where there was none.
    New(PathBuf),
    /// codeglance's hook was there already, and was written again.
    Again(PathBuf),
    /// Another hook was there: moved to `kept`.
    Replaced { hook: PathBuf, kept: PathBuf },
}

impl std::fmt::Display for Installed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Installed::New(hook) => write!(f, "installed {}", hook.display()),
            Installed::Again(hook) => write!(
                f,
                "{} was codeglance's already: written again",
                hook.display()
            ),
            Installed::Replaced { hook, kept } => write!(
                f,
                "installed {}; the hook that was there is kept as {}",
                hook.display(),
                kept.display()
            ),
        }
    }
}

/// Installs the hook for the repository at `root`.
pub fn install(root: &Path, force: bool) -> Result<Installed> {
    install_in(&hooks_dir(root)?, force)
}

/// Installs the hook in the folder `hooks`.
pub fn install_in(hooks: &Path, force: bool) -> Result<Installed> {
    fs::create_dir_all(hooks).with_context(|| format!("{} could not be made", hooks.display()))?;
    let hook = hooks.join(HOOK_FILE);
    let installed = match fs::read(&hook) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Installed::New(hook.clone()),
        Err(error) => bail!("{} could not be read: {error}", hook.display()),
        Ok(text) if is_ours(&text) => Installed::Again(hook.clone()),
        Ok(_) if !force => bail!(
            "{} is another pre-commit hook, left as it is: add the line \
             `codeglance hook pre-commit; [ $? -ne {REFUSED_STATUS} ] || exit 1` to it, \
             or run again with --force to replace it (it is kept as {KEPT_FILE})",
            hook.display()
        ),
        Ok(_) => {
            let kept = hooks.join(KEPT_FILE);
            if kept.exists() {
                bail!(
                    "{} is there already from an earlier --force: move it away first",
                    kept.display()
                );
            }
            fs::rename(&hook, &kept)
                .with_context(|| format!("{} could not be moved", hook.display()))?;
            Installed::Replaced {
                hook: hook.clone(),
                kept,
            }
        }
    };
    crate::atomic::write_readable(&hook, SCRIPT.as_bytes())
        .with_context(|| format!("{} could not be written", hook.display()))?;
    set_executable(&hook)?;
    Ok(installed)
}

/// Whether `text` is a hook codeglance wrote, this release or an earlier
/// one, and nothing more.
fn is_ours(text: &[u8]) -> bool {
    std::iter::once(SCRIPT)
        .chain(EARLIER_SCRIPTS.iter().copied())
        .any(|script| script.as_bytes() == text)
}

#[cfg(unix)]
fn set_executable(hook: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(hook, fs::Permissions::from_mode(EXECUTABLE))
        .with_context(|| format!("{} could not be made executable", hook.display()))
}

#[cfg(not(unix))]
fn set_executable(_hook: &Path) -> Result<()> {
    Ok(())
}

/// The hooks folder git runs the repository's hooks from: `core.hooksPath`
/// when set, the shared `hooks` of the git directory otherwise. Asked of
/// git with no file system monitor, and `rev-parse` runs nothing else.
fn hooks_dir(root: &Path) -> Result<PathBuf> {
    let mut git = Command::new("git");
    git.arg("-C")
        .arg(root)
        .args([
            "-c",
            "core.fsmonitor=false",
            "rev-parse",
            "--path-format=absolute",
        ])
        .args(["--git-path", "hooks"])
        .stdin(Stdio::null());
    let path = process::output(git, HOOK_LIMIT).context("git could not name the hooks folder")?;
    Ok(PathBuf::from(path.trim_end_matches(['\n', '\r'])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hook_is_written_again_and_another_is_kept_only_when_forced() {
        let dir = tempfile::tempdir().unwrap();
        let hooks = dir.path().join("hooks");
        let hook = hooks.join(HOOK_FILE);
        assert_eq!(
            install_in(&hooks, false).unwrap(),
            Installed::New(hook.clone())
        );
        let script = fs::read_to_string(&hook).unwrap();
        assert!(script.starts_with("#!/bin/sh\n") && script.contains(HOOK_MARK));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&hook).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, EXECUTABLE);
        }
        assert_eq!(
            install_in(&hooks, false).unwrap(),
            Installed::Again(hook.clone())
        );
        fs::write(&hook, "#!/bin/sh\nmake lint\n").unwrap();
        let refused = install_in(&hooks, false).unwrap_err().to_string();
        assert!(refused.contains("--force"), "{refused}");
        assert_eq!(fs::read_to_string(&hook).unwrap(), "#!/bin/sh\nmake lint\n");
        let kept = hooks.join(KEPT_FILE);
        assert_eq!(
            install_in(&hooks, true).unwrap(),
            Installed::Replaced {
                hook: hook.clone(),
                kept: kept.clone()
            }
        );
        assert_eq!(fs::read_to_string(&kept).unwrap(), "#!/bin/sh\nmake lint\n");
        assert!(fs::read_to_string(&hook).unwrap().contains(HOOK_MARK));
        fs::write(&hook, "#!/bin/sh\nother\n").unwrap();
        let twice = install_in(&hooks, true).unwrap_err().to_string();
        assert!(twice.contains("earlier --force"), "{twice}");
        assert_eq!(fs::read_to_string(&hook).unwrap(), "#!/bin/sh\nother\n");
    }

    #[test]
    fn a_hook_with_the_mark_and_lines_of_its_own_is_another_hook() {
        let dir = tempfile::tempdir().unwrap();
        let hooks = dir.path().join("hooks");
        let hook = hooks.join(HOOK_FILE);
        install_in(&hooks, false).unwrap();
        let edited = format!("{SCRIPT}make lint\n");
        fs::write(&hook, &edited).unwrap();
        let refused = install_in(&hooks, false).unwrap_err().to_string();
        assert!(refused.contains("--force"), "{refused}");
        assert_eq!(fs::read_to_string(&hook).unwrap(), edited);
        let kept = hooks.join(KEPT_FILE);
        assert_eq!(
            install_in(&hooks, true).unwrap(),
            Installed::Replaced {
                hook: hook.clone(),
                kept: kept.clone()
            }
        );
        assert_eq!(fs::read_to_string(&kept).unwrap(), edited);
        assert_eq!(fs::read_to_string(&hook).unwrap(), SCRIPT);
    }

    #[test]
    fn the_script_blocks_on_the_refusal_status_alone() {
        assert!(SCRIPT.contains(HOOK_MARK));
        assert!(
            SCRIPT.contains(&format!("-eq {REFUSED_STATUS} ] && exit 1")),
            "{SCRIPT}"
        );
        assert!(!SCRIPT.contains("exec codeglance"), "{SCRIPT}");
    }

    #[test]
    fn what_each_install_says() {
        let hook = PathBuf::from("h/pre-commit");
        assert_eq!(
            Installed::New(hook.clone()).to_string(),
            "installed h/pre-commit"
        );
        assert!(
            Installed::Again(hook.clone())
                .to_string()
                .contains("already")
        );
        let kept = PathBuf::from("h/k");
        let replaced = Installed::Replaced { hook, kept }.to_string();
        assert!(replaced.contains("kept as h/k"), "{replaced}");
    }
}
