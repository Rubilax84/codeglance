//! What one tool call of a session was, as far as looking things up goes:
//! a codeglance tool or command, a grep (the Grep tool, or `grep`/`rg`
//! starting a shell command, not filtering another's output), a language
//! server call, or a file read whole or by range.

use serde_json::Value;

const MCP_PREFIX: &str = "mcp__codeglance__";
const PROGRAM: &str = "codeglance";
const SUBCOMMANDS: &[&str] = &[
    "serve", "projects", "map", "file", "find", "read", "index", "search", "similar", "review",
    "hook", "recall", "stats",
];
const GREPS: &[&str] = &["grep", "egrep", "fgrep", "rg", "ag"];
/// Words that run the next one: `time grep`, `sudo rg`.
const WRAPPERS: &[&str] = &["time", "sudo", "command", "exec", "nice"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    /// The MCP tool's name, or `cli <subcommand>`.
    Codeglance(String),
    Grep,
    GrepInBash,
    Lsp,
    ReadWhole,
    ReadRange,
    Other,
}

pub fn classify(name: &str, input: &Value) -> Call {
    if let Some(tool) = name.strip_prefix(MCP_PREFIX) {
        return Call::Codeglance(tool.to_owned());
    }
    match name {
        "Grep" => Call::Grep,
        "LSP" => Call::Lsp,
        "Read" if input.get("offset").is_some() || input.get("limit").is_some() => Call::ReadRange,
        "Read" => Call::ReadWhole,
        "Bash" => shell(input["command"].as_str().unwrap_or_default()),
        _ => Call::Other,
    }
}

/// A codeglance command wins over a grep in the same command line.
fn shell(command: &str) -> Call {
    let segments = segments(command);
    let first_words = |segment: &str| -> Vec<String> {
        let words: Vec<String> = segment
            .split_whitespace()
            .skip_while(|word| word.contains('=') && !word.starts_with('-'))
            .skip_while(|word| WRAPPERS.contains(word))
            .map(str::to_owned)
            .collect();
        words
    };
    for (_, segment) in &segments {
        let words = first_words(segment);
        if words.first().is_some_and(|word| program(word) == PROGRAM) {
            let sub = words[1..]
                .iter()
                .find(|word| SUBCOMMANDS.contains(&word.as_str()));
            return Call::Codeglance(format!("cli {}", sub.map_or("?", |s| s.as_str())));
        }
    }
    let searched = segments.iter().any(|(piped, segment)| {
        !piped
            && first_words(segment)
                .first()
                .is_some_and(|word| GREPS.contains(&program(word)))
    });
    match searched {
        true => Call::GrepInBash,
        false => Call::Other,
    }
}

/// `~/bin/rg` as `rg`.
fn program(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// The simple commands of a command line, each with whether a pipe feeds
/// it; separators inside quotes are text, and so is a here-document's body.
fn segments(command: &str) -> Vec<(bool, String)> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut piped = false;
    let mut quote: Option<char> = None;
    let mut documents: Vec<String> = Vec::new();
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        if quote.is_none() && c == '<' && chars.peek() == Some(&'<') {
            chars.next();
            if chars.peek() != Some(&'<') {
                documents.push(delimiter(&mut chars));
            }
            continue;
        }
        if quote.is_none() && c == '\n' && !documents.is_empty() {
            skip_bodies(&mut chars, std::mem::take(&mut documents));
        }
        match (quote, c) {
            (Some(open), _) if c == open => {
                quote = None;
                current.push(c);
            }
            (Some(_), _) => current.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                current.push(c);
            }
            (None, '|' | ';' | '&' | '\n' | '(' | ')') => {
                let doubled = matches!(c, '|' | '&') && chars.peek() == Some(&c);
                if doubled {
                    chars.next();
                }
                segments.push((piped, std::mem::take(&mut current)));
                piped = c == '|' && !doubled;
            }
            (None, _) => current.push(c),
        }
    }
    segments.push((piped, current));
    segments
}

/// The word after `<<` or `<<-`, its quotes taken off.
fn delimiter(chars: &mut std::iter::Peekable<std::str::Chars>) -> String {
    if chars.peek() == Some(&'-') {
        chars.next();
    }
    while chars.peek().is_some_and(|c| *c == ' ' || *c == '\t') {
        chars.next();
    }
    let mut word = String::new();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() || matches!(c, ';' | '|' | '&' | ')' | '<' | '>') {
            break;
        }
        chars.next();
        if c != '\'' && c != '"' {
            word.push(c);
        }
    }
    word
}

/// Past the bodies of `documents`, in order, each up to its delimiter line.
fn skip_bodies(chars: &mut std::iter::Peekable<std::str::Chars>, documents: Vec<String>) {
    for document in documents {
        loop {
            let line: String = chars.by_ref().take_while(|c| *c != '\n').collect();
            if line.trim() == document || chars.peek().is_none() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bash(command: &str) -> Call {
        classify("Bash", &json!({ "command": command }))
    }

    #[test]
    fn each_tool_is_what_it_looks_up_with() {
        assert_eq!(
            classify("mcp__codeglance__read_symbol", &json!({})),
            Call::Codeglance("read_symbol".into())
        );
        assert_eq!(classify("Grep", &json!({})), Call::Grep);
        assert_eq!(classify("LSP", &json!({})), Call::Lsp);
        assert_eq!(
            classify("Read", &json!({"file_path": "a"})),
            Call::ReadWhole
        );
        assert_eq!(classify("Read", &json!({"offset": 3})), Call::ReadRange);
        assert_eq!(classify("Read", &json!({"limit": 3})), Call::ReadRange);
        assert_eq!(classify("mcp__other__find", &json!({})), Call::Other);
        assert_eq!(classify("Bash", &json!({})), Call::Other);
    }

    #[test]
    fn a_codeglance_command_is_named_by_its_subcommand_wherever_it_runs() {
        assert_eq!(
            bash("codeglance find Cart"),
            Call::Codeglance("cli find".into())
        );
        assert_eq!(
            bash("cd /x && ~/bin/codeglance --repo api review --diff origin/dev | head"),
            Call::Codeglance("cli review".into())
        );
        assert_eq!(
            bash("time codeglance read Cart.add; grep -rn x ."),
            Call::Codeglance("cli read".into()),
            "it wins over the grep beside it"
        );
        assert_eq!(
            bash("codeglance --version"),
            Call::Codeglance("cli ?".into())
        );
        assert_eq!(bash("cat ~/work/codeglance/README.md"), Call::Other);
    }

    #[test]
    fn a_grep_counts_when_it_searches_not_when_it_filters() {
        for search in [
            "grep -rn saveOrder src",
            "cd api && rg -l Cart",
            "LC_ALL=C grep x a.ts",
            "ls; /usr/bin/grep x y",
            "(grep x y)",
            "a || grep x y",
            "cat > a <<'EOF'\nbody\nEOF\ngrep -n x a",
            "cat <<A <<B\none\nA\ntwo\nB\nrg z",
            "x <<< 'y'; grep x y",
            "cat <<-END\n\tbody\n\tEND\ngrep y z",
            "cat <<< 'x'\ngrep y z",
        ] {
            assert_eq!(bash(search), Call::GrepInBash, "{search}");
        }
        for filter in [
            "git log | grep fix",
            "cargo test 2>&1 | grep -E 'a|b'",
            "echo 'x; grep y'",
            "echo \"a && rg b\"",
            "npm run build",
            "cat > a.rs <<'EOF'\ngrep -rn x\nlet s = 'it's';\nEOF\nls",
            "python3 - <<EOF\n(grep x y)\nEOF",
            "cat <<-END | wc -l\n\tgrep x\n\tEND",
            "cat <<< 'grep x'",
            "cat <<EOF\ngrep x never closed",
        ] {
            assert_eq!(bash(filter), Call::Other, "{filter}");
        }
    }
}
