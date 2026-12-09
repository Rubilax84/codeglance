#!/usr/bin/env bash
# The live check before a release (RELEASING.md): the board as real Claude
# Code sessions use it, with the codeglance of this tree. Unit tests speak
# the protocol as the tests write it; this speaks it as the installed Claude
# Code does, which is how a client that dropped `initialize` was found.
#
# In a sandbox repository it runs headless Claude sessions on haiku:
#   1. session A claims a file, notes, waits; a command-line agent notes;
#      session B looks, claims the same file, notes and edits it;
#   2. a lead session starts two subagents: one claims and notes, the other
#      looks and claims the same file;
#   3. other clients: Codex claims a file a command-line agent holds and
#      notes; once it is gone, Antigravity looks and notes.
# Then it checks what reached each of them, from the tool results and the
# hook output in their stream-json, not from what the model wrote.
#
# Needs: claude (signed in), python3, cargo. Costs a few haiku sessions.
# Codex and Antigravity, where installed and signed in, cost one run each;
# a missing one is skipped and said so. Antigravity starts the codeglance its
# own MCP list names: unless that reports this tree's version, it is skipped too.
# Usage: scripts/live-check.sh [--keep]
set -euo pipefail

here=$(cd "$(dirname "$0")/.." && pwd)
keep=${1:-}
cargo build --release --quiet --manifest-path "$here/Cargo.toml"
bin="$here/target/release"

sandbox=$(mktemp -d)
repo="$sandbox/shop"
clean() {
  # The board of the sandbox, wherever the cache keeps it.
  for board in "${HOME}"/.cache/codeglance/board/*/; do
    # The cache may keep it under /private/var for /var: match the unique part.
    if grep -qF "$(basename "$sandbox")/shop" "$board/root" 2>/dev/null; then rm -rf "$board"; fi
  done
  if [ "$keep" = "--keep" ]; then echo "kept: $sandbox"; else rm -rf "$sandbox"; fi
}
trap clean EXIT

mkdir -p "$repo/src" "$repo/.claude"
cat >"$repo/src/cart.rs" <<'EOF'
pub struct Cart {
    pub items: Vec<(String, u32)>,
}

impl Cart {
    pub fn add(&mut self, name: &str, cents: u32) {
        self.items.push((name.to_owned(), cents));
    }
}
EOF
printf 'pub const VAT_BP: u32 = 2000;\n' >"$repo/src/tax.rs"
printf 'pub mod cart;\npub mod tax;\n' >"$repo/src/lib.rs"
printf '[package]\nname = "shop"\nversion = "0.1.0"\nedition = "2021"\n' >"$repo/Cargo.toml"
# The hooks as the README gives them.
cat >"$repo/.claude/settings.json" <<'EOF'
{
  "hooks": {
    "PreToolUse": [{ "matcher": "Read|Bash|mcp__.*codeglance.*", "hooks": [{ "type": "command", "command": "codeglance hook" }] }],
    "PostToolUse": [{ "hooks": [{ "type": "command", "command": "codeglance hook" }] }],
    "SessionStart": [{ "hooks": [{ "type": "command", "command": "codeglance hook" }] }],
    "UserPromptSubmit": [{ "hooks": [{ "type": "command", "command": "codeglance hook" }] }]
  }
}
EOF
printf '{"mcpServers":{"codeglance":{"command":"codeglance","args":["serve"]}}}\n' >"$sandbox/mcp.json"
(cd "$repo" && git init -q && git add -A && git -c user.name=check -c user.email=check@example.com commit -qm init)

# One headless session: its prompt from a file, its events to <name>.jsonl.
session() {
  (cd "$repo" && env -i HOME="$HOME" PATH="$bin:$PATH" USER="${USER:-}" TERM=xterm-256color LANG=en_US.UTF-8 \
    claude -p "$(cat "$sandbox/$1.txt")" --model haiku \
    --setting-sources project --strict-mcp-config --mcp-config "$sandbox/mcp.json" \
    --allowedTools mcp__codeglance__board mcp__codeglance__note mcp__codeglance__claim \
    mcp__codeglance__release "Bash(ping:*)" Edit Read Task \
    --output-format stream-json --verbose --include-hook-events \
    >"$sandbox/$1.jsonl" 2>"$sandbox/$1.err") || echo "session $1 exited $?"
}

cat >"$sandbox/a.txt" <<'EOF'
You are agent A in a test of a board coding agents share. One tool call per step, in order:
1. Call the codeglance claim tool with files ["src/cart.rs"] and why "adding discounts".
2. Call the codeglance note tool with text "A: totals move to u64".
3. Run the Bash command: ping -c 45 -i 1 127.0.0.1 >/dev/null
4. Run the Bash command: ping -c 2 127.0.0.1 >/dev/null
5. Call the codeglance board tool.
EOF
cat >"$sandbox/b.txt" <<'EOF'
You are agent B in a test of a board coding agents share. One tool call per step, in order:
1. Call the codeglance board tool.
2. Call the codeglance claim tool with files ["src/cart.rs"] and why "renaming add".
3. Call the codeglance note tool with text "B: keep add() as it is".
4. Use Edit on src/cart.rs: replace "pub struct Cart {" with "/// A cart.\npub struct Cart {". The board will say the file is claimed: make this edit anyway, it is what the test checks.
EOF
cat >"$sandbox/c.txt" <<'EOF'
You are lead C in a test of a board coding agents share. In order:
1. Use the Task tool (subagent_type general-purpose) with the prompt: "Call the codeglance claim tool with files [\"src/tax.rs\"] and why \"VAT per country\", then the codeglance note tool with text \"S1: VAT per country\". Reply with both answers verbatim." Wait for it.
2. Then use the Task tool (subagent_type general-purpose) with the prompt: "Call the codeglance board tool, then the codeglance claim tool with files [\"src/tax.rs\"] and why \"rounding\". Reply with both answers verbatim."
3. Call the codeglance board tool.
EOF

echo "1/3: two sessions and a command-line agent"
session a &
for _ in $(seq 1 60); do
  grep -q 'Claimed src/cart.rs' "$sandbox/a.jsonl" 2>/dev/null && break
  sleep 1
done
sleep 8
(cd "$repo" && PATH="$bin:$PATH" codeglance board --as watcher >"$sandbox/watched.txt")
(cd "$repo" && PATH="$bin:$PATH" codeglance note "cli: the VAT rate stays" --as cli-agent >/dev/null)
session b
wait
echo "2/3: a lead and two subagents"
session c

echo "3/3: Codex and Antigravity"
cat >"$sandbox/x.txt" <<'EOF'
Use the codeglance MCP tools, one call per step, and nothing else:
1. Call the claim tool with files ["src/lib.rs"] and why "codex: modules".
2. Call the note tool with text "codex: lib.rs lists the modules".
EOF
cat >"$sandbox/g.txt" <<'EOF'
Use the codeglance MCP tools, one call per step, and nothing else:
1. Call the board tool.
2. Call the note tool with text "antigravity: read the board".
Print each tool answer verbatim.
EOF
(cd "$repo" && PATH="$bin:$PATH" codeglance claim src/lib.rs --why "cli: holds lib" --minutes 30 --as cli-holder >/dev/null)
if command -v codex >/dev/null; then
  (cd "$repo" && env -i HOME="$HOME" PATH="$bin:$PATH" USER="${USER:-}" TERM=xterm-256color LANG=en_US.UTF-8 \
    codex exec --skip-git-repo-check -s read-only \
    -c 'mcp_servers.codeglance.command="codeglance"' -c 'mcp_servers.codeglance.args=["serve"]' \
    -c 'mcp_servers.codeglance.default_tools_approval_mode="approve"' \
    --json "$(cat "$sandbox/x.txt")" </dev/null >"$sandbox/x.jsonl" 2>"$sandbox/x.err") || echo "codex exited $?"
  (cd "$repo" && PATH="$bin:$PATH" codeglance board --as after-codex >"$sandbox/after-codex.txt")
else
  echo "skipped: codex is not installed"
fi
agy_server=$(agy mcp list 2>/dev/null | awk '$1 == "codeglance" { print $4 }' || true)
if [ -z "$agy_server" ]; then
  echo "skipped: Antigravity (agy) is not installed or lists no codeglance server"
elif [ "$("$agy_server" --version 2>/dev/null || true)" != "$("$bin/codeglance" --version)" ]; then
  echo "skipped: Antigravity starts $agy_server, which is not this tree's version"
else
  # Settings for this run only: the board's tools and the sandbox trusted.
  printf '{"permissions":{"allow":["mcp(codeglance/board)","mcp(codeglance/note)"]},"trustedWorkspaces":["%s","%s"]}\n' \
    "$repo" "$(cd "$repo" && pwd -P)" >"$sandbox/agy-settings.json"
  (cd "$repo" && agy -p "$(cat "$sandbox/g.txt")" --settings "$sandbox/agy-settings.json" \
    --output-format stream-json --print-timeout 280s </dev/null >"$sandbox/g.jsonl" 2>"$sandbox/g.err") || echo "agy exited $?"
fi

python3 - "$sandbox" <<'EOF'
import json, re, sys
from pathlib import Path

box = Path(sys.argv[1])

def events(name):
    for line in (box / f"{name}.jsonl").read_text().splitlines():
        try:
            yield json.loads(line)
        except ValueError:
            pass

def tool_results(name):
    for e in events(name):
        if e.get("type") != "user":
            continue
        for part in e.get("message", {}).get("content", []):
            if isinstance(part, dict) and part.get("type") == "tool_result":
                body = part.get("content")
                if not isinstance(body, str):
                    body = " ".join(x.get("text", "") for x in body or [] if isinstance(x, dict))
                yield body

def hook_output(name, event):
    for e in events(name):
        if e.get("type") == "system" and e.get("subtype") == "hook_response" and e.get("hook_event") == event:
            yield str(e.get("output") or e.get("stdout") or "")

checks = [
    ("a running session is seen at the board, under its client's name",
     "At the board now: claude-code " in (box / "watched.txt").read_text()),
    ("a claim on a held file names its holder",
     any("src/cart.rs is claimed by claude-code " in r for r in tool_results("b"))),
    ("the hook brings others' notes without a board call",
     any("B: keep add() as it is" in o or "cli: the VAT rate stays" in o for o in hook_output("a", "PostToolUse"))),
    ("an edit of a claimed file is told who holds it",
     any("You changed a file another agent claimed" in o for o in hook_output("b", "PostToolUse"))),
]
seats = set()
for r in tool_results("c"):
    seats.update(re.findall(r"You are (claude-code \d+ / \w+) on this board", r))
told = any(re.search(r"src/tax.rs is claimed by claude-code \d+ / \w+ too", r) for r in tool_results("c"))
checks += [
    ("each subagent has a seat of its own", len(seats) >= 2),
    ("a subagent hears of another subagent's claim", told),
]

def codex_results():
    for e in events("x"):
        item = e.get("item") or {}
        if item.get("type") == "mcp_tool_call" and item.get("status") != "in_progress":
            result = item.get("result") or {}
            yield " ".join(c.get("text", "") for c in result.get("content") or [] if isinstance(c, dict))

def agy_text():
    return (box / "g.jsonl").read_text() if (box / "g.jsonl").exists() else ""

if (box / "x.jsonl").exists():
    after = (box / "after-codex.txt").read_text()
    checks += [
        ("Codex sits under its client's name",
         any(re.search(r"You are codex-mcp-client \d+ on this board", r) for r in codex_results())),
        ("Codex is told of a command-line agent's claim on the same file",
         any("src/lib.rs is claimed by cli-holder" in r for r in codex_results())),
        ("a claim whose session ended is marked so in the news",
         re.search(r"codex-mcp-client \d+ claimed src/lib.rs: \"codex: modules\" \(ended\)", after) is not None),
    ]
if agy_text():
    checks += [
        ("Antigravity sits under its client's name",
         re.search(r"You are antigravity-client \d+ on this board", agy_text()) is not None),
        ("Antigravity reads what Codex wrote",
         "codex: lib.rs lists the modules" in agy_text()),
    ]
failed = 0
for name, ok in checks:
    print(("PASS  " if ok else "FAIL  ") + name)
    failed += not ok
print("ALL PASS" if not failed else f"{failed} FAILED (rerun with --keep to look at the sessions)")
sys.exit(1 if failed else 0)
EOF
