# Changelog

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
