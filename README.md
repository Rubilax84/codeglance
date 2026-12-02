# codeglance

An [MCP](https://modelcontextprotocol.io) server that lets an AI coding agent
look at the shape of a repository before it reads any of it: a map of a
project (one line per file), the outline of a file with line ranges, and
where a symbol is defined.

## Why

An agent that wants one method of a 600-line file usually reads all 600
lines, and pays for every one of them in tokens and context. With an
outline it reads the 40 lines it needs:

```
map_file libs/orders/src/orders.service.ts
export @Injectable class OrdersService L8-212
  constructor L12-16
  method load L18-55
  method save L57-98
  ...
212 lines
```

Then it reads `L57-98` and nothing else.

## Install

```sh
cargo install --path .
```

It needs `git` on the `PATH`.

## Add it to Claude Code

From inside the repository:

```sh
claude mcp add codeglance -- codeglance serve
```

The server works on the repository that holds the directory it starts in.
To have it in every project, add it with user scope:
`claude mcp add --scope user codeglance -- codeglance serve`.
Any other MCP client starts it the same way: the command `codeglance serve`
over stdio.

## The tools

Every tool is also a CLI command that prints the same text:
`codeglance projects`, `codeglance map <target>`, `codeglance file <path>`,
`codeglance find <name> [--in <target>]`, with `--repo <dir>` to look at
another repository.

**list_projects** - the projects of a monorepo, from its `project.json`
files: name, root, tags and the import alias from `tsconfig.base.json`.

```
orders  libs/orders  [scope:orders, type:data]  @acme/orders
orders-ui  libs/orders/ui  [scope:orders, type:ui]  @acme/orders-ui
shop  apps/shop  [type:app]
```

**map_project** `target` - one line per file of a project (by name or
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

**map_file** `path` - every class, interface, type, enum, function and
top-level const of one file, with methods, the constructor, getters and
setters under their class.

```
export interface Order L1-12
export type OrderId L14-14
export function toTotal L16-40
const VAT L42-42
44 lines
```

**find_symbol** `name`, optional `target` - where a name is defined: exact
matches first, then names starting with it in any case.

```
libs/orders/src/lib/order.ts:1  interface  Order
libs/orders/src/lib/order-line.ts:3  class  OrderLine
apps/shop/src/cart.ts:40  method  orderAll  (in Cart)
```

Languages: TypeScript (`.ts .mts .cts`, `.tsx`) and JavaScript
(`.js .mjs .cjs .jsx`), through tree-sitter. Every other file shows its
line count. A new language is one more `Outliner` in `src/outline`.

## The cache

An outline is kept under the git blob id of the content it was read from,
in `.agent-cache/codeglance/v1/<sha[0..2]>/<sha>.json` at the repository
root. A changed file has a different blob id, so an entry is never stale
and there is nothing to invalidate.

- A file git has unchanged in its index is looked up by the id git already
  holds, without being read.
- A modified or untracked file is read and hashed. Only cache misses are
  parsed.
- Every call asks git again (`git ls-files -s`, `git status`), so an edit
  made a second ago is seen.
- `.agent-cache/.gitignore` (`*`) is written when it is missing, so the
  cache is never committed. Entries not written for 30 days are removed
  when the server starts. A corrupt entry is a miss and is written again.

There are no background threads, no file watcher and no network calls.

## What it reads and writes

The tool arguments come from a model, and a model can be prompt-injected,
so every path goes through one guard:

- Only files git tracks, or untracked files git does not ignore, are ever
  read. `.env`, build output and anything else in `.gitignore` are refused.
- A path is resolved against the repository root and refused if it leaves
  it (`../`, an absolute path elsewhere, `~/.ssh/...`). Symlinks are never
  followed.
- `git` is run with argument lists, never through a shell.
- It writes only inside `.agent-cache/codeglance` (and the one
  `.agent-cache/.gitignore`).
- It talks only over stdio.

## Limits

- An answer is at most 400 lines, then `… N more (narrow the path)`;
  `find_symbol` lists at most 50 definitions.
- A source file over 1 MiB is shown by its line count only.
- Class fields, nested functions and CommonJS `module.exports` are not
  outlined.

## Roadmap

- Semantic search over the same cache.
- Several repositories in one server (a product split over a few): the
  tools already read the repository through a `RepoSource`, so this is one
  source per root and an optional `repo` argument, with the content-keyed
  cache unchanged.
- More languages: each is one more `Outliner`.

## License

MIT
