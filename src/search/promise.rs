//! The order a search embeds the files not embedded yet in, while it
//! waits: the budget runs out long before a large repository is embedded,
//! and in path order it is spent on whatever sorts first (`.agents/`,
//! `old-scripts/`) while the answer waits in `src/`. A file whose path and
//! text hold more of the question's words goes first, and of those the
//! smaller one, which embeds sooner and is more likely about the question
//! alone. The words are looked for as plain text, lower-cased: a whole
//! repository has to be read inside the budget, and splitting every file
//! into words took a quarter of it; a stem found inside a longer word
//! (`token` in `refreshToken`) is what is wanted here anyway.

use crate::lexical::words;
use crate::repo::Repo;
use std::cmp::Reverse;

/// `paths` most promising first for the question `query`; files equal on
/// all counts keep their order. For test requests a test wins a word tie before size.
pub fn promising_first(repo: &Repo, paths: Vec<String>, query: &str) -> Vec<String> {
    let question = words(query);
    if paths.is_empty() {
        return paths;
    }
    let mut scored: Vec<(Promise, String)> = paths
        .into_iter()
        .map(|path| (promise(repo, &path, &question), path))
        .collect();
    let prefer_tests = super::prior::asks_for_tests(query);
    scored.sort_by_cached_key(|(promise, path)| {
        (
            Reverse(promise.shared),
            Reverse(prefer_tests && super::prior::test_source(path)),
            promise.size,
        )
    });
    scored.into_iter().map(|(_, path)| path).collect()
}

struct Promise {
    /// How many of the question's words its path or text holds.
    shared: usize,
    /// Its length in bytes; one that cannot be read goes last of its kind.
    size: usize,
}

fn promise(repo: &Repo, path: &str, question: &[String]) -> Promise {
    let (mut bytes, size) = match repo.read(path) {
        Ok(bytes) => {
            let size = bytes.len();
            (bytes, size)
        }
        Err(_) => (Vec::new(), usize::MAX),
    };
    bytes.extend_from_slice(b"\n");
    bytes.extend_from_slice(path.as_bytes());
    bytes.make_ascii_lowercase();
    let text = String::from_utf8_lossy(&bytes);
    let shared = question
        .iter()
        .filter(|word| text.contains(word.as_str()))
        .count();
    Promise { shared, size }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap()
            .status;
        assert!(status.success(), "git {args:?}");
    }

    /// A repository of `files`, scanned.
    fn repo(files: &[(&str, &str)]) -> (tempfile::TempDir, Repo) {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q", "-b", "main"]);
        for (path, text) in files {
            let full = dir.path().join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, text).unwrap();
        }
        git(dir.path(), &["add", "-A"]);
        git(dir.path(), &["commit", "-q", "--no-verify", "-m", "f"]);
        let repo = Repo::scan(dir.path().canonicalize().unwrap()).unwrap();
        (dir, repo)
    }

    fn order(repo: &Repo, paths: &[&str], question: &str) -> Vec<String> {
        let paths = paths.iter().map(|path| path.to_string()).collect();
        promising_first(repo, paths, question)
    }

    #[test]
    fn more_of_the_question_s_words_go_first_and_ties_keep_their_order() {
        let (_dir, repo) = repo(&[
            ("a.ts", "nothing to see\n"),
            ("b.ts", "the token\n"),
            ("c.ts", "nothing either\n"),
            ("d.ts", "refresh the token\n"),
        ]);
        assert_eq!(
            order(&repo, &["a.ts", "b.ts", "c.ts", "d.ts"], "refresh token"),
            ["d.ts", "b.ts", "a.ts", "c.ts"]
        );
    }

    #[test]
    fn of_files_that_share_as_many_words_the_smaller_goes_first() {
        let (_dir, repo) = repo(&[
            (
                "big.ts",
                "refresh the token, and a great deal more besides\n",
            ),
            ("small.ts", "refresh token\n"),
            ("none.ts", "x\n"),
        ]);
        assert_eq!(
            order(&repo, &["big.ts", "none.ts", "small.ts"], "refresh token"),
            ["small.ts", "big.ts", "none.ts"]
        );
    }

    #[test]
    fn a_word_inside_a_camel_case_name_counts() {
        let (_dir, repo) = repo(&[("a.ts", "x\n"), ("b.ts", "renewAccessToken()\n")]);
        assert_eq!(order(&repo, &["a.ts", "b.ts"], "token"), ["b.ts", "a.ts"]);
    }

    #[test]
    fn the_words_of_the_path_count_and_an_unreadable_file_has_only_those() {
        let (dir, repo) = repo(&[
            ("plain.ts", "export const a = 1;\n"),
            ("token/refresh.ts", "export const b = 2;\n"),
            ("gone.ts", "refresh the token\n"),
        ]);
        std::fs::remove_file(dir.path().join("gone.ts")).unwrap();
        assert_eq!(
            order(
                &repo,
                &["plain.ts", "gone.ts", "token/refresh.ts"],
                "refresh token"
            ),
            ["token/refresh.ts", "plain.ts", "gone.ts"],
            "the scan still lists gone.ts, but its words are no longer there"
        );
    }

    #[test]
    fn explicit_test_queries_break_word_ties_before_size() {
        let (_dir, repo) = repo(&[("a.ts", "save"), ("b.spec.ts", "save the order")]);
        let paths = ["a.ts", "b.spec.ts"];
        assert_eq!(order(&repo, &paths, "save"), paths);
        assert_eq!(
            order(&repo, &paths, "tests for save"),
            ["b.spec.ts", "a.ts"]
        );
    }

    /// Past twenty files an unstable sort no longer keeps equal ones in
    /// place: the order a search embeds in must not depend on it.
    #[test]
    fn a_long_list_keeps_the_order_of_files_that_tie() {
        let files: Vec<(String, &str)> = (0..64)
            .map(|n| {
                let text = if n % 3 == 0 { "the token\n" } else { "none\n" };
                (format!("f{n:02}.ts"), text)
            })
            .collect();
        let borrowed: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), *t)).collect();
        let (_dir, repo) = repo(&borrowed);
        let paths: Vec<&str> = borrowed.iter().map(|(path, _)| *path).collect();
        let got = order(&repo, &paths, "token");
        let (with, without): (Vec<&str>, Vec<&str>) = paths
            .iter()
            .partition(|path| files.iter().any(|(p, t)| p == *path && t.contains("token")));
        assert_eq!(got, [with, without].concat());
    }
}
