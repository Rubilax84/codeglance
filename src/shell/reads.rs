//! What a shell command line prints of the files it names: each file,
//! from which line and how many lines. Only the commands that print what
//! they read are found (`cat`, `less`, `more`, `bat`, `sed -n A,Bp`,
//! `sed ''`, `head`, `tail -n +K`), and only when nothing else touches
//! their output; the guards judge these
//! reads and `codeglance stats` counts them.

use super::{Segment, is_cd, is_plain, located, words};
use std::path::{Path, PathBuf};

pub const CAT: &str = "cat";
/// The options of `cat` (GNU's and BSD's) that still print every file
/// whole: numbered, squeezed or with the invisible characters shown.
const CAT_FLAGS: &str = "AbeEnstTuv";
/// After it every word is a file.
const END_OF_OPTIONS: &str = "--";
/// The file `-` is what comes in, not a file.
const STDIN: &str = "-";
/// The pagers: with their output not a terminal, as a tool call's never
/// is, each prints its files whole.
const PAGERS: &[&str] = &["less", "more", "bat"];
/// The options of `bat` that still print every line, without the pager.
const BAT: &str = "bat";
const BAT_FLAGS: &[&str] = &[
    "-p",
    "-pp",
    "-P",
    "--plain",
    "--paging=never",
    "-n",
    "--number",
];
const SED: &str = "sed";
const SED_QUIET: &str = "-n";
const SED_SCRIPT: &str = "-e";
const SED_QUIET_SCRIPT: &str = "-ne";
const SED_PRINT: char = 'p';
/// The last line of the file, in a sed address.
const SED_LAST: &str = "$";
const HEAD: &str = "head";
const TAIL: &str = "tail";
/// The option of `head` and `tail` that takes the count of lines.
const LINES: &str = "-n";
const LINES_LONG: &str = "--lines";
/// How many lines `head` prints with no count.
const HEAD_DEFAULT_LINES: usize = 10;
/// `tail -n +K`: from line K to the end.
const FROM_LINE: char = '+';

/// A read of `path` from line `first` (1-based), taking `count` lines or,
/// with none, the rest of the file.
#[derive(Debug, PartialEq, Eq)]
pub struct FileRead {
    pub path: PathBuf,
    pub first: usize,
    pub count: Option<usize>,
}

impl FileRead {
    pub fn whole(path: impl Into<PathBuf>) -> Self {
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

/// The words one simple command is judged by, run in `dir` (relative to
/// where the line starts): its own words, or the files its globs stand
/// for; `None` to leave it unjudged.
pub type WordsOf<'a> = &'a dyn Fn(&str, &Path) -> Option<Vec<String>>;

/// The words of a plain simple command, without following any glob.
pub fn plain_words(text: &str, _dir: &Path) -> Option<Vec<String>> {
    is_plain(text).then(|| words(text))
}

/// The reads one simple command's words make, or `None` when the words are
/// not that command.
type Reader = fn(&[String]) -> Option<Vec<FileRead>>;

/// Every command that prints what it reads. A new one is a reader here.
const READERS: &[Reader] = &[cat, pager, sed_range, head, tail];

/// The reads of the simple command `words`, or `None` for one that is not
/// a read.
pub fn reads_of(words: &[String]) -> Option<Vec<FileRead>> {
    READERS.iter().find_map(|reader| reader(words))
}

/// The reads of every simple command of `segments` that prints what it
/// reads, by its place in `segments`, each under the directories its
/// earlier plain `cd`s moved to (`~` from `home`). A command whose output
/// a pipe takes on is not judged, nor one `words_of` leaves out; a pipe
/// into it is nothing, since these read files.
pub fn segment_reads(
    segments: &[Segment],
    home: Option<&Path>,
    words_of: WordsOf,
) -> Vec<(usize, Vec<FileRead>)> {
    let mut reads = Vec::new();
    for (at, dir) in located(segments, home) {
        if segments.get(at + 1).is_some_and(|next| next.piped) {
            continue;
        }
        let Some(words) = words_of(&segments[at].text, &dir) else {
            continue;
        };
        if let Some(found) = reads_of(&words) {
            let found = found.into_iter().map(|read| FileRead {
                path: dir.join(read.path),
                ..read
            });
            reads.push((at, found.collect()));
        }
    }
    reads
}

/// The reads of a line that does nothing but read: every simple command a
/// `cd` or a read `segment_reads` finds. `None` for any other line, whose
/// other commands may change what it reads or print more, and for one
/// that reads nothing.
pub fn only_reads(
    segments: &[Segment],
    home: Option<&Path>,
    words_of: WordsOf,
) -> Option<Vec<FileRead>> {
    let found = segment_reads(segments, home, words_of);
    let reading = |at: usize| found.iter().any(|(read_at, _)| *read_at == at);
    let only = segments
        .iter()
        .enumerate()
        .all(|(at, segment)| reading(at) || is_cd(segment));
    let reads: Vec<FileRead> = found.into_iter().flat_map(|(_, reads)| reads).collect();
    (only && !reads.is_empty()).then_some(reads)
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

/// `less file...`, `more file...`, `bat file...`: each file whole. Any
/// option (but `bat`'s that still print every line) makes it another
/// command: `bat -r 10:20` is a range, `less +G` starts elsewhere.
fn pager(words: &[String]) -> Option<Vec<FileRead>> {
    let [pager, args @ ..] = words else {
        return None;
    };
    if !PAGERS.contains(&pager.as_str()) {
        return None;
    }
    let flags = |word: &&String| pager == BAT && BAT_FLAGS.contains(&word.as_str());
    let files = &args[args.iter().take_while(flags).count()..];
    let plain = |file: &String| file != STDIN && !file.starts_with(['-', '+']);
    (!files.is_empty() && files.iter().all(plain))
        .then(|| files.iter().map(FileRead::whole).collect())
}

/// `sed -n A,Bp file`: lines A to B of one file, to its end for `A,$p`,
/// all of it for `p`; the script may follow `-e` or `-ne`. Without `-n`,
/// only the empty script (`sed '' file`) is a read: the whole file.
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
    let [file] = files.as_slice() else {
        return None;
    };
    let script = script?;
    let (first, count) = match quiet {
        true => printed(script.strip_suffix(SED_PRINT)?)?,
        false if script.is_empty() => (1, None),
        false => return None,
    };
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

/// `head file...`, `head -n N`, `head -N`, `head -nN`: the first N lines
/// of each file, ten with no count. Another option (`-c`, a count from
/// the end `-n -5`) makes it another command.
fn head(words: &[String]) -> Option<Vec<FileRead>> {
    let (count, files) = counted(words, HEAD)?;
    let count = match count {
        None => HEAD_DEFAULT_LINES,
        Some(count) => count.parse::<usize>().ok()?,
    };
    Some(
        files
            .iter()
            .map(|file| FileRead {
                path: file.into(),
                first: 1,
                count: Some(count),
            })
            .collect(),
    )
}

/// `tail -n +K file...`: line K to the end of each file. A count from the
/// end (`tail file`, `tail -n 20`) is not judged: what it takes depends on
/// a length the line does not show.
fn tail(words: &[String]) -> Option<Vec<FileRead>> {
    let (count, files) = counted(words, TAIL)?;
    let first = count?
        .strip_prefix(FROM_LINE)?
        .parse::<usize>()
        .ok()?
        .max(1);
    Some(
        files
            .iter()
            .map(|file| FileRead {
                path: file.into(),
                first,
                count: None,
            })
            .collect(),
    )
}

/// The count and files of `program [-n N | -nN | --lines N | -N] file...`:
/// at most one count, at least one file, no other option, no `-`.
fn counted<'a>(words: &'a [String], program: &str) -> Option<(Option<&'a str>, &'a [String])> {
    let [first, args @ ..] = words else {
        return None;
    };
    if first != program {
        return None;
    }
    let (count, files) = match args {
        [flag, count, files @ ..] if flag == LINES || flag == LINES_LONG => {
            (Some(count.as_str()), files)
        }
        [flag, files @ ..] if flag.starts_with(LINES) && flag.len() > LINES.len() => {
            (Some(&flag[LINES.len()..]), files)
        }
        [flag, files @ ..]
            if flag.len() > 1
                && flag.starts_with('-')
                && flag[1..].chars().all(|c| c.is_ascii_digit()) =>
        {
            (Some(&flag[1..]), files)
        }
        files => (None, files),
    };
    let plain = |file: &String| !file.starts_with('-');
    (!files.is_empty() && files.iter().all(plain)).then_some((count, files))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::segments;

    fn reads(command: &str) -> Option<Vec<FileRead>> {
        reads_of(&words(command))
    }

    fn range(path: &str, first: usize, count: Option<usize>) -> FileRead {
        FileRead {
            path: path.into(),
            first,
            count,
        }
    }

    #[test]
    fn head_takes_its_count_or_ten_lines_of_each_file() {
        for (command, want) in [
            ("head a.rs", vec![range("a.rs", 1, Some(10))]),
            ("head -n 400 a.rs", vec![range("a.rs", 1, Some(400))]),
            ("head -n400 a.rs", vec![range("a.rs", 1, Some(400))]),
            ("head --lines 7 a.rs", vec![range("a.rs", 1, Some(7))]),
            ("head -40 a.rs", vec![range("a.rs", 1, Some(40))]),
            (
                "head -n 3 a.rs b.rs",
                vec![range("a.rs", 1, Some(3)), range("b.rs", 1, Some(3))],
            ),
        ] {
            assert_eq!(reads(command), Some(want), "{command}");
        }
        for other in [
            "head",
            "head -n 5",
            "head -c 100 a.rs",
            "head -n -5 a.rs",
            "head -n x a.rs",
            "head -nx a.rs",
            "head -n 5 a.rs -",
            "head -q a.rs",
            "head - a.rs",
            "header a.rs",
        ] {
            assert_eq!(reads(other), None, "{other}");
        }
    }

    #[test]
    fn a_pager_prints_each_file_whole_and_an_option_makes_it_another_command() {
        let whole = |paths: &[&str]| Some(paths.iter().map(FileRead::whole).collect::<Vec<_>>());
        for (command, want) in [
            ("less a.rs", whole(&["a.rs"])),
            ("more a.rs b.rs", whole(&["a.rs", "b.rs"])),
            ("bat a.rs", whole(&["a.rs"])),
            ("bat -p a.rs", whole(&["a.rs"])),
            ("bat --paging=never -n a.rs", whole(&["a.rs"])),
            ("bat --plain a.rs", whole(&["a.rs"])),
        ] {
            assert_eq!(reads(command), want, "{command}");
        }
        for other in [
            "less",
            "bat",
            "less -N a.rs",
            "less +G a.rs",
            "less -p",
            "more +20 a.rs",
            "bat -r 10:20 a.rs",
            "bat --line-range 10:20 a.rs",
            "bat -l rust a.rs",
            "bat -p",
            "less -",
            "less -- a.rs",
            "less -p a.rs",
            "lesser a.rs",
        ] {
            assert_eq!(reads(other), None, "{other}");
        }
    }

    #[test]
    fn sed_without_n_is_a_read_only_with_the_empty_script() {
        for command in ["sed '' a.rs", "sed \"\" a.rs", "sed -e '' a.rs"] {
            assert_eq!(
                reads(command),
                Some(vec![FileRead::whole("a.rs")]),
                "{command}"
            );
        }
        for other in [
            "sed p a.rs",
            "sed 's/a/b/' a.rs",
            "sed '' a.rs b.rs",
            "sed ''",
            "sed -i '' a.rs",
            "sed -n '' a.rs",
            "sed '' -",
        ] {
            assert_eq!(reads(other), None, "{other}");
        }
    }

    #[test]
    fn tail_is_a_read_only_from_a_line_on() {
        assert_eq!(
            reads("tail -n +20 a.rs"),
            Some(vec![range("a.rs", 20, None)])
        );
        assert_eq!(reads("tail -n+1 a.rs"), Some(vec![range("a.rs", 1, None)]));
        assert_eq!(reads("tail -n +0 a.rs"), Some(vec![range("a.rs", 1, None)]));
        for other in [
            "tail a.rs",
            "tail -n 20 a.rs",
            "tail -20 a.rs",
            "tail -f a.log",
            "tail -n +x a.rs",
            "tail -n +5",
            "tail -c +5 a.rs",
        ] {
            assert_eq!(reads(other), None, "{other}");
        }
    }

    #[test]
    fn only_reads_wants_every_command_a_cd_or_a_read() {
        let only = |command: &str| only_reads(&segments(command), None, &plain_words);
        assert_eq!(
            only("cd src && cat a.rs"),
            Some(vec![FileRead::whole("src/a.rs")])
        );
        assert_eq!(
            only("sed -n 1,5p a.rs; head b.rs"),
            Some(vec![range("a.rs", 1, Some(5)), range("b.rs", 1, Some(10))])
        );
        for other in [
            "cat a.rs && cargo test",
            "cat a.rs | grep x",
            "cd src",
            "cat > a.rs <<'EOF'\nx\nEOF",
            "cat src/*.rs",
            "",
        ] {
            assert_eq!(only(other), None, "{other}");
        }
    }
}
