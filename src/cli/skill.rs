//! `codeglance skill`: the agent skill this build was made with, printed for
//! an agent's skills folder or for a program that installs it. The text is
//! compiled in, so the skill always matches the installed version and no
//! file is read at run time; it needs no repository.

use anyhow::Result;

/// The skill, byte for byte as it is in the repository.
pub const TEXT: &str = include_str!("../../skills/codeglance/SKILL.md");

pub fn print() -> Result<()> {
    print!("{TEXT}");
    Ok(())
}
