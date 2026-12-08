//! What a tool call is about to read: each file, from which line and how
//! many lines. The guard judges the reads; this only finds them, and finds
//! nothing in what it cannot parse.

use crate::hook::glob::{self, ANY_ONE, ANY_RUN};
use crate::hook::{BASH_TOOL, home};
use crate::shell;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const READ_TOOL: &str = "Read";
const CAT: &str = "cat";
/// The options of `cat` (GNU's and BSD's) that still print every file
/// whole: numbered, squeezed or with the invisible characters shown.
const CAT_FLAGS: &str = "AbeEnstTuv";
/// After it every word is a file.
const END_OF_OPTIONS: &str = "--";
/// The file `-` is what comes in, not a file.
const STDIN: &str = "-";
const SED: &str = "sed";
const SED_QUIET: &str = "-n";
const SED_SCRIPT: &str = "-e";
const SED_QUIET_SCRIPT: &str = "-ne";
const SED_PRINT: char = 'p';
/// The last line of the file, in a sed address.
const SED_LAST: &str = "$";
/// What makes a word of `cat` stand for the files it matches.
const EXPANDED: &[char] = &[ANY_RUN, ANY_ONE, '{', '}'];
/// The most files the globs of one `cat` stand for that are judged: past
/// it the command is not, rather than open them all to count their lines.
pub const EXPANDED_MAX: usize = 256;

/// A read of `path` from line `first` (1-based), taking `count` lines or,
/// with none, the rest of the file.
#[derive(Debug, PartialEq, Eq)]
pub struct FileRead {
    pub path: PathBuf,
    pub first: usize,
    pub count: Option<usize>,
}

impl FileRead {
    fn whole(path: impl Into<PathBuf>) -> Self {
        FileRead {
            path: path.into(),
            first: 1,
            count: None,
        }
    }

    /// The last line it takes of a file of `lines`.
    pub fn last(&self, lines: usize) -> usize {
        self.last_asked().unwrap_or(lines).min(lines)
    }

    /// The last line its range asks for; none to the end. An offset and a
    /// limit past what a line number holds stop at the last one.
    pub fn last_asked(&self) -> Option<usize> {
        self.count
            .map(|count| self.first.saturating_add(count).saturating_sub(1))
    }

    /// How many lines it takes of a file of `lines`.
    pub fn taken(&self, lines: usize) -> usize {
        (self.last(lines) + 1).saturating_sub(self.first)
    }

    /// Whether it names a range rather than reading the whole file.
    pub fn is_ranged(&self) -> bool {
        self.first > 1 || self.count.is_some()
    }
}

/// The reads of a Read call, or of every plain command of a Bash call that
/// prints a file or a range of it, resolved against the event's cwd.
pub fn file_reads(event: &Value) -> Vec<FileRead> {
    let input = &event["tool_input"];
    let cwd = Path::new(event["cwd"].as_str().unwrap_or_default());
    match (
        event["tool_name"].as_str(),
        input["file_path"].as_str(),
        input["command"].as_str(),
    ) {
        (Some(READ_TOOL), Some(file), _) => vec![FileRead {
            path: cwd.join(file),
            first: input["offset"]
                .as_u64()
                .map_or(1, |offset| offset.max(1) as usize),
            count: input["limit"].as_u64().map(|limit| limit as usize),
        }],
        (Some(BASH_TOOL), _, Some(command)) => {
            resolved(command_reads(command, home().as_deref(), cwd), cwd)
        }
        _ => Vec::new(),
    }
}

/// The reads of a call that does nothing but read: a Read call, or a Bash
/// call whose every simple command is a `cd` or a read `file_reads` finds.
/// `None` for any other call, whose other commands may change what it
/// reads, and for one that reads nothing.
pub fn only_file_reads(event: &Value) -> Option<Vec<FileRead>> {
    let reads = match event["tool_name"].as_str()? {
        READ_TOOL => file_reads(event),
        BASH_TOOL => {
            let cwd = Path::new(event["cwd"].as_str().unwrap_or_default());
            let segments = segments(event["tool_input"]["command"].as_str()?);
            let found = segment_reads(&segments, home().as_deref(), cwd);
            let reading = |at: usize| found.iter().any(|(read_at, _)| *read_at == at);
            let only = segments
                .iter()
                .enumerate()
                .all(|(at, segment)| reading(at) || shell::is_cd(segment));
            only.then_some(())?;
            resolved(
                found.into_iter().flat_map(|(_, reads)| reads).collect(),
                cwd,
            )
        }
        _ => return None,
    };
    (!reads.is_empty()).then_some(reads)
}

/// `reads` from the directory the command started in.
fn resolved(reads: Vec<FileRead>, cwd: &Path) -> Vec<FileRead> {
    reads
        .into_iter()
        .map(|read| FileRead {
            path: cwd.join(read.path),
            ..read
        })
        .collect()
}

/// The reads one simple command's words make, or `None` when the words are
/// not that command.
type Reader = fn(&[String]) -> Option<Vec<FileRead>>;

/// Every command that prints what it reads. A new one is a reader here.
const READERS: &[Reader] = &[cat, sed_range];

/// The reads of every plain command of `command` that prints what it reads,
/// each under the directories its earlier plain `cd`s moved to (`~` from
/// `home`, the rest from `cwd`). The globs and braces of a `cat` with no
/// quote in it stand for the files they match there. A command with a
/// pipe that filters what it prints, a redirection other than of its
/// errors (`2>/dev/null`, `2>&1`) or another expansion is
/// not judged, nor is anything after a `cd` it cannot follow; a pipe into
/// it is nothing, since these read files.
fn command_reads(command: &str, home: Option<&Path>, cwd: &Path) -> Vec<FileRead> {
    segment_reads(&segments(command), home, cwd)
        .into_iter()
        .flat_map(|(_, reads)| reads)
        .collect()
}

/// The simple commands of `command`, the redirections of its errors left
/// out: they change nothing of what it prints.
fn segments(command: &str) -> Vec<shell::Segment> {
    shell::segments(&shell::without_error_redirections(command))
}

/// The reads of `command_reads`, by the place in `segments` of the command
/// that makes them.
fn segment_reads(
    segments: &[shell::Segment],
    home: Option<&Path>,
    cwd: &Path,
) -> Vec<(usize, Vec<FileRead>)> {
    let mut reads = Vec::new();
    for (at, dir) in shell::located(segments, home) {
        let segment = &segments[at];
        let piped_on = segments.get(at + 1).is_some_and(|next| next.piped);
        let expands = segment.text.contains(EXPANDED) && shell::is_plain_with_globs(&segment.text);
        let words = match (piped_on, expands, shell::is_plain(&segment.text)) {
            (true, _, _) => continue,
            (false, true, _) => match expanded(&shell::words(&segment.text), &cwd.join(&dir)) {
                Some(words) => words,
                None => continue,
            },
            (false, false, true) => shell::words(&segment.text),
            (false, false, false) => continue,
        };
        if let Some(found) = READERS.iter().find_map(|reader| reader(&words)) {
            let found = found.into_iter().map(|read| FileRead {
                path: dir.join(read.path),
                ..read
            });
            reads.push((at, found.collect()));
        }
    }
    reads
}

/// `cat` and its files, each read whole: options that still print them
/// whole (`-n`) before them, `--` to end the options; another option or
/// `-` makes it another command.
fn cat(words: &[String]) -> Option<Vec<FileRead>> {
    let [cat, args @ ..] = words else {
        return None;
    };
    if cat != CAT {
        return None;
    }
    let flags = |word: &&String| {
        let letters = word.strip_prefix('-').unwrap_or_default();
        !letters.is_empty() && letters.chars().all(|flag| CAT_FLAGS.contains(flag))
    };
    let options = args.iter().take_while(flags).count();
    let (ended, files) = match &args[options..] {
        [end, files @ ..] if end == END_OF_OPTIONS => (true, files),
        files => (false, files),
    };
    let plain = |file: &String| file != STDIN && (ended || !file.starts_with('-'));
    files
        .iter()
        .all(plain)
        .then(|| files.iter().map(FileRead::whole).collect())
}

/// The words of a `cat` run in `dir`, its globs and braces as the files
/// they stand for; `None` for another command, braces it cannot spread, a
/// folder it cannot list (one with a glob in its name among them) or more
/// than `EXPANDED_MAX` files.
fn expanded(words: &[String], dir: &Path) -> Option<Vec<String>> {
    let [program, args @ ..] = words else {
        return None;
    };
    if program != CAT {
        return None;
    }
    let mut files = Vec::new();
    for word in args {
        for spread in glob::spread(word)? {
            match spread.contains([ANY_RUN, ANY_ONE]) {
                true => files.extend(matching(&spread, dir)?),
                false => files.push(spread),
            }
        }
        if files.len() > EXPANDED_MAX {
            return None;
        }
    }
    Some([program.clone()].into_iter().chain(files).collect())
}

/// The files in `dir` that `pattern` matches, as the shell sorts and names
/// them: a hidden one only for a pattern that starts with a dot; `None`
/// for a folder it cannot list.
fn matching(pattern: &str, dir: &Path) -> Option<Vec<String>> {
    let pattern = Path::new(pattern);
    let folder = pattern.parent()?;
    let name = pattern.file_name()?.to_str()?;
    let mut names: Vec<String> = std::fs::read_dir(dir.join(folder))
        .ok()?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|found| {
            (!found.starts_with('.') || name.starts_with('.')) && glob::matches(name, found)
        })
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|found| Some(folder.join(found).to_str()?.to_owned()))
        .collect()
}

/// `sed -n A,Bp file`: lines A to B of one file, to its end for `A,$p`,
/// all of it for `p`; the script may follow `-e` or `-ne`.
fn sed_range(words: &[String]) -> Option<Vec<FileRead>> {
    let [sed, args @ ..] = words else {
        return None;
    };
    if sed != SED {
        return None;
    }
    let (mut quiet, mut script, mut files) = (false, None, Vec::new());
    let mut args = args.iter();
    while let Some(word) = args.next() {
        match word.as_str() {
            SED_QUIET => quiet = true,
            SED_SCRIPT | SED_QUIET_SCRIPT if script.is_none() => {
                quiet |= word == SED_QUIET_SCRIPT;
                script = Some(args.next()?);
            }
            _ if word.starts_with('-') => return None,
            _ if script.is_none() => script = Some(word),
            _ => files.push(word),
        }
    }
    let ([file], true) = (files.as_slice(), quiet) else {
        return None;
    };
    let (first, count) = printed(script?.strip_suffix(SED_PRINT)?)?;
    Some(vec![FileRead {
        path: file.into(),
        first,
        count,
    }])
}

/// The first line and how many a sed address prints: none for the whole
/// file, `A,B` or `A,$` for a range.
fn printed(address: &str) -> Option<(usize, Option<usize>)> {
    if address.is_empty() {
        return Some((1, None));
    }
    let (from, to) = address.split_once(',')?;
    let first = from.parse::<usize>().ok().filter(|first| *first >= 1)?;
    if to == SED_LAST {
        return Some((first, None));
    }
    let last = to.parse::<usize>().ok().filter(|last| *last >= first)?;
    Some((first, Some(last - first + 1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn whole(path: &str) -> FileRead {
        FileRead::whole(path)
    }

    fn range(path: &str, first: usize, count: usize) -> FileRead {
        FileRead {
            path: path.into(),
            first,
            count: Some(count),
        }
    }

    fn reads(command: &str) -> Vec<FileRead> {
        command_reads(command, Some(Path::new("/home/me")), Path::new("/nowhere"))
    }

    fn targets(command: &str) -> Vec<String> {
        reads(command)
            .iter()
            .map(|read| read.path.to_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn every_plain_cat_of_a_compound_command_is_found() {
        assert_eq!(reads("cat a.ts"), [whole("a.ts")]);
        assert_eq!(targets("  cat   src/a.ts "), ["src/a.ts"]);
        assert_eq!(targets("cat a.ts b.ts"), ["a.ts", "b.ts"]);
        assert_eq!(
            targets("cat REVIEW.md; grep -n x CLAUDE.md | head; cat a.ts"),
            ["REVIEW.md", "a.ts"]
        );
        assert_eq!(targets("ls && cat a.ts\ncat b.ts"), ["a.ts", "b.ts"]);
        assert_eq!(targets("false || cat a.ts"), ["a.ts"]);
        assert_eq!(
            targets("ls | cat a.ts"),
            ["a.ts"],
            "a cat of files reads no pipe"
        );
    }

    #[test]
    fn a_read_is_found_under_the_cds_before_it() {
        assert_eq!(targets("cd /r && cat a.ts"), ["/r/a.ts"]);
        assert_eq!(targets("cd /r; cat a.ts"), ["/r/a.ts"]);
        assert_eq!(
            targets("cd src && cat a.ts; cd lib && cat b.ts"),
            ["src/a.ts", "src/lib/b.ts"]
        );
        assert_eq!(targets("cat a.ts; cd /x; cat b.ts"), ["a.ts", "/x/b.ts"]);
        assert_eq!(targets("cd ~/r && cat a.ts"), ["/home/me/r/a.ts"]);
        assert_eq!(targets("cd ~ && cat a.ts"), ["/home/me/a.ts"]);
        assert_eq!(targets("x=$(cd r && pwd); cat a.ts"), ["a.ts"]);
        assert_eq!(targets("(cat a.ts)"), ["a.ts"]);
        assert_eq!(
            reads("cd /r && sed -n 1,20p a.ts"),
            [range("/r/a.ts", 1, 20)],
            "a range keeps its lines under a cd"
        );
        for lost in [
            "cd $(pwd) && cat a.ts",
            "cd my dir && cat a.ts",
            "cd - && cat a.ts",
            "cd && cat a.ts",
            "cd ~other && cat a.ts",
            "ls | cd r && cat a.ts",
            "cd r | ls; cat a.ts",
            "(cd r && ls); cat a.ts",
            "x=$(cat a.ts)",
        ] {
            assert!(targets(lost).is_empty(), "{lost}");
        }
        assert_eq!(
            targets("cat a.ts; cd $X; cat b.ts"),
            ["a.ts"],
            "nothing after a lost cd"
        );
        assert_eq!(
            targets("cd \"my dir\" && cat 'a b.ts' \"c.ts\" &"),
            ["my dir/a b.ts", "my dir/c.ts"],
            "quoted words are words, and a cat in the background still prints"
        );
    }

    #[test]
    fn a_cat_with_options_that_print_the_file_whole_reads_it_whole() {
        for command in [
            "cat -n a.ts",
            "cat -nA a.ts",
            "cat -b -s a.ts",
            "cat -- a.ts",
            "cat -n -- a.ts",
            "cat a.ts 2>/dev/null",
            "cat a.ts 2>&1",
            "cat -n a.ts 2>/dev/null",
        ] {
            assert_eq!(reads(command), [whole("a.ts")], "{command}");
        }
        assert_eq!(reads("cat -- -a.ts"), [whole("-a.ts")]);
    }

    #[test]
    fn a_call_that_only_reads_may_send_its_errors_away() {
        let only = |command: &str| {
            let event = serde_json::json!({"tool_name": BASH_TOOL, "cwd": "/r",
                "tool_input": {"command": command}});
            only_file_reads(&event)
        };
        let a = || Some(vec![FileRead::whole("/r/a.ts")]);
        assert_eq!(only("cat a.ts 2>/dev/null"), a());
        assert_eq!(only("cd /r && cat -n a.ts 2>&1"), a());
        assert_eq!(only("cat a.ts > b.ts"), None);
        assert_eq!(only("cat a.ts; rm b.ts"), None);
    }

    #[test]
    fn a_sed_range_is_found_with_its_lines() {
        assert_eq!(reads("sed -n 1,20p a.ts"), [range("a.ts", 1, 20)]);
        assert_eq!(reads("sed -n '30,30p' a.ts"), [range("a.ts", 30, 1)]);
        let forms = [
            ("sed -n -e 1,400p a.ts", range("a.ts", 1, 400)),
            ("sed -ne 1,400p a.ts", range("a.ts", 1, 400)),
            ("sed -e 2,3p -n a.ts", range("a.ts", 2, 2)),
            ("sed -n 1,9p a.ts 2>/dev/null", range("a.ts", 1, 9)),
            ("sed -n '1,$p' a.ts", whole("a.ts")),
            ("sed -n p a.ts", whole("a.ts")),
            (
                "sed -n '5,$p' a.ts",
                FileRead {
                    path: "a.ts".into(),
                    first: 5,
                    count: None,
                },
            ),
        ];
        for (command, want) in forms {
            assert_eq!(reads(command), [want], "{command}");
        }
        assert_eq!(
            reads("sed -n \"5,9p\" a.ts; cat b.ts"),
            [range("a.ts", 5, 5), whole("b.ts")]
        );
        for other in [
            "sed -n 20,1p a.ts",
            "sed -n 0,9p a.ts",
            "sed -n 1,9 a.ts",
            "sed -n 9p a.ts",
            "sed -n 1,$p a.ts",
            "sed -n '0,$p' a.ts",
            "sed -n '1,$' a.ts",
            "sed -n -e 1,9p -e 20,30p a.ts",
            "sed -e 1,9p a.ts",
            "sed -n -e",
            "sed -n -i 1,9p a.ts",
            "sed -n 1,9p -- a.ts",
            "sed -en 1,9p a.ts",
            "sed -n /a/,/b/p a.ts",
            "sed -n 1,x9p a.ts",
            "sed 1,9p a.ts",
            "sed -n 1,9p a.ts b.ts",
            "sed -n 1,9p -",
            "sed -i 1,9p a.ts",
            "sed -n 1,9p a.ts | grep x",
            "sed -n 1,9p",
            "seed -n 1,9p a.ts",
        ] {
            assert!(reads(other).is_empty(), "{other}");
        }
    }

    #[test]
    fn a_piece_that_is_more_than_a_plain_read_is_not_judged() {
        for other in [
            "cat a.ts | head",
            "cat -x a.ts",
            "cat -nx a.ts",
            "cat --version",
            "cat --number a.ts",
            "cat a.ts -",
            "cat -n -",
            "cat -- -",
            "cat a.ts -n",
            "cat a.ts 2>/tmp/errors",
            "cat a.ts 2>&1 >b.ts",
            "cat $F",
            "cat ~/a.ts",
            "cat [ab].ts",
            "cat a.ts > b.ts",
            "cat < a.ts",
            "head -40 a.ts",
            "echo \"x; cat a.ts\"",
            "echo 'x && cat a.ts'",
            "python3 - <<'EOF'\ncat a.ts\nEOF",
            "cat",
            "",
        ] {
            assert!(targets(other).is_empty(), "{other}");
        }
    }

    /// A folder with `names` in it, empty files.
    fn folder(names: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for name in names {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        dir
    }

    fn expanded_targets(command: &str, cwd: &Path) -> Vec<String> {
        command_reads(command, None, cwd)
            .iter()
            .map(|read| read.path.to_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn the_globs_and_braces_of_a_cat_stand_for_the_files_they_match() {
        let dir = folder(&[
            "src/b.ts",
            "src/a.ts",
            "src/a.html",
            "src/ab.ts",
            "src/.hidden.ts",
            "src/deep/c.ts",
        ]);
        let at = dir.path();
        let src = |names: &[&str]| -> Vec<String> {
            names.iter().map(|name| format!("src/{name}")).collect()
        };
        let cases: [(&str, Vec<String>); 9] = [
            ("cat src/*.ts", src(&["a.ts", "ab.ts", "b.ts"])),
            ("cat src/?.ts", src(&["a.ts", "b.ts"])),
            (
                "cat src/*.{ts,html}",
                src(&["a.ts", "ab.ts", "b.ts", "a.html"]),
            ),
            ("cat src/{a,b}.ts", src(&["a.ts", "b.ts"])),
            ("cat src/.*.ts", src(&[".hidden.ts"])),
            ("cat src/*.rs", vec![]),
            ("cat src/a.ts src/*.html", src(&["a.ts", "a.html"])),
            ("cat -n src/b*.ts", src(&["b.ts"])),
            (
                "cd src && cat *.ts",
                vec!["src/a.ts".into(), "src/ab.ts".into(), "src/b.ts".into()],
            ),
        ];
        for (command, want) in cases {
            assert_eq!(expanded_targets(command, at), want, "{command}");
        }
        let absolute = format!("cat {}/src/?.ts", at.display());
        assert_eq!(
            expanded_targets(&absolute, Path::new("/elsewhere")),
            vec![
                format!("{}/src/a.ts", at.display()),
                format!("{}/src/b.ts", at.display())
            ]
        );
    }

    #[test]
    fn a_glob_it_cannot_follow_is_not_judged() {
        let dir = folder(&["src/a.ts", "src/deep/c.ts"]);
        let at = dir.path();
        for command in [
            "cat */a.ts",
            "cat gone/*.ts",
            "cat -x src/*.ts",
            "sed -n 1,5p src/*.ts",
            "cat \"src/a.ts\" src/*.ts",
            "cat src/{a,b}/{c,d}.ts",
            "cat src/*.ts | head",
            "cat src/[ab].ts",
        ] {
            assert!(expanded_targets(command, at).is_empty(), "{command}");
        }
        let names: Vec<String> = (0..=EXPANDED_MAX)
            .map(|n| format!("many/f{n}.ts"))
            .collect();
        let many = folder(&names.iter().map(String::as_str).collect::<Vec<_>>());
        assert!(
            expanded_targets("cat many/*.ts", many.path()).is_empty(),
            "past EXPANDED_MAX"
        );
        std::fs::remove_file(many.path().join("many/f0.ts")).unwrap();
        assert_eq!(
            expanded_targets("cat many/*.ts", many.path()).len(),
            EXPANDED_MAX
        );
    }

    #[test]
    fn a_read_call_keeps_its_offset_and_limit() {
        let event = |input: Value| json!({"tool_name": "Read", "cwd": "/r", "tool_input": input});
        assert_eq!(
            file_reads(&event(json!({"file_path": "/r/a.ts"}))),
            [whole("/r/a.ts")]
        );
        assert_eq!(
            file_reads(&event(json!({"file_path": "a.ts", "limit": 40}))),
            [range("/r/a.ts", 1, 40)]
        );
        assert_eq!(
            file_reads(&event(json!({"file_path": "a.ts", "offset": 30}))),
            [FileRead {
                path: "/r/a.ts".into(),
                first: 30,
                count: None
            }]
        );
        assert_eq!(
            file_reads(&event(
                json!({"file_path": "a.ts", "offset": 0, "limit": 9})
            )),
            [range("/r/a.ts", 1, 9)],
            "offset 0 is the first line"
        );
        assert!(file_reads(&event(json!({}))).is_empty());
        let grep = json!({"tool_name": "Grep", "tool_input": {"path": "/r/a.ts"}});
        assert!(file_reads(&grep).is_empty());
    }

    #[test]
    fn a_bash_read_is_resolved_against_cwd() {
        let bash = |command: &str| {
            file_reads(
                &json!({"tool_name": "Bash", "cwd": "/r", "tool_input": {"command": command}}),
            )
        };
        assert_eq!(
            bash("cd sub && cat a.ts; sed -n 2,3p /x/b.ts"),
            [whole("/r/sub/a.ts"), range("/x/b.ts", 2, 2)]
        );
        assert!(bash("ls").is_empty());
    }

    #[test]
    fn a_read_takes_the_lines_of_its_range_that_the_file_has() {
        assert_eq!(whole("a").taken(200), 200);
        assert_eq!(whole("a").last(200), 200);
        assert!(!whole("a").is_ranged());
        assert_eq!(range("a", 1, 200).taken(200), 200);
        assert_eq!(range("a", 1, 500).taken(200), 200, "a limit past the end");
        assert_eq!(range("a", 1, 500).last(200), 200);
        assert_eq!(range("a", 41, 40).taken(200), 40);
        assert_eq!(range("a", 41, 40).last(200), 80);
        assert_eq!(range("a", 181, 40).taken(200), 20);
        assert_eq!(range("a", 300, 40).taken(200), 0, "past the end");
        assert_eq!(range("a", 1, 0).taken(200), 0);
        let from_30 = FileRead {
            path: "a".into(),
            first: 30,
            count: None,
        };
        assert_eq!(from_30.taken(200), 171);
        assert!(from_30.is_ranged());
        assert!(range("a", 1, 200).is_ranged());
    }
}
