# Changelog

## 0.15.2 - 2026-12-22

### Fixed

- **"Depends on" of a search with context** lists a method written in an
  `impl` away from its type (another file than the `struct`), and a Rust
  type whose `impl` stands in the same file as it: the two were taken for
  two symbols of one name, and neither was shown.
- **The order of a search's first hits**: the hint that a hit calls the
  leader sees a method called on a value, in such an `impl` too.

## 0.15.1 - 2026-12-22

### Fixed

- **`uses` finds a method called on a value** (`cart.total()`) in another
  file, in every language. It answered `nowhere else` for such a method;
  `--impact`, which starts from the same uses, missed its callers and tests.
- **A Rust method in an `impl` away from its type** counts as imported
  where the type is, so `review --completeness` and `--impact` link its
  callers and tests.
- **A call on a value in a file that imports the module** and never names
  the type is listed as `used by name` instead of being left out.
- **`pub mod cart;` is no longer taken for a `pub use`:** a file that only
  names `crate` was counted as importing every public module of the root.
- **Searches started at once by a newly installed codeglance** all failed
  with a Core ML error about `functionName` until one ran alone. Processes
  now load the model in turns, by a lock file beside it.

## 0.15.0 - 2026-12-21

### Added

- **`search --task`** (MCP: `search_code` with `task: true`) adds to the
  search context short excerpts of the first direct test, one related type
  and up to two helpers, within 2,000 source characters.
- **Architecture map:** `map DIR --architecture` (MCP: `map_project` with
  `architecture: true`) groups files by directory with a likely entry file,
  representative exports and the directories each one uses. The MCP server
  updates it incrementally between requests.
- **Session history:** `map_project` with `session: true` lists recent reads
  and the worktree's changes, and can record a short `decision` note. It is
  kept in memory for the connection only.
- **Check after an edit:** `review --diff HEAD --completeness` (MCP:
  `review_diff` with `completeness: true`) lists unchanged callers,
  implementations of changed contracts and tests that were not touched.
  Indirect tests follow the same evidence-backed callers as `--impact`.
- **Background indexing in MCP:** after a code search the server picks up
  edited files every three seconds. `CODEGLANCE_BACKGROUND_INDEX=0` turns
  it off.

### Changed

- **MCP remembers code it already returned** for ten minutes per repository
  and connection: `read_symbol` and search context answer `Unchanged`
  without `seen`. Pass `seen: []` to get the source again.
- **Search context goes deeper:** it follows up to two dependencies a level
  further (`Via`), names implementations and subclasses of a type it
  depends on, the nearby project config and a test that matches by file
  name. Long declarations show the lines that match the query.
- **Better ranking for descriptions:** up to 64 candidates are weighed by
  behavioral signals (a conditional throw, a branch, a call), a declaration
  whose name matches the question moves ahead of a helper it uses, and
  programming synonyms and acronyms such as JWT count as matches.

## 0.14.0 - 2026-12-21

### Added

- **Impact before an edit:** `codeglance uses NAME --impact` (MCP:
  `find_uses` with `impact: true`) lists the files, callers and tests a
  change to a definition can reach, with the shortest path to each test and
  the definitions no test reaches. It needs no diff and no model.
  `review --diff --impact` (MCP: `review_diff` with `impact: true`) ranks the
  tests a diff touches. No test is run.
- **Callers up to five levels:** `--depth` for `uses`, `review` and search
  context now takes 1 to 5. Class and interface names follow explicit
  `extends`, `implements`, Python base classes and Rust `impl Trait for Type`.
- **`search --context`** (MCP: `search_code` with `context: true`) returns
  the top match with its code, its dependencies, uses and tests in one call.
- **Reuse code already seen:** `read --reuse` and search context return an
  Implementation ID; pass it back with `--seen ID` (MCP: `seen`) and an
  unchanged declaration is not sent again. Codeglance stores no read history.
- `stats --adoption` counts what an agent did right after a semantic search
  (`search_followups`).
- `eval --audit` inspects the first 20 hits and compares header reranking
  offline. `CODEGLANCE_LINKED_CONTEXT=1` optionally adds a directly called
  helper to the prompt context.

### Changed

- **Better ranking:** an exact declaration name gets a strong bonus, long
  descriptions lean on meaning over words, asking for tests favours test
  files, a description that names a kind of declaration favours that kind,
  and close results are reranked by the operation the query asks for. On
  the pinned corpora first-place answers rose from 57 to 73 of 120, and from
  17 to 22 of 30 for queries that name the code.
- **Faster reindexing after an edit:** unchanged chunks of a changed file
  reuse their vectors; only edited chunks are embedded again.
- **Agents search in English and reply in the user's language:** the tool
  guides, the skill and `instructions` say so. The prompt-context hook skips
  prompts it cannot match in English.

## 0.13.0 - 2026-12-20

### Added

- **`--compact` for `file`, `uses`, `review` and `stats`** prints the same
  facts in fewer words, for an agent that pays for every token: the paths,
  line ranges, names, warnings and exit codes stay. Without it the output is
  as before, and so are the MCP tools' answers, `stats --json` and
  `stats --adoption`. `docs/tools.md` explains the short labels.

## 0.12.0 - 2026-12-20

### Added

- **`codeglance stats --adoption`** reports, as JSON, what the lookups were
  for: definitions, implementations, uses, outlines, searches and the board,
  and how many greps plainly asked for a definition. With `--json` it is added
  to the full report.
- **`codeglance doctor --probe-search`** says whether `serve` offers
  `search_code` here and runs one query on the local model.
- **`codeglance instructions --agent claude|codex|agy`** prints a one-line
  guide to looking code up, for an agent's instructions. It edits nothing.
- **Optional prompt context, off by default.** With
  `CODEGLANCE_AUTO_CONTEXT=1` the `UserPromptSubmit` hook adds up to three
  likely code locations for a task about code, within 300 ms and 480 bytes,
  from an index already built. `codeglance context` previews it on a task given
  on stdin. The prompt stays on this machine and is not stored.

### Changed

- **The server starts faster in a large cache:** a checkout's cache is scanned
  for old entries once a day, not at every start.
- **Started outside a repository, the server says how to go on** with the CLI
  and `--repo`, and no longer asks the client to load its lookup tools at once.
- `stats` names every command of the CLI. `uses`, `board`, `claim` and others
  were counted as `cli ?`.
- **The skill covers what the commands do today:** a refused large diff,
  several files read together and a refused commit, `similar <path>`, a claim
  of one definition, `CODEGLANCE_AS`, `hook install-git` as the user's to
  decide, the limit of 8 names and exit status 1, and calls ready to run in a
  subagent's brief.

### Fixed

- `scripts/build-binaries.sh` keeps the builder's home folder out of the
  program: source paths are remapped, as in envai's release build. The
  0.11.2 binary on the release page was rebuilt this way.

## 0.11.2 - 2026-12-17

### Fixed

- **A board entry a Codex session makes from the command line carries its
  session.** `codeglance claim`, `note`, `release` and `board` run by Codex
  wrote no session, so `envai` took a Codex session's own claims for
  someone else's. They now take Codex's `CODEX_THREAD_ID` (a plain id only)
  and the board shows `· session <8 chars>` as for Claude Code; under both
  Codex and Claude Code (`CLAUDECODE` set) none is written rather than the
  wrong one.

## 0.11.1 - 2026-12-16

- **A claim's answer says when silence ends it.** It said "for 120 min" while
  the board showed "90 min left"; for a session served by a process it now
  adds that the claim also ends when the session is silent for 90 min.
- **A claim over several boards of a folder is all or none.** When a later
  board could not be written, the claims already written on the earlier ones
  are released again and the error is returned.
- **A claim notice is never displaced by the outside-reach hint**, and a hint
  that was not shown is not counted.
- **The outside-reach hint's count is kept under the board's lock**, so two
  hooks at once lose none; a repository path with a space or a quote is
  quoted in the suggested `--repo`, and a repository reached through a link
  is named by the path the command used, not by its target.
- **`board` in a folder of repositories shows the claims inside each
  repository**, named from the folder (`one/src/m.rs`), and so does the news
  the hooks bring. Only repositories that already have a board are read, at
  most 16; a single repository is unchanged.
- **A server of 0.10 still running is not lapsed by 0.11.** Only a mark that
  says it is touched at each call (written by 0.11 and after) lets a claim
  lapse 90 min after its holder's last sign of life; older marks keep their
  claim's own time and the process's life.

## 0.11.0 - 2026-12-16

- **A hint for long-file reads and definition greps in another repository** (#25).
  The guards stay silent outside the session's reach, so an agent working in a
  sibling repository read it with `cat` and `grep` and never met codeglance.
  Now a whole read of a long source file (the guard's own thresholds) or a grep
  for one definition in a git repository outside the reach runs as asked with
  one line of context naming `codeglance file <path> --repo <repo>` or
  `codeglance find <name> --repo <repo>`. Nothing is read, outlined or answered
  from that repository, a file outside git or a short one gets none, and a line
  is given at once and then once in ten calls about a repository. `stats`
  counts them as `hinted outside reach` (and `hinted_outside_reach` in the
  JSON). Claude Code and Codex; Antigravity's hook only refuses.
- **In a folder of repositories a path says the repository** (#23). `map_file`'s
  `path`, the `target` of `map_project`, `find_symbol`, `read_symbol`,
  `search_code` and `dead_code`, and `review_diff`'s new `path` take a path
  absolute or from the folder (`smip-backend/src/x.ts`), so `repo` is no longer
  needed there. A path is held to the rule `repo` is, on its real path: outside
  the folder, with `..`, or leading out through a link is refused, and a `repo`
  that names another repository than an absolute path leads into is an error,
  not a silent pick. `review_diff` (now with `repo` too) and `find_uses` read
  one repository: asked of a folder with neither, they answer with the
  repositories there are (`...; here: smip-backend, spikerz-vault`). A served
  single repository is unchanged.
- **Claims across a folder of repositories, and a silent session's claims
  lapse** (#24). From a folder of repositories `claim` writes each file on
  the board of its own repository, and `release` with no files releases the
  seat's claims at every repository under the folder and says where
  (`one: Released all your claims.`); named files go to their repositories.
  For clients without a `SessionEnd` hook (Antigravity), a claim of a running
  server now ends 90 minutes after the server was last called or wrote on the
  board, when that is sooner than its minutes: every call notes itself on the
  session's mark (at most once a minute), and readers, the hooks and the
  commit guard all see the claim as ended. Nothing new is written to the
  board; Claude Code's `SessionEnd` release is unchanged.

## 0.10.1 - 2026-12-16

- **`scripts/coreml/convert.py` keeps a dotted model name whole** (#22). The
  description beside a converted model drops only `.mlpackage`, so
  `qwen3-0.6b` gets `qwen3-0.6b.json`, the rule 0.10.0 gave codeglance itself.
- **A lookup that fails among several names exits 1** (#22), an error, rather
  than 4, which means nothing was found.
- **GitHub is codeglance's public home.** crates.io, the Homebrew formula and
  its README link point there; releases and their binaries stay on GitLab.

## 0.10.0 - 2026-12-16

- **A model description is read only from a regular file, and a dotted
  package name finds its own.** `<name>.json` beside the model is read
  through the same regular-file check as the tools' inputs, at most 64 KB:
  a FIFO there no longer hangs `serve`, `search` and `doctor`, and a link
  to `/dev/zero` no longer fills memory; either is refused in a line. A
  package named without `.mlpackage` keeps the dots of its name:
  `qwen3-0.6b` reads `qwen3-0.6b.json`, not `qwen3-0.json`.
- **The crate leaves out what it does not build with.** `bench/`,
  `scripts/` and `eval/README.md` are no longer packaged; the evaluation
  sets stay, as a test loads them.
- **Another embedding model can be tried without a rebuild** (#17).
  `scripts/coreml` converts Qwen3-Embedding-0.6B and
  papr-embed-code-1-0.6b besides CodeRankEmbed (`--model <name>`, a
  loader per model, the pins in `models.py`) and writes `<name>.json`
  beside the package: the id its vectors are cached under, their length
  and the words put before a question. codeglance reads it, so `--model`
  runs such a package; a package without one is CodeRankEmbed, as the one
  `codeglance model` installs, and one that cannot be read is refused,
  never taken for CodeRankEmbed. Measured on the evaluation set, neither
  replaces CodeRankEmbed: far better in Python (75% first against
  50-55%), worse in Rust and TypeScript, worse over all on both arms, at
  four times the size and three times the indexing time
  (eval/README.md). The default model does not change.
- **A class is found by what its body says** (#16). `search_code` embeds
  a class as all its lines (cut at 4 KB like any chunk) beside one chunk
  per method, instead of its header alone: `class Proxy:` or `export
  class $ZodAsyncError extends Error {` gave a question describing the
  type nothing to match, and a header of three lines or fewer ranked
  lower too. Both now come in the ten (9th and 1st; neither did before).
  An `impl` block or a module keeps its header. `codeglance similar`
  counts a change for a class only on its own lines, so a change to a
  method still probes the method alone. Vectors are cut anew
  (`CHUNKER_VERSION` 3): the first search or `codeglance index` after the
  update embeds the repository again; chunk count and vector size do not
  change. Evaluation: `tune` 47% first, 78% in the ten, MRR 0.59 (was
  42%, 77%, 0.55); `held` 48%, 88%, 0.61 (47%, 85%, 0.59), but Python
  loses one first place on `held` (55% to 50%) and two of ten on the
  identifier questions (90% to 70%). eval/README.md has both tables.

- **A paired replay bench, `bench/`** (#14). The same coding task runs
  headless (`claude -p`) with codeglance on and off: 30 tasks replayed
  from commits of six public repositories (two large, two small, two
  awkward), each in a fresh copy at the commit's parent with no ref or
  object of the answer, in Claude Code's sandbox, neither arm loading the
  user's settings, hooks or CLAUDE.md. It measures what reading tools
  brought in before the first edit, the turns to it, re-reads, the tests
  with the reference's test files over the result, closeness to the
  reference diff and passive "spiral" counts, and reports medians with a
  bootstrap interval. Not part of the crate. A v2 "search" set (24 tasks
  from the large repositories: symptom prompts linted against the
  reference, navigation questions scored by a key, the turns and read
  tokens to the first relevant file), a private set read from outside the
  repository, and Sonnet and Haiku arms with a budget each. The first
  full run (v1, 60 runs, Sonnet) found no effect on those small tasks:
  `bench/results/2026-12-15.md`.
- **`names`, an array, in `read_symbol`, `find_symbol` and `find_uses`** (#13).
  The schema now shows `names: ["parseConfig", "Cart.add"]` (array of
  strings, at most 8 a call, echoed as before), so a model reading it makes
  one call instead of three or a grep for `A\|B\|C`. `name` is still taken,
  a string (possibly space-joined) or a list; giving both is refused in a
  line, and so is an empty `names`. Neither is `required` in the schema (a
  top-level `anyOf` is refused by some clients). The server instructions,
  the read guard's refusal, the subagent orientation, the CLI help and the
  docs say the plural form.
- **`search_code` ranks closer to the meaning** (#12). The file's words
  count half as much (`WEIGHTS`: chunk 0.5, file 1, was 1 and 2), and a
  chunk of three lines or fewer loses 1 instead of 2. At the old weights
  every chunk of the file that shares the most words with a question
  gained two standard deviations of the cosine and filled the top ten over
  the answer, and the constants and types a question asked for sank
  below longer code. Tuned on the `tune` half of the evaluation set only:
  on the `held` half the answer comes first for 47% of the questions (was
  42%; the cosine alone 45%) and in the ten for 85% (82%; 83%), MRR 0.59
  (0.53; 0.56), at or above the cosine in every language for first place
  and MRR. `eval/identifier_questions.jsonl` adds 30 questions that name
  the code, asked with `codeglance eval --questions
  identifier_questions.jsonl`: 63% first and 93% in the ten (was 67% and
  83%). eval/README.md has the analysis and both tables.

- **`stats` names why the prompt's prefix changed** (#11). Each `changed`
  rebuild gets a cause from what Claude Code wrote before it:
  `model_switch`, `prompt_rebuilt` (a new prompt snapshot), `tools_loaded`
  (a tool search loaded deferred tools), `server_dropped` (the server lost
  the prefix while the client changed nothing) or `unknown`. The text
  report lists them, `changed 2: #24 tools_loaded, #197 model_switch`, and
  `--json` carries `changed_causes` beside `changed_at` and
  `rebuilds_changed_by_cause` in total and by session, `null` for Codex.
  Three miscounts fixed with it: a big write that read everything cached
  (a long tool answer in a subagent) is no rebuild; a line whose usage
  records no prompt (Claude Code's placeholder, or a response written
  after a compaction for a request made before it) no longer moves the
  clock nor spends the compaction, so the rebuild after it is
  `compacted`, not `changed`. Over a week of both profiles, the 7
  `changed` were 5 rebuilds (4 `tools_loaded`, the first load of
  claude-in-chrome's tools; 1 `model_switch`) and 2 subagents' growth.
  The test that the MCP tool list is byte-identical across restarts now
  holds the server's instructions too.

- **A repeatable evaluation of `search_code`** (#3). `eval/` holds 120
  plain-language questions about four public repositories pinned by commit
  (codeglance and ripgrep in Rust, httpx in Python, zod in TypeScript),
  half of them held out, and `eval/README.md` how to clone them. The hidden
  `codeglance eval --corpora <dir> --cache <dir> [--split tune|held|all]
  [--json]` refuses a corpus off its commit or changed, indexes each into
  a cache folder of its own, puts every question to the search
  `search_code` runs under the whole formula and under the cosine alone
  (`COSINE_ALONE`, a weight for the demotions added to `Weights`), and
  reports first place, in the ten and MRR per corpus, language and split.
  First result, 2026-12-15: the formula 40% first and 78% in the ten, the
  cosine alone 46% and 81%; the table is in `eval/README.md`.

- **`WHY:`, `NOTE:` and `SAFETY:` comments in the outline** (#9). `map_file`
  and `codeglance file` list them under the definition they stand in (at
  file level outside any), as `SAFETY L31: the buffer was checked above`:
  the line and the first line of the text, cut at 100 characters, so the
  decision is seen before the edit. Read from the comment nodes of the
  tree already parsed, in every language outlined and in the script blocks
  of Vue, Svelte and Astro; only a capital marker and a colon at the start
  of a comment's text count, never one in a string or in the middle of a
  comment. Outlines are read again once (`OUTLINER_VERSION` is raised to
  8; the cache format is the same, an entry without notes still reads).
- **`codeglance uses <name>` and the `find_uses` tool** (#9). Who uses a
  definition, asked of any name: its definitions, where each is used, the
  tests that name it and, with `--depth N` (1 to 3, default 1; `depth` in
  the tool), its callers up to N levels and the tests reached through them.
  It is the pass `review` makes of each definition a change adds, taken
  out so both call it, not a second one. Found by name, so the answer says
  a common name (`new`, `run`) gathers other types' calls too. Several
  names in one call as `read` takes them; a name with several definitions
  lists up to 5 with their own uses, the rest named; `Class.method` takes
  one. `find_uses` takes `repo` like the lookups and is deferred, read-only
  and named in the server's instructions.
- **Exit codes for scripts: `find`, `read` and `uses`** (#9). 0 when every
  name has one definition (a type's `impl` blocks count as one), 3 when a
  name has several (all are still printed), 4 when a name has none (the
  names that start with it are still listed). With several names the worst
  of them is the status, 3 before 4 before 0; a name past the 8 a call
  takes, or past the 600 lines, or whose lookup failed, counts as 4. 1
  stays an error and 2 a usage error. Before, `find` and `read` exited 0
  with "no definition of `X`" on stdout; a script that relied on that
  should read 4. The MCP tools are unchanged: their text is the same.

- **`stats` counts Codex sessions too** (#8). Beside Claude Code's, the
  project's Codex sessions are counted: the rollouts of `CODEX_HOME`, else
  `~/.codex`, whose session ran in the project's folder, named on a
  `codex:` line under the profile. A shell command is counted as a Bash
  one is (a grep, a read whole or by range, a codeglance command), an MCP
  tool by its server and tool; calls made from a code-mode script count
  as the calls they are, the script itself not. Each session's line names
  its agent (`claude`, `codex`), a line per agent comes before `all` when
  both are present, and `--json` carries `agent` per session and
  `by_agent`. What Codex does not record (subagents, cache writes,
  rebuilds) is left out of the text and `null` in the JSON, not zero.
  `--config-dir` takes a Codex directory (one holding `sessions/`) and
  says so; only the day folders of the `--days` window are opened, and of
  a project's rollouts only the first line until enough are found.

- **An orientation experiment at a subagent's start** (#6). Each subagent
  is drawn into an arm by a hash of its id: 70 in a hundred
  (`orientation`) start with five lines on how to look code up (several
  names in one `read_symbol` or `codeglance read`, `map_file` before a
  long file, grep for text and uses, the CLI with `--repo` for another
  repository) above the repository's shape they were given before; 30
  (`none`) start with nothing. The line naming each tool and the board is
  gone from the orientation. The arm is kept in the subagent's session
  folder (`orientation-arm`), and `stats` (and `stats --json`, under
  `orientation_arms`) compares the arms: subagents, codeglance's share of
  their lookups, the bytes their reads answered with, files read whole
  and turns, in all and a subagent. `CODEGLANCE_ORIENTATION=off` says and
  keeps nothing. The `SubagentStart` hook entry is unchanged.
- **The line after a grep for a definition is gone** (#6). Added in 0.8.1,
  it was given 31 times in a week and the next lookup of that name went
  through codeglance none of them (grep 8 times, the file read with `sed`
  or `cat` 9 times). The `PostToolUse` entry still brings the board's news
  and the outlines a session saw; the hook entries need no change. The
  `grep-hints` count older versions kept in a session's folder is removed
  when the folders are tidied.
- **Several names in one lookup** (#6). `codeglance read A B C` and
  `codeglance find A B`, and over MCP `read_symbol` and `find_symbol` with
  `name` holding several names separated by spaces or commas (a list of
  strings is taken too), answer every name in one reply, each as it would
  alone: the same 3 definitions of 120 lines a name, at most 8 names and
  600 lines together, the names left out named at the end. A name with no
  definition, or whose lookup failed, takes one line and the others still
  answer. One name answers exactly as before, so existing calls and
  permission rules are unchanged; the schema stays one string (`name`),
  and the descriptions say `Several names in one call`. In a week of
  transcripts half the definition greps of three subagents asked for 2-7
  names in one pattern, where the CLI took one name a call. Only a string
  is split: each CLI argument and each element of a list is one name
  whole, so `codeglance read 'Embedder for CoreMl'` and `names:
  ["Embedder for CoreMl"]` read a Rust `impl` block as 0.9.1 did, while
  `find Cart totals` (two arguments) is two names.
- **The hook claims a file before a session first edits it** (#7). On
  `PreToolUse` of `Edit`, `MultiEdit`, `Write` or `NotebookEdit` in Claude
  Code the file is claimed on the board under the session's own server,
  with its session (a subagent's edit as its session's), why being the
  session's title or else the branch from `.git/HEAD`, marked `on edit`;
  the request's words are never written. One write a file a session,
  renewed once less than half of its 120 minutes is left; `SessionEnd`
  releases them. The edit always goes ahead: when another session holds the
  file, the agent gets one line, who, how long ago and why. Only files of
  the session's repository; silent without the agent's own server at the
  board; off with `CODEGLANCE_CLAIM_ON_EDIT=off`. The hook entry now
  matches the edit tools and `SessionEnd` (docs/setup.md). The board's
  news after a tool call no longer tells a session of its own session's
  claims made under another name.
- **The read guard covers the pagers and `sed ''` too** (#2). A Bash call of
  nothing but `less FILE`, `more FILE`, `bat FILE` (with `-p`, `--plain`,
  `-P`, `--paging=never` or `-n`) or `sed '' FILE` prints the file whole, as
  `cat` does, and a long source file read so is refused with the answer a
  Read gets. Any other option (`bat -r 10:20`, `less -N`, `more +20`), a pipe
  (`cat f | wc -l`), a redirect, a short file or one that is not source runs
  as before. `stats` counts these reads as whole reads too.
- **A lost bet is not refused again** (#2). A refusal bets that the outline
  and a range will do; when the agent, refused a file, came back for a range
  of it and then asks for it whole all the same, that file's whole reads run
  from then on in that context, by Read and by Bash, also once the file
  changed (the outline it saw counted only while the file was unchanged).
  Kept as paths in `bet-refused` and `bet-lost` of the session's folder.
- **`stats --days N` counts only what was written in the window** (#10).
  A transcript is still picked by when its file was last written, but its
  entries are now counted by their own time: calls, answers, cost and
  rebuilds. A session started days before and resumed inside the window no
  longer brings its whole history; its line says where counting began,
  `493adb0c  2026-12-15 (counted from 12-12)`, and the JSON carries the same
  as `counted_from` per session. A session or subagent that wrote nothing in
  the window is left out, and a subagent last written before it is not
  opened. `--sessions N` counts whole sessions, as before.
- **`stats` reads the profile the agent in the folder gets** (#5):
  `--config-dir`, else `CLAUDE_CONFIG_DIR`, else the profile envai starts
  there (`envai status --json`, a second at most; envai missing, failing or
  slow is no answer), else `~/.claude`. In a work folder envai runs with
  `~/.claude-work`, `stats` used to count the personal profile's old
  sessions as this folder's. The first line names the profile and why
  (`profile: ~/.claude-work (from envai)`; on stderr with `--json`), and
  when it has no session of the folder and another `~/.claude*` profile
  has some, the error names that one with the options that read it.
  `--config-dir` now goes with `--sessions`: the project's latest sessions
  in that profile.

## 0.9.1 - 2026-12-13

- `codeglance agy-allow --board` adds the board's tools (`board`, `claim`,
  `note`, `release`) to the permission rules it prints. The server's
  instructions tell an agent to call `board` at a task's start, and the rules
  held only the tools that read, so an Antigravity started in the background
  stopped at that call with nobody to allow it. Without the option the rules
  are what they were: what one agent writes on the board another reads, so an
  agent nobody watches writes there only when the launcher's owner says so.

## 0.9.0 - 2026-12-13

- **A skill for the agent**, `skills/codeglance/SKILL.md`: the uses the
  tools' descriptions leave out - another repository through the CLI, a
  review with `similar` and `review`, the board, a refused read, `stats`
  after a subagent, `doctor`. `skills/README.md` tells an agent where
  Claude Code, Codex and Antigravity keep skills and how to install it.
- **`codeglance skill`** prints the skill the program was built with, for an
  agent's skills folder or for a program that installs it. It needs no
  repository and reads no file at run time.
- The skill says three more things about accepting work: measure a review
  from the ref the work left, not from `HEAD`; where `stats` finds a session
  that worked in another folder; and that accepting is `similar`, `review` and
  `stats`, each time.

## 0.8.2 - 2026-12-10

- **A call with wrong arguments is told what the tool takes.** rmcp
  answered `failed to deserialize parameters: missing field ...` and
  nothing else, and an agent that had never seen the schemas kept
  guessing. The message now stays first and a line follows, written from
  the listed schema: `review_diff takes: ref (required, string) - ...;
  depth (integer) - ...`.
- **`codeglance agy-allow [--server NAME]`** prints, as one JSON array,
  `mcp(NAME/tool)` for every tool that declares itself read-only (the
  board's writing tools are not in it), for Antigravity launcher scripts
  that had the list typed by hand. No repository is needed; a name outside
  `[A-Za-z0-9_-]` is refused.

## 0.8.1 - 2026-12-10

- **A grep in Bash for where a name is defined is told where it is.**
  Refusing such greps taught nothing; now, after one has run, the
  `PostToolUse` hook adds one line naming the definition's path, line and
  kind and the `read_symbol` call (or `codeglance read`) that prints only
  it. Only for a pattern that is a declaring keyword and a name, when the
  grep printed at most two files whose outlines define exactly that name
  once or twice, within the session's reach and not ignored by git; at
  most three times per context (`grep-hints` in the session's folder, a
  subagent counting apart). Replayed over a week of transcripts: 41 of
  13,051 greps in Bash, about 16,000 input-token equivalents.

## 0.8.0 - 2026-12-10

Measured on two days of agents' transcripts, the hook's refusals cost more
than they saved: each one is one more model response that reads the whole
context again, about 15,000 input-token equivalents, and most refused
reads were of files under 250 lines.

- **The read guard refuses only files over 400 lines** (`LONG_FILE_LINES`,
  was 150), whole or a range of 80% of them, and files read together only
  past 1,600 lines (`TOGETHER_LINES`, four times `LONG_FILE_LINES`, was
  600). A file up to 400 lines costs about what the refusal does.
- **The read guard judges a Bash call only when it does nothing but read
  and `cd`.** A long `cat`, `sed` or `head` among other commands (`ls apps
  && cat big.ts && git status`) runs, as a grep there did: refused, the
  agent had to send the rest again. A pipeline runs too, whatever side the
  read is on. A refused call that reads other files says to read those on
  their own; one that reads nothing else no longer says to run the rest.
- **The grep guard is gone.** A grep for where a name is defined runs:
  refused with the definitions as the answer, agents grepped the same name
  again at once in 31% of the cases it still refused, so it saved no
  tokens. The answer's machinery (`Tools::exact_definitions`, `Exact`,
  `find::Asked`, `OTHER_CODE_READ_FILES`/`_BYTES`, `Repo::hides_any`)
  went with it.
- **Reading a file again is no longer refused.** Most refused rereads were
  made again at once, each a response for nothing. The reread guard and
  its `reread-records` are gone; `outlined-files` keeps only the path,
  size and modification time (an older version's lines are dropped, and
  such a file is outlined once more).
- **Shorter tool text.** The tool and parameter descriptions are 42%
  shorter (5,086 to 2,965 characters) and the server's instructions 43%
  (1,707 to 965); names and schemas are unchanged, and `tools/list` is
  7,288 characters of JSON instead of 9,411. They ride in every request of
  every agent.
- **Only the navigation tools are always loaded**: `map_file`,
  `find_symbol`, `read_symbol`, `map_project` and `search_code`. The
  board's tools (`board`, `claim`, `release`, `note`) and `list_projects`
  are deferred behind tool search, as `review_diff` and `dead_code` were;
  the instructions name them. The always-loaded tools' JSON is 3,277
  characters instead of 5,659.

## 0.7.1 - 2026-12-10

- **`codeglance doctor` reads a hook behind envai's guard.** envai 0.18.1
  writes the hook as `command -v <program> ... || exit 0; exec <program>
  hook`, so an agent sees no error while brew replaces codeglance; doctor
  now checks the program behind the guard as it checks a plain hook,
  quoted paths included, and a real wrapper still shows as one.

## 0.7.0 - 2026-12-10

- **`codeglance stats` shows what the prompt cache cost.** Per session and
  in total: input, cache writes (5 minutes and 1 hour), cache reads and
  output tokens, a weighted total in input-token equivalents, and every
  cache rebuild after the cold start told by cause: the cache expired, the
  history was compacted, or the prompt's beginning changed (with the
  numbers of those responses, the ones worth a look). Read from the
  transcripts alone; each response is counted once. Also in `--json`.
- **A claim says when nobody else holds the files**, and the server's
  instructions say a claim is news for the user only when someone else
  holds them: models had reported their own claims as files taken.

## 0.6.1 - 2026-12-10

- **Smaller tool schemas.** The input schemas in `tools/list` drop
  `$schema`, `format` and `null` from their type lists: an optional field
  is already said by not being required. They ride in every model request
  of every agent; the list is about 9% smaller.
- **A Codex session has its name on the board.** A call from Codex names
  its session from `sessionId` (or the turn metadata's `session_id`), as
  Claude Code's hook does, instead of leaving an unnamed agent.
- **`codeglance stats` reads past a broken line.** A transcript line that
  is not UTF-8 is skipped alone; before, the rest of the file went
  uncounted.

## 0.6.0 - 2026-12-09

- **`codeglance doctor`.** When codeglance seems not to work, one run
  says what is wrong and what to do: the repository it would serve, its
  cache, the semantic search model, the server and hooks registered in
  Claude Code, Codex and Antigravity, and the version; `--json` for
  scripts, exit status 1 when a check fails. Read only, no network.

## 0.5.0 - 2026-12-09

- **The pre-commit hook holds `git commit -a` and `git commit <path>`
  too**, in a worktree as well: it reads the temporary index git hands it
  (`GIT_INDEX_FILE`) instead of the repository's own, which those commits
  leave unchanged.
- **`install-git` writes again only a hook that is exactly codeglance's.**
  A hook with lines added to it is another hook: refused without
  `--force`, and kept as `pre-commit.before-codeglance` with it.
- **The hook blocks a commit only on a refusal.** `codeglance hook
  pre-commit` refuses with a status of its own (3); the script lets every
  other failure through with a one-line warning, an older `codeglance` on
  the path, a crash or a working folder that cannot be read included.
- **An empty `CODEGLANCE_AS` is no name**: `board`, `claim`, `note` and
  `release` write as `cli` instead of failing.
- **The pre-commit hook's refusal no longer offers `--no-verify`**: agents
  took it for leave to go past the hook. It offers unstaging, the board and
  waiting, and `CODEGLANCE_AS` for a claim that is the committer's own.
- **`codeglance board`, `note`, `claim` and `release` take their name from
  `CODEGLANCE_AS`** when `--as` is not given, as the hook does: a claim
  made with it set no longer lands as `cli` and stops its own commit.
- **`codeglance dead [target]` and the `dead_code` tool.** The top-level
  definitions no other file names and their own file only declares, of a
  project, a directory or the whole repository. Tests, entry files,
  `main`/`init`, class and `impl` members and decorated or attributed
  definitions (`#[derive]` and other inert attributes aside) are left out.
  By name and approximate, and said so; the tool is deferred, like
  `review_diff`.
- **`map_project` fits a budget of tokens.** `budget_tokens` (`codeglance
  map <target> --budget N`) ranks every file of the scope by how many
  other files name what it exports, and its definitions by the same count,
  writes the most named first until the budget is spent and counts what
  was left out. Matched by name, and said so.
- **`review` follows callers of callers.** Under each changed definition
  it lists the callers up to two levels above the direct ones (`--depth 1`
  to `3`, `depth` in `review_diff`) and every test reached through them,
  marked `names it` or `2 up`, the closest first. Found by name like the
  uses, and said so; one more pass over the code a level, a name in over
  200 places or past 64 a level is counted, not followed.
- **Claims are held at commit by git's own hook.** `codeglance hook
  pre-commit` refuses a commit that stages changes in what another agent
  claimed on the board, naming who, why and until when (UTC, and the
  minutes left); `codeglance hook install-git` writes it into the
  repository's hooks folder and never replaces another hook without
  `--force`, which keeps it as `pre-commit.before-codeglance`. It reads
  the board of the repository and of every worktree of it, so a claim
  made in one worktree counts in another. The committer's own claims (a
  server above the hook, or one its agent started; the name in
  `CODEGLANCE_AS`) and ended ones never stop it, and a board that cannot
  be read lets the commit go with a warning. The agent hook's commit
  guard is unchanged.
- **The board marks a quiet agent as stale.** An agent at the board that
  neither came to it nor wrote on it for over 60 minutes is shown as
  `stale, last seen 90 min ago`.

- **Worktrees of one repository share their vectors.** Every cache was
  kept per checkout path, so a new worktree embedded again every file the
  main checkout had embedded already, though vectors are keyed by the
  blob id of the content. Semantic search and `similar` now keep them in
  the main checkout's folder, found from the git directory the worktrees
  share (`git rev-parse --git-common-dir`, once per server or command): a
  repository without worktrees keeps them where it always did.
  `tests/worktrees.rs` indexes the main checkout, then a worktree that
  holds two of its files unchanged and one of its own, which embeds one.

- **Line numbers right after an edit are pinned by a test.** An agent
  reported stale lines after an edit. `tests/fresh_lines.rs` edits a file
  and calls find_symbol and map_file at once: lines added, an edit that
  keeps the size and the modification time, uncommitted and over a
  committed file. Each answers with the lines the file has now, since a
  changed file's outline is keyed by the hash of its bytes read at that
  call. No code changed.
- **`map_file` and `codeglance file` say what a type holds.** A SOLID
  check reads a type whole, and the outline gave it the lines but not the
  size. The line of a class, a struct or an `impl` now ends with its
  counts: `class X L362-3510  48 fields, 95 methods, 14 injects`. A Rust
  struct counts the methods of every `impl` of it in the file, trait impls
  included; injects are a class's injected dependencies (constructor
  parameters typed with a class, `inject()` fields). Counted from the
  symbols already parsed, in two passes over each list of siblings. The
  counting helpers the review used (`own_type`, the method kinds) moved to
  `outline::members`, shared by both.
- **Every refusal names the call to make, its arguments filled in.** The
  read guard said "map_file from the codeglance MCP server" and left the
  agent to fill in the call, the grep guard "read_symbol" with only the
  shell form. A refused Read, `read_file`, `cat`, `sed`, `head` or `tail`
  now names `map_file path="src/x.ts"`, `codeglance file src/x.ts` and
  `sed -n <first>,<last>p src/x.ts` for the outline's ranges; a refused
  grep or rg names `read_symbol name="Cart"` (with `target="<file>"` when
  it greps one file) beside `codeglance read Cart`.
- **A worktree's tools answer from the worktree, now pinned by a test.**
  A server started in `.worktrees/x` under the main checkout already took
  the worktree's `.git` file for its top level; `tests/worktrees.rs` holds
  find_symbol, map_file and search_code there to the worktree's own files
  (a file it deleted, one it added, an edit not committed) against the
  main checkout's and a sibling worktree's, all cached under one home, and
  from a folder inside the worktree too. No code changed.
- **The server's instructions carry a cheat sheet.** In Antigravity the
  MCP tools load lazily and the client's own instructions say to search
  with `rg`/`grep`, so an agent reached for the shell before it ever
  looked a codeglance tool up. The instructions now end with one line a
  tool, what each takes: `map_file {path}`, `find_symbol {name}`,
  `read_symbol {name, or Class.method}` and, where search runs,
  `search_code {query}`. codeglance writes no `GEMINI.md`, so the server's
  instructions are the one place.
- **`codeglance stats` counts shell reads as reads.** A `cat` of a file
  went under "Where the rest went" and a `sed -n A,Bp` was not a read at
  all, so most reads of an agent that reads through the shell were not in
  the `read` line. A shell command that does nothing but print files now
  counts as a read whole (`cat`, `sed -n p`) or by range (`sed -n A,Bp`,
  `head`, `tail -n +K`), in the same counts, answer bytes and extension
  breakdown as the Read tool, found by the same parser the read guard
  uses. Calls of `codeglance recall` handed a `--transcript` or run inside
  codeglance's own tree are left out of the tally: they were the command's
  own development.
- **`head` and `tail` are reads too.** The read guard judged `cat` and
  `sed -n A,Bp` in a shell command, and `head -n 1000 big.ts` or `tail -n
  +1 big.ts` printed a long source file whole past it. `head FILE...`
  (ten lines, or `-n N`, `-nN`, `-N`) and `tail -n +K FILE...` are now
  reads by range, judged like a Read with an offset and a limit: one that
  takes most of a long file is refused with its outline. A `tail` counting
  from the end, `-c` and `-f` are not judged. The parser of these reads
  moved to `shell::reads`, shared with `codeglance stats`. Claude Code's
  `Bash` and Antigravity's `run_command` both go through it; a test table
  (`tests/shell_guards.rs`) pins what each refuses and what it lets run:
  heredocs, `cat > f`, a pipe into grep, `.json`/`.md`/`.html`/`.txt`/logs/
  configs, short files, `sed` ranges, greps for text.

## 0.4.0 - 2026-12-09

- **`codeglance recall` forwards to `envai recall`.** It had gone, and the
  instructions and habits of 0.3 failed on "unrecognized subcommand". A
  hidden `recall` now runs `envai recall` with the arguments as given (exec,
  no shell), dropping and naming `--sessions` and `--transcript`; without
  envai it says where recall lives and exits 2.
- **The hooks never answer about another repository.** The read, grep,
  diff and commit guards resolved the path in a call to whatever
  repository held it, and a hook answers before the harness asks the user
  anything: `grep -rn -A3 'function loadSecrets' <other>/src` returned
  that repository's source, a Read of a long file there its outline, `cd
  <other> && git show HEAD` its changed files. Each guard now stays silent
  unless the repository's real top level is at or under the event `cwd`'s
  reach: its repository, or the folder of repositories it is, the rule the
  MCP server's `repo` already follows (`Reach`, in `roots.rs`, shared by
  both). A link that leads out, an event without an absolute `cwd`, a `gh
  pr diff -R` and, in Antigravity, a command `Cwd` beyond the
  conversation's are silent too.
- **A grep that searches ignored files says they were not searched.** The
  grep guard answers from the files git keeps; to `grep -r`, `egrep`,
  `fgrep`, `rg --no-ignore`/`-u`/`-L`, ag's `-u`/`-U` and `git grep
  --no-index` over a folder it worded that answer as complete. It now adds
  a line saying files git ignores were not searched.
- **No board entry is lost to a prune.** Past 256 KB an append rewrote
  the board and renamed the rewrite over it; a line another process
  appended in between went into the file the rename unlinked, so a claim
  or a release could vanish. An append and its prune now hold an exclusive
  lock on `board.lock` (0600) beside the board, waited for up to 2 s;
  without a turn in time the line is written all the same and the prune
  is left for later.
- **A file with parse errors says its outline may be incomplete.** One
  syntax error (an edit half done, merge conflict markers) left every
  later definition out of a TypeScript outline, silently. `file` and `map`
  now say `parse errors: outline may be incomplete`; `find` and `read`
  name such files on the `not read:` line when nothing was found; the
  read hook lets a whole read of one run instead of handing over the short
  outline; the grep guard lets a grep run when one of them holds the name.
  An outliner implements `read`, which returns the symbols and whether the
  parse had errors. Outlines cached before are made again (`outliners-7`).
- **A folder's claim meets the files in it.** `claim src` was accepted
  but met no claim or edit of a file inside it. A folder that is there is
  now claimed as `src/`, and meets, warns about and releases every claim
  and edit under it, either way round: a module refactored whole is one
  claim, not twenty.
- **One file, one claim, however it is spelled.** A claimed path is
  resolved before it is checked, so `./src/../src/a.ts` is `src/a.ts`
  (`../x`, `src/../../x`, `~/../x` and a link out are still refused), and
  one that is there is named as the disk spells it: on a disk that ignores
  case `SRC/LONG.ts` and `src/long.ts` are one claim, and a link inside the
  repository is named by the file it leads to.
- **`review` and `similar` compare a moved file with its old path.** A
  file that was only renamed had every definition listed as added; one
  only moved is now no change, and one moved and edited shows what changed.

- **An empty or relative `HOME` is no home.** With `HOME=`, `HOME=.` or
  `HOME=rel/home`, the caches, the sessions' files, the orientation and
  the board were written into the current directory, usually the
  repository: `.cache/` showed up in `git status` and later `map` runs
  listed it, and a server tidied a committed `.cache/codeglance/sessions`
  away. One `home()` now takes `$HOME` only when it is absolute, for every
  store, the grammars, the model and the Claude Code configuration;
  otherwise nothing is kept, as with `HOME` unset.
- **Destructured declarations are outlined.** `export const {
  useGetOrdersQuery, useAddOrderMutation } = ordersApi` (Redux Toolkit),
  `export const { actions, reducer } = slice` and `export const [gamma,
  delta] = pair()` gave no entry, so `find useGetOrdersQuery` found no
  definition. Each bound name is now outlined with the declaration's
  keyword and lines: shorthand, a renamed key's value, defaults, rest and
  nested patterns, in TypeScript, TSX and JavaScript. Outlines cached
  before are made again (`outliners-6`).
- **The subagent orientation is capped and framed.** Each repository and
  directory name has its control and direction characters replaced and is
  cut at 40 characters, the directory lines stop at 2,000 characters
  together, and a line says the names are for orientation only, no
  instruction.
- **Hooks wait 4 s for git, not 30 s.** The grep guard and the subagent
  orientation scanned with the 30 s limit of a command, so a FIFO
  `.gitignore` held every such hook for half a minute. The limit is now
  chosen by the caller: 30 s for the CLI and MCP, 4 s for every hook.
- **`grammar add` checks its folder before downloading.** curl wrote the
  download into a folder that was only vetted afterwards.
- **The board.** `release` repeats a name it holds no claim of with its
  control and direction characters replaced and cut, and a task's name
  that mentions a path (`fix #12 in ../../victim`) is claimed as a task
  instead of refused as a path; a path with a blank in it is still checked.

- **A path git lists reaches the disk only once checked.** A hand-written
  `.git/index` can name `../outside/a.ts`, an absolute path or
  `.git/config`, and git lists it as tracked: `map`, `find`, `read`, the
  MCP tools and the grep guard read and printed files outside the
  repository. Every path from git is now a `RepoPath`, whose only
  constructor refuses anything but plain names (no `..`, `.`, empty part,
  leading `/`, or `.git` in any letter case); the repository keys its
  files by it and the one way to a file on disk takes it. A refused entry
  is set aside unread. A known file is opened with `O_NOFOLLOW`, without
  waiting, and judged by the opened handle, so a symlink or FIFO swapped in
  after the scan is not read.
- **The diff guard's neutral options win.** `git diff
  --ignore-submodules=none HEAD` was measured with the call's option after
  the guard's `--ignore-submodules=dirty`, so git asked a dirty submodule
  for its status, running the clean filter its config names, before the
  call was approved. The neutral options now come after the call's own,
  and a call naming `--ignore-submodules` or `--submodule` is left to run
  unmeasured.
- **One unreadable file no longer fails every answer.** A tracked file
  replaced by a symlink or a FIFO, or of mode 000, made `map`, `find`,
  `read`, search and `review` fail whole. It is now listed as
  `unreadable`, left out of the diff a review reads, and named on a closing
  `not read:` line of `find`, `read` and `review`, which names files over
  1 MiB too: a definition in one of those was answered as `no definition`.
- **`review` names a default export's imports.** `export default function
  widget()` used as `import Widget from './d1'` and `<Widget />` was
  reported as used nowhere; each default import of its module is now
  listed as `imported as  Widget in src/page.ts:1`.
- **A variable is labelled as declared.** `export let v = 1, w = 2` was
  outlined as two `const`s; `let` and `var` are now their own kinds.
- **A Python file nested past the parser keeps its outer definitions.**
  900 nested `def`s listed the 390th as top-level and `find f0` found
  nothing; the definitions that start a line are now kept.
- **The board.** A claim through a symlink out of the repository is
  refused, and `release` of a path never claimed says so instead of
  `Released`.

- **git is run on the folder asked about, whatever the environment
  says.** An exported `GIT_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE`,
  `GIT_OBJECT_DIRECTORY`, `GIT_ALTERNATE_OBJECT_DIRECTORIES`,
  `GIT_COMMON_DIR` or `GIT_NAMESPACE` (a git hook codeglance runs under,
  a shell that set one) pointed every git call at another tree:
  `GIT_WORK_TREE=<other> codeglance map .` printed `dir .  0 files`. They
  are removed for every git codeglance starts.
- **`stats` names the flags it has.** With no sessions found, or no
  configuration, it said to pass `--transcript`, which it does not take;
  it now names `--repo` and `--config-dir`.
- **A hook's advice runs from where the agent stands.** The command line
  now takes paths from the current directory, but the guards still wrote
  them from the repository's top level: a read refused in `apps/web` said
  `codeglance file apps/web/src/long.ts`, which from there looks for
  `apps/web/apps/web/src/long.ts`. Every path a guard prints inside a
  command to run - the read guard's `codeglance file`, the grep guard's
  `--in`, the diff guard's file list for `git diff -- <path>` - is now
  written from the event's `cwd`, in one place for all three. The diff's
  list asks git for paths from the top level (`--no-relative`), whatever
  `diff.relative` says.
- **A file over 1 MiB is never read.** Every file git lists, an untracked
  one included, was read whole before its size was looked at: an
  untracked 3 GB `dump.sql` made `codeglance map .`, and the hook before
  every grep, hold 3 GB in memory. A file past 1 MiB is now told by its
  length alone, listed as `large` and outlined as `too large to outline`,
  without its lines counted; a changed one's blob id is hashed a chunk at
  a time. A file in a language codeglance does not outline is read for
  the grep guard only up to 1 MiB: past it, it may hold the name, and the
  grep runs.
- **The cache moved out of the repository.** Outlines, vectors, word
  counts and regions are kept in `~/.cache/codeglance/repos/<key>/`, one
  folder per repository (0700, entries 0600), keyed by a hash of its
  canonical path. Nothing is written into a repository any more, and
  nothing it holds is read as the cache: a clone committing
  `.agent-cache` as a folder under any spelling, a symlink or a submodule
  filled the cache with outlines it chose, and a submodule there got past
  every check. The `.agent-cache/codeglance` folder every release up to
  0.3.11 wrote inside each repository is no longer used, read or removed:
  delete it by hand when you like, and `.agent-cache` itself when no
  other tool keeps anything there. A
  repository's folder unused
  for 30 days is removed when the server starts. An outline read back is
  taken only when its symbols' lines lie inside the file and in order and
  its names hold no control character.
- **A cache entry is written only for content that hashes to its id.**
  A repository whose index named a file by another blob's id (a crafted
  index, or a stat it told git to trust) had its file outlined and kept
  under that id, where a sibling in the same folder of repositories read
  it as its own. Outlines, regions, vectors and word counts are now kept
  only when the bytes read hash to the id they are kept under.
- **Every filter driver is emptied, whatever its name.** git is run with
  each filter driver its configuration names switched off, read from all
  the keys as bytes, so a driver named with the empty string or with a
  byte that is no UTF-8 no longer runs. When the configuration cannot be
  listed (a failure, or past 4 s), git is not run at all instead of run
  without the list.
- **Go, Python, Java and C# tests are told from code.** `*_test.go`,
  `test_*.py`, `*_test.py`, `*Test(s).java` and `*Test(s).cs` rank below
  the code they exercise and are left out of `similar` and of the files
  `review` maps, like `*.spec.ts` already were.
- **A review no longer says a renamed import is used nowhere.** A
  definition brought in as `from shop import helper as h` or `import {
  total as sum }` was listed as used nowhere else; the review now lists
  each import that renames it (`used imported as  h in app/use.py:1`) and
  says `none by its own name`.
- **An answer is capped in bytes, not only in lines.** Each line of
  every answer, over MCP and on the command line, is cut at 400
  characters with `… N more`, and the whole answer at 64 KiB on a line's
  end: 400 lines of a minified file were megabytes.
- **A command's paths are relative to where it runs.** `codeglance file
  a.ts` in `sub/` read the root's `a.ts`; a path on the command line is
  now relative to the current directory, still refused past the root. A
  target or a claim that names nothing there is taken as given (a
  project's name), and the MCP tools keep paths relative to the root.
- **`repo` stays inside the served folder.** The MCP tools' `repo`
  answered about any repository on the machine; it now takes only one at
  or under the folder the server serves (one of a folder of
  repositories, or one nested in the served repository), judged on the
  real path of the repository that holds what it names, and refuses any
  other with a message naming the served folder.
- **Downloads are bounded and ignore `.curlrc`.** `curl` is run with
  `-q`, so a `.curlrc` cannot add options to the model's or a grammar's
  download, and with `--max-filesize` and `--max-time`: a grammar at most
  64 MiB in 5 minutes, the model 512 MiB in an hour.
- **A method called `method` keeps its name.** Only a constructor named
  after its kind is shown once (`constructor L2-2`); any other member
  whose name is its kind is shown with both.
- **What a caller sent comes back cut short.** Every error that repeats a
  path, a ref or a `repo` shows at most 200 characters of it, on one
  line, however long it was or whatever it held.
- **A path with blanks around it is taken as written first.** A file
  whose name starts or ends with a blank is found; the trimmed name is
  tried only when the name as written is not there.
- **TypeScript namespaces and nested Python classes are outlined.** A
  `namespace`, `declare namespace`, `module 'x'`, `declare module 'x'` and
  `declare global` are modules holding what they declare, 32 deep at
  most. A Python class in a class, and a definition under `if`, `elif`,
  `else`, `try`, `except`, `finally` or `with`, are outlined. The outliner
  version is raised, so every cached outline is made again once.
- **A file whose name git quotes is in the diff.** A changed file named
  with a `"` or a `\` came out of `git diff` between quotes and was left
  out of `review --diff`, `similar --diff`, the pull request review and
  the commit guard; its header is now unquoted first.
- **A refused grep is answered with what the grep would find, or runs.**
  A pattern that ends at the name (`class Order`) is answered with every
  definition whose name starts with it (`OrderService` too), since the
  grep matches those; `\b`, `(`, a blank or `-w` after the name keeps it
  to the name. A grep that ignores case (`-i`, `-y`, ag's smart case with
  a lowercase pattern, ripgrep's `-S`) runs, and so does one of more than
  8 paths. Each repository a grep names is scanned once per call, not once
  per path and name.
- **No name a repository chose starts a line of an answer.** A file or
  folder whose name holds a newline, another control character, a line
  or paragraph separator or a mark that turns the text around is known
  (a folder holding it is not empty) but never listed, read, diffed or
  named, and a grep for a definition in a repository holding one runs. A
  name inside a file, a project's name, tags and alias, and the
  repository's own folder reach every answer (CLI, MCP and the hooks)
  with each such character replaced by U+FFFD; a name sent to look for is
  repeated cut at 200 characters. The orientation a subagent is given
  carries the version that wrote it, so one an older version listed is
  listed again.
- **The reread guard never stands between an agent and its Edit.** A Read
  is refused only after a read Claude Code counts as the one an Edit needs:
  a Read shown whole, or a Bash view of one file in one command with no
  pipe, redirection or expansion. After `cat a.rs b.rs`, a `cd` before the
  `cat`, `2>/dev/null` or a Read cut short with no `limit`, the Read runs;
  a Bash call printing the lines again is still refused. A range of at most
  20 lines is never refused. `reread-records` keep whether a read counts
  for an Edit; lines written by an older version are dropped.
- **Files read together are refused past 600 lines, not 300.** No call of
  up to four short files is refused: each is cheaper to read than to
  outline, and an agent naming a few to change them needs them all. A file
  whose outline the context saw, or that it edited or claimed, does not
  count in those lines.
- **A file the context works on reads whole.** The read guard no longer
  refuses a long file the session's (or subagent's own) transcript shows
  an `Edit`, `MultiEdit`, `Write` or `NotebookEdit` of, nor one an open
  board claim of the session's holds (by `session_id` or by its board
  name). The transcript is read from where the last look stopped, at most
  its last 4 MiB at once, and the files found are kept in `edited-files`;
  it is looked at only for a long file about to be refused. Codex's
  transcript is not read.
- **A context that makes every refused call again stops being refused.**
  Each refused call made again is counted in `retried-read-refused`; after
  two, the context's whole reads of long files run, with the outline added
  as `additionalContext` and no `permissionDecision`, so nothing is
  approved that the permission rules would not approve.
- **A grep that asks for lines around a match gets the source.** `-A`,
  `-B`, `-C` (and their long forms) with more than 0 lines are answered
  with each definition's body as `codeglance read` prints it, capped the
  same way, instead of only where it is. The command is not rewritten
  (`updatedInput`): it would cost the same round trip and be judged by the
  permission rules as a different command.
- **A subagent starts with an orientation.** On `SubagentStart` the hook
  adds at most 25 lines: the top directories, the number of projects and
  which tool answers which question; cached per repository until its index
  changes or a day passes. It never blocks the start.
- **The board's "is this claim mine" is shared** by the commit guard and
  the read guard.

- **Git runs nothing a repository configures.** Every git call a hook, the
  board, `diff` or a review makes goes through one builder: no pager,
  `core.fsmonitor` and `log.showSignature` off, every `filter.<name>`
  emptied and not required, `--no-ext-diff --no-textconv
  --ignore-submodules=dirty` on a diff, no optional locks. A cloned
  repository's config can no longer run a program when the hook measures
  a diff, judges a commit or asks what git ignores.
- **A grep is read in its own dialect.** `grep "a|b"` looks for the text
  `a|b` (a basic expression); `\|` and `\(` are choices and groups there,
  `|` and `(` with `-E`, `-P`, `egrep`, ripgrep and ag; `-F`, `fgrep` and
  ag's `-Q` take the pattern as text. Each `-e` is a choice of its own.
  Groups nested past 32 end the parse (50,000 `(` used to overflow the
  stack).
- **Several names in one grep.** `grep "fn a\|fn b"`, `-E "fn (a|b)"`,
  `rg "fn a|fn b"` and several `-e` are split into their choices; when
  every choice looks for a definition the index has, the answer names each
  of them; one choice that is text lets the grep run.
- **A refused grep made again runs.** Like the other guards, the grep guard
  keeps the call it refused, and the same call made again right after runs
  once: the answer lists what the outlines hold, and a definition they miss
  (a class inside a function) is found by the grep.
- **A grep of one file is answered with `read <name> --in <file>`**; when
  the name is defined in more files than `read` shows (`mod tests`), the
  grep runs. `read` lists the definitions it hid past its cap, with
  `path:line`, and says how to narrow (`--in`, `Class.method`).
- **`stats` counts a grep as a code lookup only when it searches source**:
  greps over logs, temporary folders and other files are left out.
- **More reads are judged.** `cat -n f`, `cat -- f`, `cat f 2>/dev/null`,
  `cat f 2>&1`, `sed -n -e 1,400p f`, `sed -ne 1,400p f`, `sed -n '1,$p' f`
  and `sed -n p f` count like `cat f` and `sed -n 1,400p f`.
- **One git call for the files a call reads.** The read and reread guards
  ask `git check-ignore --stdin -z` once per repository for all the files
  of a call (each path once), and only when a file is long enough to judge;
  40 files used to be 40 git processes.
- **A diff's context does not change its measure.** `git diff -U3 HEAD`,
  `--unified=1`, `-p`, `--color` and other options that only print the
  patch otherwise are left out when the diff is measured, so the summary
  is the stat's and not the patch's last line.
- **Open claims outlive the board's pruning.** A board past its size keeps
  every claim not yet expired, and the releases of those who hold one.
- **Antigravity: a way past a refusal, and the command's own `Cwd`.** Agy's
  hashed `conversationId` names the folder the guards keep a session's
  refusals and outlines in, so a refused call made again runs once as in
  Claude Code; `run_command` is judged in its `Cwd`.
- **`$PWD` and `${PWD}`** outside single quotes are the directory the
  command runs in, for the commit guard (`git -C "$PWD"`, a path).
- **No hang on a FIFO.** The hooks read a path from a tool's input only
  when it is a regular file of bounded size.
- The command line is split by job (`src/cli/`), each part under 300 lines.

- **Claims of a symbol, and a word before a commit.** A claim may name
  `path#Symbol` (`src/cart.ts#Cart.total`, as `read_symbol` names it;
  letters, digits and `_ . : $`, at most 128), so two agents in different
  functions of one file no longer warn each other. Where the symbol stands
  is read from the outline when a change is judged; one not found any more
  counts as the whole file, `(not found now)`. After an `Edit` the hook
  places the edit by its new text, and tells of a claim only when the edit
  is in the claimed symbol (a `Write` meets the whole file). A new
  `PreToolUse` guard refuses once a `git commit` (`-C`, `cd`, `git add x
  &&`, `-a`, paths) whose staged or taken changes meet another live agent's
  claim, naming who, what and why; made again, the commit runs. No git
  call is made unless the line commits and others hold open claims on that
  repository's board. Old boards read as before: a claim's names were
  strings already.
- **The board names each seat's session.** The hook writes the
  `session_id` of `SessionStart`, `UserPromptSubmit` and a board tool's
  `PreToolUse` on the mark of its agent's server, and the server puts it
  on each note, claim and release; `board` shows the first eight
  characters on a seat and a claim (`claude-code 4410 · session
  0b7d3c1e`) and, when `envai` is on the `PATH` and a line has a session,
  once: `Why someone claimed a file: envai recall --session <id>`. A
  subagent's calls carry its session's id. Only a plain id (letters,
  digits, `-`, `_`, at most 64) is kept, from a hook or a board file; the
  field is optional, so older boards and older binaries read each other.
- **C# is outlined, with a grammar installed apart.** `codeglance grammar
  add csharp` (or `--from` a library `scripts/build-grammars.sh` built)
  installs C#'s tree-sitter grammar as a shared library, loaded the first
  time a `.cs` file is outlined; the binary grows by 0.1 MB instead of 7.
  It is loaded only if its SHA-256 is the one the binary pins for this
  platform, it and its folder belong to you or root and nobody else may
  write them, and its ABI is one tree-sitter reads. `grammar list` and
  `grammar remove`; without the grammar `codeglance file` and `map_file`
  say how to install it. Namespaces (block and file-scoped) hold their
  types; classes, structs, interfaces, enums, records, delegates,
  constructors, methods, properties and constants, with attributes and
  field and dependency counts. `find_symbol` and `read_symbol` now find a
  member at any depth (a C# method under its class under its namespace, a
  Java nested type's methods), under its own parent. The model download
  follows redirects to HTTPS only, and its sum is computed in-process.
- **A file outlined once is read whole without a second call.** The read
  guard still refuses a long file read whole and shows its outline, but once
  the context was shown that outline (by the refusal, `codeglance file` in
  Bash or the MCP `map_file`), a later whole or most-of-file read of the same
  unchanged file runs. A changed file, another session or subagent, and files
  read together are judged as before; a compaction forgets the outlines.
- **Java, Vue, Svelte and Astro files are outlined.** Java (tree-sitter,
  +0.5 MB): classes, interfaces, enums, records (as classes), annotation
  types (as interfaces), constructors, methods and `static final` constants,
  nested types under their parent, annotations as the decorator, `public` as
  `export`, and field and injected-dependency counts for a review. In `.vue`,
  `.svelte` and `.astro` the `<script>` blocks (and Astro's frontmatter) are
  outlined at their real lines; the file has no grammar, so a review reads
  names in it by their spelling. Cached outlines are made again
  (`outliners-3`).
- **`review --pr <N>` reviews the checked out pull or merge request.** It
  asks `gh` (GitHub) or `glab` (GitLab), picked by the `origin` URL, for the
  target branch and head commit, refuses unless `HEAD` is that head and
  `origin/<target>` is fetched, and reviews from their merge base, as
  `--diff <merge-base>` does. `--pr` and `--diff` exclude each other. CLI only,
  not in `review_diff`.
- **One server answers about any local repository.** `list_projects`,
  `map_project`, `map_file`, `find_symbol`, `read_symbol` and `search_code`
  take an optional absolute `repo` (a repository or a folder of them; a
  relative path, `..` or a non-repository is refused). The answer starts
  with `repo: <path>`; up to four other roots are kept, least recently used
  dropped first, and `search_code` reuses the loaded model. Without `repo`
  nothing changes.
- **`review` lists only uses in code, confirmed ones first.** A name in a
  comment, string, import, object key or local binding, in a file with its
  own symbol of the name, or a method without its type (`Arc::new`) is no
  longer a use; uses in the defining or an importing file are `used`, the
  rest `used by name`. The parsed regions are cached per blob (`regions-v1`).
- **A refused whole read of a long file can be made again.** The read guard still
  refuses first, with the outline, but the same call made again right after
  runs (`read-refused`, one `Hatch` like the diff and reread guards); a third
  is refused again, and without a sessions folder it refuses as before.
- Removed: `codeglance recall` and the after-compaction notes; use `envai recall`.
- **A large diff printed whole is refused.** The hook refuses a Bash call
  that is only `git diff` or `git show` of revisions, or `gh pr diff N`,
  whose output goes to the screen whole and changes over 400 lines (git
  asked with `--shortstat`, GitHub with `gh pr view --json`, 3 seconds at
  most). The refusal lists the files changed (the first 60), names lockfiles
  and generated files as the ones to skip and gives the ways in:
  `git diff <args> -- <path>`, `codeglance review --diff <base>`,
  `gh pr diff N --name-only`; the same call made again runs. A diff piped,
  redirected, as a stat, limited to paths, among other commands, with an
  option off its list or that cannot be measured runs as asked. The way
  past a refusal is now one `Hatch` shared with the reread guard.
- **A file read again unchanged is refused.** The hook refuses a Read, or a
  Bash call of nothing but plain `cat` and `sed -n A,Bp` reads (and `cd`s),
  of lines the same context already read whole from a file of the
  repository whose size and modification time have not changed since. The
  refusal names the earlier read; the same call made again runs, so a lost
  output never blocks. A compaction or `/clear` forgets the reads; each
  subagent keeps its own. An output cut short, failed or interrupted is not
  kept.

## 0.3.11 - 2026-12-07

- **Every tool says how it acts.** The MCP listing now carries each tool's
  annotations: the seven that read code (`list_projects`, `map_project`,
  `map_file`, `find_symbol`, `read_symbol`, `search_code`, `review_diff`)
  are read-only, idempotent and stay on this machine; the board's four
  (`board`, `note`, `claim`, `release`) write only to the board, delete
  nothing and stay on this machine too. A client can let the readers run
  without asking.

## 0.3.10 - 2026-12-07

- **The context note waits until 260k.** The hook's once-per-step note about a
  long conversation now starts at 260k tokens (then every 50k), not 180k:
  at 180k it came while most tasks were still well in progress.

## 0.3.9 - 2026-12-07

- **Recall and after-compaction help move to `envai recall`.** When
  `envai recall --event` is registered in Claude Code's `settings.json`,
  `codeglance hook` steps aside for `SessionStart` (`compact`), `PostCompact`
  and the post-compaction put-back (leaving roster, board, context-size and
  same-file notices intact); otherwise the after-compaction note and
  `codeglance recall` (on stderr) point to `envai recall` for the next release.

## 0.3.8 - 2026-12-07

- **`stats` counts the turns before the first edit.** For every prompt that
  ends in an edit, it counts the looking turns before it (reads, greps,
  codeglance lookups and nothing else), how many of them read the edited
  file, its test or a file it imports, the seconds to the first edit and
  the bytes read; it prints the median and p90 per model, main session and
  subagents apart. Only counts, never a path or a command.

## 0.3.7 - 2026-12-07

- **A read refusal carries the outline.** When the guard refuses a long
  file read whole, the refusal holds the file's outline (up to 80 lines,
  then a pointer to `codeglance file`), so the agent goes straight to the
  range it needs instead of asking for the outline first. The server's
  instructions speak of grep in Bash, not of a Grep tool.
- **Python and Go.** `.py`, `.pyi` and `.go` files are outlined (functions,
  classes and methods, decorators, constants; Go methods under their
  receiver type, structs, interfaces, const and var), indexed by semantic
  search and compared by `similar`.
- **Antigravity gets the guards.** `codeglance hook` tells an Antigravity
  event by its camelCase `hookEventName`, and its `view_file`, `read_file`
  and `run_command` meet the same read and grep guards as Claude Code's.
  A refusal is `{"decision":"deny"}`; nothing refused prints nothing, never
  `allow`, so Antigravity keeps its own permission prompt. Register it in
  `~/.gemini/config/hooks.json` (see the README).
- **A long session is told once to compact or hand off.** On a prompt, when
  the context passes 180k tokens and again at each further 50k, the hook
  adds one short note suggesting `/compact` or a new session with a brief.
  It starts over after a compaction.
- **`stats` shows where the rest went.** What it counted as other is split:
  Bash by program (git diff and show apart, cargo, node tools, cat, sed,
  head and tail, python...), reads by kind of file, other tools by name,
  with calls and bytes; main and subagent turns apart. Numbers only.

- **The grep guard answers more of the greps it should.** Measured on a
  week of real sessions, 238 greps for a definition are answered where 216
  were, and none it answered before runs now.
  - A grep over a whole folder is no longer let through because the
    folder holds Python, Swift or SQL somewhere: such files stop it only
    when they mention the name (up to 256 files and 16 MiB read).
  - grep's `--include` and ripgrep's `-g` and `-t` narrow the answer to
    the files they name instead of letting the grep run.
  - An alternation of one name, `export (function|const) total` or
    `class Cart\|interface Cart`, is answered with the definitions of
    either kind.
- **Several files read whole at once count together.** A call that reads
  several source files whole, none of them long, is refused like one long
  file once their lines pass 300, with each file and its lines named and
  the outline as the way in. On a week of real sessions it stops 54 calls
  that printed 0.95 MB.
- **`cat` with a glob is judged.** `cat src/*.ts` and `cat src/{a,b}.ts`
  stand for the files they match (up to 256), so a glob no longer reads a
  folder past the guard.
- **Fixed: a grep over several paths no longer hides a definition.** When
  one path held a language codeglance does not outline, the guard answered
  from the other paths alone; now the grep runs.

## 0.3.6 - 2026-12-06

- **Faster on every call.** The repository that holds a folder is found by
  looking for `.git` instead of starting git, and the index and the working
  tree are asked at the same time: a hook or a tool call waits for two git
  commands in turn where it waited for four. On a monorepo of
  11,000 files `codeglance file` takes 45 ms where it took 57, the hook
  before a read 9 ms where it took 14.
- **`find_symbol` and `read_symbol` read outlines side by side.** A lookup
  over a large repository reads thousands of cached outlines; it reads them
  on several threads now, in the same order: 97 ms where it took 153.
- **A release keeps the cache.** Outlines are cached by the version of the
  outliners, raised only when the same source is outlined differently, not
  by the release: an upgrade no longer outlines the whole repository again.
  A test holds the version to what samples of every language outline to.
- **Migrations no longer stop the grep guard.** SQL defines functions and
  types, never a class, an interface or a constant, so `.sql` files beside
  the code stop only a grep for a function or a type: a grep for
  `class Cart` in a repository with migrations is answered with the
  definition instead of running.
- **Search loads only the model function it needs.** The Core ML model has
  one function per input length; each is loaded the first time a text of
  that length comes, so a search's question loads one: 332 ms where it took
  425.
- **What is read is kept.** Cached outlines, vectors and words were pruned
  30 days after they were written, even when they were read every day; a
  read now keeps an entry (at most one write a day), so an unchanged file's
  vectors are not made again by the model each month.
- **The sessions' folders are tidied when a server starts**, not only after
  a compaction, and kept within 1 GiB together, the folders written longest
  ago going first.
- **The hook after an edit reads fewer transcripts.** A subagent quiet for
  longer than a session counts as working made no edit since, so its
  transcript is not read.

## 0.3.5 - 2026-12-05

- **`stats` measures the answers.** Beside how often each kind of call was
  made, `codeglance stats` adds up how much text each kind sent back into
  the context: an `answers` line in the report and `output_bytes` in
  `--json`. A count of calls says who was asked; the bytes say what it
  cost.

## 0.3.4 - 2026-12-05

- **`codeglance model` downloads the search model.** One command installs
  the ready Core ML model (252 MB) with its tokenizer and its licences into
  `~/.cache/codeglance/coreml`: checked against its pinned SHA-256 before
  anything is unpacked, nothing left behind when a step fails, and nothing
  downloaded when the model is already there. No Python needed; the hint
  without a model names the command.

## 0.3.3 - 2026-12-05

- **Codex gets the hook.** Codex runs hooks the way Claude Code does, and
  the same `codeglance hook` answers there: the board at the start and at
  each prompt and tool call, a long file read whole with `cat` sent to the
  outline, and word when `apply_patch` changes a file another agent
  claimed, for every file of the patch. Codex runs a hook once you trust it
  with `/hooks`. The README has the entries for both clients.
- **One hook block for Claude Code.** The README gives the whole hook at
  once, beside the server, instead of two blocks in two sections.
- **A ready binary for the Mac, and Homebrew.** `brew install
  rubilax84/tap/codeglance` installs one file for Apple Silicon and Intel,
  so a Mac needs no Rust toolchain. Each release builds it from a clean
  checkout of its tag (`scripts/build-binaries.sh`) and attaches it, with
  its SHA-256, to the GitLab release (`scripts/publish-binaries.sh`).

## 0.3.2 - 2026-12-05

- **A claim that ended says so in the news.** A claim no longer holding
  (its minutes ran out, its session ended or its writer released it) was
  shown in "New" as if it still held. Its line now ends with `(ended)`, on
  the board and in the notes the hook brings.
- **The live check speaks to Codex and Antigravity too.** Where they are
  installed, `scripts/live-check.sh` has Codex claim a file a command-line
  agent holds and Antigravity read what Codex wrote; a missing one is
  skipped and said so.

## 0.3.1 - 2026-12-05

- **A Claude Code session is named on the board again.** Claude Code
  2.1.337 speaks MCP 2026-07-28, which has no `initialize`: the client
  names itself in every request's `_meta` instead, and the board called
  every Claude session `agent <pid>`. The seat now takes the name from the
  first request that carries it (the tool listing a client makes as it
  starts), so a session is `claude-code <pid>` and its subagents
  `claude-code <pid> / <id>`. A client that says who it is in
  `initialize` keeps that name.

## 0.3.0 - 2026-12-05

- **`review_diff`, the review as an MCP tool.** The same text as
  `codeglance review --diff <ref>`, cut at the same limits, the ref checked
  the same way; in a folder of repositories it refuses, as the command
  does. An agent reaches it without going through Bash, so "Types it
  grows" comes with every review it asks for. It is the one tool not
  marked always-loaded: it is called once a review, not before every Read.
- **`review --diff <ref> --strict` is a gate.** When a type the change
  grows is past a limit it exits with status 2 and names each type and
  limit on a line of stderr; stdout is unchanged, and without `--strict`
  the exit status stays 0.
- **A TypeScript class's injected dependencies are counted apart from its
  fields.** A field set by `inject(...)` and a constructor parameter typed
  with a class are deps; the review shows them after the fields
  (`2 fields, 7 deps`) and asks past 6, and `--strict` counts them too.
  Each member is counted once, so fields go down by as many (cache format
  `v5`).
- **`stats --config-dir <DIR> --days <N> --json`.** Counts every
  project's sessions in one Claude Code configuration directory written in
  the latest N days (7 by default), subagents included, and prints them
  together as one JSON object with fixed field names. `--json` works for a
  project's latest sessions too; without the new flags `stats` is as it
  was.

## 0.2.6 - 2026-12-05

- **`review --diff` measures each type the change grows, whole.** A
  struct is counted with every `impl` of it across files, a class with its
  members: fields, own methods, trait impls, lines and files, with each
  part's lines listed. Past 15 methods or 10 fields it asks whether the
  type still does one job. A change can be clean as a diff and still add
  the n-th method to a type that already does several; this shows it.
  Outlines now count a struct's or class's fields (cache format `v4`).
- **Each subagent sits at the board under a seat of its own.** Claude Code
  sends a session's subagents through the session's one server, so they
  all wrote as the session and read its news. The hook now leaves word of
  which subagent makes a board call, the server answers from that
  subagent's seat (`claude-code 5120 / a1b2c3d4`), and the hook's news and
  claims are kept per subagent too. To get it, the `PreToolUse` matcher of
  the hook takes the codeglance tools: `Read|Bash|mcp__.*codeglance.*`.
  Without that the board answers as before. The command line refuses a
  name an agent at the board is using.
- **git runs nothing a repository configures.** A downloaded repository's
  `.git/config` could name a program for git to run on each read of the
  index (`core.fsmonitor`) or each file it hashes (a clean or process
  filter), and codeglance runs git on whatever folder an agent reads. Both
  are switched off for every git codeglance runs; settings given through
  `GIT_CONFIG_*` are kept.
- A file git was told not to watch (`assume-unchanged`, `skip-worktree`)
  is outlined from the disk, not from the blob it had when told.
- A cached outline is the release's own: an entry another release wrote is
  outlined again (cache format `v3`, now `v4`). A cache folder a repository commits
  is neither read nor written.
- The server keeps up to 10 000 outlines in memory in front of the disk
  cache.
- Board news is noticed by the board's size as well as its time, so a note
  written within the file system's clock step is still heard.
- Another session's subagents count as that session in the list a new
  session gets and in the word after an edit: an edit a subagent made is
  the session's, and a session whose subagent writes is working.
- A claimed file has one spelling (`./a/../b.rs` is `b.rs`), and a path
  through a link into the repository is inside it.
- The read hook names a file as the tools of a folder of repositories do.
- A definition grep runs where source codeglance does not outline lives.
- Transcripts are read a line at a time, not whole into memory.
- Every file codeglance writes goes through one atomic writer with a
  temporary name per write; the hook's memory of the board is owner-only.

## 0.2.5 - 2026-12-05

- **The server starts outside a repository too.** An agent started in the
  home folder, or anywhere no repository is, used to find no codeglance
  tools at all, since `serve` ended at once; the agents that keep one list
  of servers for every folder, such as Antigravity, met it first. Now the
  tools are listed and each answers where the server was started and to
  start the agent in a repository or a folder of them. The commands keep
  refusing as before.

## 0.2.4 - 2026-12-04

- **A board every agent in a repository shares**, whatever its tool:
  Claude Code, Codex, Antigravity or anything else that speaks MCP. Each
  running server marks its agent present; four new tools, `board`, `note`,
  `claim` and `release`, show who is here and what they claimed and noted,
  leave a note, and claim files (or a task) for up to eight hours, ended
  sooner by a release or the agent's server ending. The same from the
  command line under a given name (`codeglance board --as aider`). In
  Claude Code the hook brings it without asking: the board at the start of
  a session, what others wrote since at the next prompt or tool call, and
  who claimed a file just edited. Local files under
  `~/.cache/codeglance/board`, owner-only; what one agent wrote reaches
  another for orientation only.
  Codes in what an agent wrote that would clear the screen, fill the
  clipboard or turn a line around are shown as `�`, never sent on to a
  terminal.

## 0.2.3 - 2026-12-04

- **`recall` ranks by words alone, and better**: the embedding model's
  cosine made its answers worse, measured on 43 questions asked of past
  sessions in other words than their answers: across sessions the answer
  was in the first ten for 20 of them with the model and 33 without (MRR
  0.24 to 0.52), in one session for 38 and 41 (MRR 0.63 to 0.78). A search
  takes 0.2-0.7 s instead of about 5, and the hooks after a compaction no
  longer load the model. A Russian or Ukrainian word is cut to its first
  five letters, so its forms meet (`хранение`, `хранения`); this changes
  how text becomes words, so the code search counts its words once again
  too. The vectors older versions kept for each session are removed at the
  next compaction.
- **`recall` searches every session of the project**, not only the latest
  ten, every entry ranked by its words counted over all of them. The words
  of each session are kept (hashes and counts, no text) and read again only
  when its transcript changed: on 535 sessions and 10 GB of transcripts,
  104 MB of words. Sessions never indexed are read for up to 10 s a search,
  the latest first, and the answer says how many are left. A session's
  folder now lives 200 days after its last write.
- **Sessions hear of each other**: a session that starts gets the other
  sessions of the project, the latest first, one line each (working now
  or how long ago, title, branch, last prompt and last words), so it knows
  who works beside it or, with nobody working, what was done before. A
  session that edits a file hears when another session working now
  changed the same file in the last 15 minutes. Read from the last MiB of
  each transcript: about 0.3 s at the start on a project of 500 sessions,
  under 10 ms on a tool call. The `SessionStart` hook needs no `compact`
  matcher any more.
- **`stats` no longer counts a picture as a file read whole**: a Read of a
  PNG, JPEG, GIF, WebP, BMP or PDF is looking at a screenshot or a render,
  not looking code up, and a session that checked its renders showed
  hundreds of whole reads it never made.

## 0.2.2 - 2026-12-04

- **A range over most of a long file is refused like a whole read**: an
  agent refused once read the file anyway as Read with `offset: 1` and a
  `limit` of its length, which ran since only a Read with no offset was
  judged. A Read, or a plain `sed -n A,Bp FILE` in a Bash call, that takes
  80% of a long file's lines or more is refused like `cat`, and the
  reason names the lines it asked for. Replayed on 42,984 ranged reads
  from real sessions, it refuses 152 more, and nothing it refused before
  runs now.
- **The hook answers a grep for a definition inside a chained command**:
  `cd ~/shop && sed -n 1,40p a.ts; grep -n -A20 "export function total"
  b.ts; git status` was run as asked, since only a command that was one
  grep was judged, and agents chain nearly every grep. Each grep of the
  command is judged under the `cd`s before it, and when it is not the
  whole command the answer asks for it again with `codeglance read
  <name>` in the grep's place - for a command of up to 400 characters,
  past which sending it again costs more than the grep's lines. A grep
  inside `$( ... )`, `<( ... )` or `>( ... )` is not judged, and a `cd`
  inside one moves nothing after it. Both guards follow `cd ~` and
  `cd ~/dir`. Replayed on 18,889 definition greps from real sessions,
  the hook answers 1,171 of them (184 before).

## 0.2.1 - 2026-12-03

- Listed in the MCP Registry as `io.github.Rubilax84/codeglance`
  (`server.json`); mirrored on GitHub.

## 0.2.0 - 2026-12-03

- **Search ranks a chunk of three lines or fewer below the rest** unless
  it matches far better: constants, types and one-line constructors had
  crowded the functions a question was about out of the top ten. On 40
  held-out questions the right symbol is in the ten 78% of the time
  (70%) and first 42% (38%); on the 36 the weights were set on, first
  53% (47%).
- **The hook answers a grep for a definition**: `grep -rn "class Cart"`,
  `rg 'fn total'` and the like are refused with where the name is
  defined, as find_symbol lists it, when it is defined under the grep's
  paths; any other grep runs. The keyword says what the name must be
  (`fn total` is not answered by a field `total`); a phrase (`the class
  Cart`), a pattern that goes on to a value (`const store = inject`), a
  grep that filters the files (`--include`, `-g`, `-t`), one that counts
  or lists files (`-c`, `-L`, `-q`) and one piped to anything but `head`,
  `tail`, `sort` or `cat` run; the answer names only the paths the name
  was found under.
- The read guard's refusal of a Read no longer ends with advice for a
  Bash command, and a `cat` of a long file after a pipe (`ls | cat a.ts`),
  which prints it whole, is refused like any other.

## 0.1.0 - 2026-12-03

The first release.

- **Map and outline** (`list_projects`, `map_project`, `map_file`): the
  projects of a monorepo, a project one line per file, a file's classes,
  functions, types and methods with their line ranges, for TypeScript,
  JavaScript, Rust (impls by their type, inline modules, attributes) and
  Markdown (headings and numbered steps). Outlines are cached by git blob
  id.
- **Definitions** (`find_symbol`, `read_symbol`): where a name is defined,
  and its source in one call.
- **Semantic search** (`search_code`, macOS): CodeRankEmbed on the Apple
  Neural Engine, fused with BM25 of the words and the doc comments.
- **`codeglance similar`**: the closest existing code for each function a
  change adds, to catch a second implementation.
- **`codeglance review`**: for each definition a change adds or rewrites,
  where it is used and which tests name it.
- **`codeglance recall`**: a Claude Code transcript searched, the latest
  sessions of the project by default, and the hook that puts the closest
  entries back after a compaction.
- **`codeglance hook`**: a long file read whole is refused with its
  outline as the way in.
- **`codeglance stats`**: how the latest sessions looked code up.
- A folder of repositories answers as one; a worktree beside its
  repository is listed once.
