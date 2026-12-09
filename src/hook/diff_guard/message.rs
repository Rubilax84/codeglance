//! What a refusal says: the files the diff changes, the ones not worth
//! reading, and the ways in.

use super::command::{Diff, GitDiff, PrDiff};
use super::measure::Overview;

/// The most files listed; the rest are counted.
const LISTED_FILES: usize = 60;
/// Files that are long, generated, and seldom the point of a change.
const GENERATED_NAMES: &[&str] = &[
    "package-lock.json",
    "Cargo.lock",
    "yarn.lock",
    "pnpm-lock.yaml",
];
const GENERATED_SUFFIXES: &[&str] = &[".min.js", ".snap"];

/// The refusal of `diff`, each of its files listed as `named` names a path
/// from the top level.
pub fn refusal(
    diff: &Diff,
    overview: &Overview,
    limit: usize,
    named: impl Fn(&str) -> String,
) -> String {
    let files = listing(overview, named);
    let skip = generated(overview)
        .map(|names| format!("\nNot worth reading, skip them: {}.", names.join(", ")))
        .unwrap_or_default();
    format!(
        "This prints {} changed lines ({}), over the {limit} it is worth in the context. \
         Changed files:\n{files}{skip}\n{}",
        overview.changed,
        overview.summary,
        ways_in(diff)
    )
}

/// The first files, as `named` names them, and how many are left out.
fn listing(overview: &Overview, named: impl Fn(&str) -> String) -> String {
    let mut lines: Vec<String> = overview
        .files
        .iter()
        .take(LISTED_FILES)
        .map(|file| format!("{} | {}", named(&file.path), file.counts))
        .collect();
    if overview.files.len() > LISTED_FILES {
        lines.push(format!(
            "... and {} more files",
            overview.files.len() - LISTED_FILES
        ));
    }
    lines.join("\n")
}

/// The lockfiles and generated files the diff changes, if any.
fn generated(overview: &Overview) -> Option<Vec<&str>> {
    let names: Vec<&str> = overview
        .files
        .iter()
        .map(|file| file.path.as_str())
        .filter(|path| {
            let name = path.rsplit('/').next().unwrap_or(path);
            GENERATED_NAMES.contains(&name)
                || GENERATED_SUFFIXES
                    .iter()
                    .any(|suffix| name.ends_with(suffix))
        })
        .collect();
    (!names.is_empty()).then_some(names)
}

fn ways_in(diff: &Diff) -> String {
    match diff {
        Diff::Git(git) => git_ways_in(git),
        Diff::Pr(pr) => pr_ways_in(pr),
    }
}

fn git_ways_in(git: &GitDiff) -> String {
    let args = git.args.join(" ");
    let call = format!("git {} {args}", git.subcommand.name());
    format!(
        "Read the files that matter with `{} -- <path>`, or get the changed definitions and \
         where they are used with `codeglance review --diff <base>`. To get the whole diff \
         anyway, make this same call again and it runs.",
        call.trim_end()
    )
}

fn pr_ways_in(pr: &PrDiff) -> String {
    let number = &pr.number;
    format!(
        "List the files with `gh pr diff {number} --name-only`, then fetch the pull request \
         (`git fetch origin pull/{number}/head`) and read the ones that matter with \
         `git diff <base>...FETCH_HEAD -- <path>`. To get the whole diff anyway, make this \
         same call again and it runs."
    )
}
