# codeglance: Stats, doctor, the cache, what it reads and writes, limits

[Back to the README](../README.md)

## Usage stats

See [Reading session counts](tools.md#reading-session-counts) for the labels used by `--compact`.

`codeglance stats [--compact]` counts how the latest sessions of the project in the
current directory looked code up, their subagents included: codeglance
(by tool, MCP or command), grep (the tool, or `grep`/`rg`/`ag` starting a
command in Bash that nothing pipes into), a language server, and files
read whole or by a line range: by the Read tool, or by a shell command
that does nothing but print files (`cat a.rs` whole, `sed -n 1,40p a.rs`,
`head` and `tail -n +K` by range, as the read guard finds them), both in
the same `read` counts and per-extension breakdown. A `cat` piped into
something else, or chained with another command, stays under its program
in "Where the rest went". A picture or a PDF the Read tool shows is
looked at, not looked up, and is not counted. Calls of `codeglance
recall` made while developing it, handed a `--transcript` or run inside
codeglance's own source tree (a `Cargo.toml` naming the `codeglance`
package), are left out. It is how to see whether the agents reach
for the map at all, before and after a change to their instructions.

```
2 sessions and 3 subagents, newest first:
  9f1c27ab  claude  2026-12-03  codeglance 77  grep 393 (bash 393)  lsp 0  read 8 whole, 35 by range
  5d0e84c3  claude  2026-12-02  codeglance 0  grep 458 (bash 458)  lsp 0  read 54 whole, 6 by range
all: codeglance 77  grep 851 (bash 851)  lsp 0  read 62 whole, 41 by range
codeglance: cli find 6, cli read 1, find_symbol 40, map_file 30
answers: codeglance 212.4 KB  grep 3.1 MB (bash 3.1 MB)  lsp 0 B  read 640.2 KB whole, 188.0 KB by range  everything else 4.6 MB
codeglance took 8% of the 928 lookups (codeglance, grep, lsp)
```

The `answers` line is how much text each kind of call sent back into the
context, the part of the tokens it cost (about four bytes a token): the
text of each answer once, pictures left out, under the kind of the call it
answers. A shell command counts whole under grep when a lookup starts one
of its parts, so `grep -rn X src && cat a.ts` adds the `cat` to grep too.

When subagents were drawn into the arms of the orientation experiment
([at their start](sessions.md#orientation-for-a-subagent)), a block
compares the arms, each subagent counted in the arm kept in its folder
and those with none kept left out:

```
Orientation experiment, subagents by arm:
  orientation  subagents 14  codeglance 41% of 220 lookups  read 812.0 KB (58.0 KB a subagent), 9 whole  turns 530 (37 a subagent)
  none  subagents 6  codeglance 12% of 140 lookups  read 655.3 KB (109.2 KB a subagent), 11 whole  turns 290 (48 a subagent)
```

`read` is what Read and the shell reads above answered with, whole and by
range together; the arms are 70 and 30 in a hundred, so compare the
figures a subagent. `--json` has them under `orientation_arms`, by arm:
`subagents`, `lookups`, `codeglance_calls`, `read_bytes`,
`whole_file_reads` and `turns`.

`--adoption` prints, as JSON, what the lookups were for: `codeglance` has
the calls by group (`definitions`, `implementations`, `uses`, `outlines`,
`semantic`, `analysis`, `coordination`, `maintenance`), `definition_greps` the
greps that plainly ask where a name is defined (`fn total`, `class Cart`),
`ambiguous_greps` those for a bare name, which may want every use of it, and
`excluded_greps` those for text. `definition_share` is codeglance's part of
the lookups for a definition, and `null` when more than 30 in a hundred of the
greps counted are ambiguous. With `--json` the same object is added to the
full report under `adoption`.

`search_followups` counts the first tool called within 120 seconds after a
semantic search returns in the same transcript and user turn. It groups
calls into `search_again`, `read_or_navigate`, `grep_or_lsp` and `other`.
A second search can explore a different question. The count alone cannot
measure search failures. Searches with overlapping calls, missing timestamps
or only Codex script completion records are skipped. The report uses existing
local transcripts and saves no queries or results.

`--sessions N` sets how many (10 by default). Only counts are printed: no
command, path or text from a transcript. A gigabyte of transcripts
takes about a second.

The sessions are read from the profile (Claude Code configuration folder)
the agent in the folder gets, and the first line names it: `--config-dir`
when given, else `CLAUDE_CONFIG_DIR`, else the profile envai starts in the
folder (`envai status --json`, waited for a second at most), else
`~/.claude`. Any but the last says why:

```
profile: ~/.claude-work (from envai)
```

With `--json` that line goes to stderr, so stdout stays one object. When
the profile has no session of the folder and another `~/.claude*` folder
has some, the error ends with a line naming it and the options that read
it: `--config-dir ~/.claude-work --sessions 10`.

`--config-dir <DIR>` with `--sessions N` counts the project's latest
sessions in that profile. Alone, it counts every project's sessions in one
Claude Code configuration directory instead (the one `CLAUDE_CONFIG_DIR` names),
what they wrote in the latest `--days N` (7 by default), subagents
included. Only the entries whose own time falls in the window are
counted: calls, answers, cost and rebuilds. A session resumed inside the
window brings what it did there, not its history, and its line says when
its counting began, `493adb0c  claude  2026-12-15 (counted from 12-12)`; one that
wrote nothing in the window is left out. `--sessions` counts whole
sessions. `--json` prints all the sessions together
as one object, for a program to read, with or without `--config-dir`:

```
{"codeglance_by_tool":{"find_symbol":40,"map_file":30},"codeglance_calls":70,"grep_calls":120,"grep_in_bash_calls":95,"lsp_calls":0,"output_bytes":{"codeglance":217498,"grep":1210340,"grep_in_bash":2040112,"other":4823450,"read_range":192512,"read_whole":655564},"ranged_reads":41,"sessions":12,"subagents":5,"whole_file_reads":8}
```

`grep_calls` holds the Grep tool and greps in a shell, `grep_in_bash_calls`
the second of them. `output_bytes` gives the answers' bytes by kind, the
Grep tool's under `grep` and the shell's under `grep_in_bash`, a kind with
no answer left out. Each session under `cache.sessions` carries
`counted_from`, the `MM-DD` its counting began on, or `null` when it was
counted from its start. Only the transcripts written in the window are
opened, a subagent's too; the rest cost a stat each. An opened one is read
whole, the entries before the window only to follow the cache's clock and
the calls their answers belong to.

### Rebuilds of the prompt cache

A Claude Code session's line ends with what the cache cost and its
rebuilds: responses after the cold start (the first write of 10k tokens
or more) that wrote more than they read and read less than the largest
prompt cached since the last rebuild. One that read all of it lost
nothing, however much more it wrote (a long tool answer), and is none.
A line whose usage records no prompt (all zeros: a placeholder Claude
Code writes itself, or a response to a request made before a compaction
written after it) changes nothing. Each rebuild has a cause: `compacted`
when a compaction summary came since the previous response, `expired`
when the previous write's lifetime (5 minutes or an hour) ran out, else
`changed`, the prefix itself changed, and then why, from what Claude Code
wrote down since the previous response:

| cause | seen as |
| --- | --- |
| `model_switch` | the response came from another model than the previous one |
| `prompt_rebuilt` | a `prompt_snapshot`: the client built its prompt anew |
| `tools_loaded` | a `deferred_tools_record`: a tool search loaded deferred tools |
| `server_dropped` | a `thinking_drop` whose client change is `none` |
| `unknown` | none of these |

In that order when several were written. A session lists its first five
changed rebuilds of the main transcript by response number and cause,
`rebuilds 3 (expired 1, changed 2: #24 tools_loaded, #197 model_switch)`;
a total counts them by cause, `changed 5: tools_loaded 4, model_switch 1`.
In `--json`, `cache.rebuilds_changed_by_cause` and each session's hold
the counts by cause, and a session's `changed_causes` the cause of each
response number in `changed_at`; all `null` for Codex, which records no
cache writes.

### Codex sessions

Codex's sessions of the project are counted beside Claude Code's: the
rollouts (`sessions/<year>/<month>/<day>/rollout-*.jsonl`) of the Codex
directory `CODEX_HOME` names, else `~/.codex`, whose first line says the
session ran in the project's folder (that folder exactly, not one above
or below it), the latest `--sessions N` of them. A line under the
profile names the directory, `codex: ~/.codex` (`(from CODEX_HOME)` when
the variable moved it); none when there is no such directory. Each
session's line says its agent, and with both agents in the list a line
for each comes before `all`:

```
profile: ~/.claude-work (from envai)
codex: ~/.codex
3 sessions and 2 subagents, newest first:
  9f1c27ab  claude  2026-12-03  codeglance 77  grep 393 (bash 393)  lsp 0  read 8 whole, 35 by range
  7c4e19d2  codex   2026-12-02  codeglance 2  grep 1 (bash 1)  lsp 0  read 1 whole, 0 by range  cost 69.2k (in 39.9k, read 182.1k, out 2.2k)
  5d0e84c3  claude  2026-11-30  codeglance 0  grep 458 (bash 458)  lsp 0  read 54 whole, 6 by range
claude: codeglance 77  grep 851 (bash 851)  lsp 0  read 62 whole, 41 by range
codex: codeglance 2  grep 1 (bash 1)  lsp 0  read 1 whole, 0 by range  cost 69.2k (in 39.9k, read 182.1k, out 2.2k)
all: ...
```

A project with no Claude Code session is no error while Codex has one.
Codex runs its searches and reads through its shell tool, so a command is
counted as a `Bash` one is: `rg` searching source is a grep, `cat a.rs`
a whole read, `sed -n 1,40p` a ranged one, `codeglance find` a codeglance
call; an MCP tool is counted by its server and tool, so codeglance's own
are codeglance calls. Both ways Codex writes a call are read: a function
call with its output, and, when the model writes a script that calls the
tools itself ("code mode"), each call the script made, completed with its
answer; the script's own call and output are left out, as its answer
repeats theirs. A record Codex adds in a newer version is skipped.

What a rollout does not record is left out rather than shown as zero:
Codex keeps no subagents apart, so the first line has none and `turns`
no subagent part; it records the input tokens read from the cache but no
cache write, so its cost shows input, read and output (the same weights,
which are Anthropic's) and no writes or rebuilds. A turn is a response
that reported its tokens. In `--json`, every session under
`cache.sessions` carries `agent` (`claude`, `codex`), `by_agent` holds the
same totals for each agent present, and what was not recorded is `null`:
`subagents`, `turns.subagent`, the cache writes and the rebuilds.

`--config-dir` takes a Codex directory too, told by the `sessions/`
folder in it (a folder named `.claude*` is always Claude Code's), and the
first line says so: `codex: ~/.codex (from --config-dir)`. Alone it
counts every project's rollouts of the latest `--days N`; with
`--sessions N`, the project's latest. Either kind given, only that one is
read.

Only the day folders that may hold an entry of the window are listed
(a day folder is named by the local date its session began, so a day's
margin either way), and of each rollout in them its entries are counted
by their own time, as a transcript's. A session resumed days later into
an older day folder is therefore not seen by `--days`. To find the
project's sessions, only a rollout's first line is read, newest first,
until `--sessions N` are found; a rollout is read line by line, never
whole, and a line that holds none of the records counted is not parsed.
No link is followed, to a day folder or to a rollout. A folder or a path
a rollout names is compared, never opened, so a `codeglance recall` Codex
ran is left out as development only when handed a `--transcript`. Of a
rollout only counts and its session id are printed; an id, or a tool or
server name, that is not a plain name (letters, digits, `_-.`, at most 64)
is printed as the file's name or `other`.

## When it seems not to work: doctor

```sh
codeglance doctor          # one line a check; --json for scripts
codeglance doctor --probe-search   # also runs one query on the local model
```

One run says what is wrong and what to do: which repository the server
would answer about from here (and how many projects `list_projects` sees),
whether its cache can be written and is filled yet, whether the semantic
search model and tokenizer are where `search` looks (`--model`,
`CODEGLANCE_MODEL`, then `~/.cache/codeglance/coreml`; off macOS search_code
is not offered), whether Claude Code (`~/.claude.json`, or inside
`CLAUDE_CONFIG_DIR`: this repository's local scope first, then its
`.mcp.json`, then the user scope, as Claude Code goes by them), Codex (`config.toml` in `CODEX_HOME` or `~/.codex`)
and Antigravity (`~/.gemini/config/mcp_config.json`) have a `codeglance`
server whose program is there and executable (`!` when it is another
codeglance than the one running `doctor`, compared by path, never run),
whether their hook files run `codeglance hook`, and this binary's version. Each line is `✓`, `!` (works,
something is missing) or `✗` (broken), with what to do under it. A command run
through another program is `!` and not checked. It reads only regular
files of at most 32 MB, so a link a repository holds to a device or a FIFO
is refused, not read: no indexing, no model loaded, no network, and of an agent's
configuration only the `codeglance` entry, so no other server or
environment value is shown. Exit status 1 when a check is `✗`.

## The cache

An outline is kept under the git blob id of the content it was read from,
in `~/.cache/codeglance/repos/<key>/v5/<sha[0..2]>/<sha>.json`, where
`<key>` is the first 16 hex of the sha1 of the repository's canonical path
(a folder of repositories has one for the folder). A changed file has a
different blob id, so an entry is never stale and there is nothing to
invalidate.

- A file git has unchanged in its index is looked up by the id git already
  holds, without being read.
- A modified or untracked file is read and hashed. Only cache misses are
  parsed.
- Every call asks git again (`git ls-files -s`, `git status`), so an edit
  made a second ago is seen.
- The cache is the user's, never the repository's: nothing is written
  into the repository, and nothing it holds is read as the cache. The
  `.agent-cache/codeglance` folder every release up to 0.3.11 wrote there
  (or an `.agent-cache` a repository commits, as a folder, symlink or
  submodule) is ignored and left in place; delete it by hand when you
  like. Each repository's folder is 0700 and
  its entries 0600, with a `root` file naming the repository.
- An entry is written only under the blob id of the bytes it was made
  from: an index that names a file by another blob's id (a crafted index,
  a stat git was told to trust) outlines what is on disk and keeps
  nothing, so no repository - a sibling in a folder of them, or another
  file of its own - is ever served an entry made from other content.
- On startup the server removes cache folders unused for 30 days.
  Within a checkout it scans entries unused for 30 days once a day.
  A separate private `last-prune` stamp records the scan. Reading an entry
  keeps it fresh with at most one write a day. A corrupt entry is a
  miss and is written again, and so is one the outliners could not have
  made: a symbol's lines outside the file or out of order, or a name with
  a control character in it.
- An outline outlives a release: it is made again only when the outliners
  read the same source differently.
- The vectors of semantic search are kept in the main checkout's folder
  for the main checkout and every git worktree of it (the folder of the
  git directory they share, a bare repository's own for its worktrees),
  so a worktree embeds only the files whose content the others never had.
  The other caches stay per worktree: they cost no model to make.

There are no background threads, no file watcher and no network calls.

## What it reads and writes

The tool arguments come from a model, and a model can be prompt-injected,
so every path goes through one guard:

- Only files git tracks, or untracked files git does not ignore, are ever
  read. `.env`, build output and anything else in `.gitignore` are refused.
- A path is resolved against the repository root (on the command line,
  against the current directory inside it) and refused if it leaves
  it (`../`, an absolute path elsewhere, `~/.ssh/...`). Symlinks are never
  followed: a known file is opened with `O_NOFOLLOW` and judged by the
  opened handle, so one swapped for a symlink or a FIFO after it was looked
  at is not read. A path git itself lists is used only when every part of
  it is a plain name (no `..`, `.`, empty part, leading `/` or `.git` in
  any letter case), so a hand-written index naming `../outside/a.ts` or
  `.git/config` reads nothing: such an entry is set aside unread. In a folder of repositories only the directories right under
  it with a `.git` of their own are read; hidden ones, symlinks and loose
  files in the folder are not.
- `stats` runs `envai status --json` in the project's folder, when no
  `--config-dir` or `CLAUDE_CONFIG_DIR` names the profile: by argument
  list, never through a shell, killed after a second. Its answer is used
  only as the path of an existing absolute folder; envai missing, failing,
  slow or saying anything else leaves `~/.claude`.
- `git` is run with argument lists, never through a shell, and runs
  nothing the repository's own config names: no file system monitor,
  filter, external diff, text conversion, signature program, pager or
  hook, no submodule entered (`--ignore-submodules=dirty
  --submodule=short`, placed after any option the call gave, so the call
  cannot turn them back), and no fetch of a
  missing object from a promisor remote (no transport is allowed at
  all). A git command that has not ended after 30 s is stopped, after 4 s
  in a hook (a subagent's orientation and every guard), which then lets the call run as asked.
- A file git was told not to watch (assume-unchanged, skip-worktree) is
  read only when every folder on its way from the root is a real
  directory, not a symlink.
- A name the repository chose never starts a line of an answer. A file or
  folder whose name holds a control character (a newline among them), a
  line or paragraph separator or a mark that turns the text around is
  known but never listed, read, diffed or named. Every other name an answer prints
  (paths, symbols, projects, tags, the repository's folder) has each such
  character replaced by U+FFFD, and a name sent to look for is repeated
  cut at 200 characters.
- An outline goes 32 symbols deep, and a syntax tree is read 1024 nodes
  deep: a file nested deeper is read down to there, never past the stack.
- It writes nothing into a repository: only its caches under
  `~/.cache/codeglance/repos/` (*The cache*), the compiled model beside the model, and
  the grammars `codeglance grammar add` installs. Every place under the
  home directory is used only when `$HOME` is an absolute path: an empty
  or relative one (`HOME=`, `HOME=.`) is no home, and then nothing is kept
  and the board refuses, as with `HOME` unset. The only code it loads
  is a grammar library whose SHA-256 the binary pins (*More languages*).
- `stats` and the hook read a transcript only if it is a `.jsonl` file
  under a `projects/` directory of a folder whose name starts with
  `.claude` (Claude Code's own, `~/.claude*`), judged after
  links are resolved. `stats` lists only the folder of the project it runs
  in, and in it only files, not links. `stats --config-dir` lists the
  project folders of that one directory, which must be such a folder, and
  follows no link to a project folder or a transcript. A session's own
  files are kept in `~/.cache/codeglance/sessions/<session>/`, created
  0700. A session's folder is removed 200 days after it was last written,
  past the half year Claude Code can be set to keep transcripts, and past
  1 GiB for all of them the folders written longest ago go first; both when
  the server starts, which also removes what the `recall` of older versions
  kept there (`terms.cgs`, `summary.txt`). The text kept there is
  `neighbours-told`: the short names of other sessions and the paths of
  files this one was told they edited, so it is told once. And
  `outlined-files`, 0600, per session and per subagent
  (`<session>-agent-<id>`): the paths, sizes and modification times of
  the last 256 files whose outline the context was shown, no text,
  removed at a compaction or `/clear`; each guard keeps the call it
  refused last as `<guard>-refused` (`read-refused`, `diff-refused`).
  Beside them, per session and per subagent: `edited-files` (how far the transcript was read, then the
  paths of the last 256 files it edited), `bet-refused` and `bet-lost`
  (the paths of the last 256 files the read guard refused whole, and of
  those then read by a range, whose whole reads run), `edit-claims` (the
  claims the hook made for the session and its subagents on edit: until,
  server pid, seat, repository and file, one a line, removed at `SessionEnd`),
  `edit-claim-title` (the session's title, looked up once) and `retried-<guard>` (how many
  refused calls were made again, a number), `outside-hints` (calls since the
  last hint per repository outside the reach, a line each) and `outside-hinted`
  (hints given, a number, which `stats` reads). A subagent's folder,
  `<session>-agent-<agent id>`, holds `orientation-arm`: the arm of the
  orientation experiment it was drawn into, `orientation` or `none`. A `grep-hints` file an older
  version left is removed when the folders are tidied.
- The orientation a subagent is given is kept in
  `~/.cache/codeglance/orientation/<the sha256 of the repository's path>`,
  0600 in a 0700 folder: the stamp it was made for and the words (directory
  names, no file contents).
- The board of a repository is kept in
  `~/.cache/codeglance/board/<the first 16 hex of the sha1 of its path>/`,
  0700 with its files 0600: `board.jsonl`, the entries (who, when, the note
  or the claimed paths relative to the repository and why), `present/<pid>`
  for each server at it, and `root`, the repository's path. A claimed path
  that leaves the repository is refused. Past 256 KB the board keeps the
  entries of the last 14 days, the newest half of that size; an append and
  that prune take turns through an exclusive lock on `board.lock` (0600),
  so no entry written meanwhile is lost. The hook keeps
  `board-seen`, `board-self`, `board-told` and `board-place` (the
  session's directory and its repository) in the session's folder.
- `doctor` reads, and never writes, the agents' configuration files named
  in *When it seems not to work: doctor*; of each it shows only whether a
  `codeglance` entry is there and where its program is, and says why one
  does not parse by its line, never by its text.
- Over MCP, `repo` reaches only repositories at or under the folder the
  server serves, judged on the real path of the repository that holds what
  it names: a prompt-injected model cannot point the tools at another
  repository of the user's. In a folder of repositories a path argument is
  held to the same rule (`roots/locate.rs`): resolved to a real path, never
  through `..`, and a repository it leads into outside the folder is refused.
- It talks only over stdio.

## Exit codes of `find`, `read` and `uses`

For a script: the status says what the lookup came to, the text on stdout
is printed whole in every case.

| status | meaning |
| --- | --- |
| 0 | every name has one definition: the answer is on stdout. A type and its `impl` blocks are one definition |
| 3 | a name has several definitions (ambiguous): all are listed, up to the usual caps; `Class.method`, or `--in <target>`, takes one |
| 4 | a name has no definition: stdout says so and lists the names that start with it |
| 1 | an error (not a repository, a path that is no target, a bad ref) |
| 2 | a usage error (no name, `--depth` outside 1 to 5) |

With several names the worst of them is the status: 3 if any is
ambiguous, else 4 if any has none, else 0. A name that was not looked up
(past the 8 a call takes or the 600 lines, said on stdout) or whose lookup
failed counts as having none. `find` matches the name in any case and
counts only a definition of exactly that name: `find cart` where only
`CartItem` exists is 4, with `CartItem` listed. The MCP tools print the same
text and carry no status.

## Limits

- An answer is at most 400 lines, then `… N more (narrow the path)`;
  `find_symbol` lists at most 50 definitions, `read_symbol` shows 3 of 120
  lines each; asked several names at once, both take at most 8 and stop
  past 600 lines together, at a name's end, naming the rest; `review` 100 definitions and 5 files of uses for each; `uses` follows 5 definitions of a name, lists the rest, and shows 5 files and 5 lines of each file for uses and 8 callers and tests reached.
- Every answer, over MCP and on the command line, has each line cut at
  400 characters (`… N more`) and the whole cut at 64 KiB on a line's end
  (`… N more lines past 65536 bytes`), so a minified file or a generated
  name cannot flood a context.
- `review` sees what a change adds or rewrites, not what it removes: the
  callers of a deleted function are for the build to find.
- `review` measures a type's `impl` blocks at the top of a file, not
  inside an inline `mod`, and a tuple struct's fields are not counted.
- `review` tells a TypeScript dependency by its type's name: a parameter
  typed with an interface (`Options`) is counted as a dep, one typed with
  a union (`Api | null`), a primitive or nothing is not, and a field set
  in the constructor's body (`this.api = inject(Api)`) is not counted at
  all. A JavaScript class's fields are not counted.
- `review --strict` and `review_diff` use the built-in limits (15 methods,
  10 fields, 6 deps); a repository cannot set its own yet.
- `stats --config-dir` takes a transcript by when it was last written and
  counts its entries by their own `timestamp`; an entry without one goes
  with the entry before it, and the time of an entry is trusted as Claude
  Code wrote it.
- A file over 1 MiB is listed as `large` and never read: no outline, no
  line count, no chunks for search; a changed one is still hashed for its
  blob id, a chunk at a time. A known file that cannot be read now
  (replaced by a symlink or a FIFO, or mode 000) is listed as `unreadable`
  and left out of the diff a review reads. `find_symbol`, `read_symbol`
  and `review` end with a line naming either kind (`not read: 2 over 1 MiB
  (a.js, b.js); 1 unreadable (bad.ts)`).
- A file with a syntax error (an edit half done, conflict markers) is
  outlined only as far as the parser could read it: `file` and `map` say
  `parse errors: outline may be incomplete`, `find` and `read` name it
  (`not read: 1 past a parse error (broken.ts)`) when they found nothing,
  and the read hook lets a whole read of it run.
- Class fields, nested functions and CommonJS `module.exports` are not
  outlined (fields are only counted); nor are Markdown's underlined
  (setext) headings or a numbered item that fits on one line, nor Rust's
  struct fields (counted too), enum variants,
  items a macro expands to or the items of an `extern` block.
- Search and `similar` tell a test by its path: a Rust `mod tests` inside a
  file is ranked as code.
