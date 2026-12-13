# The codeglance skill: installing it, for an agent

`skills/codeglance/SKILL.md` teaches an agent the uses of codeglance its tool
descriptions leave out: code in another repository, reviewing a change, the
board, what to do after a refused read, and what to check when it seems
broken. It is one file with no scripts, in the `SKILL.md` format Claude Code,
Codex and Antigravity all read.

You are an agent asked to install it. A skill is a standing instruction for
every later session, so install it when the person asked for it, and say where
you put it.

## 1. Find your skills folder

| Agent | For every project of this login | For one repository |
| --- | --- | --- |
| Claude Code | `${CLAUDE_CONFIG_DIR:-~/.claude}/skills/codeglance/` | `<repository>/.claude/skills/codeglance/` |
| Codex | `${CODEX_HOME:-~/.codex}/skills/codeglance/` | - |
| Antigravity | `~/.gemini/config/skills/codeglance/` | `<repository>/.agents/skills/codeglance/` |

Choose the login-wide folder unless the person asked for one repository. A
skill in a repository is committed with it and reaches everybody who works
there: ask before adding it to a repository that is not yours.

On a machine with several logins (envai profiles), each profile has a folder
of its own: `$CLAUDE_CONFIG_DIR` names the one this session runs under.
Install into that one only; another login's folder is the person's to decide.

## 2. Put the file there

With the program installed, the first way: it needs neither a clone nor the
network, and the file always matches the installed version.

```sh
mkdir -p "${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/codeglance"
codeglance skill > "${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/codeglance/SKILL.md"
```

From a clone of this repository:

```sh
mkdir -p "${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/codeglance"
cp skills/codeglance/SKILL.md "${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/codeglance/SKILL.md"
```

Without a clone:

```sh
mkdir -p "${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/codeglance"
curl -fsSL https://gitlab.com/dryaglin.andrei/codeglance/-/raw/main/skills/codeglance/SKILL.md \
  -o "${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/codeglance/SKILL.md"
```

For another agent, put its folder from the table in place of the Claude Code
one. A file is already there: read both and tell the person what would change
before replacing it.

## 3. Check it

- The file starts with `---`, a `name: codeglance` line and a `description:` line.
- `codeglance --version` answers. The skill describes the program, it does not
  install it: without the program, point the person to the Install section of
  the [README](../README.md).
- A session started after the install lists a skill named `codeglance`. Sessions
  already running do not see it until they are restarted.

## Updating and removing

Updating is step 2 again. Removing is deleting the `codeglance` folder you made in
step 1, and nothing else.
