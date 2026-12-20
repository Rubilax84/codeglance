//! What one tool call of a session was, as far as looking things up goes:
//! a codeglance tool or command, a grep (the Grep tool, or `grep`/`rg`
//! starting a shell command, not filtering another's output nor reading a log or one file that is not source), a language
//! server call, or a file read whole or by range: by the Read tool, or by
//! a shell command that does nothing but print files (`cat`, `sed -n
//! A,Bp`, `head`, `tail -n +K`, as the read guard finds them). A picture or
//! a PDF the Read tool shows is looked at, not looked up, so it is not a
//! read here.

use super::{grep_target, other};
use crate::shell::{self, FileRead, GREPS, Segment};
use serde_json::Value;

const MCP_PREFIX: &str = "mcp__codeglance__";
const PROGRAM: &str = "codeglance";
/// Parse only the prefix. Even an incomplete lookup has a known intent.
/// Skip global option values before matching a command (a repo may be called "read").
fn subcommand(words: &[String]) -> &str {
    use clap::CommandFactory;
    static CLI: std::sync::LazyLock<clap::Command> =
        std::sync::LazyLock::new(crate::args::Cli::command);
    let mut args = words.iter();
    while let Some(word) = args.next() {
        if let Some(flag) = word.strip_prefix("--") {
            let (name, value) = flag
                .split_once('=')
                .map_or((flag, false), |(k, _)| (k, true));
            let Some(arg) = CLI.get_arguments().find(|a| a.get_long() == Some(name)) else {
                return "?";
            };
            if arg.get_action().takes_values() && !value {
                args.next();
            }
        } else {
            return CLI
                .find_subcommand(word.as_str())
                .map_or("?", |cmd| cmd.get_name());
        }
    }
    "?"
}
/// What the Read tool shows as an image or as pages rather than as lines.
const PICTURES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "pdf"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    /// The MCP tool's name, or `cli <subcommand>`.
    Codeglance(String),
    Grep,
    GrepInBash,
    Lsp,
    ReadWhole,
    ReadRange,
    /// Any other tool: Bash by program group, other tool by name, or picture read.
    Other(String),
}

impl Call {
    /// The name its answers are added up under, the same for every tool of
    /// a kind.
    pub fn kind(&self) -> &'static str {
        match self {
            Call::Codeglance(_) => "codeglance",
            Call::Grep => "grep",
            Call::GrepInBash => "grep_in_bash",
            Call::Lsp => "lsp",
            Call::ReadWhole => "read_whole",
            Call::ReadRange => "read_range",
            Call::Other(_) => "other",
        }
    }
}

pub fn classify(name: &str, input: &Value) -> Call {
    if let Some(tool) = name.strip_prefix(MCP_PREFIX) {
        return Call::Codeglance(tool.to_owned());
    }
    match name {
        "Grep" => Call::Grep,
        "LSP" => Call::Lsp,
        "Read" if is_picture(input) => Call::Other(other::PICTURE_KEY.to_owned()),
        "Read" if input.get("offset").is_some() || input.get("limit").is_some() => Call::ReadRange,
        "Read" => Call::ReadWhole,
        "Bash" => shell(input["command"].as_str().unwrap_or_default()),
        _ => Call::Other(other::tool_key(name)),
    }
}

/// The file a read call reads, the first of a shell read's; empty for
/// another call.
pub fn read_file(name: &str, input: &Value) -> String {
    match name {
        "Bash" => shell_reads(input["command"].as_str().unwrap_or_default())
            .and_then(|reads| reads.into_iter().next())
            .map(|read| read.path.to_string_lossy().into_owned())
            .unwrap_or_default(),
        _ => input["file_path"].as_str().unwrap_or_default().to_owned(),
    }
}

/// The reads of a shell command that does nothing but read (and `cd`).
fn shell_reads(command: &str) -> Option<Vec<FileRead>> {
    let segments = shell::segments(&shell::without_error_redirections(command));
    shell::only_reads(&segments, None, &shell::plain_words)
}

fn is_picture(input: &Value) -> bool {
    let path = std::path::Path::new(input["file_path"].as_str().unwrap_or_default());
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| PICTURES.contains(&extension.to_ascii_lowercase().as_str()))
}

/// A codeglance command wins over a grep in the same command line.
fn shell(command: &str) -> Call {
    let segments = shell::segments(command);
    let program_of = |segment: &Segment| -> Vec<String> {
        shell::command(&shell::words(&segment.text)).to_vec()
    };
    for segment in &segments {
        let words = program_of(segment);
        if words
            .first()
            .is_some_and(|word| shell::program(word) == PROGRAM)
        {
            return Call::Codeglance(format!("cli {}", subcommand(&words[1..])));
        }
    }
    let searched = segments.iter().any(searches_code);
    if searched {
        return Call::GrepInBash;
    }
    match shell_reads(command) {
        Some(reads) if reads.iter().all(FileRead::is_ranged) => Call::ReadRange,
        Some(_) => Call::ReadWhole,
        None => Call::Other(other::bash_group(&segments).to_owned()),
    }
}

fn searches_code(segment: &Segment) -> bool {
    !segment.piped
        && shell::command(&shell::words(&segment.text))
            .first()
            .is_some_and(|word| GREPS.contains(&shell::program(word)))
        && grep_target::searches_code(segment)
}

#[derive(Debug, PartialEq)]
pub(super) enum Intent {
    Definition,
    Ambiguous,
    Other,
}

fn intent(pattern: &str) -> Intent {
    if shell::pattern::wanted(pattern).is_some() {
        Intent::Definition
    } else {
        let name = pattern
            .trim_start_matches(r"\b")
            .trim_start_matches(r"\<")
            .trim_end_matches(r"\b")
            .trim_end_matches(r"\>");
        let identifier = |s: &str| {
            s.starts_with(|c: char| c.is_alphabetic() || matches!(c, '_' | '$'))
                && s.chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '$'))
        };
        if name
            .replace(r"\.", ".")
            .split("::")
            .flat_map(|part| part.split('.'))
            .all(identifier)
        {
            Intent::Ambiguous
        } else {
            Intent::Other
        }
    }
}

pub(super) fn grep_intent(input: &Value, bash: bool) -> Intent {
    if !bash {
        if input["path"]
            .as_str()
            .is_some_and(|p| !grep_target::may_hold_source(p))
        {
            return Intent::Other;
        }
        return intent(input["pattern"].as_str().unwrap_or_default());
    }
    let segments = shell::segments(input["command"].as_str().unwrap_or_default());
    // One shell call is one observation. An explicit definition wins.
    let mut result = Intent::Other;
    for segment in segments.iter().filter(|s| searches_code(s)) {
        if let Some((pattern, _)) = shell::grep::query(segment) {
            match intent(&pattern) {
                Intent::Definition => return Intent::Definition,
                Intent::Ambiguous => result = Intent::Ambiguous,
                Intent::Other => (),
            }
        }
    }
    result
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
        assert_eq!(
            classify("mcp__other__find", &json!({})),
            Call::Other("mcp__other".into())
        );
    }

    #[test]
    fn a_picture_or_a_pdf_is_looked_at_not_read() {
        for path in [
            "shot.png",
            "a/b/Render.JPG",
            "x.jpeg",
            "y.gif",
            "z.webp",
            "w.bmp",
            "spec.pdf",
        ] {
            assert_eq!(
                classify("Read", &json!({"file_path": path})),
                Call::Other(other::PICTURE_KEY.into()),
                "{path}"
            );
        }
        assert_eq!(
            classify("Read", &json!({"file_path": "doc.pdf", "pages": "1-3"})),
            Call::Other(other::PICTURE_KEY.into())
        );
        for path in ["icon.svg", "png.ts", "pngs/a.rs", "Makefile", "a.png.md"] {
            assert_eq!(
                classify("Read", &json!({"file_path": path})),
                Call::ReadWhole,
                "{path}"
            );
        }
        assert_eq!(
            classify("Read", &json!({"file_path": "big.ts", "offset": 3})),
            Call::ReadRange
        );
        assert_eq!(
            classify("Bash", &json!({})),
            Call::Other(other::OTHER.into())
        );
    }

    #[test]
    fn compound_searches_and_bounded_names() {
        for cmd in [
            "rg 'fn total' src && rg 'class Cart' src",
            "rg TODO src; rg 'fn total' src",
        ] {
            assert_eq!(
                grep_intent(&json!({"command":cmd}), true),
                Intent::Definition
            );
        }
        for p in [
            r"\bCart\b",
            r"\<Cart\>",
            "Cart::new",
            r"cart\.total",
            "cart.total",
        ] {
            assert_eq!(intent(p), Intent::Ambiguous);
        }
    }

    #[test]
    fn intent_keeps_text_and_identifiers_apart() {
        for (p, expected) in [
            ("Cart", Intent::Ambiguous),
            ("class Cart", Intent::Definition),
            ("some text", Intent::Other),
            ("Cart|Order", Intent::Other),
        ] {
            assert_eq!(grep_intent(&json!({"pattern":p}), false), expected);
            assert_eq!(
                grep_intent(&json!({"command":format!("rg -n '{p}' src")}), true),
                expected
            );
        }
        assert_eq!(
            grep_intent(&json!({"pattern":"class Cart","path":"test.log"}), false),
            Intent::Other
        );
    }

    #[test]
    fn all_commands_and_global_values() {
        use clap::CommandFactory;
        for cmd in crate::args::Cli::command().get_subcommands() {
            let name = cmd.get_name();
            assert_eq!(
                bash(&format!(
                    "codeglance --repo read --model=find --tokenizer uses {name}"
                )),
                Call::Codeglance(format!("cli {name}"))
            );
        }
        assert_eq!(
            bash("codeglance bogus find"),
            Call::Codeglance("cli ?".into())
        );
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
        assert_eq!(
            bash("cat ~/work/codeglance/README.md"),
            Call::Other(other::CAT.into())
        );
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
            "cargo test | tee log; grep -rn x src",
            "grep -rn x /tmp/a.log src",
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
            "cargo test --all 2>&1 | grep -E FAILED",
            "git log --oneline | grep fix",
            "ps aux | grep node",
            "grep ERROR server.log",
            "grep -n FAILED /tmp/out",
            "rg x /private/tmp/s/scratch/notes.rs",
            "grep version package.json",
            "ls; grep -n Added CHANGELOG.md",
        ] {
            assert_eq!(bash(filter).kind(), "other", "{filter}");
        }
    }

    #[test]
    fn bash_commands_are_grouped_by_first_unpiped_program() {
        for (command, expected) in [
            ("git diff --stat", other::GIT_DIFF),
            ("git -C api diff", other::GIT_DIFF),
            ("git show HEAD", other::GIT_SHOW),
            ("git log -n 5", other::GIT_LOG),
            ("git status", other::GIT),
            ("git commit -m diff", other::GIT),
            ("git", other::GIT),
            ("cd x && cargo test", other::CARGO),
            ("cargo clippy --all-targets", other::CARGO),
            ("npx nx test", other::NODE_TOOLS),
            ("npm run build", other::NODE_TOOLS),
            ("pnpm install", other::NODE_TOOLS),
            ("yarn test", other::NODE_TOOLS),
            ("nx affected -t test", other::NODE_TOOLS),
            ("cat a | head", other::CAT),
            ("| head", other::OTHER),
            ("echo hi | head", other::OTHER),
            ("sed -i s/a/b/ a.rs", other::SED),
            ("sed -n '1,10p' a.rs | grep x", other::SED),
            ("head -c 20 a.txt", other::HEAD_TAIL),
            ("cat > a.rs <<'EOF'\nx\nEOF", other::CAT),
            ("cat a.rs && cargo test", other::CAT),
            ("tail -f app.log", other::HEAD_TAIL),
            ("ls -la", other::LS_FIND),
            ("find . -name '*.rs'", other::LS_FIND),
            ("python script.py", other::PYTHON),
            ("python3 -c 'print(1)'", other::PYTHON),
            ("curl -s https://example.com", other::CURL),
            ("gh pr view 1", other::GH_GLAB),
            ("glab mr list", other::GH_GLAB),
            ("cd /tmp", other::OTHER),
            ("wc -l a.txt", other::OTHER),
        ] {
            assert_eq!(bash(command), Call::Other(expected.into()), "{command}");
        }
    }

    #[test]
    fn a_shell_command_that_only_prints_files_is_a_read() {
        for (command, expected, file) in [
            ("cat src/a.rs", Call::ReadWhole, "src/a.rs"),
            ("cd src && cat -n a.rs b.md", Call::ReadWhole, "src/a.rs"),
            (
                "cat package.json 2>/dev/null",
                Call::ReadWhole,
                "package.json",
            ),
            ("sed -n '1,40p' src/a.rs", Call::ReadRange, "src/a.rs"),
            ("sed -n p src/a.rs", Call::ReadWhole, "src/a.rs"),
            ("head -n 20 a.txt", Call::ReadRange, "a.txt"),
            ("tail -n +5 a.ts", Call::ReadRange, "a.ts"),
            ("sed -n 1,5p a.rs; cat b.rs", Call::ReadWhole, "a.rs"),
        ] {
            assert_eq!(bash(command), expected, "{command}");
            assert_eq!(read_file("Bash", &json!({ "command": command })), file);
        }
        assert_eq!(read_file("Read", &json!({"file_path": "a.rs"})), "a.rs");
        assert_eq!(read_file("Bash", &json!({"command": "ls"})), "");
        assert_eq!(read_file("Glob", &json!({})), "");
    }

    #[test]
    fn read_extensions_group_into_fixed_buckets() {
        for (path, expected) in [
            ("src/main.rs", other::EXT_CODE),
            ("a.ts", other::EXT_CODE),
            ("App.tsx", other::EXT_CODE),
            ("index.js", other::EXT_CODE),
            ("mod.mjs", other::EXT_CODE),
            ("script.py", other::EXT_CODE),
            ("main.go", other::EXT_CODE),
            ("lib.cpp", other::EXT_CODE),
            ("migrations/01.sql", other::EXT_CODE),
            ("README.md", other::EXT_MD),
            ("docs/GUIDE.MARKDOWN", other::EXT_MD),
            ("package.json", other::EXT_JSON),
            ("session.jsonl", other::EXT_JSONL),
            ("server.log", other::EXT_LOG),
            ("Makefile", other::EXT_OTHER),
            ("notes.txt", other::EXT_OTHER),
            ("", other::EXT_OTHER),
        ] {
            assert_eq!(other::read_group(path), expected, "{path}");
        }
    }

    #[test]
    fn other_tools_keep_name_and_mcp_reduces_to_server() {
        for (name, expected) in [
            ("Edit", "Edit"),
            ("Write", "Write"),
            ("Agent", "Agent"),
            ("WebFetch", "WebFetch"),
            ("TodoWrite", "TodoWrite"),
            ("mcp__linear__list_issues", "mcp__linear"),
            ("mcp__srv__nested__tool", "mcp__srv"),
            ("mcp__justserver", "mcp__justserver"),
            ("", other::OTHER),
        ] {
            assert_eq!(
                classify(name, &json!({})),
                Call::Other(expected.into()),
                "{name}"
            );
        }
    }
}
