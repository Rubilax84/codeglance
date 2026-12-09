//! An agent's configuration file read whole into a JSON value: JSON as
//! Claude Code and Antigravity write it, TOML as Codex does. Why one does
//! not parse is said by its line alone, never by a piece of its text: the
//! file may hold another server's tokens.

use serde_json::Value;
use std::io::ErrorKind;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Json,
    Toml,
}

/// What was found at a configuration's path.
#[derive(Debug)]
pub enum Read {
    Missing,
    /// There, but not readable: why, as the system says it.
    Unreadable(String),
    /// Read, but not of its format: where it stops parsing.
    Malformed(String),
    Parsed(Value),
}

/// The file at `path`, parsed as `format`.
pub fn read(path: &Path, format: Format) -> Read {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Read::Missing,
        Err(error) => return Read::Unreadable(error.kind().to_string()),
    };
    match format {
        Format::Json => match serde_json::from_str(&text) {
            Ok(value) => Read::Parsed(value),
            Err(error) => Read::Malformed(format!(
                "not valid JSON at line {}, column {}",
                error.line(),
                error.column()
            )),
        },
        Format::Toml => match toml::from_str(&text) {
            Ok(value) => Read::Parsed(value),
            Err(error) => {
                let at = error.span().map_or(0, |span| span.start);
                let line = text[..at.min(text.len())].matches('\n').count() + 1;
                Read::Malformed(format!("not valid TOML at line {line}"))
            }
        },
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    const SECRET: &str = "value-not-to-be-shown";

    #[test]
    fn json_and_toml_parse_into_one_value() {
        let dir = tempfile::tempdir().unwrap();
        let (json, toml) = (dir.path().join("a.json"), dir.path().join("a.toml"));
        fs::write(&json, r#"{"mcpServers":{"x":{"command":"y"}}}"#).unwrap();
        fs::write(&toml, "[mcp_servers.x]\ncommand = \"y\"\n").unwrap();
        let Read::Parsed(json) = read(&json, Format::Json) else {
            panic!()
        };
        let Read::Parsed(toml) = read(&toml, Format::Toml) else {
            panic!()
        };
        assert_eq!(json["mcpServers"]["x"]["command"], "y");
        assert_eq!(toml["mcp_servers"]["x"]["command"], "y");
    }

    #[test]
    fn a_broken_file_is_said_by_its_line_never_its_text() {
        let dir = tempfile::tempdir().unwrap();
        let (json, toml) = (dir.path().join("a.json"), dir.path().join("a.toml"));
        fs::write(&json, format!("{{\n\"token\": {SECRET}\n}}")).unwrap();
        fs::write(&toml, format!("a = 1\ntoken = {SECRET}\n")).unwrap();
        for (path, format, said) in [
            (&json, Format::Json, "not valid JSON at line 2"),
            (&toml, Format::Toml, "not valid TOML at line 2"),
        ] {
            let Read::Malformed(why) = read(path, format) else {
                panic!("{format:?}")
            };
            assert!(why.starts_with(said), "{why}");
            assert!(!why.contains(SECRET), "{why}");
        }
    }

    #[test]
    fn a_missing_or_unreadable_file_is_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.json");
        assert!(matches!(read(&file, Format::Json), Read::Missing));
        fs::write(&file, "{}").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        assert!(matches!(read(&file, Format::Json), Read::Unreadable(_)));
        assert!(
            matches!(read(dir.path(), Format::Json), Read::Unreadable(_)),
            "a folder"
        );
    }
}
