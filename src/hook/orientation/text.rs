//! The orientation's words: the repository's top directories with what
//! they hold, its projects, and which tool answers which question - at
//! most `MAX_LINES` lines whatever the repository's size.

/// The most lines the orientation takes.
pub const MAX_LINES: usize = 25;
/// The most top directories named, one line each.
const DIRS_SHOWN: usize = 18;
/// The most folders named inside one top directory.
const INSIDE_SHOWN: usize = 8;
/// Which codeglance tool answers which question, in one line.
pub const TOOLS_LINE: &str = "Before grep or a whole read: find_symbol (`codeglance find <name>`) \
     says where a name is defined, read_symbol (`codeglance read <name>`) shows its code, map_file \
     (`codeglance file <path>`) outlines a long file, map_project (`codeglance map <dir>`) lists a \
     directory, search_code (`codeglance search \"<what it does>\"`) finds code by what it does; \
     board and claim before you change files others may touch.";

/// The orientation of a repository named `name` holding `paths` (from its
/// top level), with `projects` project.json files.
pub fn orientation(name: &str, paths: &[&str], projects: usize) -> String {
    let dirs = top_dirs(paths);
    let mut lines = vec![format!(
        "codeglance: {name} holds {} files. Its top directories (files, folders inside):",
        paths.len()
    )];
    for (dir, count, inside) in dirs.iter().take(DIRS_SHOWN) {
        let mut line = format!("  {dir}/ {count}");
        if !inside.is_empty() {
            let shown: Vec<&str> = inside.iter().take(INSIDE_SHOWN).map(|(n, _)| *n).collect();
            line.push_str(&format!(": {}", shown.join(", ")));
            if inside.len() > INSIDE_SHOWN {
                line.push_str(&format!(" (+{})", inside.len() - INSIDE_SHOWN));
            }
        }
        lines.push(line);
    }
    if dirs.len() > DIRS_SHOWN {
        lines.push(format!("  … {} more directories", dirs.len() - DIRS_SHOWN));
    }
    if projects > 0 {
        lines.push(format!(
            "{projects} projects have a project.json: list_projects (`codeglance projects`) names them."
        ));
    }
    lines.push(TOOLS_LINE.to_owned());
    lines.join("\n")
}

/// A top directory, its file count and the folders inside it with theirs.
type Dir<'a> = (&'a str, usize, Vec<(&'a str, usize)>);

/// The top directories of `paths`, the fullest first, each with the
/// folders inside it, the fullest first.
fn top_dirs<'a>(paths: &[&'a str]) -> Vec<Dir<'a>> {
    let mut dirs: Vec<Dir<'a>> = Vec::new();
    for path in paths {
        let Some((top, rest)) = path.split_once('/') else {
            continue;
        };
        let at = match dirs.iter().position(|(dir, _, _)| *dir == top) {
            Some(at) => at,
            None => {
                dirs.push((top, 0, Vec::new()));
                dirs.len() - 1
            }
        };
        let (_, count, inside) = &mut dirs[at];
        *count += 1;
        if let Some((folder, _)) = rest.split_once('/') {
            match inside.iter_mut().find(|(name, _)| *name == folder) {
                Some((_, n)) => *n += 1,
                None => inside.push((folder, 1)),
            }
        }
    }
    for (_, _, inside) in &mut dirs {
        inside.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    }
    dirs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_directories_come_fullest_first_with_their_folders() {
        let paths = [
            "Cargo.toml",
            "src/a.rs",
            "src/hook/b.rs",
            "src/hook/c.rs",
            "src/board/d.rs",
            "tests/e.rs",
        ];
        let text = orientation("demo", &paths, 0);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[0],
            "codeglance: demo holds 6 files. Its top directories (files, folders inside):"
        );
        assert_eq!(lines[1], "  src/ 4: hook, board");
        assert_eq!(lines[2], "  tests/ 1");
        assert_eq!(lines[3], TOOLS_LINE, "no projects, no project line");
        assert_eq!(lines.len(), 4);
    }

    #[test]
    fn a_huge_repository_stays_within_the_line_cap() {
        let owned: Vec<String> = (0..40)
            .flat_map(|d| (0..20).map(move |f| format!("dir{d:02}/sub{f:02}/x.rs")))
            .collect();
        let paths: Vec<&str> = owned.iter().map(String::as_str).collect();
        let text = orientation("big", &paths, 55);
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines.len() <= MAX_LINES, "{}", lines.len());
        assert_eq!(lines[DIRS_SHOWN + 1], "  … 22 more directories");
        assert!(lines[1].ends_with("(+12)"), "{}", lines[1]);
        assert!(text.contains("55 projects have a project.json"));
    }
}
