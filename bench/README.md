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
- `tasks_search.toml` (`--set search`, v2): 24 tasks from the large
  repositories (ripgrep, hono, datasette) where the agent has to find the
  code first: 8 bugs whose cause is two or more calls from the symptom, 8
  contract changes (5+ hunks of the reference in 2+ non-test files), 4
  features by analogy, 4 navigation questions (`type = "nav"`, no edit,
  `commit = parent`, a `key` of files and functions the answer must
  name). Prompts are symptoms or user-level requests written by hand, and
  `tasks --set search --check` lints each against its reference
  (`cgbench/lint.py`): no compound identifier, no function, type or module
  the diff defines (a single word only in its own case), no file name and
  no backtick. A word the tests need (a JSON key, an option's name) is
  allowed per task in `lint_allow`, where a reviewer sees it. 16 or more
  of the 20 edit tasks must have tests that tell.
- A private set (`--set layerflow`): its `repos.toml` and
  `tasks_layerflow.toml` live in `~/work/codeglance-bench-private`
  (`CGBENCH_PRIVATE`), never in this repository; the harness reads them
  only when they exist. A private repository may name `strip`, files
  deleted from every per-run copy (its own agent instructions, hooks and
  MCP config), marked skip-worktree so neither `git status` nor the scored
  diff shows them. A set with no test command is scored by its diff, the
  first relevant file and, for questions, the key.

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
python3 bench.py batch --run-id full --models sonnet   # every task, both arms, one run at a time
python3 bench.py batch --set search --run-id v2 --models sonnet,haiku   # both arms on each model
python3 -m unittest discover -s tests -t .        # the harness's own tests
```

The clones go to `~/work/codeglance-bench-repos` (`CGBENCH_REPOS`), the
runs to `~/work/replay-bench-runs/<run-id>/<task>-<model>-<arm>/` (the
first v1 batch, before models, used `<task>-<arm>`): `stream.jsonl`
(the run), `session/` (Claude Code's transcript, subagents included),
`settings.json` and `mcp.json` (what the arm got), `index.log`,
`meta.json`, then `agent.diff` and `score.json` from `score`. The
on arm's binary is `../target/release/codeglance` (`--binary`); build it
with `cargo build --release` first.

Every command takes `--set v1|search|layerflow` (v1 by default). The
per-run budget follows the model (`--budget` overrides): $5 for Sonnet, $2
for Haiku; a model without one needs `--budget`.

`batch` runs every task (or the ones named) in both arms on each model of
`--models`, in an order shuffled per task and model (`--seed`, written to `order.json`), scores each run at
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
- **read tokens, whole run**, and the **turns to the first relevant
  file**, the calls and read tokens before it: relevant means a non-test
  file of the reference (a question: a file of its key), opened by a Read
  or shell read of it, or a codeglance read whose result shows its path;
  empty when the run never opened one;
- **questions**: whether the answer names each file and function of the
  key (`cgbench/navscore.py`: a file by its path or its name, a function
  as a whole word);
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
ratios, tasks resampled (seed 14, 10,000 resamples), overall and by model,
repository kind and task type; on and off are paired within a model.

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
- **An on-arm hook codeglance does not install** fails the isolation
  check, as any hook does in the off arm.
- **A dependency layout per lockfile**: hono's older commits use bun or
  yarn lockfiles, which the bench cannot install (`pnpm install
  --frozen-lockfile`), so the search set takes hono's tasks from after its
  move to pnpm.
- **Skills are off in both arms** (no setting source), so a skill that
  names codeglance is not measured.
- **A stripped file's name stays in git's index** (skip-worktree hides it
  from status and the diff, not from `git ls-files`): the agent can see
  that a CLAUDE.md existed, never what it said.
- **A run that leaves a background task running** (a test suite started
  with run_in_background) wakes when the task ends and reports again,
  and `claude -p` stays up until the timeout. Cost is a running total.
  Turns, time and tokens are summed over the reports, and a run killed
  at the timeout is marked `timeout` in the report.
- **ripgrep's old integration tests look for `rg` beside the test binary**,
  which cargo 1.100 no longer puts there (its build-dir layout): the search
  set's test commands build first and link `target/debug/rg` into place.
  An agent running those tests itself, in either arm, sees them fail.
- **Express's mocha keeps the process alive** after the suite (open
  handles), so its test command passes `--exit`.
- **Focused test commands**: express and datasette run the files the
  commit's tests touch, not the whole suite. ds-chip-links has none: its
  own test files error at the commit, so it is judged by its diff alone.

## Local search latency

From the Codeglance repository root, with the local model installed, run

```sh
cargo build --release --locked
target/release/codeglance index
python3 bench/context_probe.py --binary target/release/codeglance --questions eval/questions.jsonl --corpus codeglance --cold 20
```

Each of the first 20 matching questions starts a fresh MCP process. The OS and
on-disk caches persist. The cold p50 and p95 include server startup and one
query. Startup alone ends after tool discovery. Both percentiles use the
nearest rank among successful calls. Check failures, partial indexes and
the number of cases before comparing runs. Two consecutive timeouts stop
replay. Omit `--cold 20` to reuse one server and measure warm latency.
`--details FILE` creates a private file with result paths and case numbers.
The report omits prompt text.

## Prompt context replay

With an indexed checkout, run the actual opt-in hook in a fresh process
per task. The benchmark sets `CODEGLANCE_AUTO_CONTEXT=1` and
`CODEGLANCE_CONTEXT_REPLAY=1` in that child only, bypassing the session
fingerprint. No agent, remote model or network service is required.

```sh
python3 bench/context_probe.py --binary target/release/codeglance --hook --questions eval/questions.jsonl --corpus codeglance
python3 bench/context_probe.py --binary target/release/codeglance --hook --commits 100
```

The first command uses reference files from the evaluation set. The second
uses subjects from the latest 100 non-merge commits with the source paths
they touched, skipping changes with no recognized source path. It searches
the current checkout. This is a proxy for historical work, and the subject
may already name the implementation. For local first-turn replays use
`--sessions DIR` with an authorized Claude project directory. Only explicit
source file tools and recognized shell reads are counted as reference paths.
Shell commands in the transcript are parsed as data and never executed.

Compare hits with answers for precision against reference files and answers
with cases for coverage. A file match does not establish relevance. Hook
latencies include silent calls. Silence can come from the input filter, the
index, the model, a timeout or low scores. The benchmark counts process and
protocol failures separately from silence. Empty selections exit nonzero.

### Local release build baseline

The initial hook replay used the working tree based on Codeglance
`d3f7577` and the envai checkout at `0bdd470`. Both had local indexes.

| Input | Cases | Answers | Top-three file hits | Silent |
| --- | ---: | ---: | ---: | ---: |
| Codeglance evaluation questions | 20 | 13 | 11 | 7 |
| Codeglance commit subjects | 69 | 28 | 27 | 41 |
| envai commit subjects | 53 | 10 | 8 | 43 |

All answers arrived within 300 ms. The commit rows each start from 100
non-merge commits. Only one recorded first turn qualified across both
projects, and the hook stayed silent. This sample is too small to measure
agent adoption or justify enabling the feature by default.

## Offline token comparison for symbol reads

Run from the Codeglance checkout with Node, ripgrep and a built binary.
This benchmark starts no agents. Install the tokenizer in a local build
directory if needed.

```sh
npm install --prefix target/token-check --ignore-scripts --no-audit --no-fund js-tiktoken@1.0.21
NODE_PATH="$PWD/target/token-check/node_modules" node bench/token_pairs.cjs target/debug/codeglance
```

Each of ten tasks asks for one complete Rust function and its location.
The script checks every returned source line and number against the
checkout, then counts each stdout separately with o200k_base. A missing
or ambiguous definition or a truncated body fails the benchmark.
The same names and source tree are used in all four runs.

| Tool output | Tokens in the local run |
|---|---:|
| Codeglance read | 1,249 |
| rg with 30 lines after the match | 5,183 |
| rg with the exact length and repeated paths | 1,771 |
| rg with the exact length and a single path heading | 1,249 |

The exact-length comparisons give ripgrep the correct range in advance
from the verified Codeglance result. They isolate formatting overhead.
The fixed window illustrates the cost of extra context. These numbers
measure tool output only. They exclude prompts, billed agent usage,
reasoning, retries, editing and test execution.
