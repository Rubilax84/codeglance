//! The vectors of one session's entries, in one file per vector space,
//! kept outside every repository: a transcript holds whatever the session
//! saw, secrets included, so its vectors live beside nothing else and are
//! readable by their owner only.

use half::f16;
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// An entry's key: the sha1 of the text that was embedded.
pub type Key = [u8; 20];
const KEY_BYTES: usize = 20;
const VALUE_BYTES: usize = 2;
const ENTRY_EXTENSION: &str = "vec";
#[cfg(unix)]
const PRIVATE_DIR_MODE: u32 = 0o700;

pub fn key(text: &str) -> Key {
    sha1_smol::Sha1::from(text).digest().bytes()
}

/// `<sessions>/<session>/<space>-<dims>.vec`: records of a key and `dims`
/// f16 values, appended. A record cut short by a crash is ignored.
pub struct SessionVectors {
    dir: PathBuf,
    file: PathBuf,
    dims: usize,
}

impl SessionVectors {
    pub fn new(sessions: &Path, session: &str, space: &str, dims: usize) -> SessionVectors {
        let dir = sessions.join(plain(session));
        let file = dir.join(format!("{}-{dims}.{ENTRY_EXTENSION}", plain(space)));
        SessionVectors { dir, file, dims }
    }

    pub fn load(&self) -> HashMap<Key, Vec<f32>> {
        let Ok(bytes) = fs::read(&self.file) else {
            return HashMap::new();
        };
        bytes
            .chunks_exact(KEY_BYTES + self.dims * VALUE_BYTES)
            .map(|record| {
                let (key, values) = record.split_at(KEY_BYTES);
                let vector = values
                    .as_chunks::<VALUE_BYTES>()
                    .0
                    .iter()
                    .map(|pair| f16::from_le_bytes(*pair).to_f32())
                    .collect();
                (key.try_into().unwrap_or([0; KEY_BYTES]), vector)
            })
            .collect()
    }

    /// Best effort: a vector of the wrong length is skipped, and a failure
    /// to write only means the entry is embedded again next time.
    pub fn append(&self, vectors: &[(Key, Vec<f32>)]) {
        let mut bytes = Vec::new();
        for (key, vector) in vectors.iter().filter(|(_, v)| v.len() == self.dims) {
            bytes.extend_from_slice(key);
            for value in vector {
                bytes.extend_from_slice(&f16::from_f32(*value).to_le_bytes());
            }
        }
        if bytes.is_empty() || create_private_dir(&self.dir).is_err() {
            return;
        }
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file)
        {
            let _ = file.write_all(&bytes);
        }
    }
}

/// Removes the vectors of sessions not written for `age`; returns how many
/// sessions went.
pub fn prune(sessions: &Path, age: Duration) -> usize {
    let Some(cutoff) = SystemTime::now().checked_sub(age) else {
        return 0;
    };
    let Ok(dirs) = fs::read_dir(sessions) else {
        return 0;
    };
    dirs.flatten()
        .filter(|dir| last_written(&dir.path()).is_some_and(|written| written < cutoff))
        .filter(|dir| fs::remove_dir_all(dir.path()).is_ok())
        .count()
}

/// The newest of a session folder and its files: appending to a file does
/// not touch the folder's own time.
fn last_written(dir: &Path) -> Option<SystemTime> {
    let modified = |path: &Path| fs::metadata(path).and_then(|meta| meta.modified()).ok();
    let files = fs::read_dir(dir).ok()?.flatten().map(|file| file.path());
    std::iter::once(dir.to_path_buf())
        .chain(files)
        .filter_map(|path| modified(&path))
        .max()
}

/// Only letters, digits, `-` and `_`, so no name can leave the folder.
fn plain(name: &str) -> String {
    let kept: String = name
        .chars()
        .map(
            |c| match c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                true => c,
                false => '_',
            },
        )
        .collect();
    match kept.is_empty() {
        true => "_".to_owned(),
        false => kept,
    }
}

fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, PRIVATE_DIR_MODE);
    builder.create(dir)
}
