//! Markdown: its headings as sections nested by level, each running to the
//! last line before the next heading of its level or above, and in them
//! every numbered item at the start of a line that runs over more than one
//! line - the steps of a playbook, which an agent otherwise finds with
//! `grep -n '^2\.'`. A one-line item needs no range. Nothing inside a
//! fenced code block counts: a `# comment` in a shell example is no heading.

use super::{Outliner, Parsed, Symbol, SymbolKind, extension};

const MARKDOWN_EXTENSIONS: &[&str] = &["md", "markdown"];
const MAX_LEVEL: usize = 6;
/// A heading may be indented this much and stay a heading.
const MAX_INDENT: usize = 3;
/// An item's number: at most so many digits, and a letter (`4a.`).
const MAX_DIGITS: usize = 3;
const NAME_MAX_CHARS: usize = 60;
const FENCES: [char; 2] = ['`', '~'];
const FENCE_MIN: usize = 3;
const BOLD: &str = "**";

pub struct Markdown;

impl Outliner for Markdown {
    fn language(&self) -> &'static str {
        "markdown"
    }
    fn supports(&self, path: &str) -> bool {
        MARKDOWN_EXTENSIONS.contains(&extension(path).as_str())
    }
    fn read(&self, source: &str) -> anyhow::Result<Parsed> {
        Ok(Parsed::whole(Sections::read(source)))
    }
    fn is_code(&self) -> bool {
        false
    }
}

/// The sections still open, innermost last, with their levels.
#[derive(Default)]
struct Sections {
    open: Vec<(usize, Symbol)>,
    roots: Vec<Symbol>,
    item: Option<Symbol>,
    /// The last line with text on it so far.
    last_text: usize,
}

impl Sections {
    fn read(source: &str) -> Vec<Symbol> {
        let lines: Vec<&str> = source.lines().collect();
        let code = fenced(&lines);
        let mut sections = Sections::default();
        for (at, text) in lines.iter().enumerate() {
            let line = at + 1;
            let at_margin = text.starts_with(|c: char| !c.is_whitespace());
            if at_margin {
                sections.close_item();
            }
            if !code[at] {
                if let Some((level, name)) = heading(text) {
                    sections.close_to(level);
                    sections
                        .open
                        .push((level, symbol(SymbolKind::Section, name, line)));
                } else if let Some(name) = numbered(text) {
                    sections.item = Some(symbol(SymbolKind::Item, name, line));
                }
            }
            if !text.trim().is_empty() {
                sections.last_text = line;
            }
        }
        sections.close_item();
        sections.close_to(1);
        sections.roots
    }

    /// The item ends at the last line of text before this one; one that
    /// took a single line is dropped.
    fn close_item(&mut self) {
        if let Some(mut item) = self.item.take() {
            item.end_line = self.last_text.max(item.start_line);
            if item.end_line > item.start_line {
                self.place(item);
            }
        }
    }

    /// Ends every open section of `level` or deeper.
    fn close_to(&mut self, level: usize) {
        while self.open.last().is_some_and(|(open, _)| *open >= level) {
            let (_, mut section) = self.open.pop().expect("checked above");
            section.end_line = self.last_text.max(section.start_line);
            self.place(section);
        }
    }

    fn place(&mut self, symbol: Symbol) {
        match self.open.last_mut() {
            Some((_, parent)) => parent.children.push(symbol),
            None => self.roots.push(symbol),
        }
    }
}

fn symbol(kind: SymbolKind, name: String, line: usize) -> Symbol {
    Symbol {
        kind,
        name,
        exported: false,
        decorator: None,
        start_line: line,
        end_line: line,
        name_line: None,
        children: Vec::new(),
        fields: 0,
        deps: 0,
    }
}

/// `## The tools ##` as level 2, `The tools`.
fn heading(text: &str) -> Option<(usize, String)> {
    let indent = text.len() - text.trim_start_matches(' ').len();
    if indent > MAX_INDENT {
        return None;
    }
    let marks = &text[indent..];
    let level = marks.len() - marks.trim_start_matches('#').len();
    let rest = &marks[level..];
    if !(1..=MAX_LEVEL).contains(&level) || !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return None;
    }
    let name = rest.trim().trim_end_matches('#').trim();
    (!name.is_empty())
        .then(|| shortened(name))
        .map(|name| (level, name))
}

/// `2. **Run the checks**: ...` as `2. Run the checks`; the bold
/// words are the step's title when it opens with them.
fn numbered(text: &str) -> Option<String> {
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if !(1..=MAX_DIGITS).contains(&digits) {
        return None;
    }
    let after = &text[digits..];
    let letter = usize::from(after.starts_with(|c: char| c.is_ascii_lowercase()));
    let rest = after[letter..].strip_prefix(". ")?.trim();
    if rest.is_empty() {
        return None;
    }
    let title = rest
        .strip_prefix(BOLD)
        .and_then(|bold| bold.split_once(BOLD))
        .map_or(rest, |(title, _)| title);
    Some(format!(
        "{}. {}",
        &text[..digits + letter],
        shortened(title)
    ))
}

/// Without the backticks and stars, at most `NAME_MAX_CHARS` characters.
fn shortened(text: &str) -> String {
    let plain: String = text.chars().filter(|c| !matches!(c, '`' | '*')).collect();
    let plain = plain.trim();
    match plain.char_indices().nth(NAME_MAX_CHARS) {
        Some((cut, _)) => format!("{}…", plain[..cut].trim_end()),
        None => plain.to_owned(),
    }
}

/// Which lines are a fence or inside one; a fence left open runs to the end.
fn fenced(lines: &[&str]) -> Vec<bool> {
    let mut open: Option<(char, usize)> = None;
    lines
        .iter()
        .map(|text| {
            let text = text.trim_start();
            let fence = FENCES.into_iter().find_map(|mark| {
                let run = text.len() - text.trim_start_matches(mark).len();
                (run >= FENCE_MIN).then_some((mark, run))
            });
            match (open, fence) {
                (None, Some(found)) => open = Some(found),
                (Some((mark, run)), Some((found, length)))
                    if found == mark && length >= run && text[length..].trim().is_empty() =>
                {
                    open = None;
                    return true;
                }
                _ => {}
            }
            open.is_some()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `kind name L1-2`, children indented.
    fn shape(source: &str) -> Vec<String> {
        fn walk(symbols: &[Symbol], depth: usize, out: &mut Vec<String>) {
            for s in symbols {
                out.push(format!(
                    "{}{} {} L{}-{}",
                    "  ".repeat(depth),
                    s.kind.label(),
                    s.name,
                    s.start_line,
                    s.end_line
                ));
                walk(&s.children, depth + 1, out);
            }
        }
        let mut out = Vec::new();
        walk(&Sections::read(source), 0, &mut out);
        out
    }

    #[test]
    fn headings_nest_by_level_and_end_at_their_last_line_of_text() {
        let source = "# Guide\nintro\n\n## Install\nrun it\n\n\n### On a Mac ###\nbrew\n## Use\nlook\n\n# Other\n";
        assert_eq!(
            shape(source),
            [
                "section Guide L1-11",
                "  section Install L4-9",
                "    section On a Mac L8-9",
                "  section Use L10-11",
                "section Other L13-13",
            ]
        );
    }

    #[test]
    fn only_a_real_heading_is_one() {
        let source = "#hashtag\n####### seven\n    # indented code\n   # Three spaces\n#\n# \n";
        assert_eq!(
            shape(source),
            ["section Three spaces L4-6"],
            "the rest is its text"
        );
    }

    #[test]
    fn nothing_inside_a_fence_counts_and_an_open_one_runs_to_the_end() {
        let source = "# Real\n```bash\n# not a heading\n1. not\n   a step\n```\n## After\n~~~~\n# inside\n~~~\n# still inside\n";
        assert_eq!(
            shape(source),
            ["section Real L1-11", "  section After L7-11"],
            "a ~~~ does not close a ~~~~ fence"
        );
        let info = "```\n```bash\n# inside still\n```\n# Out\n";
        assert_eq!(
            shape(info),
            ["section Out L5-5"],
            "a fence with words after it opens, it never closes"
        );
    }

    #[test]
    fn a_numbered_item_over_several_lines_is_a_step_of_its_section() {
        let source = "## Order\n\
                      1. **Freeze the `main` branch**: then\n   \
                         `git tag`.\n\
                      2. One line only.\n\
                      4a. **Tag the commit** with\n   \
                          the version\n\n   \
                          and push it.\n\
                      not indented, so the item ended\n  \
                        12. indented, no step\n\
                      ## Next\n";
        assert_eq!(
            shape(source),
            [
                "section Order L1-10",
                "  item 1. Freeze the main branch L2-3",
                "  item 4a. Tag the commit L5-8",
                "section Next L11-11",
            ]
        );
    }

    #[test]
    fn an_item_ends_at_a_heading_and_one_before_any_heading_is_a_root() {
        let source =
            "1. Install\n   it\n# Use\n10. Plain text title that runs on\n    over two lines\n";
        assert_eq!(
            shape(source),
            [
                "item 1. Install L1-2",
                "section Use L3-5",
                "  item 10. Plain text title that runs on L4-5",
            ]
        );
        for no_step in [
            "1000. four digits\n  x\n",
            "1.no space\n  x\n",
            "1. \n  x\n",
            "1) paren\n  x\n",
        ] {
            assert!(shape(no_step).is_empty(), "{no_step:?}");
        }
    }

    #[test]
    fn a_long_name_is_cut_on_a_character() {
        let long = format!("# {}\n", "ж".repeat(NAME_MAX_CHARS + 5));
        let name = &Sections::read(&long)[0].name;
        assert_eq!(name.chars().count(), NAME_MAX_CHARS + 1);
        assert!(name.ends_with('…'));
        assert!(Sections::read("").is_empty());
    }
}
