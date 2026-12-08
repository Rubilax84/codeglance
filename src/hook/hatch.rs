//! The way past a refusal: a refused call runs when the agent makes it
//! again, so an output lost or cut short never blocks it. Each refused call
//! is kept in a file of its own, named after the guard and the call's
//! hash: calls refused together in one parallel batch and retried together
//! each find their own, and two hooks running at once never write the same
//! file. Past `KEPT` refused calls the oldest are forgotten.

use super::board_memory::Memory;
use serde_json::Value;

/// How many refused calls of one guard a context keeps.
const KEPT: usize = 16;
/// How much of the call's hash names its file.
const HASH_CHARS: usize = 16;

pub struct Hatch<'a> {
    memory: &'a Memory,
    /// The guard's name for its files in the context's folder.
    file: &'static str,
}

impl<'a> Hatch<'a> {
    pub fn new(memory: &'a Memory, file: &'static str) -> Self {
        Hatch { memory, file }
    }

    /// Whether `event`'s call is one refused before; the way past is used
    /// up by it, and only its own.
    pub fn take(&self, event: &Value) -> bool {
        let call = call_of(event);
        let name = self.name_of(&call);
        let repeated = self.memory.read(&name) == Some(call);
        if repeated {
            self.memory.forget(&name);
        }
        repeated
    }

    /// Remembers `event`'s call as refused.
    pub fn open(&self, event: &Value) {
        let call = call_of(event);
        self.memory.write(&self.name_of(&call), &call);
        let kept = self.memory.names_oldest_first(&self.prefix());
        for name in kept.iter().take(kept.len().saturating_sub(KEPT)) {
            self.memory.forget(name);
        }
    }

    /// Forgets every refused call of the guard.
    pub fn clear(&self) {
        for name in self.memory.names_oldest_first(&self.prefix()) {
            self.memory.forget(&name);
        }
    }

    fn prefix(&self) -> String {
        format!("{}-", self.file)
    }

    fn name_of(&self, call: &str) -> String {
        let hash = crate::hash::sha256(call.as_bytes());
        format!("{}{}", self.prefix(), &hash[..HASH_CHARS])
    }
}

/// The tool and its input: what makes two calls the same.
fn call_of(event: &Value) -> String {
    format!("{}\n{}", event["tool_name"], event["tool_input"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn memory(home: &std::path::Path) -> Memory {
        let event = json!({"transcript_path": home.join("p/s.jsonl")});
        Memory::of(&home.join("sessions"), &event).unwrap()
    }

    /// Every file under `dir`.
    fn walkdir(dir: &std::path::Path) -> impl Iterator<Item = std::path::PathBuf> {
        let mut files = Vec::new();
        let mut dirs = vec![dir.to_path_buf()];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                match entry.path().is_dir() {
                    true => dirs.push(entry.path()),
                    false => files.push(entry.path()),
                }
            }
        }
        files.into_iter()
    }

    fn call(n: usize) -> Value {
        json!({"tool_name": "Bash", "tool_input": {"command": format!("cat {n}.rs")}})
    }

    #[test]
    fn calls_refused_together_each_run_once_when_made_again() {
        let home = tempfile::tempdir().unwrap();
        let memory = memory(home.path());
        let hatch = Hatch::new(&memory, "test-refused");
        hatch.open(&call(1));
        hatch.open(&call(2));
        assert!(hatch.take(&call(2)) && hatch.take(&call(1)));
        assert!(!hatch.take(&call(1)), "the way past is used up");
        assert!(!hatch.take(&call(3)), "never refused");
    }

    #[test]
    fn another_guard_keeps_its_own_calls_and_clear_forgets_them_all() {
        let home = tempfile::tempdir().unwrap();
        let memory = memory(home.path());
        let (read, reread) = (
            Hatch::new(&memory, "read-refused"),
            Hatch::new(&memory, "reread-refused"),
        );
        read.open(&call(1));
        reread.open(&call(2));
        assert!(!read.take(&call(2)), "another guard's refusal");
        read.open(&call(3));
        read.clear();
        assert!(!read.take(&call(1)) && !read.take(&call(3)));
        assert!(reread.take(&call(2)), "clearing one guard spares another");
    }

    #[test]
    fn past_the_cap_the_oldest_refused_call_is_forgotten() {
        let home = tempfile::tempdir().unwrap();
        let memory = memory(home.path());
        let hatch = Hatch::new(&memory, "test-refused");
        for n in 0..KEPT {
            hatch.open(&call(n));
        }
        // Written in one tick, their times would tie: set them apart.
        let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(600);
        for n in 0..KEPT {
            let name = hatch.name_of(&call_of(&call(n)));
            let file = walkdir(home.path()).find(|path| path.ends_with(&name));
            let file = std::fs::File::options().append(true).open(file.unwrap());
            let at = long_ago + std::time::Duration::from_secs(n as u64);
            file.unwrap().set_modified(at).unwrap();
        }
        hatch.open(&call(KEPT));
        assert!(!hatch.take(&call(0)), "the oldest went");
        assert!((1..=KEPT).all(|n| hatch.take(&call(n))));
    }
}
