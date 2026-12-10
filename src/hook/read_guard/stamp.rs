//! A file as it was when the context saw its outline: the path, its size
//! and its modification time. No content is kept.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const FIELDS: usize = 3;

/// The size and modification time of a file: while both stay, its lines
/// are taken to stay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub size: u64,
    /// Nanoseconds since the epoch.
    pub modified: u128,
}

impl Stamp {
    pub fn of(file: &Path) -> Option<Stamp> {
        let meta = std::fs::metadata(file).ok()?;
        let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        meta.is_file().then_some(Stamp {
            size: meta.len(),
            modified: modified.as_nanos(),
        })
    }
}

/// `path`, canonical, with its stamp then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamped {
    pub path: PathBuf,
    pub stamp: Stamp,
}

impl Stamped {
    /// `file` as it is now; `None` for a file it cannot stat.
    pub fn of(file: &Path) -> Option<Stamped> {
        Some(Stamped {
            path: file.to_path_buf(),
            stamp: Stamp::of(file)?,
        })
    }

    /// One line of the store; `None` for a path a line cannot hold.
    pub fn to_line(&self) -> Option<String> {
        let path = self.path.to_str().filter(|path| !path.contains('\n'))?;
        Some(format!(
            "{}\t{}\t{path}",
            self.stamp.size, self.stamp.modified
        ))
    }

    /// A line `to_line` wrote; `None` for any other, one an older version
    /// wrote among them: a file forgotten is only one outlined again.
    pub fn from_line(line: &str) -> Option<Stamped> {
        let fields: Vec<&str> = line.splitn(FIELDS, '\t').collect();
        let [size, modified, path] = fields.as_slice() else {
            return None;
        };
        Some(Stamped {
            path: PathBuf::from(path),
            stamp: Stamp {
                size: size.parse().ok()?,
                modified: modified.parse().ok()?,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_reads_back_as_written_and_an_older_line_reads_as_none() {
        let kept = Stamped {
            path: PathBuf::from("/r/a b.ts"),
            stamp: Stamp {
                size: 12,
                modified: 34,
            },
        };
        let line = kept.to_line().unwrap();
        assert_eq!(Stamped::from_line(&line), Some(kept));
        // The six fields the reread guard's records had.
        assert_eq!(Stamped::from_line("1\tend\t12\t34\tview\t/r/a.ts"), None);
        let broken = Stamped {
            path: PathBuf::from("/r/a\nb.ts"),
            ..Stamped::from_line(&line).unwrap()
        };
        assert_eq!(broken.to_line(), None, "a path a line cannot hold");
    }
}
