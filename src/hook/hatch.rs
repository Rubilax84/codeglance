//! The way past a refusal: the call refused last in a context runs when
//! the agent makes it again, so an output lost or cut short never blocks
//! it. Each guard keeps its own refused call, in a file of its own name.

use super::board_memory::Memory;
use serde_json::Value;

pub struct Hatch<'a> {
    memory: &'a Memory,
    /// The file of the context's folder that keeps the refused call.
    file: &'static str,
}

impl<'a> Hatch<'a> {
    pub fn new(memory: &'a Memory, file: &'static str) -> Self {
        Hatch { memory, file }
    }

    /// Whether `event`'s call is the one refused last; the way past is
    /// used up by it.
    pub fn take(&self, event: &Value) -> bool {
        let repeated = self.memory.read(self.file) == Some(call_of(event));
        if repeated {
            self.clear();
        }
        repeated
    }

    /// Remembers `event`'s call as the one refused last.
    pub fn open(&self, event: &Value) {
        self.memory.write(self.file, &call_of(event));
    }

    pub fn clear(&self) {
        self.memory.forget(self.file);
    }
}

/// The tool and its input: what makes two calls the same.
fn call_of(event: &Value) -> String {
    format!("{}\n{}", event["tool_name"], event["tool_input"])
}
