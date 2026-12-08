//! The way past a refusal: a refused call runs when the agent makes it
//! again, so an output lost or cut short never blocks it. Each refused call
//! is kept in a file of its own, named after the guard and the call's
//! hash: calls refused together in one parallel batch and retried together
//! each find their own, and two hooks running at once never write the same
//! file. Past `KEPT` refused calls the oldest are forgotten.
//!
//! Each call made again is counted, per guard and per context, in one
//! small file: a context that made `IGNORED_AFTER` refused calls again
//! ignores that guard's refusals, and each one costs it a round trip that
//! saves nothing. A guard may ask and stop refusing there.

use super::board_memory::Memory;
use serde_json::Value;

/// How many refused calls of one guard a context keeps.
const KEPT: usize = 16;
const BASH: &str = "Bash";
/// How much of the call's hash names its file.
const HASH_CHARS: usize = 16;
/// How many refused calls a context makes again before it is taken to
/// ignore the guard's refusals.
pub const IGNORED_AFTER: usize = 2;
/// The start of the file a guard counts the calls made again in; not the
/// guard's own prefix, which `clear` and the trim empty.
const RETRIED_PREFIX: &str = "retried-";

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
            let retried = (self.retries() + 1).to_string();
            self.memory.write(&self.retried_file(), &retried);
        }
        repeated
    }

    /// How many refused calls the context made again, ever.
    pub fn retries(&self) -> usize {
        self.memory
            .read(&self.retried_file())
            .and_then(|count| count.trim().parse().ok())
            .unwrap_or(0)
    }

    /// Whether the context ignores this guard's refusals: it made
    /// `IGNORED_AFTER` of them again.
    pub fn ignored(&self) -> bool {
        self.retries() >= IGNORED_AFTER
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

    fn retried_file(&self) -> String {
        format!("{RETRIED_PREFIX}{}", self.file)
    }

    fn prefix(&self) -> String {
        format!("{}-", self.file)
    }

    fn name_of(&self, call: &str) -> String {
        let hash = crate::hash::sha256(call.as_bytes());
        format!("{}{}", self.prefix(), &hash[..HASH_CHARS])
    }
}

/// The tool and its input: what makes two calls the same. A Bash call is
/// its command alone: a retry with another description is the same call.
fn call_of(event: &Value) -> String {
    let input = &event["tool_input"];
    let input = match event["tool_name"].as_str() {
        Some(BASH) => &input["command"],
        _ => input,
    };
    format!("{}\n{}", event["tool_name"], input)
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
    fn each_call_made_again_is_counted_and_two_mean_the_refusals_are_ignored() {
        let home = tempfile::tempdir().unwrap();
        let memory = memory(home.path());
        let (hatch, other) = (
            Hatch::new(&memory, "test-refused"),
            Hatch::new(&memory, "other-refused"),
        );
        hatch.open(&call(1));
        assert!(!hatch.take(&call(2)), "a call never refused");
        assert_eq!((hatch.retries(), hatch.ignored()), (0, false));
        assert!(hatch.take(&call(1)));
        assert_eq!((hatch.retries(), hatch.ignored()), (1, false));
        hatch.open(&call(3));
        hatch.clear();
        assert_eq!(hatch.retries(), 1, "clear keeps the count");
        hatch.open(&call(3));
        assert!(hatch.take(&call(3)));
        assert_eq!((hatch.retries(), hatch.ignored()), (IGNORED_AFTER, true));
        assert!(!other.ignored(), "another guard counts its own");
        memory.write(&hatch.retried_file(), "garbage");
        assert_eq!(hatch.retries(), 0, "an unreadable count is none");
    }

    #[test]
    fn a_bash_call_is_its_command_alone_and_another_tool_its_whole_input() {
        let home = tempfile::tempdir().unwrap();
        let memory = memory(home.path());
        let hatch = Hatch::new(&memory, "test-refused");
        let bash = |command: &str, description: &str| json!({"tool_name": "Bash", "tool_input": {"command": command, "description": description}});
        let read = |path: &str, limit: u32| json!({"tool_name": "Read", "tool_input": {"file_path": path, "limit": limit}});
        hatch.open(&bash("git diff", "first try"));
        assert!(
            !hatch.take(&bash("git show", "first try")),
            "another command"
        );
        assert!(hatch.take(&bash("git diff", "a retry, reworded")));
        hatch.open(&read("a.rs", 10));
        assert!(
            !hatch.take(&read("a.rs", 20)),
            "a Read keeps its whole input"
        );
        assert!(hatch.take(&read("a.rs", 10)));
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
    fn a_temp_file_another_hook_is_writing_is_neither_trimmed_nor_cleared() {
        let home = tempfile::tempdir().unwrap();
        let memory = memory(home.path());
        let hatch = Hatch::new(&memory, "test-refused");
        let in_flight = format!("test-refused-0123.1-1.{}", crate::atomic::TEMP_EXTENSION);
        memory.write(&in_flight, "half");
        for n in 0..=KEPT {
            hatch.open(&call(n));
        }
        assert_eq!(memory.read(&in_flight).as_deref(), Some("half"), "trim");
        hatch.clear();
        assert_eq!(memory.read(&in_flight).as_deref(), Some("half"), "clear");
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
