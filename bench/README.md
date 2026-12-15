# The replay bench (#14)

Does codeglance make a coding agent cheaper or better at a real task? The
bench answers by pairs: the same task, run headless by Claude Code twice,
once with codeglance (its MCP server, its hooks, the `codeglance` program
on PATH) and once without, everything else the same. The tasks are real
commits of public repositories, replayed from their parent.

Python 3.11+ (stdlib only), git, and the toolchains of the repositories
in use (cargo, node with npm and pnpm, python3.13). Nothing here is part of
the crate.

## The set

- `repos.toml`: six repositories, each pinned: **large** (ripgrep, hono:
  well parsed, over 30k lines, files over 500), **small** (tenacity, uuid),
  **awkward** (datasette, Python with Jinja templates and JavaScript;
  express, untyped JavaScript). Each names its test command, the commands
  that fetch its dependencies once, and the regex of its test files.
- `tasks.toml`: 30 tasks, 5 a repository: 10 bug fixes, 8 contract
  changes, 6 features made by analogy, 6 "anti-codeglance" tasks (a test,
  a version bump, a one-line edit where looking code up buys nothing). By
  the reference diff, without lock files and changelogs: 15 S (5-30 lines),
  10 M (30-100), 5 L (100-250). The prompt is the commit message, issue
  numbers and trailers taken out, rewritten by hand where it said too
  little. `bench.py tasks --check` holds the quotas.

## Running

```sh
cd bench
python3 bench.py setup tenacity ripgrep           # clone at the pin, fetch the deps (network on)
python3 bench.py leaks                            # every task's copy holds no ref or object of its answer
python3 bench.py check ten-ordinal                # the tests: red at the parent, green at the commit
python3 bench.py run ten-ordinal off --run-id trial --model sonnet
python3 bench.py run ten-ordinal on  --run-id trial --model sonnet
python3 bench.py score ~/work/replay-bench-runs/trial/ten-ordinal-*
python3 bench.py report ~/work/replay-bench-runs/trial
python3 bench.py batch --run-id full --model sonnet   # every task, both arms, one run at a time
python3 -m unittest discover -s tests -t .        # the harness's own tests
```

The clones go to `~/work/codeglance-bench-repos` (`CGBENCH_REPOS`), the
runs to `~/work/replay-bench-runs/<run-id>/<task>-<arm>/`: `stream.jsonl`
(the run), `session/` (Claude Code's transcript, subagents included),
`settings.json` and `mcp.json` (what the arm got), `index.log`,
`meta.json`, then `agent.diff` and `score.json` from `score`. The
on arm's binary is `../target/release/codeglance` (`--binary`); build it
with `cargo build --release` first.

`batch` runs every task (or the ones named) in both arms, in an order
shuffled per task (`--seed`, written to `order.json`), scores each run at
once and deletes its copy. A run whose isolation check finds a problem is
set aside (`<run>.rejected1`) and run once more; the second result stands.
A batch stopped half way resumes: runs with a `score.json` are skipped.

`setup` installs, for a repository with `task_setup`, each task's own
dependencies in `.deps/<repo>/tasks/<task>` (a checkout of the parent at
which its lockfile is installed), and the copy links them through
`{task}`: the pinned clone's dependencies do not build a 2024 commit.
Tasks whose tests also pass at the parent carry `tests_discriminate = false`
in `tasks.toml`; the report marks them `*` and counts only the others in
"tests passed". Run one task at a time: each is a
whole agent session, and the tests of the large repositories build the
project.

## What a run is

1. **A fresh copy** at `ws/<random>/<repo>`: a new repository that fetched
   only the parent commit from the clone, so no tag, branch or object of
   the answer exists in it (`assert_no_leak` checks HEAD, every ref and
   the answer's commit). Dependencies are links to `.deps`, kept out of
   git. The path names neither the arm nor the task.
2. **The arm's configuration**, from `cgbench/arms.py`:
   `--setting-sources ""` (no user, project or local settings, so none of
   the user's hooks, plugins, permissions or CLAUDE.md), `--settings` with
   the sandbox (network off, writes only inside the copy, no unsandboxed
   escape), the same allow list for both arms, Read denied on `~/.claude`
   and `~/.claude.json`, `--strict-mcp-config` with an empty server list
   (off) or codeglance alone (on), `--disable-slash-commands`, web tools
   disallowed, `--permission-mode acceptEdits --permission-prompts none`,
   `--max-turns`, `--max-budget-usd` and a wall-clock timeout that kills the
   process group. The on arm adds the hooks exactly as `docs/setup.md`
   installs them (a test holds the two equal) and a PATH folder holding
   only the codeglance under test; both arms' PATH lacks the installed
   codeglance and envai. The child gets a fresh environment (HOME, USER,
   LOGNAME, TMPDIR, LANG, PATH), not the caller's. The on arm's copy is
   indexed before the run, so the run does not pay for the index.
3. **Isolation from the transcript**: `score` refuses to trust the setup
   and checks the run's own `init` event and hooks. Both arms: the sandbox
   on, no skills, commands, plugins beyond the built-in ones or web tools.
   Off: no codeglance tool, no MCP server, no hook ran, the word
   "codeglance" nowhere in the results or the agent's text. On: the server
   connected, its tools offered, SessionStart and PreToolUse hooks ran.
   Any problem is listed in `score.json` and the report.

## What it measures

Per run, from the main thread (a subagent's reads are counted apart):

- **read tokens before the first edit**: the results of reading calls
  (Read, Grep, Glob, codeglance's lookups, `cat`/`sed -n`/`grep`/`git log`
  in Bash) before the first Edit, Write or file-writing Bash, at four
  characters a token, the same estimate in both arms;
- **turns before the first edit** (assistant messages);
- **re-reads**: a read whose lines were all read before (Read ranges,
  `cat`, `sed -n 'A,Bp'`, `head`, `tail -n +K`, through `cd`);
- **tests**: the task's test command after the reference commit's test
  files are copied over the agent's result;
- **closeness to the reference**: changed-line precision, recall and F1,
  and the files' Jaccard index, test files left out;
- **cost**, as `claude -p` reports it: `total_cost_usd`, the usage tokens,
  turns and duration;
- **spirals**, passive counters only (`cgbench/spirals.py`): repeats (2 of
  5 steps a near-identical search or a re-read), dead ends (3 of 5
  searches empty or refused) and drift (5 steps without following an
  import or running a check).

`report` prints every run and, for each measure, the median of both arms
and the median on/off ratio with a 95% bootstrap interval of the log
ratios, tasks resampled (seed 14, 10,000 resamples).

## Known limits

- **Rust's inline tests cannot be overlaid**: ripgrep's tests live in the
  files the agent edits, so only `tests/` comes from the reference; there a
  green run says the build and the old tests pass, not that the bug is
  fixed (`check` shows `parent_passes: true` for such a task).
- **Tokens are estimated** from result characters; Claude Code reports
  usage per turn, not per tool result. Hook output that reaches the model
  is counted apart (`hook_output_tokens`).
- **Following an import** is approximated: a step follows when a name it
  went to appears in the previous result.
- **Transcripts persist** under `~/.claude/projects/<copy path>`: the
  codeglance hook reads `transcript_path`, so the session cannot be kept
  in memory only. `run` copies them into the run's folder.
- **The clones' folder name** (`codeglance-bench-repos`) is visible to
  both arms through the dependency links; the isolation check ignores that
  path and only that path.
- **Skills are off in both arms** (no setting source), so a skill that
  names codeglance is not measured.
- **Express's mocha keeps the process alive** after the suite (open
  handles), so its test command passes `--exit`.
- **Focused test commands**: express and datasette run the files the
  commit's tests touch, not the whole suite. ds-chip-links has none: its
  own test files error at the commit, so it is judged by its diff alone.
