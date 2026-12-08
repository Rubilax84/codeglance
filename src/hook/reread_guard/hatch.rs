//! The way past a refusal: the call refused last in a context runs when
//! the agent makes it again, so an output lost or cut short never blocks
//! it.

use crate::hook::board_memory::Memory;
use serde_json::Value;

const REFUSED_FILE: &str = "reread-refused";

pub struct Hatch<'a> {
    memory: &'a Memory,
}

impl<'a> Hatch<'a> {
    pub fn new(memory: &'a Memory) -> Self {
        Hatch { memory }
    }

    /// Whether `event`'s call is the one refused last; the way past is
    /// used up by it.
    pub fn take(&self, event: &Value) -> bool {
        let repeated = self.memory.read(REFUSED_FILE) == Some(call_of(event));
        if repeated {
            self.clear();
        }
        repeated
    }

    /// Remembers `event`'s call as the one refused last.
    pub fn open(&self, event: &Value) {
        self.memory.write(REFUSED_FILE, &call_of(event));
    }

    pub fn clear(&self) {
        self.memory.forget(REFUSED_FILE);
    }
}

/// The tool and its input: what makes two calls the same.
fn call_of(event: &Value) -> String {
    format!("{}\n{}", event["tool_name"], event["tool_input"])
}
