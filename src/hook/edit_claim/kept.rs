//! The claims the hook made for a session, in the session's own folder: so
//! a later edit of the same file writes nothing until its claim runs low,
//! and the session's end releases them, each on its repository's board. A
//! session and its subagents keep one list: they claim as one.

use crate::board::alive;
use crate::hook::board_memory::Memory;

/// One claim a line: `until\tpid\tby\troot\tfile`.
const KEPT_FILE: &str = "edit-claims";
const FIELDS: usize = 5;

/// A claim of one file the hook made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    /// The repository's top level, whose board holds the claim.
    pub root: String,
    /// The file as the board names it.
    pub file: String,
    /// When it ends by itself, in the board's microseconds.
    pub until: u64,
    /// The server whose end ends it.
    pub pid: u32,
    /// The seat it was made under.
    pub by: String,
}

impl Held {
    /// Whether it still holds at `at`: its time not run out, its server
    /// still running.
    pub fn holds_at(&self, at: u64) -> bool {
        self.until > at && alive(self.pid)
    }

    /// Whether it is the claim of `file` in `root`.
    pub fn is_of(&self, root: &str, file: &str) -> bool {
        self.root == root && self.file == file
    }

    fn to_line(&self) -> Option<String> {
        let plain = |text: &str| !text.contains(['\t', '\n']);
        [&self.by, &self.root, &self.file]
            .iter()
            .all(|field| plain(field))
            .then(|| {
                let (until, pid) = (self.until, self.pid);
                format!("{until}\t{pid}\t{}\t{}\t{}", self.by, self.root, self.file)
            })
    }

    fn from_line(line: &str) -> Option<Held> {
        let fields: Vec<&str> = line.splitn(FIELDS, '\t').collect();
        let [until, pid, by, root, file] = fields.as_slice() else {
            return None;
        };
        Some(Held {
            root: (*root).to_owned(),
            file: (*file).to_owned(),
            until: until.parse().ok()?,
            pid: pid.parse().ok()?,
            by: (*by).to_owned(),
        })
    }
}

pub struct Kept<'a> {
    memory: &'a Memory,
}

impl<'a> Kept<'a> {
    pub fn new(memory: &'a Memory) -> Self {
        Kept { memory }
    }

    /// The claim kept of `file` in `root`.
    pub fn of(&self, root: &str, file: &str) -> Option<Held> {
        self.all().into_iter().find(|held| held.is_of(root, file))
    }

    /// Keeps `held`, in place of the one of its file.
    pub fn put(&self, held: Held) {
        let mut all: Vec<Held> = self
            .all()
            .into_iter()
            .filter(|kept| !kept.is_of(&held.root, &held.file))
            .collect();
        all.push(held);
        let text: String = all
            .iter()
            .filter_map(Held::to_line)
            .map(|line| line + "\n")
            .collect();
        self.memory.write(KEPT_FILE, &text);
    }

    /// Every claim kept.
    pub fn all(&self) -> Vec<Held> {
        self.memory
            .read(KEPT_FILE)
            .unwrap_or_default()
            .lines()
            .filter_map(Held::from_line)
            .collect()
    }

    pub fn forget(&self) {
        self.memory.forget(KEPT_FILE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn held(file: &str, until: u64) -> Held {
        Held {
            root: "/r".into(),
            file: file.into(),
            until,
            pid: std::process::id(),
            by: "claude-code 7".into(),
        }
    }

    #[test]
    fn a_claim_kept_replaces_the_one_of_its_file_and_a_bad_line_is_none() {
        let home = tempfile::tempdir().unwrap();
        let event = json!({"transcript_path": home.path().join("p/s.jsonl")});
        let memory = Memory::of_session(&home.path().join("sessions"), &event).unwrap();
        let kept = Kept::new(&memory);
        kept.put(held("src/a.rs", 5));
        kept.put(held("src/b c.rs", 6));
        kept.put(held("src/a.rs", 9));
        let elsewhere = Held {
            root: "/other".into(),
            ..held("src/a.rs", 3)
        };
        kept.put(elsewhere.clone());
        assert_eq!(
            kept.all(),
            [
                held("src/b c.rs", 6),
                held("src/a.rs", 9),
                elsewhere.clone()
            ]
        );
        assert_eq!(kept.of("/r", "src/a.rs"), Some(held("src/a.rs", 9)));
        assert_eq!(kept.of("/other", "src/a.rs"), Some(elsewhere));
        kept.put(held("src/a\tb.rs", 9));
        assert_eq!(
            kept.of("/r", "src/a\tb.rs"),
            None,
            "a name a line cannot hold"
        );
        let tabbed = Held {
            root: "/r\tx".into(),
            ..held("src/d.rs", 9)
        };
        let before = kept.all().len();
        kept.put(tabbed);
        assert_eq!(kept.all().len(), before, "a root a line cannot hold");
        memory.write(KEPT_FILE, "x\t1\tby\t/r\tsrc/a.rs\n");
        assert_eq!(kept.all(), []);
        kept.forget();
        assert_eq!(kept.all(), []);
    }

    #[test]
    fn a_claim_holds_until_its_time_or_its_server_ends() {
        let live = held("a.rs", 10);
        assert!(live.holds_at(9));
        assert!(!live.holds_at(10));
        let ended = Held { pid: 0, ..live };
        assert!(!ended.holds_at(9));
    }
}
