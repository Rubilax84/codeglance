# codeglance: Setting it up

[Back to the README](../README.md)

## Add it to Claude Code

From inside the repository:

```sh
claude mcp add codeglance -- codeglance serve
```

The server works on the repository that holds the directory it starts in.
Started in a folder that is no repository itself but holds some side by
side (a product split over a few repositories, checked out next to each
other), it answers about all of them as one, every path starting with the
directory of its repository: `api/src/main.ts`. Each repository is read
through its own git, and the list is read again on every call, so one
cloned since is seen. A git worktree checked out beside its repository, the
way a pull request is often reviewed (`api` and `api-pr-12`), holds the
same files: a search over the folder lists each file the worktree has
unchanged once, under the main checkout's path, and only the files the two
differ in twice, the old and the new. Named as a target, the worktree shows
all of its files. Started inside a worktree, also one under the main
checkout (`.worktrees/x`), the server works on that worktree: its own
files, its index and its edits not yet committed, never the main
checkout's or a sibling worktree's, even with every cache under one home
(`tests/worktrees.rs` holds find_symbol, map_file and search_code to it).
`similar` and `review` still need one repository: they
compare that repository's changes. Started anywhere else, such as the home
folder, the server still starts, and each tool answers that it is in no
repository and that the agent should be started in one or in a folder of
them; it searches nothing and keeps nothing there. To have it in every
project, add it with user scope:
`claude mcp add --scope user codeglance -- codeglance serve`.
Any other MCP client starts it the same way: the command `codeglance serve`
over stdio.

Then the hook, one command for every event it answers, in
`~/.claude/settings.json` (or a project's `.claude/settings.json`):

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Read|Bash|Edit|MultiEdit|Write|NotebookEdit|mcp__.*codeglance.*",
        "hooks": [{ "type": "command", "command": "codeglance hook" }]
      }
    ],
    "SessionStart": [
      { "hooks": [{ "type": "command", "command": "codeglance hook", "timeout": 60 }] }
    ],
    "SessionEnd": [
      { "hooks": [{ "type": "command", "command": "codeglance hook", "timeout": 10 }] }
    ],
    "SubagentStart": [
      { "hooks": [{ "type": "command", "command": "codeglance hook", "timeout": 10 }] }
    ],
    "PostCompact": [
      { "hooks": [{ "type": "command", "command": "codeglance hook", "timeout": 10 }] }
    ],
    "UserPromptSubmit": [
      { "hooks": [{ "type": "command", "command": "codeglance hook", "timeout": 30 }] }
    ],
    "PostToolUse": [
      { "hooks": [{ "type": "command", "command": "codeglance hook", "timeout": 30 }] }
    ]
  }
}
```

It sends subagents to the outline before they read a long file
([the hook](#make-subagents-use-it-the-hook)) and brings the board to the session ([a board for every
agent](board.md#a-board-for-every-agent)); most subagents start told how to
look code up, as [an experiment](sessions.md#orientation-for-a-subagent)
(`CODEGLANCE_ORIENTATION=off` stops it). [envai](https://gitlab.com/dryaglin.andrei/envai)
writes both, the server and the hook, with `envai codeglance on <profile>`.

Claude Code defers MCP tools behind tool search by default: the prompt holds
only their names, and the agent has to search for a tool before it can call
it. Agents tend to skip that step and go straight to Read and Grep, so the
tools meant to come before a Read or a grep (`map_file`, `find_symbol`,
`read_symbol`, `map_project`, `search_code`) are listed with `_meta:
{"anthropic/alwaysLoad": true}` and come in the prompt from the first turn,
with no configuration. Other clients ignore the key. The rest are left
deferred, called once a task or less: the board's tools, `list_projects`,
`review_diff`, `find_uses` and `dead_code`. The server's instructions name them, so a
tool search finds them when they are needed.

The server's instructions end with a cheat sheet, one line a tool: what
`map_file`, `find_symbol`, `read_symbol` and (where the repository can be
searched) `search_code` take and answer. A client that loads MCP tools
lazily, Antigravity among them, shows the agent only the instructions
before the first call, and its own instructions send it to `rg`; the
sheet is enough to call a tool by name without looking it up first.

### Antigravity

In Antigravity (`agy`), the same `codeglance hook` command guards `view_file`,
`read_file` and `run_command` when registered in a workspace's
`.agents/hooks.json` or globally under `~/.gemini/config/`:

```json
{"codeglance":{"PreToolUse":[{"matcher":"*","hooks":[{"type":"command","command":"codeglance hook","timeout":10}]}]}}
```

It answers agy the way it answers Claude Code, with agy's own
`{"decision":"deny","reason":...}`, and prints nothing for a call it lets
run, so agy's own permission prompt still decides. Agy's events name no
transcript, so what a session keeps (the way past a refusal, the files it
outlined) is kept per conversation: the hashed `conversationId` names its
folder under `~/.cache/codeglance/sessions`, and a refused call made again
in the same conversation runs once, as in Claude Code. An event without a
`conversationId` keeps nothing and its refusals have no way past. A
`run_command` is judged in its own `Cwd` when it names one, else in the
event's `cwd`.

### Make subagents use it: the hook

A tool in the prompt is still only offered. Subagents (a code review that
fans out, an explorer) read with Read, `cat` and `sed` all the same, and a
line in CLAUDE.md asking for the outline first does not reach them. A hook
does: Claude Code runs it before every tool call of the session and of
every subagent. This is the `PreToolUse` entry of the hook above.
The codeglance part of the matcher is for the board: before a subagent's
board call the hook tells the server which subagent makes it (see "A board
for every agent"); without it the hook guards reads as before. The edit
tools in it, with `SessionEnd`, claim a file before the session first edits
it ("Claims on edit" in [the board](board.md)); without them nothing is
claimed for the agent.
`codeglance hook` refuses a Read, or a Bash call of nothing but plain
`cat FILE...`, `less FILE...`, `more FILE...`, `bat FILE...`, `sed -n A,Bp FILE`,
`sed '' FILE`, `head [-n N] FILE...` or `tail -n +K FILE...`
and `cd`s (agents chain their reads: `cd src && cat a.ts b.ts; cat c.ts`,
each judged under the `cd`s before it, `~` included), that takes most of a file over 400 lines that
map_file outlines: the whole file, or a range of 80% of its lines or more.
A refusal costs the agent one more model response, which reads its whole
context again (about 15,000 input-token equivalents a refusal, measured on
agents' transcripts with cache reads at a tenth of the price); a file up to
400 lines costs about that to read whole, so it reads as asked.
A range is the way an agent refused once reads the file anyway, so it is
refused the same way, by its lines. Files that are not long are judged
together: when one call reads several of them whole and their lines pass
1,600 (four long files' worth), it is refused the same way, naming each file
with its lines. Each short file is cheaper to read than to outline, and so
are the few an agent names to change them together, so no call of up to
four short files is refused; the rule is for a folder's worth printed at
once, where one outline of the folder pays. A file whose outline the
context saw, or that it works on (below), does not count in those lines. A `cat` with no quote in it may use globs and braces
(`cat src/*.ts`, `cat src/{a,b}.ts`): they stand for the files they match
there, up to 256 of them. `cat` may number or show its lines (`-n`, `-b`,
`-A` and the other options that still print every line), end its options
with `--`, `bat` take the options that still print every line without its
pager (`-p`, `--plain`, `-P`, `--paging=never`, `-n`), and `sed` take its
script after `-e` or `-ne`, to the end (`'5,$p'`) or whole (`p`, or the
empty script without `-n`); any other option of a pager (`less -N`, `bat -r
10:20`, `more +20`) leaves it unjudged, `head` take its count as `-n N`, `-nN` or `-N` (ten
lines without one) and `tail` read from a line on (`-n +K`); a `tail` that
counts from the end takes lines the command does not show, and is not
judged. Errors sent away (`2>/dev/null`, `2>&1`) change
nothing. A read among other commands (`ls && cat a.ts && git status`)
runs: refused, the agent would send the rest of the command again, one
more response that reads its whole context. So does any pipeline, whose
pipe filters what the read prints or adds another command, and a read
with another redirect, another expansion or a glob in a folder's name;
quoted names are read as the shell reads them, and a heredoc's body is
text, not commands. A refusal of a call that reads other files too tells
the agent to read those on their own.
The reason the agent reads names each long file and the way in, as a call
ready to make: `map_file path="<path>"`, or `codeglance file <path>` in Bash
where the server is not connected, then a ranged Read or `sed -n
<first>,<last>p <path>` over the outline's ranges. A path inside a command the hook suggests, here and
in a diff's file list, is written from the event's `cwd`, where
the agent runs it (`src/long.ts` from `apps/web`); a cwd outside the
repository gets the path from its top level. Everything else runs as asked: a range over less of the file, a
short file, another language, a file over 1 MiB, outside git, ignored by it
or a link out of the repository, any other tool, and input it cannot parse.
The outline comes first, but the refused call made again right after runs (the
refusal says so; `read-refused` in the session's folder keeps the call refused
last, and a third call is refused again); without a sessions folder there is no
way past it.
Outline first is the rule, not never whole: once a file's outline was shown to
the context, a later whole or most-of-the-file read of it runs, without a second
call, while the file is unchanged (same size and modification time; an edit
may have moved the outline, so it is shown again). An outline is shown by a
refusal that carried it, or by a successful `codeglance file <path>` in Bash or
the MCP `map_file`, which the `PostToolUse` hook records; a refusal without one
(binary, no symbols, several files together) records nothing. Only the path, size and time are kept, in
`outlined-files` of the session's (or subagent's) folder, the last 256; a
compaction or `/clear` forgets them with the reads.

A long file the context works on reads whole without a refusal too: the
agent reads it to edit it or to check its edit, and refused, it only makes
the same call again. A file is in hand when the context's transcript shows
an `Edit`, `MultiEdit`, `Write` or `NotebookEdit` of it (a subagent's own
transcript, beside its session's, for a subagent), or when an open claim
on the board of its repository holds it and is the session's (by its
`session_id`, or by the name a board answer gave it). The transcript is
read on from where the last look stopped, at most its last 4 MiB in one
look (an edit further back, in a long transcript looked at for the first
time, is not seen); how far and the files found (the last 256) are kept
in `edited-files` of the session's (or subagent's) folder. This is looked
up only for a long file about to be refused: the new part of the
transcript and one read of each board, a few milliseconds even on a
200 MB transcript. Codex's transcript is not read. Files read together
are looked up the same way, only when their lines pass 1,600.

A context that ignores the refusals stops being refused. Each refused call
made again is counted (`retried-read-refused` in its folder, never cleared
by a compaction); once a context made two of them, its whole reads of long
files run from then on, and a file's outline comes with the call as
`additionalContext`, added beside the result without approving anything:
the answer carries no `permissionDecision`, so the call goes through the
permission rules as it would without the hook. Refusing an agent that
makes every refused call again costs it a round trip each time and saves
nothing. Below two, it is refused as before.

A refusal is a bet that the outline and a range will do. When the agent,
refused a file, came back for a range of it (a Read with offset and limit
or a `sed -n A,Bp` over less than 80% of it) and then asks for it whole all
the same, the bet was lost on that file: its whole reads run from then on in
that context, by Read and by Bash alike, also once the file changed. The
refused files and the lost ones are kept as paths in `bet-refused` and
`bet-lost` of the session's (or subagent's) folder, the last 256 of each.

Reading a file again is not refused. Most refused rereads were made again
at once: each cost a response that reads the whole context, to save the
lines read twice.

A grep in Bash runs as asked, a grep for where a name is defined
included. Refused with the definitions as the answer, agents grepped the
same name again at once about as often as they took the answer, so the
refusal cost a response more often than it saved one.

A line after such a grep naming the definition (0.8.1 to 0.9.x) was
removed: in a week it was given 31 times, and the next lookup of that name
went through codeglance none of them. Several names in one `read` or
`read_symbol` call is what replaced the grep (see
[The tools](tools.md#the-tools)).

It also refuses printing a large diff whole: `git diff` or `git show` of
revisions (`git diff main...HEAD`, `cd api && git diff HEAD~3`), and
`gh pr diff 42`. Agents pull in every line of a diff, lockfiles and
generated files included, and read the part that matters. For a `git diff`
the hook asks git for the same call plus `--shortstat`; over 400 changed
lines (insertions and deletions) the call is refused, and the reason lists
what `git diff --stat` shows for it (the first 60 files, then how many more),
names the lockfiles and generated files in it (`package-lock.json`,
`Cargo.lock`, `yarn.lock`, `pnpm-lock.yaml`, `*.min.js`, `*.snap`) as the
ones to skip, and says how to go on: `git diff <args> -- <path>` for the
files that matter, `codeglance review --diff <base>` for the changed
definitions and their uses. For a pull request it asks `gh pr view N --json
additions,deletions,files`, waiting 3 seconds at most, and lists the files
from that answer, largest first; its way in is `gh pr diff N --name-only`,
or `git fetch origin pull/N/head` and `git diff <base>...FETCH_HEAD -- <path>`.
The same call made again runs. Only a diff that is the whole output of a
command counts: one piped (`| head`, `| grep`, `| wc`), redirected,
`--stat`, `--name-only`, `--numstat`, `--shortstat` or limited to a path
after `--`, a line with other commands in it, an option it does not know
(an `--ext-diff`, `--output` or `-c` could run a program; every option is
on a list), and a diff it cannot measure (git fails, `gh` is missing or
slower than 3 seconds) run as asked. Nothing is run through a shell: git
and `gh` get the arguments read from the call, and git is told
`--no-ext-diff --no-textconv`. A Bash call that is no diff only has its
command line read; a diff costs one `git diff --shortstat` (or one `gh pr
view`), and a refused one a `--stat` besides.

Every guard answers only about the session's own place: the repository
that holds the event's `cwd`, or the repositories in it when the `cwd` is
a folder of them, the same reach the MCP server serves. A read, diff
or commit of another repository runs as asked, and the hook says nothing
about it: a hook answers before the agent's harness asks the user for
permission, so an outline, a function's body or the files a commit changes
from another repository would be handed over unasked. Paths are compared
as real paths, so a link inside the repository that leads out is outside.
An event without an absolute `cwd`, and a `gh pr diff -R owner/name`, get
no answer either; in Antigravity a command's own `Cwd` must be within the
conversation's `cwd`.

One thing is said about such a repository: a long source file read whole
(the guard's own thresholds) or a grep for one definition (`struct Cart`)
in a git repository outside the reach runs as asked with one line of
context, `long file in ~/work/other: codeglance file src/x.ts --repo
~/work/other, then read the range you need` or `codeglance find Cart --repo
...`. It names a command and nothing more: nothing of that repository is
outlined, parsed or answered by the hook, only the file's lines counted.
A line is given for a repository at once and then once in ten calls about
it, per context, and `codeglance stats` counts them as `hinted outside
reach`. Claude Code and Codex; Antigravity's hook answers only to refuse,
so it gets none.

It always exits 0, so a hook that breaks never blocks an agent. It reads
only the file the call names, to count its lines, and writes only what
map_file caches.

## Add it to Codex

```sh
codex mcp add codeglance -- codeglance serve
```

Codex runs hooks the way Claude Code does, with the same events and
fields, so the same command answers there. In `~/.codex/hooks.json` (or a
project's `.codex/hooks.json`):

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Read|Bash|mcp__.*codeglance.*",
        "hooks": [{ "type": "command", "command": "codeglance hook" }]
      }
    ],
    "SessionStart": [
      { "hooks": [{ "type": "command", "command": "codeglance hook", "timeout": 60 }] }
    ],
    "UserPromptSubmit": [
      { "hooks": [{ "type": "command", "command": "codeglance hook", "timeout": 30 }] }
    ],
    "PostToolUse": [
      { "hooks": [{ "type": "command", "command": "codeglance hook", "timeout": 30 }] }
    ]
  }
}
```

Codex runs a hook only once you trust it: `/hooks` in Codex, once, and
again after the entry changes. Then a long file read whole with `cat` or
`sed` is sent to the outline, the board comes to the session at its start
and at each prompt and tool call, and when `apply_patch` changes a file
another agent claimed, Codex is told who holds it, for every file of the
patch. `envai codeglance on <profile>` writes both for a Codex profile too.

## A skill for the agent

The tools' own descriptions cover the everyday lookups. What an agent still
does by habit - grep in a repository the server does not serve, a review
without `similar` and `review`, an edit without a claim, a refused read tried
again by another door - is in a skill: [`skills/codeglance/SKILL.md`](../skills/codeglance/SKILL.md),
one file in the format Claude Code, Codex and Antigravity read. The installed
program carries the same skill: `codeglance skill` prints it, e.g.
`codeglance skill > ~/.claude/skills/codeglance/SKILL.md`. Ask the agent
to install it, or do it by hand: [`skills/README.md`](../skills/README.md) says
where each agent keeps its skills.

## Optional prompt context

This experiment is **off by default**. It works with a client that calls
`codeglance hook` for `UserPromptSubmit` and supplies a prompt, an absolute
working directory and a plain session ID. No extra MCP tool is needed.

In a single indexed repository with the local semantic model, preview a task
on standard input before enabling it. For example, in Codeglance itself:

```sh
codeglance doctor --probe-search
codeglance index
printf '%s\n' 'Find where the cache removes old entries' | codeglance context
```

Set `CODEGLANCE_AUTO_CONTEXT=1` in the hook process environment to try it.
Unset the variable to stop it. No profile or hook file changes automatically.
The preview uses the same selection rules but has no session or time limit.

The hook can append up to three distinct source paths, line ranges and names,
within 480 UTF-8 bytes. Treat these as untrusted repository data. Short replies,
slash commands, fenced code and prompts larger than 2,048 bytes are skipped.
The hook runs before the agent can translate the task. It only previews
prompts with an English cue and a code term or compound identifier, and
skips prompts containing non-ASCII letters. This is a conservative heuristic.
For skipped prompts the agent can still search in English and answer in the
user's language. Scores are relative to the repository. A first hit below
4.0 suppresses the suggestion. Other hits must score at least 3.5 and remain
within 1.25 of the first.

To try an extra location for a directly called helper, set
`CODEGLANCE_LINKED_CONTEXT=1` alongside `CODEGLANCE_AUTO_CONTEXT=1`.
For a manual preview only, use a fully indexed repository and run

```sh
printf '%s\n' 'Find the function calculateShippingPrice for order delivery' |
  CODEGLANCE_LINKED_CONTEXT=1 codeglance context
```

This optional mode can append one location in the first file when fewer
than three locations are shown. It keeps all original rows and the same
480-byte limit. The leading function must be ahead by at least 0.5 if
there is a runner-up. The worker checks the syntax tree for a bare call
to a single distinct top-level helper in that file. It skips files over
128 KiB, parse errors, ambiguous declarations and recognized local
bindings. Links are name-based hints. Dynamic dispatch, imports and calls
through object members are outside this experiment. With the flag unset,
the worker skips this additional file read and parse.

The hook checks that the event and process are in the same repository and
skips a home-directory repository. It gives the search worker the remainder
of a 300 ms budget after reading the event, allowing 10 ms for shutdown.
A missing model, incomplete vector index, timeout or weak result produces
no extra text. Existing board and compaction notices remain independent.
An edited file can make the vector index incomplete until the next index
refresh. The hook never embeds source files to fill gaps.

Prompt text goes to the local worker through stdin. Codeglance stores no
prompt text for this feature. To suppress consecutive identical suggestions
the session keeps a fingerprint of the repository and last result. This
suppression happens after search. The [offline benchmark](../bench/README.md#prompt-context-replay)
skips this session state.
