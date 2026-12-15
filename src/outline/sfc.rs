//! Single-file components (Vue, Svelte, Astro): the code of each script
//! block, read by the JavaScript or TypeScript outliner and moved to the
//! lines it stands on in the file. The file as a whole has no grammar
//! (`grammar()` is `None`), so a review reads names in it by their
//! spelling, as it does in a language it has no tree for.

use super::{JavaScript, Outliner, Parsed, Symbol, Tsx, TypeScript, extension};
use anyhow::Result;

const SCRIPT_OPEN: &str = "<script";
const SCRIPT_CLOSE: &str = "</script";
const FENCE: &str = "---";

pub struct Sfc {
    name: &'static str,
    extensions: &'static [&'static str],
    /// Astro: code between two `---` lines opens the file.
    frontmatter: bool,
    /// Astro scripts are TypeScript; elsewhere only `lang="ts"` makes them so.
    typescript_by_default: bool,
}

impl Sfc {
    pub fn vue() -> Sfc {
        Sfc::new("vue", &["vue"], false, false)
    }
    pub fn svelte() -> Sfc {
        Sfc::new("svelte", &["svelte"], false, false)
    }
    pub fn astro() -> Sfc {
        Sfc::new("astro", &["astro"], true, true)
    }

    fn new(
        name: &'static str,
        extensions: &'static [&'static str],
        frontmatter: bool,
        typescript_by_default: bool,
    ) -> Sfc {
        Sfc {
            name,
            extensions,
            frontmatter,
            typescript_by_default,
        }
    }

    fn read_block(&self, block: &Block) -> Result<Parsed> {
        let mut parsed = match block.language(self.typescript_by_default) {
            ScriptLanguage::TypeScript => TypeScript.read(&block.code)?,
            ScriptLanguage::Tsx => Tsx.read(&block.code)?,
            ScriptLanguage::JavaScript => JavaScript.read(&block.code)?,
        };
        parsed
            .symbols
            .iter_mut()
            .for_each(|s| shift(s, block.first_row));
        parsed.notes = (parsed.notes.into_iter())
            .map(|note| note.shifted(block.first_row))
            .collect();
        Ok(parsed)
    }
}

impl Outliner for Sfc {
    fn language(&self) -> &'static str {
        self.name
    }
    fn supports(&self, path: &str) -> bool {
        self.extensions.contains(&extension(path).as_str())
    }
    fn read(&self, source: &str) -> Result<Parsed> {
        let mut all = Parsed::default();
        for block in blocks(source, self.frontmatter) {
            let parsed = self.read_block(&block)?;
            all.symbols.extend(parsed.symbols);
            all.notes.extend(parsed.notes);
            all.errors |= parsed.errors;
        }
        Ok(all)
    }
}

enum ScriptLanguage {
    TypeScript,
    Tsx,
    JavaScript,
}

/// The code of one script block and the row (0-based) it starts on.
struct Block {
    /// The opening tag, empty for Astro's frontmatter.
    tag: String,
    code: String,
    first_row: usize,
}

impl Block {
    fn language(&self, typescript_by_default: bool) -> ScriptLanguage {
        match attribute(&self.tag, "lang").as_deref() {
            Some("ts" | "typescript") => ScriptLanguage::TypeScript,
            Some("tsx") => ScriptLanguage::Tsx,
            Some(_) => ScriptLanguage::JavaScript,
            None if typescript_by_default => ScriptLanguage::TypeScript,
            None => ScriptLanguage::JavaScript,
        }
    }
}

/// The script blocks of `source`: Astro's frontmatter, then each
/// `<script ...>` (its opening tag may span lines). A line is not scanned
/// for the end of a block, so a `</script` inside a string cuts the block
/// short there, and a `<script` in a comment or a template string opens
/// one; each only loses the symbols after it.
fn blocks(source: &str, frontmatter: bool) -> Vec<Block> {
    let lines: Vec<&str> = source.lines().collect();
    let mut blocks = Vec::new();
    let mut row = 0;
    if frontmatter && lines.first().is_some_and(|line| line.trim_end() == FENCE) {
        let closing = lines.iter().skip(1).position(|l| l.trim_end() == FENCE);
        if let Some(end) = closing {
            blocks.push(Block {
                tag: String::new(),
                code: lines[1..=end].join("\n"),
                first_row: 1,
            });
            row = end + 2;
        }
    }
    while row < lines.len() {
        match script_at(&lines, row) {
            Some((block, next)) => {
                blocks.extend(block);
                row = next;
            }
            None => row += 1,
        }
    }
    blocks
}

/// The script that opens on `row`, when one does, and the row after it.
/// A `<script ... />` has no code, so no block.
fn script_at(lines: &[&str], row: usize) -> Option<(Option<Block>, usize)> {
    let rest = lines[row].trim_start().strip_prefix(SCRIPT_OPEN)?;
    if !rest.starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/') && !rest.is_empty() {
        return None;
    }
    let mut tag_end = row;
    while !lines[tag_end].contains('>') && tag_end + 1 < lines.len() {
        tag_end += 1;
    }
    let tag = lines[row..=tag_end].join(" ");
    let (opening, after) = lines[tag_end]
        .split_once('>')
        .unwrap_or((lines[tag_end], ""));
    if opening.ends_with('/') {
        return Some((None, tag_end + 1));
    }
    let mut code = Vec::new();
    let mut at = tag_end;
    let mut text = after;
    loop {
        if let Some((before, _)) = text.split_once(SCRIPT_CLOSE) {
            code.push(before);
            break;
        }
        code.push(text);
        at += 1;
        match lines.get(at) {
            Some(line) => text = line,
            None => break,
        }
    }
    let block = Block {
        tag,
        code: code.join("\n"),
        first_row: tag_end,
    };
    Some((Some(block), at + 1))
}

/// The value of `name` in an opening tag: `lang="ts"`, `lang='ts'`, `lang=ts`.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let pattern = format!(" {name}=");
    let (_, rest) = tag.split_once(&pattern)?;
    let value = rest.trim_start_matches(['"', '\'']);
    let end = value
        .find(['"', '\'', ' ', '>', '/'])
        .unwrap_or(value.len());
    Some(value[..end].to_owned())
}

/// Moves a symbol, and what is in it, down by `rows`.
fn shift(symbol: &mut Symbol, rows: usize) {
    symbol.start_line += rows;
    symbol.end_line += rows;
    if let Some(line) = symbol.name_line.as_mut() {
        *line += rows;
    }
    symbol.children.iter_mut().for_each(|c| shift(c, rows));
}
