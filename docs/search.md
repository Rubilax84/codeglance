# codeglance: Search, similar code, review and dead code

[Back to the README](../README.md)

## Semantic search

Agents write semantic queries in English and reply in the user's language.
Translate the intended behavior while preserving identifiers, paths and
literal strings. For example, “Где проверяют срок действия refreshToken?”
becomes `check expiration of refreshToken`. Search once in English.
Exact symbol lookups keep the original spelling in every language.

The agent supplies the English query. The CLI and MCP server accept the
query as supplied and make no translation service calls.

"Where is the code that retries a failed upload?" `search_code` embeds the
question with [CodeRankEmbed](https://huggingface.co/nomic-ai/CodeRankEmbed)
on the Apple Neural Engine, scores its words with BM25, and answers with
the ten best chunks:

```
search_code "save the order in the database"
libs/orders/src/orders.service.ts:57-98  method  OrdersService.save  4.612
libs/orders/src/order.repo.ts:12-30  function  insertOrder  3.587
...
```

For implementation work, request the first match and its context in one call.

```sh
codeglance search --context "save the order in the database"
```

The MCP equivalent is `search_code` with
`{"query":"save the order in the database","context":true}`.
The response includes three locations at most and an excerpt of the first
declaration (up to 40 lines and 2,800 source characters). The target limits
the ranked matches. Links can cross that target within the repository.
For long declarations, the excerpt keeps the opening lines and can jump
to a later match among the first 120 lines. Line numbers and ellipses
mark gaps. Different excerpts have different implementation IDs.

Codeglance checks the declaration's references against local and imported
definitions. It prioritizes names matching the query and lists up to five
direct dependencies. A Rust method counts where its type is imported, even
when its `impl` is in another file than the type. At depth two or more it follows up to two of these
functions or methods and shows up to five additional locations marked
`Via`. Cycles and repeated locations are skipped. It lists five uses per level and
five test locations. Set `--depth 1` through `--depth 5` with `--context`
to change the default of three levels. MCP accepts the same `depth`. The first 120
source lines supply candidate dependency names. Import evidence and local
bindings help filter unrelated matches. Dynamic dispatch, aliases and
ambiguous names can leave gaps. These links are navigation hints.
When a result depends on a class, interface or trait, context checks
up to two such dependencies for implementations and subclasses. It
shows up to three related implementation files. `Nearby config` identifies
recognized manifests in the nearest enclosing project directory.
`Possible test by filename` is a naming hint when there is no direct
test reference in that file. Neither hint proves a dependency. Only
paths are included for these hints.

### Task context

Use `codeglance search --task "save the order in the database"` or
`search_code` with `task: true` to include context and source excerpts
for the first direct test, one related type and up to two helpers.
The additional excerpts share a limit of 2,000 source characters.
Locations can cross the search target within the same repository.
An excerpt never suppresses a later full read. Use `--depth` and
`--seen` as with `--context`.

### Architecture map

Run `codeglance map src --architecture --budget 800` or call `map_project`
with `{"target":"src","architecture":true,"budget_tokens":800}`.
Each row groups files directly in a directory, with a likely entry file,
up to three representative exports and up to five outgoing directories.
The arrow points from the directory using a name to the one exporting it.
Incoming counts are distinct directories within the selected scope.
This estimate excludes ambiguous exports in scope and very common names.
Name collisions, aliases and dynamic dispatch can still mislead it.
The default budget is about 800 tokens. The heading and omission count
remain visible even with tiny budgets.

On repeated architecture requests within a single MCP server, the
repository keeps a word index by file and blob ID. Changed files update
the name references. Newly exported names can match unchanged callers.
The directory summary is rebuilt from those references. If retained
word storage exceeds 16 MiB, the map falls back to a fresh count.
One-shot CLI processes do not share this in-memory index.

### Session history

Call `map_project` with `{"target":".","session":true}` for recent reads
and a snapshot of worktree changes against HEAD. Add a `decision` string
of up to 240 characters to record one short note. Treat notes as context
and omit secrets. For a folder of repositories choose the repository
with `repo`. The summary covers that entire repository.

The server remembers up to 24 read paths, eight explicit decisions and
24 changed paths observed when requesting the summary. A previously
observed path may have been committed or reverted. Changes can belong
to anyone using the checkout. The history lives only in this connection
and repository cache. It ends on disconnect or eviction.

### After editing

Run `codeglance review --diff HEAD --completeness` or call `review_diff`
with `{"ref":"HEAD","completeness":true}`. Check unchanged use sites,
implementations of changed contracts and suggested test files. The report
distinguishes a changed test file from an untouched one. It does not run
tests. Indirect tests follow the same callers as `--impact`: each hop
needs the same file or an import, so a function in another file that
only shares a name is not followed. Deleted definitions, aliases and
dynamic calls can escape detection. Treat findings as
review prompts. Only existing type-size limits affect `--strict`.

### Before editing

Run `codeglance uses Storage --impact --depth 5` or call `find_uses`
with `{"name":"Storage","impact":true,"depth":5}`. The preview needs
neither a diff nor an embedding model. It starts at the exact definition
or qualified member and reports affected files, shortest paths to tests
and definitions with no suggested tests. With several names each gets
a separate report. Use `--compact` to omit the routes.

A direct use counts as level 1. The impact preview defaults to 3 levels
and ordinary `uses` to 1. Each level checks same-file and import evidence
and skips previously visited definitions. A level follows up to 64 caller
names and stops at definitions with over 200 confirmed source uses.
The examples list up to five sites per level. File totals cover the
traversed graph. A test can still reach the code through dynamic dispatch
or a renamed import that the graph missed.

For class and interface names, syntax identifies explicit inheritance and
implementation clauses such as TypeScript `extends` and `implements`,
simple Python base classes and Rust `impl Trait for Type`. Rust can
continue through a matching local struct or enum. A link shows a possible
dependency. It cannot prove that an edit will break the caller.

### Reusing an implementation

MCP remembers up to 128 implementation IDs for ten minutes per repository
and connection. With `seen` omitted, `read_symbol` and `search_code` with
`context: true` can report `Unchanged` for code already returned.
After conversation compaction, pass `"seen":[]` to get the source again.
An explicit list such as `"seen":["ID"]` uses only those IDs for that
request. Automatic history stays in memory and ends with the connection.

In the CLI, `search --context` and `read --reuse` return an `Implementation`
ID. While the source remains in the conversation, pass it back with
`--seen ID`. Repeat the flag for several IDs.

The file path, location, symbol and full declaration text determine the
ID. A changed declaration is shown again even if only its hidden tail
changed. A shortened search excerpt cannot suppress a longer read.
Links are recalculated on each context request.

### Background indexing

After a successful MCP code search in a repository, the server checks
for changes every three seconds and processes up to four queued paths
per check. The initial full index still uses `codeglance index`.
Set `CODEGLANCE_BACKGROUND_INDEX=0` before starting the MCP server
to disable polling. CLI searches do not start a background worker.

### Candidate selection

For descriptive English queries, search considers up to 64 candidates
before returning ten. It keeps the first three results from the original
ranker, which supply the implementation context. If no new candidate
enters an existing ten, that list retains its original scores and order.

Requests for types and modules favor matching declarations. For errors,
branches and calls, a second pass checks up to eight candidate spans
for signals such as a conditional throw, a return within a function
that branches, or a call sharing a query term. Grammar regions exclude
comments, string contents and imports. The signals estimate behavior
without executing code or proving control flow. Search falls back to
its other signals when source or grammar information is missing.
Short queries, quoted text, paths and explicit test requests bypass
this pass. Exact name matches retain the previous ranking.

### Ranking related definitions

For descriptions of six or more words, a close candidate can move ahead
of a helper it references when its name better matches the query. The
check uses code locations and local or import evidence. If several
matching constants belong to one type, the type can move ahead of them.
These checks only reorder existing results.

### English query expansion

Close matches in the top ten can move up when declaration names support
a programming synonym alongside another matching term, or an acronym
such as JWT for “JSON web token”. The original embedding stays the same.
Single identifiers, paths and double-quoted or backtick queries bypass
this step.

### Search setup and ranking

- **Set-up (macOS only):** download the ready Core ML model once (252 MB);
  it is checked against its SHA-256 before anything is unpacked, and put
  where codeglance looks by default:

  ```sh
  codeglance model
  ```

  It is [CodeRankEmbed](https://huggingface.co/nomic-ai/CodeRankEmbed)
  (MIT) as [scripts/coreml](../scripts/coreml/README.md) converts it, with its
  tokenizer and `LICENSE.txt` (its MIT licence, and the Apache 2.0 licence
  of Snowflake's Arctic-Embed-M-Long it was trained from). To make it
  yourself instead, follow that README. Either way it lands in
  `~/.cache/codeglance/`, where codeglance looks by default; elsewhere,
  pass `--model <path to .mlpackage>` (or set `CODEGLANCE_MODEL`), with
  `tokenizer.json` beside it or `--tokenizer <file>`. Another model
  converted by those scripts (`--model <name>`) comes with `<name>.json`
  beside its package: the id its vectors are cached under, their length
  and the words put before a question; a package without one is
  CodeRankEmbed, one that cannot be read is refused. Qwen3-Embedding-0.6B
  and papr-embed-code-1-0.6b were measured that way (#17): better in
  Python, worse in Rust and TypeScript and over all, at four times the
  size ([the evaluation set](../eval/README.md)). Without a model the
  server does not list `search_code` at all; on other systems it builds
  and runs without it.
- **What is embedded:** every TypeScript, JavaScript, Rust, Python, Go, Java, Vue, Svelte and Astro file git knows, cut
  along its outline: one chunk per top-level function, type and const, a
  class as one chunk of all its lines (cut at 4 KB like any chunk) plus one
  chunk per method (with the class line for context), an `impl` block or a
  module as its header plus one chunk per member, a file without
  declarations as one chunk. A class used to be its header alone: for
  `class Proxy:` that was one line with nothing a question describing the
  type could match, and a chunk of three lines or fewer ranks lower (#16). Each chunk starts at
  the comment right above its declaration, the plain words a question
  most often shares. A chunk is read up to 4 KB; the model reads its first
  512 tokens.
- **How it ranks:** every chunk of the scope gets three signals - the
  cosine of its vector with the question's (as a standard score over the
  scope), BM25 of the chunk, and BM25 of its whole file (each over the
  question's words: identifiers split at case, `_`, `-` and digits,
  common English words dropped, plurals folded). The score shown is
  `cosine z + 0.5 x chunk BM25 / best + file BM25 / best`, less 1 for tests,
  specs, stories, fixtures and mocks (`*.spec.*`, `*_test.go`,
  `test_*.py`, `*_test.py`, `*Test.java`, `*Tests.cs`, a `tests/` folder
  and the like), so they come after the code they exercise, and less 1 for a chunk of three lines or fewer (a constant, a
  type, a one-line constructor: mostly names, close to many questions and
  the answer to few). For requests such as `tests for saveOrder`,
  `где тесты для saveOrder` or `тести для saveOrder`, test files gain 1
  instead of losing 1. Stories and mock and fixture directories keep
  their penalty. When indexing during a search, test files also win
  ties on matching words before file size decides. This heuristic uses
  whole words and file paths. In Rust the ranking also recognizes symbols
  under `tests.` in ordinary source files. The initial indexing order
  only knows the file path and text.
  For queries with six or more whitespace-separated words, both BM25
  weights drop to a quarter of their usual values. The penalty for short
  chunks drops to 0.5, and the adjustment for test files and inline Rust
  tests doubles. This lets meaning carry more weight when the words of a
  long description happen to match unrelated code in the same file.
  For these longer queries, if several chunks are within 0.25 of the
  leading score, the best chunk BM25 among them can break the tie.
  It must exceed 1.5 times the next best chunk BM25 in that group.
  Its bonus is `0.25 × (1 − runner-up BM25 / best BM25)`.
  A longer description that starts by asking for a particular kind of
  declaration adds 0.6 to matches of that kind. For example, “maximum
  number of clients per worker” favors constants, while “check the
  maximum number of clients” does not.
  A second semantic pass can resolve close results for descriptions
  starting with a recognized operation such as `throw`, `convert` or
  `decode`. It runs only when the leader's name lacks a matching verb
  and a challenger within 0.6 points names that operation. The local
  model embeds a short description of the operation and compares it to
  existing chunk vectors. A matching challenger gains six times its
  positive cosine advantage, capped at 0.6. A failed second embedding
  leaves the original ranking intact.
  When the entire query names a declaration, the declaration gains 4
  for an exact name or 3.5 if it matches after ignoring spaces, underscores
  and ASCII case. For example, `saveOrder()`, `save_order` and `save order`
  all favor the definition of `saveOrder` over its callers. A qualifier
  such as `Cart.` or `Cart::` must also match. A longer question such as
  `where is saveOrder called` gets no bonus for mentioning the name.
  On 36 plain-language questions about one TypeScript
  monorepo the formula of 0.9.1 (chunk 1, file 2, short chunks less 2) put
  the right symbol first 53% of the time (cosine alone: 19%) and in the
  ten 89% (47%); on 40 more, written apart and never tuned on, 42% and
  78%. That repository and those questions are not public; the repeatable
  measure is the [evaluation set](../eval/README.md), 120 questions about
  four public repositories in Rust, Python and TypeScript, pinned by commit
  (`codeglance eval`). On it the formula of 0.9.1 put the answer first 40%
  of the time and in the ten 78%, the cosine alone 46% and 81%; tuned on
  its `tune` half (#12), the formula at that time scored 44% and 81%, and on the
  `held` half, never tuned on, 47% and 85% against the cosine's 45% and
  83%. In a paired run on the pinned corpora, adding the name bonus
  raised first-place hits from 17 to 22 of 30 on `identifier_questions.jsonl`
  and top-ten hits from 28 to 29. Mean reciprocal rank rose from 0.71
  to 0.82. On the 120 plain-language questions both runs scored 48%
  first, 83% in the ten and 0.60 mean reciprocal rank.
  After adjusting for descriptions and inline tests, first-place answers
  rose from 57 to 65 out of 120. Top-ten accuracy reached 88% and MRR
  reached 0.64. On the 60 held-out questions alone, first place rose
  from 29 to 32 and top-ten hits from 53 to 55. This initially cost
  ripgrep one first-place answer (6 of 20, down from 7). Breaking close
  ties by local word matches then raised ripgrep to 8 of 20 and the
  total to 67 of 120 (56% first, 88% in the ten, MRR 0.65). Both gains
  were on the tuning split. The held-out split and the 30 name queries
  kept their aggregate scores.
  Adding the declaration preference raised first place from 67 to 70 of
  120 (58%), with 37 of 60 on tune and 33 of 60 on held. Top-ten accuracy
  stayed at 88% and MRR rose from 0.65 to 0.67.
  Operation reranking raised first place to 73 of 120 (61%) and MRR
  to 0.68. All three gains came from httpx on tune. Held stayed at
  33 of 60, name queries at 22 of 30 and top-ten hits at 106 of 120.
- **The CLI:** `codeglance index [target]` embeds whatever is not embedded
  yet (progress on stderr, then files, chunks and seconds);
  `codeglance search <query> [--target <target>]` prints what the tool
  answers. A search embeds missing files itself for up to 3 seconds, those
  whose path and text hold the most of the question's words first, so a
  first search in a large repository spends them on likely answers rather
  than on what sorts first; then it ends with `N files not indexed yet:
  run codeglance index`.
- **The vectors** are kept like the outlines, by blob id and model, in
  the repository's cache folder under `vectors-v1/` as f16, and the word counts of
  every chunk in `terms-v1/` (counted without the model, so never left
  for later); both are ranked by brute force (no approximate index). The
  compiled model is kept beside the `.mlpackage` as `.mlmodelc`, with a
  `.lock` by which processes compile and load it in turns. The
  question is never written anywhere.
  When building a file with multiple chunks, the disk cache also keeps a
  checksummed `.rows` file keyed by path hash and model/chunker version.
  It points to a cached blob and lists hashes of the exact strings passed
  to the embedder. After an edit, only unmatched chunks need embedding.
  Line ranges always come from the new outline. A missing or invalid
  hint falls back to a full file build. `index` reports reused chunks in
  changed files separately from whole-file cache hits.

## Similar code

A code review should catch a second implementation of something the
repository already has. `codeglance similar` shows, for every function,
method or class a change adds or rewrites, the three closest chunks
elsewhere in the repository; whether one is a duplicate or only looks like
one is for the reviewer to judge, so there is no verdict:

```
$ codeglance similar --diff origin/dev
libs/billing/src/standing.ts
  9-28 billingStateFor
    0.57 libs/settings/src/billing.state.ts:71-90 billingSummaryOf
    0.52 ./billing-grace.ts:31-61 resolvePaymentStanding
    0.46 libs/orders/src/order-due-state.ts:16-23 orderDueStateOf
```

A reviewer (an agent, through Bash) runs it on the branch, reads the
lines of each neighbour and asks: does this do what the new code does?
Here the second one does - the same grace-period rule, renamed - so the
change should call `resolvePaymentStanding` instead.

- `--diff <ref>`: the chunks of code whose lines overlap
  what `git diff -U0 <ref>` added in the working tree, untracked files
  whole; lines only deleted add nothing. A class's chunk holds its
  methods' lines too, so it counts only for its own lines outside them (a
  field, its header): a change to a method probes that method alone. `<path>...` instead: every chunk
  of those files or directories. An absolute path to a file outside every
  git repository is read as it is, to try a snippet.
- Each chunk is embedded as code (cached vectors are used when its file is
  indexed) and compared by cosine with every embedded chunk of the
  repository except its own file's and tests'; one chunk per file, the
  best three, none under cos 0.35 (0.9 for a chunk under 3 lines, so a
  one-line constant shows only a near-copy). An interface, a type or an
  enum is compared only with another of them and lists only a near-copy
  (cos 0.9): shapes with like fields score like rewrites, and a shape is
  never a second implementation of a function. Each file is named once,
  a neighbour in its directory as `./file`; on a 59-file diff that halved
  the output (45 KB to 23 KB) and kept all 24 rewrites found. Tests, specs, stories,
  fixtures and mocks of the repository are neither probed nor offered as
  neighbours. Files not indexed yet are counted.
- Measured on a TypeScript monorepo (28k chunks): 24 functions rewritten
  from existing ones (renamed, restructured) found their original in the
  three 24 times, first 17 times, at cos 0.38-0.78; functions that only
  look like an existing one (same inputs, other result) score the same, so
  the reviewer gets both. Random pairs: median 0.11, 1.7% at 0.35 or more.
  Fusing BM25 of the chunk's words moved the original first in 20 of 24
  but not into the three more often, so it is left out. One file takes
  about 0.3 s, a 30-file diff under 2 s.
- It writes nothing: a probe's vector is not cached. `--diff` resolves the
  ref with `git rev-parse` first and refuses one that starts with `-`.

## Review map

See [Reading uses and reviews](tools.md#reading-uses-and-reviews) for the labels used by `--compact`.

`codeglance review --diff <ref> [--compact]` walks a change the way a reviewer does:
for each function, method, class, type or const it adds or rewrites since
`<ref>` (uncommitted edits and new files included, tests left out), where
it is used and which tests name it. A definition no test names, or that
nothing uses, is the first thing to look at. A file moved is compared with
its old path: only what changed in it is listed.

```
libs/orders/src/lib/order.ts
  16-40  function  toTotal
    used   3 in 2 files: apps/shop/src/cart.ts:40 Cart.orderAll, 52 Cart.reset; apps/shop/src/api.ts:12 handler
    tests  none names it
  44-58  method  Basket.add
    used   1: apps/shop/src/cart.ts:61 Cart.fill
    tests  2: libs/orders/src/lib/basket.spec.ts:8, 19
```

Of a class it lists the members the change touched, and the class itself
when only its own lines or its constructor changed. A use is the name as
an identifier in code, read with the language's grammar: not in a comment,
a string, an import, an object key or a local binding, and not in a file
that declares its own symbol of the name without importing the defining
one. A method needs its type (`Type::m`, `Type.m`, `Self::m` in its
`impl`, or a call on a value in a file that names the type), so `Arc::new`
is not a use of `Session::new`. A Rust method in an `impl` away from its
type (`src/cart/sum.rs` for a `Cart` of `src/cart/mod.rs`) is imported with
the type. A call on a value in a file that imports the module but never
names the type (`self.cart.total()`) is a name only. Uses in the defining
file or a file that imports it are listed as `used`; the rest, which may be another symbol of
the name or a use the import rules cannot follow, after them as `used by
name`. An import that renames it (`from shop import helper as h`,
`import { total as sum }`, `use shop::total as sum`) is not followed: it is
listed as `used imported as  h in app/use.py:1`, and the definition is
then `none by its own name`, never `nowhere else`. A JavaScript or
TypeScript default export is listed the same way under each name a default
import of its module gives it (`import Widget from './widget'` as
`imported as  Widget in src/page.ts:1`), the module told by its file's
name, or its folder's for an `index` file. A language without a
grammar is matched by name, as before.

The callers are then followed up, by name like the uses: the symbols that
use a caller of the definition, and theirs, two levels by default
(`--depth 1` to `5`; `review_diff` takes `depth`). Two lines say what that
reaches, only when it reaches more than the direct uses:

```
    callers  2 up: Shop.checkout, handler; 3 up: main
    tests reached  3, closest first: libs/orders/src/lib/order.spec.ts:8 (names it), apps/shop/src/shop.spec.ts:30 (2 up), apps/shop/e2e/buy.spec.ts:4 (3 up)
```

A test is listed once however many of its lines name a caller. A test
that names a caller two levels up exercises the change through it,
so a definition no test names may still be tested. It is approximate both
ways: a caller is found by its name, not through types or imports, and a
name that stands in more than 200 places (`new`, `run`), or past the 64
names one level looks up, is not followed but counted (`1 not followed`).
Each level past the first reads the code once more. A Rust
`#[test]`, or a module under `#[cfg(test)]`, is a test where it stands, and
is not reviewed itself. It reads every file of code
once, about a second for 7,000 files and 37 MB, and needs no model; for a
second implementation of what the change adds, run `codeglance similar`
beside it.

Each type the change grows is then measured whole, because a change that
is clean as a diff can still add the twentieth method to a type that
already does several jobs. A struct is counted with every `impl` of it,
in whichever files they are (a trait's `impl` apart), a class with its
members; fields are the named fields of a struct, or a class's fields and
its constructor's parameter properties. A TypeScript class's injected
dependencies are counted apart, as deps, each member once: a field set by
`inject(...)`, and a constructor parameter, a property or not, typed with
a class (a named type starting with an uppercase letter, `Api`,
`Repository<User>`); they are shown after the fields when there are any
(`2 fields, 7 deps`). Past 15 methods of its own, 10 fields or 6 deps it is
asked whether it still does one job, and every part is listed for a SOLID
verdict that reads all of it:

```
Types it grows, whole: read every part before a SOLID verdict
  Dashboard  struct  5 fields, 47 methods, 1015 lines in 11 files  past 15 methods: one job still?
    src/ui/dashboard/absent.rs:19-84; src/ui/dashboard/board.rs:42-83; src/ui/dashboard/details.rs:21-165; … 8 more files
```

Of two types of one name, the change grows the one whose file shares the
most folders with the changed file, and each `impl` goes to the one
nearest it. The files are those the uses pass already found naming the
type, so the measure costs one outline lookup each.

`codeglance review --pr <N>` is the same review of the pull request (GitHub)
or merge request (GitLab) number N that is checked out, measured from where
its branch left its target branch: `origin` says which forge it is (github.com,
gitlab.com, or a host with `gitlab` in its name; any other is refused, with
`--diff` as the way out), and `gh pr view` or `glab mr view` says the target
branch and the head commit. It refuses when `HEAD` is not that head
(`gh pr checkout N` / `glab mr checkout N` first) or when `origin/<target>`
was not fetched (`git fetch origin <target>`); it fetches and checks out
nothing. One `gh`/`glab` call (20 s at most, no shell, the number an integer,
its stderr never printed) and two `git` calls come before the review. `--pr`
and `--diff` exclude each other, and `--strict` works with either. The MCP tool
`review_diff` takes only a ref: a tool that is read-only and offline stays so.

`--strict` makes the measure a gate for CI: stdout is the same, and when a
type the change grows is past a limit the command exits with status 2 (1
stays an error, such as a bad ref) and names each limit on a line of
stderr:

```
src/ui/dashboard.rs: Dashboard has 47 methods, past 15
```

The same review is the MCP tool `review_diff`, so an agent gets it
without thinking of the command.

### Test impact

Run `codeglance review --diff HEAD --impact --depth 3` to prioritize test
files for the working tree. For a branch, replace `HEAD` with its base.
The MCP equivalent is `review_diff` with
`{"ref":"HEAD","impact":true,"depth":3}`. Add `--compact` on the CLI to
omit the individual paths through callers. The usual `--strict` checks
still apply. No tests are executed.

For example, a test two steps from a change might appear as

```text
  src/mid.spec.ts  distance 2  changed 1
    src/core.ts:1 core -> src/mid.ts:2 mid -> src/mid.spec.ts:2
```

Each file appears once. Its distance is the shortest path from a changed
definition. At equal distance, files reaching more distinct changes come
first, then paths sort alphabetically. The full report gives one shortest
route per change and test file. Intermediate lines point to declarations.
The final line points to a reference in the test file. The report also
lists changed definitions without a suggested test and source files with
uses.

Each step requires a same-file reference or evidence that the file
imports the defining module. The graph is built on demand, keyed by file,
line, owner and name. It follows at most 100 changed definitions and 64
distinct callers per additional level. Above 200 confirmed non-test sites
for a definition, expansion stops there. Depth defaults to two and ranges
from one to three. Unresolved callers and limits are reported.

Use this as a shortlist. Name-only matches, renamed imports and probable
local bindings are left out. Imports alone cannot establish the runtime
target. Dynamic dispatch, deleted definitions, unrecognized test layouts
and tests that invoke a binary can escape detection. Keep the full suite
for verification.

## Dead code

`codeglance dead [target]` (the `dead_code` tool) lists the top-level
definitions of the code in a project, a directory or the whole repository
that no other file names and that their own file names only where it
declares them:

```
src/lib/legacy.ts
  12-30  function  oldTotal
src/util/strings.rs
  4-9  function  pad_left
2 definitions in 2 files. No other file names these, and their own file only declares them. Found by name, so approximate: ...
```

Left out as wired from outside the code: test files, entry files
(`main.rs`, `lib.rs`, `index.ts`, `__init__.py`, `public-api.ts` and the
like) and everything in them, `main`/`init`/`setup`, the members of a class
or an `impl` (a trait's methods are called through it), and a definition
under a decorator (`@Component`, `@app.route`) or an attribute other than an
inert one (`#[tokio::main]`, `#[no_mangle]`, `#[cfg(...)]`; `#[derive]`,
`#[allow]` and the like do not count). Overloads are one entry.

It is found by name, in one read of every file of code: a name in a
comment, a string or another symbol of the same name keeps a definition off
the list, and a use the name cannot show is missed - a renamed import, a
library's API exported whole (`pub mod`, `export *`) and never named
inside, a name built at run time or read from a template or a config file.
The list is where to look, not what to delete.
