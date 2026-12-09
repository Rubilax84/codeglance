//! An agent's configuration file read whole into a JSON value: JSON as
//! Claude Code and Antigravity write it, TOML as Codex does. Why one does
//! not parse is said by its line alone, never by a piece of its text: the
//! file may hold another server's tokens.

use crate::regular_file::{Capped, Links, read_capped};
use serde_json::Value;
use std::io::ErrorKind;
use std::path::Path;

/// The largest configuration read: an agent's account file grows with its
/// projects, but past this it is not one, and a link to a device (which
/// never ends) is refused before this matters.
pub const MAX_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Json,
    Toml,
}

/// What was found at a configuration's path.
#[derive(Debug, Clone)]
pub enum Read {
    Missing,
    /// There, but not a configuration that can be read.
    Broken(Broken),
    Parsed(Value),
}

/// Why a configuration cannot be read, and what fits it as a fix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Broken {
    /// What follows the file's name: `is a directory`.
    pub why: String,
    fix: Fix,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fix {
    MakeReadable,
    PutFile,
    RepairLink,
    Shrink,
    SaveUtf8,
    RepairSyntax,
}

impl Broken {
    fn read(why: impl Into<String>, fix: Fix) -> Read {
        Read::Broken(Broken {
            why: why.into(),
            fix,
        })
    }

    /// The fix, for the file shown as `file`.
    pub fn hint(&self, file: &str) -> String {
        match self.fix {
            Fix::MakeReadable => format!("make {file} readable by you"),
            Fix::PutFile => format!("put a regular file at {file}, or remove what is there"),
            Fix::RepairLink => format!("point the link {file} at a file, or remove it"),
            Fix::Shrink => format!("{file} is no configuration at that size: check what it holds"),
            Fix::SaveUtf8 => format!("save {file} as UTF-8 text"),
            Fix::RepairSyntax => format!("fix {file}"),
        }
    }
}

/// The file at `path`, parsed as `format`: only a regular file (through a
/// link) of at most `MAX_BYTES` is read, so a FIFO or a device a
/// repository put there neither hangs nor fills the memory.
pub fn read(path: &Path, format: Format) -> Read {
    let meta = match std::fs::metadata(path) {
        Ok(meta) => meta,
        Err(error) => return unreadable(&error),
    };
    if meta.is_dir() {
        return Broken::read("is a directory", Fix::PutFile);
    }
    if !meta.is_file() {
        return Broken::read("is not a regular file", Fix::PutFile);
    }
    let bytes = match read_capped(path, MAX_BYTES, Links::Follow) {
        Ok(Capped::Bytes(bytes)) => bytes,
        Ok(Capped::Larger(size)) => {
            let why = format!(
                "is {} MB, past the {} MB a configuration may be",
                size >> 20,
                MAX_BYTES >> 20
            );
            return Broken::read(why, Fix::Shrink);
        }
        Err(error) => return unreadable(&error),
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return Broken::read("is not UTF-8 text", Fix::SaveUtf8);
    };
    parse(&text, format)
}

fn unreadable(error: &std::io::Error) -> Read {
    let looped = error.raw_os_error() == Some(rustix::io::Errno::LOOP.raw_os_error());
    match error.kind() {
        ErrorKind::NotFound => Read::Missing,
        _ if looped => Broken::read("is a symlink loop", Fix::RepairLink),
        kind => Broken::read(format!("cannot be read: {kind}"), Fix::MakeReadable),
    }
}

fn parse(text: &str, format: Format) -> Read {
    match format {
        Format::Json => match serde_json::from_str(text) {
            Ok(value) => Read::Parsed(value),
            Err(error) => Broken::read(
                format!(
                    "is not valid JSON at line {}, column {}",
                    error.line(),
                    error.column()
                ),
                Fix::RepairSyntax,
            ),
        },
        Format::Toml => match toml::from_str(text) {
            Ok(value) => Read::Parsed(value),
            Err(error) => {
                let at = error.span().map_or(0, |span| span.start);
                let line = text[..at.min(text.len())].matches('\n').count() + 1;
                Broken::read(
                    format!("is not valid TOML at line {line}"),
                    Fix::RepairSyntax,
                )
            }
        },
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::regular_file::tests::{fifo, within_bound};
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    const SECRET: &str = "value-not-to-be-shown";

    fn broken(path: &Path) -> Broken {
        let path = path.to_path_buf();
        match within_bound(move || read(&path, Format::Json)) {
            Read::Broken(broken) => broken,
            other => panic!("{other:?}"),
        }
    }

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
            (&json, Format::Json, "is not valid JSON at line 2"),
            (&toml, Format::Toml, "is not valid TOML at line 2"),
        ] {
            let Read::Broken(broken) = read(path, format) else {
                panic!("{format:?}")
            };
            assert!(broken.why.starts_with(said), "{broken:?}");
            assert!(!broken.why.contains(SECRET), "{broken:?}");
            assert_eq!(broken.hint("f"), "fix f");
        }
    }

    #[test]
    fn a_missing_or_unreadable_file_is_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.json");
        assert!(matches!(read(&file, Format::Json), Read::Missing));
        fs::write(&file, "{}").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        let denied = broken(&file);
        assert!(denied.why.starts_with("cannot be read"), "{denied:?}");
        assert_eq!(denied.hint("f"), "make f readable by you");
    }

    #[test]
    fn a_directory_a_device_and_a_fifo_are_never_read() {
        let dir = tempfile::tempdir().unwrap();
        let folder = broken(dir.path());
        assert_eq!(folder.why, "is a directory");
        let zero = dir.path().join("zero.json");
        std::os::unix::fs::symlink("/dev/zero", &zero).unwrap();
        let device = broken(&zero);
        assert_eq!(device.why, "is not a regular file");
        assert_eq!(
            device.hint("f"),
            "put a regular file at f, or remove what is there"
        );
        let pipe = broken(&fifo(dir.path(), "pipe.json"));
        assert_eq!(pipe.why, "is not a regular file");
    }

    #[test]
    fn a_file_past_the_cap_is_told_by_its_size_never_read() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("big.json");
        fs::File::create(&file)
            .unwrap()
            .set_len(MAX_BYTES + 1)
            .unwrap();
        let big = broken(&file);
        assert_eq!(big.why, "is 32 MB, past the 32 MB a configuration may be");
        fs::File::create(&file).unwrap().set_len(MAX_BYTES).unwrap();
        let at_cap = within_bound(move || read(&file, Format::Json));
        assert!(matches!(at_cap, Read::Broken(b) if b.why.starts_with("is not valid JSON")));
    }

    #[test]
    fn a_link_loop_and_bytes_that_are_not_text_get_their_own_fix() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b): (PathBuf, PathBuf) = (dir.path().join("a.json"), dir.path().join("b.json"));
        std::os::unix::fs::symlink(&b, &a).unwrap();
        std::os::unix::fs::symlink(&a, &b).unwrap();
        let looped = broken(&a);
        assert_eq!(looped.why, "is a symlink loop");
        assert_eq!(looped.hint("f"), "point the link f at a file, or remove it");
        let binary = dir.path().join("c.json");
        fs::write(&binary, [0xff, 0xfe, b'{']).unwrap();
        let bytes = broken(&binary);
        assert_eq!(bytes.why, "is not UTF-8 text");
        assert_eq!(bytes.hint("f"), "save f as UTF-8 text");
    }
}
