# codeglance: The tools

[Back to the README](../README.md)

## The tools

Every tool is also a CLI command that prints the same text:
`codeglance projects`, `codeglance map <target>`, `codeglance file <path> [--compact]`,
`codeglance find <name>... [--in <target>]`,
`codeglance read <name>... [--in <target>]`,
`codeglance uses <name>... [--depth N] [--compact]`, `codeglance dead [target]` (and `codeglance similar` and
`codeglance review`, see [Similar code](search.md#similar-code) and
[Review map](search.md#review-map); `codeglance stats`, see
[Usage stats](reference.md#usage-stats); `codeglance board`, `note`, `claim` and
`release`, see [A board for every agent](board.md#a-board-for-every-agent);
`codeglance model`, see [Semantic search](search.md#semantic-search);
`codeglance agy-allow [--server NAME] [--board]` prints as one JSON array the
permission rules `mcp(NAME/tool)` of every tool that only reads, for an
agent's launcher to allow, and needs no repository; `--board` adds the
board's four tools, which write to the board and never to the repository:
an agent started with nobody to ask stops at its first `board` call without
them, and the server's instructions tell it to make that call; `codeglance skill` prints
the agent skill, see [A skill for the agent](setup.md#a-skill-for-the-agent), and needs
no repository), with
`--repo <dir>` to look at another repository. A path a command is given is
relative to the current directory, as in a shell (`codeglance file a.ts`
in `sub/` reads `sub/a.ts`), and still goes through the guard: one that
leaves the repository is refused. A `--in` target, a `map` target or a
claim that names nothing in the current directory is taken as given (a
project's name, an alias, a path from the root). Run from outside the
repository (with `--repo`), paths are relative to its root. The MCP
tools take paths relative to the root.

Over MCP, `list_projects`, `map_project`, `map_file`, `find_symbol`,
`read_symbol`, `search_code`, `dead_code`, `find_uses` and `review_diff` also take an optional `repo`: the absolute
path of a repository at or under the folder the server serves (one of a
folder of repositories, or one nested in the served repository), so the
agent asks about it alone instead of falling back to grep. A relative
path, one with `..`, one that is no repository and one outside the served
folder (a symlink there that leads out included) are refused with a
message. The answer's first line is `repo: <path>`, so
it is never taken for the served repository's; paths stay relative to that
repository, whose caches are kept like the served one's (*The cache*). Up to four
other repositories are kept ready, the least recently used dropped first;
`search_code` reuses the model the server already loaded. The board's
tools stay on the served repository.

In a folder of repositories the repository can be said by a path instead,
and `repo` is then not needed: the `path` of `map_file`, the `target` of
`map_project`, `find_symbol`, `read_symbol`, `search_code` and `dead_code`,
and the `path` of `review_diff`, absolute or from the folder
(`smip-backend/src/x.ts`). Such a path is judged as `repo` is, on its real
path: one outside the folder, with `..`, or leading out through a link is
refused, and so is a `repo` that names another repository than the absolute
path does (a relative path is then the repository's own). The lookups keep
answering over the whole folder, their paths starting with the repository's
directory; `review_diff` and `find_uses` read the changes and uses of one
repository, so they take it from the path (`review_diff`) or from `repo`,
and a call that names neither is answered with the repositories there are:
`...inside the repository; here: smip-backend, spikerz-vault`.

**list_projects** - the projects of a monorepo, from its `project.json`
files: name, root, tags and the import alias from `tsconfig.base.json`.

```
orders  libs/orders  [scope:orders, type:data]  @acme/orders
orders-ui  libs/orders/ui  [scope:orders, type:ui]  @acme/orders-ui
shop  apps/shop  [type:app]
```

**map_project** `target`, optional `budget_tokens` - one line per file of a project (by name or
alias), a directory, or one file: its line count and its exported
symbols with line ranges. A repository without `project.json` files works
the same with a directory.

```
project orders  libs/orders  4 files
project.json  21
src/index.ts  3
src/lib/order.ts  44  interface Order L1-12; type OrderId L14-14; function toTotal L16-40
src/lib/orders.service.ts  212  @Injectable class OrdersService L8-212
```

With `budget_tokens` (`codeglance map <target> --budget N`) a project of
any size fits: every file of it is outlined, the files are ranked by how
many other files of the repository name what they export, and each file's
definitions by the same count, and the most named are written first until
about N tokens (four bytes each) are spent. The last line counts what was
left out. Names are matched as words, so another symbol of the same name
counts too; a name in more than a tenth of the code files (and over 20 of
them), such as `read` or `parse`, is taken for others' and ranks nothing.
The ranking costs one more read of the repository's code.

```
dir libs/orders  4 files
src/lib/order.ts  44  named in 9  function toTotal L16-40; interface Order L1-12
src/lib/orders.service.ts  212  named in 3  @Injectable class OrdersService L8-212
Most named first (by name, approximate); left out for 60 tokens: 2 files, 1 definitions.
```

**map_file** `path` - every class, interface, type, enum, function and
top-level const of one file, with methods, the constructor, getters and
setters under their class. A range starts at the decorators; when the name
is further down, its line follows: `@Module class AppModule L12-60  (declared
at L58)`. A class, a struct or an `impl` says what it holds after its
range, counted from the outline already parsed: `class X L362-3510  48
fields, 95 methods, 14 injects`. A struct counts the methods of every
`impl` of it in the file (its own and a trait's, under the same parent);
the `impl` line counts its own. Injects are a class's injected dependencies,
a constructor parameter typed with a class or a field set by `inject()`,
apart from its fields; none is said when there are none, and a type that
holds nothing (`struct Marker;`) says nothing. A comment that begins
`WHY:`, `NOTE:` or `SAFETY:` is an entry too, under the definition whose
lines hold it (at file level when none does), with its line and the first
line of its text, cut at 100 characters: `SAFETY L31: the buffer was
checked above`. The marker is read at the start of the comment's text,
after `//`, `///`, `//!`, `#`, `/*` or a block's `*`, in capitals and
followed by a colon; a string that contains one, `why:` and a marker in the
middle of a comment are not notes. Markdown has none. `codeglance file`
prints the same.

```
export interface Order L1-12
export type OrderId L14-14
export function toTotal L16-40
const VAT L42-42
44 lines
```

**find_symbol** `names` (or `name`), optional `target` - where a name is defined: exact
matches first, then names starting with it in any case. Several names
at once, as for `read_symbol`.

```
libs/orders/src/lib/order.ts:1  interface  Order
libs/orders/src/lib/order-line.ts:3  class  OrderLine
apps/shop/src/cart.ts:40  method  orderAll  (in Cart)
```

**read_symbol** `names` (or `name`), optional `target` - the source of a definition by
its exact name, or `Class.method` for the method of one class: the lines
numbered from its decorators, at most 3 definitions of the name and 120
lines of each. One call where an agent made two, `find_symbol` and then a
read of the range. To edit the code the agent still reads the file: its
editor wants the file read first. Without the exact name, it lists the
names that start with it.

Several names in one call: `names` is an array of strings,
`["Cart.total", "OrdersService", "save"]`, in `find_symbol`, `read_symbol`
and `find_uses` alike. The older `name` is still taken: a string that may hold
several names separated by spaces or commas (a list of strings is taken too).
Each element of a list, and each command-line argument, is one name whole:
a Rust `impl` block is named `Embedder for CoreMl`, and `names:
["Embedder for CoreMl"]` or `codeglance read 'Embedder for CoreMl'` reads it.
Giving both is an error, and so is an empty `names`; neither is `required` in
the schema, since a top-level `anyOf` is refused by some clients. On the command line,
`codeglance read Cart.total OrdersService save` on the command line. Each
answers as it would alone, one after another with a blank line between;
a name with no definition takes one line (`no definition of `save``, or
how many names start with it), and so does one whose lookup failed, while
the others still answer. At most 8 names a call and 600 lines together:
the names past either are named at the end, to ask in another call. One
name answers exactly as before. An agent that wants three definitions
makes one call, where it used to grep for all three in one pattern.

```
apps/shop/src/cart.ts:40-44  method  orderAll  (in Cart)
40	  orderAll(): Order[] {
41	    return this.lines
42	      .filter((line) => line.quantity > 0)
43	      .map(toOrder);
44	  }
```

**search_code** `query`, optional `target` - code found by what it does,
when the agent does not know a name (see [Semantic search](search.md#semantic-search)).

**review_diff** `ref`, optional `depth` - the text of `codeglance review
--diff <ref> --depth <depth>`: each definition the change adds or rewrites
with its uses and tests, the callers of its callers and the tests reached
through them, and
each type it grows measured whole (see [Review map](search.md#review-map)). The ref
is checked as `--diff`'s is; in a folder of repositories it refuses, as the
command does.

**find_uses** `names` (or `name`, as above), optional `depth` - the text of `codeglance uses
<name> --depth <depth>`: the definitions named exactly so, where each is
used, the tests that name it and, past depth 1 (to 3, default 1), the
callers of its callers and the tests reached through them. It is the pass
`review_diff` makes of each definition a change adds, for any name: ask it
before changing a function, in place of a grep for the name. Uses are found
by name, never by type or import, so a common name (`new`, `run`) gathers
other types' calls; `Class.method` takes one of several definitions, and
several names (`names`, or arguments) answer in one call as `read_symbol`'s do
(8 a call). A name with more than 5 definitions follows the first 5 and
names the rest; each list of places shows 5 files and 5 lines of each, then
counts what it left out. It takes `repo`, like the lookups, and reads
nothing but the repository. The command's exit status for scripts
(0, 3 ambiguous, 4 nothing found, also of `find` and `read`) is in
[Exit codes](reference.md#exit-codes-of-find-read-and-uses).

**dead_code** optional `target` - the text of `codeglance dead [target]`:
the definitions nothing seems to use (see [Dead code](search.md#dead-code)).

**board**, **note** `text`, **claim** `files`, optional `why` and
`minutes`, **release** optional `files` - the board the agents in the
repository share (see [A board for every agent](board.md#a-board-for-every-agent)).

A Markdown file (`.md`, `.markdown`) is outlined by its headings, nested by
level, and under them each numbered item that starts a line and runs over
more than one: the steps of a playbook or a runbook, which an agent
otherwise finds with `grep -n '^2\.'`. A section runs to its last line
of text before the next heading of its level or above; nothing inside a
fenced code block counts.

```
section Release runbook L1-212
  section Before the release L9-120
    item 1. Freeze the branch L11-24
    item 2. Run the checks once, uncached L25-61
  section Rolling back L122-212
```

A heading is no definition: `find_symbol` and `read_symbol` answer from
code only, search does not embed documents, and the read hook lets a long
document be read whole.

Languages: TypeScript (`.ts .mts .cts`, `.tsx`), JavaScript
(`.js .mjs .cjs .jsx`), Rust (`.rs`), Python (`.py .pyi`), Go (`.go`) and Java (`.java`),
through tree-sitter, the script blocks of Vue (`.vue`), Svelte (`.svelte`)
and Astro (`.astro`, with its frontmatter), and Markdown. A TypeScript
`namespace`, `module 'x'` and `declare global` are modules holding what
they declare, a variable is labelled `const`, `let` or `var` as it
is declared, and a destructuring declaration (`export const {
useGetOrdersQuery, actions: orderActions } = api`, `const [a, ...rest] =
pair()`) outlines each name it binds, nested patterns, defaults and rest
included; a Python class holds the classes declared in it, a
definition under `if`, `try` or `with` is outlined where the statement
stands, and a file nested deeper than the parser follows keeps the
definitions that start a line. In Java a record is
a class, an annotation type an interface, a `static final` field a constant
and `public` is `export`. A script block is read as TypeScript with
`lang="ts"` (always in Astro), otherwise as JavaScript; a `</script` inside
a string ends its block early.
C# (`.cs`) is outlined once its grammar is installed (see *More languages*):
namespaces, block or file-scoped, hold their types; classes, structs,
interfaces, enums, records (`record struct` as a struct) and delegates (as
a type), their constructors, methods and properties (as methods), `const`
and `static readonly` fields as constants, attributes as the decorator and
`public` as `export`. Without it a `.cs` file shows its line count and one
line saying how to install it.
Every other file shows its line count. In Rust an `impl` is named by its
type (`impl Cart`, `impl Display for Cart`), its methods under it, so
`read_symbol Cart.fmt` finds a method in either; an inline `mod` holds its
items, the attributes above an item are shown before it (`#[cfg(test)]
mod tests`), and `pub` is shown as `export`. A new language is one more `Outliner` in
`src/outline`.

## More languages

A grammar can weigh more than the rest of the binary (C#'s alone would add
7 MB), so some are not compiled in: each is a shared library codeglance
loads the first time it outlines a file of that language. C# is the first.

```sh
codeglance grammar list                  # each language: installed, where, built for this platform
codeglance grammar add csharp            # download it (or --from <file> built by scripts/build-grammars.sh)
codeglance grammar remove csharp
```

They live in `$CODEGLANCE_GRAMMARS`, else `~/.cache/codeglance/grammars`
(beside the model), named by language and ABI (`tree-sitter-csharp.abi15.dylib`);
an install may ship them read-only in `<bin>/../share/codeglance/grammars`.
Hooks and the MCP server never download anything. The security model:

- The binary pins each library's SHA-256 per platform (`grammars.json`, compiled in); an unknown library is never loaded.
- `add` downloads with the system's `curl` over HTTPS only (redirects too), reading no `.curlrc`, at most 64 MiB and 5 minutes; the model's download is held to 512 MiB and an hour the same way.
- Only `aarch64-apple-darwin` has a pinned sum in `grammars.json` so far; on any other platform `grammar list` says the grammar is not available there, and `add` refuses it.
- `add` checks the folder (below) before it downloads into it, and the sum (downloaded or `--from`) before it writes the file, whole, 0644.
- Before loading, the file must be a regular file (no link), it and its folder owned by you or root and writable by nobody else, and hash to the pinned sum.
- The grammar's ABI must be one this tree-sitter reads; a refusal is shown in place of the outline.
- A swap between the hash and the load needs write access to that folder, which only you or root have: whoever has it already runs code as you.

A process that never meets a `.cs` file reads nothing of this; one that does
hashes the 7 MB library and loads it once (about 3 ms on an M-series Mac,
~0.2 s the first time macOS sees a newly installed file). A new language is
an entry in `grammars.json`, `scripts/build-grammars.sh <language>` on each
platform, and an outliner behind `outline::Loaded`.

## Compact CLI output

Use `--compact` on an individual command to shorten text while keeping the same paths, symbol names and exit codes. MCP replies keep their existing format. For `stats`, requesting `--json` or `--adoption` takes precedence over `--compact`.

```sh
codeglance file src/render.rs --compact
codeglance uses Review --depth 2 --compact
codeglance review --diff HEAD~1 --strict --compact
codeglance stats --sessions 3 --compact
```

### Reading an outline

In `12-18 export class Label @13 2f 1m`, the class spans lines 12 through 18 and its name appears on line 13. A single number denotes a one-line definition. The `export` marker records visibility. Member counts use `f` for fields, `m` for methods and `i` for injections.

### Reading uses and reviews

- `used 8 in 5f` means eight uses across five files. `+3f` means three more files were omitted. Within a file, `+3` means three more entries.
- `used` covers the defining file and files that import the symbol. `used-by-name` flags a possible name collision. `used-as` shows an import alias. The same distinctions apply to tests.
- `2^` marks a caller or test two levels up. These chains follow names and can include unrelated symbols. A cut count records branches skipped because a name was common or there were too many callers.
- In a type summary, `4f 2d 3m 1t 50L/2f` means four fields, two dependencies, three methods and one trait across 50 lines in two files. Check stderr for strict limit violations.

### Reading session counts

| Label | Meaning |
| --- | --- |
| `cg`, `grep`, `b`, `lsp` | Codeglance, grep, grep inside Bash (included in grep), language server |
| `rw`, `rr` | Whole-file reads and range reads |
| `cost` | Weighted input-token equivalents, with `k` for thousands and `M` for millions |
| `in`, `w5`, `w1`, `rd`, `out` | Input, five-minute and one-hour cache writes, cache reads and output tokens in the cost breakdown |
| `reb`, `exp`, `cmp`, `chg` | Cache rebuilds and causes (expiration, compaction, change) |
| `c`, `t`, `tr`, `lkp` | Calls, turns, transcripts and lookups |
| `pre-edit` | Episode count, median and p90 turns before editing, median removable turns, median seconds and bytes read |
| `arm` | Subagent group with lookup share, bytes read (`rd`) and turns, including per-subagent values |
