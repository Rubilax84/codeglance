//! What one tool call of a session was, as far as looking things up goes:
//! a codeglance tool or command, a grep (the Grep tool, or `grep`/`rg`
//! starting a shell command, not filtering another's output), a language
//! server call, or a file read whole or by range. A picture or a PDF the
//! Read tool shows is looked at, not looked up, so it is not a read here.

use crate::shell::{self, GREPS, Segment};
use serde_json::Value;

const MCP_PREFIX: &str = "mcp__codeglance__";
const PROGRAM: &str = "codeglance";
const SUBCOMMANDS: &[&str] = &[
    "serve", "projects", "map", "file", "find", "read", "index", "search", "similar", "review",
    "hook", "recall", "stats",
];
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
    Other,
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
            Call::Other => "other",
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
        "Read" if is_picture(input) => Call::Other,
        "Read" if input.get("offset").is_some() || input.get("limit").is_some() => Call::ReadRange,
        "Read" => Call::ReadWhole,
        "Bash" => shell(input["command"].as_str().unwrap_or_default()),
        _ => Call::Other,
    }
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
            let sub = words[1..]
                .iter()
                .find(|word| SUBCOMMANDS.contains(&word.as_str()));
            return Call::Codeglance(format!("cli {}", sub.map_or("?", |s| s.as_str())));
        }
    }
    let searched = segments.iter().any(|segment| {
        !segment.piped
            && program_of(segment)
                .first()
                .is_some_and(|word| GREPS.contains(&shell::program(word)))
    });
    match searched {
        true => Call::GrepInBash,
        false => Call::Other,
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
                Call::Other,
                "{path}"
            );
        }
        assert_eq!(
            classify("Read", &json!({"file_path": "doc.pdf", "pages": "1-3"})),
            Call::Other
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
