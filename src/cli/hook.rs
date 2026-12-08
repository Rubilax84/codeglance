//! `codeglance hook`: one event on stdin, the answer on stdout.

use codeglance::hook;

/// Always exits 0: a hook that fails must leave Claude Code alone, never
/// block an agent's work, so unreadable input is simply no answer.
pub fn run() {
    let mut input = String::new();
    let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut input);
    let Ok(event) = serde_json::from_str(&input) else {
        return;
    };
    if let Some(answer) = hook::answer(&event) {
        println!("{answer}");
    }
}
