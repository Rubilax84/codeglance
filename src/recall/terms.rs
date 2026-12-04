//! The words of one session's entries, kept so a search across every
//! session of a project reads a transcript only when it changed: a
//! project's sessions are gigabytes, their words a small part of that.
//! Only the hashes of the words are kept, with their counts, never text.
//! The transcript's length and time stamp the file: a session that goes on
//! is read again, one that ended never is.

use super::session_dir::{create_private_dir, of};
use crate::lexical::codec::{decode, encode};
use crate::lexical::{Bag, FileTerms, WORDS_VERSION};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const FILE_NAME: &str = "terms.cgs";
/// Raised whenever what an entry's bag is made of changes; the version of
/// how text becomes words follows it in every file.
const MAGIC: &[u8; 4] = b"CGS2";
const STAMP_BYTES: usize = 8 + 16;

/// A transcript's length and last write, in nanoseconds since 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    length: u64,
    written: u128,
}

impl Stamp {
    pub fn of(path: &Path) -> Option<Stamp> {
        let meta = fs::metadata(path).ok()?;
        let written = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(Stamp {
            length: meta.len(),
            written: written.as_nanos(),
        })
    }

    fn bytes(&self) -> Vec<u8> {
        [
            &self.length.to_le_bytes()[..],
            &self.written.to_le_bytes()[..],
        ]
        .concat()
    }
}

/// `<sessions>/<session>/terms.cgs`: the header, the stamp, then the bags
/// as the code search keeps them.
pub struct SessionTerms {
    file: Option<PathBuf>,
}

impl SessionTerms {
    /// Nowhere to keep them when `sessions` is empty (no home directory):
    /// every search then reads the transcripts.
    pub fn new(sessions: &Path, session: &str) -> SessionTerms {
        let file =
            (!sessions.as_os_str().is_empty()).then(|| of(sessions, session).join(FILE_NAME));
        SessionTerms { file }
    }

    /// The bags kept for the transcript as `stamp` says it is now; `None`
    /// when none are kept, they are of another state of it, or broken.
    pub fn load(&self, stamp: Stamp) -> Option<Vec<Bag>> {
        let bytes = fs::read(self.file.as_ref()?).ok()?;
        let rest = bytes.strip_prefix(header().as_slice())?;
        let (kept, rest) = rest.split_at_checked(STAMP_BYTES)?;
        (kept == stamp.bytes().as_slice()).then_some(())?;
        Some(decode(rest)?.bags)
    }

    /// Best effort: a failure only means reading the transcript again.
    pub fn save(&self, stamp: Stamp, bags: &[Bag]) {
        let Some(file) = &self.file else {
            return;
        };
        let Some(encoded) = encode(&FileTerms {
            bags: bags.to_vec(),
        }) else {
            return;
        };
        let Some(dir) = file.parent() else {
            return;
        };
        if create_private_dir(dir).is_err() {
            return;
        }
        let temporary = file.with_extension("tmp");
        let bytes = [header(), stamp.bytes(), encoded].concat();
        if fs::write(&temporary, bytes).is_ok() {
            let _ = fs::rename(&temporary, file);
        }
    }
}

/// The magic and the words' version: a file of another is read again.
fn header() -> Vec<u8> {
    [&MAGIC[..], &WORDS_VERSION.to_le_bytes()].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(length: u64, written: u128) -> Stamp {
        Stamp { length, written }
    }

    #[test]
    fn the_bags_come_back_only_for_the_state_they_were_kept_for() {
        let dir = tempfile::tempdir().unwrap();
        let store = SessionTerms::new(dir.path(), "s1");
        let bags = vec![Bag::of_text("cargo test failed"), Bag::of_text("")];
        assert_eq!(store.load(stamp(10, 5)), None, "nothing kept");
        store.save(stamp(10, 5), &bags);
        assert_eq!(store.load(stamp(10, 5)), Some(bags.clone()));
        assert_eq!(store.load(stamp(11, 5)), None, "the transcript grew");
        assert_eq!(store.load(stamp(10, 6)), None, "the transcript was written");
        assert!(!dir.path().join("s1/terms.tmp").exists());
        assert_eq!(
            SessionTerms::new(dir.path(), "s2").load(stamp(10, 5)),
            None,
            "another session"
        );
    }

    #[test]
    fn a_broken_file_or_no_place_to_keep_them_is_nothing_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = SessionTerms::new(dir.path(), "s1");
        store.save(stamp(1, 1), &[Bag::of_text("words")]);
        let file = dir.path().join("s1").join(FILE_NAME);
        let mut bytes = fs::read(&file).unwrap();
        bytes.pop();
        fs::write(&file, &bytes).unwrap();
        assert_eq!(store.load(stamp(1, 1)), None, "cut short");
        fs::write(&file, b"CGS1").unwrap();
        assert_eq!(store.load(stamp(1, 1)), None, "no stamp");
        let mut wrong = b"XXXX".to_vec();
        wrong.extend_from_slice(&stamp(1, 1).bytes());
        fs::write(&file, wrong).unwrap();
        assert_eq!(store.load(stamp(1, 1)), None, "another magic");
        let nowhere = SessionTerms::new(Path::new(""), "s1");
        nowhere.save(stamp(1, 1), &[Bag::of_text("words")]);
        assert_eq!(nowhere.load(stamp(1, 1)), None);
        assert!(
            !Path::new("s1").exists(),
            "nothing written beside the working directory"
        );
    }

    #[test]
    fn a_file_of_another_format_or_words_version_is_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let store = SessionTerms::new(dir.path(), "s1");
        let bags = vec![Bag::of_text("cargo test failed")];
        store.save(stamp(10, 5), &bags);
        let file = dir.path().join("s1").join(FILE_NAME);
        let saved = fs::read(&file).unwrap();
        assert_eq!(store.load(stamp(10, 5)), Some(bags), "its own header");
        let mut older = saved.clone();
        older[..4].copy_from_slice(b"CGS1");
        fs::write(&file, &older).unwrap();
        assert_eq!(store.load(stamp(10, 5)), None, "an older format");
        assert_eq!(
            &saved[4..8],
            WORDS_VERSION.to_le_bytes(),
            "the version follows"
        );
        let other = (WORDS_VERSION + 1).to_le_bytes();
        let other_words = [&saved[..4], &other[..], &saved[8..]].concat();
        fs::write(&file, &other_words).unwrap();
        assert_eq!(store.load(stamp(10, 5)), None, "another words version");
    }

    #[test]
    fn a_stamp_is_the_length_and_the_last_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.jsonl");
        fs::write(&path, "{}\n").unwrap();
        let first = Stamp::of(&path).unwrap();
        assert_eq!(first.length, 3);
        fs::write(&path, "{}\n{}\n").unwrap();
        assert_ne!(Stamp::of(&path).unwrap(), first);
        assert_eq!(Stamp::of(&dir.path().join("missing")), None);
    }
}
