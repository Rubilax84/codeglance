# codeglance

A coding agent reads far more code than it needs. Asked to change one
method, it opens the whole 600-line file, and you pay for every line: in
tokens, in time, and in a context that fills up sooner.

codeglance gives the agent a table of contents first. It sees what a file
holds, picks the part it needs, and reads only that.

```
map_file libs/orders/src/orders.service.ts
export @Injectable class OrdersService L8-212  2 fields, 3 methods, 2 injects
  constructor L12-16
  method load L18-55
  method save L57-98
  ...
212 lines
```

Then it reads lines 57-98 and nothing else.

It works with Claude Code, Codex, Antigravity and any other agent that
speaks [MCP](https://modelcontextprotocol.io). It runs on your machine,
with no account and no server, and your code never leaves it.

## What the agent gets

- **A map of the project**: one line per file, with what each exports.
- **The outline of a file**: every class, function and type with its
  lines, so a long file is read in pieces.
- **Where a name is defined, and its code**, in one call instead of a
  search and a read.
- **Search by meaning** (on a Mac): "where do we save the order" finds
  the function even when you do not know what it is called.
- **Help with a review**: which new function repeats one that already
  exists, which new code no test names, what nothing uses any more.
- **A board the agents share**: when several agents or sessions work in
  one repository, each sees who is there and which files are taken, so
  two of them do not rewrite the same file.
- **A hook that holds the agent to it.** Agents forget tools they were
  only told about. The hook stops a read of most of a long file once and
  points at the outline instead; subagents get it too.

It reads TypeScript, JavaScript, Rust, Python, Go, Java, Vue, Svelte,
Astro and Markdown, and more languages can be added.

## Install

On a Mac, with Homebrew:

```sh
brew install rubilax84/tap/codeglance
```

Anywhere else, or to build it yourself (Rust 1.89 or newer, and `git`):

```sh
cargo install codeglance
```

Search by meaning and the "similar code" check run on Apple's Neural
Engine, so they are for macOS; everything else works on macOS and Linux.

- Source: [GitLab](https://gitlab.com/dryaglin.andrei/codeglance), mirrored
  on [GitHub](https://github.com/Rubilax84/codeglance)
- MCP Registry name: `mcp-name: io.github.Rubilax84/codeglance`

## Add it to Claude Code

From inside your repository:

```sh
claude mcp add codeglance -- codeglance serve
```

For Codex it is `codex mcp add codeglance -- codeglance serve`. That is
enough to try it: ask the agent where something is defined and watch it
use `find_symbol` instead of grep.

To get the most out of it, also set up the hook, so the agent and its
subagents use the outline without being reminded, and download the search
model once with `codeglance model`. Both, and Antigravity, are in
[Setting it up](docs/setup.md).

If you keep several agent logins apart with
[envai](https://gitlab.com/dryaglin.andrei/envai), `envai codeglance on
<profile>` sets up the server, the hook and the agent's skill for that
profile in one step.

## Is it working?

```sh
codeglance doctor
```

It checks the program, the hook, the server and the search model, and
says what to do about anything that is off. `codeglance stats` shows how
often your agents looked things up through codeglance and how often they
went around it.

## Without an agent

Every tool is a command too, so you can use it yourself or from a script:

```sh
codeglance map libs/orders        # what a folder holds
codeglance file src/main.rs       # the outline of a file
codeglance find OrdersService     # where a name is defined
codeglance read OrdersService.save Cart   # several names in one call
codeglance uses OrdersService.save --depth 2   # who uses it, and which tests name it
codeglance search "save the order in the database"
codeglance review --diff main     # what a branch adds, who uses it, which tests name it
```

## Read more

The details live in their own pages:

- [Setting it up](docs/setup.md): Claude Code, Codex and Antigravity, the
  hook and exactly what it refuses, the skill for agents.
- [The tools](docs/tools.md): each tool and command, and adding languages.
- [Search, similar code, review and dead code](docs/search.md): how search
  ranks, and what it scored on real questions.
- [Sessions and subagents](docs/sessions.md): what a session is told about
  the sessions beside it.
- [The board](docs/board.md): claims, notes, and the check at commit.
- [Stats, doctor, the cache and limits](docs/reference.md): what is kept
  on disk, what is read and written, and where the edges are.

For agents there is a skill, [`skills/codeglance`](skills/codeglance/SKILL.md),
which `codeglance skill` prints; [`skills/README.md`](skills/README.md)
says where each agent keeps its skills.

## Roadmap

More languages (Kotlin, Swift, Ruby, PHP, C and C++ next), and search by
meaning for every language that has an outline.

## License

MIT
