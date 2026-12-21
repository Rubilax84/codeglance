//! One worker per active MCP repository. Poll the same git snapshot as a
//! foreground search, so ignored files, links and deleted paths stay out.
use super::Search;
use crate::hash::blob_sha1;
use crate::repo::{Blob, Repo};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

const INTERVAL: Duration = Duration::from_secs(3);
const BATCH: usize = 4;

#[derive(Default)]
pub(super) struct Worker {
    enabled: OnceLock<Weak<Search>>,
    started: OnceLock<()>,
}

impl Search {
    pub(crate) fn watch_edits(self: &Arc<Self>) {
        if std::env::var("CODEGLANCE_BACKGROUND_INDEX").as_deref() != Ok("0") {
            self.worker.enabled.get_or_init(|| Arc::downgrade(self));
        }
    }
}

impl Worker {
    pub(super) fn start(&self, search: &Search, repo: &Repo) {
        let Some(owner) = self.enabled.get() else {
            return;
        };
        self.started.get_or_init(|| {
            let weak = owner.clone();
            let mut state = Changes::default();
            // Initial indexing is still explicit. Existing dirty files are
            // checked on the first tick in case a save raced the first query.
            for (path, blob) in repo.distinct() {
                if let Blob::Indexed(id) = blob
                    && search.index.reads(path)
                {
                    state.ids.insert(path.to_owned(), id.clone());
                }
            }
            let _ = std::thread::Builder::new()
                .name("codeglance-index".into())
                .spawn(move || {
                    loop {
                        std::thread::sleep(INTERVAL);
                        let Some(search) = weak.upgrade() else { break };
                        if let Ok(repo) = search.source.scan() {
                            state.refresh(&search, &repo);
                        }
                    }
                });
        });
    }
}

#[derive(Default)]
struct Changes {
    ids: HashMap<String, String>,
    pending: VecDeque<String>,
}

impl Changes {
    fn refresh(&mut self, search: &Search, repo: &Repo) {
        let mut ids = HashMap::new();
        for (path, blob) in repo.distinct().filter(|(p, _)| search.index.reads(p)) {
            let id = match blob {
                Blob::Indexed(id) => id.clone(),
                Blob::Changed => match repo.read(path) {
                    Ok(bytes) => blob_sha1(&bytes),
                    Err(_) => continue,
                },
            };
            if self.ids.get(path) != Some(&id) {
                self.pending.push_back(path.to_owned());
            }
            ids.insert(path.to_owned(), id);
        }
        self.ids = ids;
        let mut queued = std::collections::HashSet::new();
        self.pending
            .retain(|p| self.ids.contains_key(p) && queued.insert(p.clone()));
        for _ in 0..self.pending.len().min(BATCH) {
            let Some(path) = self.pending.pop_front() else {
                break;
            };
            if search.ensure_indexed(repo, &path).is_err() {
                self.pending.push_back(path);
            }
        }
    }
}
