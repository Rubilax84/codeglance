//! One read as the guard keeps it: the file, the lines it took and the
//! file's size and modification time then. No content is kept.

use crate::hook::read_guard::FileRead;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

/// How a read that takes the file to its end writes its last line.
const TO_THE_END: &str = "end";
const FIELDS: usize = 5;

/// The size and modification time of a file: while both stay, its lines
/// are taken to stay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub size: u64,
    /// Nanoseconds since the epoch.
    pub modified: u128,
}

impl Stamp {
    pub fn of(file: &std::path::Path) -> Option<Stamp> {
        let meta = std::fs::metadata(file).ok()?;
        let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        meta.is_file().then_some(Stamp {
            size: meta.len(),
            modified: modified.as_nanos(),
        })
    }
}

/// Lines `first` to `last` (to the end with none) of `path`, canonical.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub path: PathBuf,
    pub first: usize,
    pub last: Option<usize>,
    pub stamp: Stamp,
}

impl Record {
    /// `read` of the file as it is now; `None` for a file it cannot stat.
    pub fn of(read: &FileRead) -> Option<Record> {
        let path = std::fs::canonicalize(&read.path).ok()?;
        Some(Record {
            stamp: Stamp::of(&path)?,
            path,
            first: read.first,
            last: read
                .count
                .map(|count| (read.first + count).saturating_sub(1)),
        })
    }

    /// Whether every line `other` takes of the same file, unchanged, is
    /// one this took.
    pub fn covers(&self, other: &Record) -> bool {
        self.path == other.path
            && self.stamp == other.stamp
            && self.first <= other.first
            && match (self.last, other.last) {
                (None, _) => true,
                (Some(_), None) => false,
                (Some(last), Some(other_last)) => other_last <= last,
            }
    }

    /// `lines 3-40` or `the whole file` / `lines 3 to the end`.
    pub fn describe(&self) -> String {
        match (self.first, self.last) {
            (1, None) => "the whole file".to_owned(),
            (first, None) => format!("lines {first} to the end"),
            (first, Some(last)) => format!("lines {first}-{last}"),
        }
    }

    /// One line of the store; `None` for a path a line cannot hold.
    pub fn to_line(&self) -> Option<String> {
        let path = self.path.to_str().filter(|path| !path.contains('\n'))?;
        let last = self
            .last
            .map_or(TO_THE_END.to_owned(), |last| last.to_string());
        Some(format!(
            "{}\t{last}\t{}\t{}\t{path}",
            self.first, self.stamp.size, self.stamp.modified
        ))
    }

    /// A line `to_line` wrote; `None` for any other.
    pub fn from_line(line: &str) -> Option<Record> {
        let fields: Vec<&str> = line.splitn(FIELDS, '\t').collect();
        let [first, last, size, modified, path] = fields.as_slice() else {
            return None;
        };
        Some(Record {
            path: PathBuf::from(path),
            first: first.parse().ok()?,
            last: match *last {
                TO_THE_END => None,
                last => Some(last.parse().ok()?),
            },
            stamp: Stamp {
                size: size.parse().ok()?,
                modified: modified.parse().ok()?,
            },
        })
    }
}
