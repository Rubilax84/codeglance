# Releasing codeglance

A release goes to four places: crates.io, the git tag on GitLab and its
GitHub mirror, the MCP Registry, and the macOS binary with its Homebrew
formula. There is no CI: every step runs on the
maintainer's machine, in this order.

## 1. The tree is green

```bash
cargo fmt --check
cargo clippy --all-targets
cargo test
```

Judge `cargo test` by its exit status, not by the last screen of output.

## 2. The version, in three files

- `Cargo.toml`: `version`.
- `server.json`: `version` **and** `packages[0].version`. The registry
  refuses a `server.json` whose version differs from the crate's.
- `CHANGELOG.md`: `## Unreleased` becomes `## X.Y.Z - YYYY-MM-DD`.

Then run `cargo build` so that `Cargo.lock` follows. Commit the four files
as `chore: release X.Y.Z`, with a body that says what the release brings.

## 3. The live check

Nothing is published before the release was used the way its users use
it. Green tests are not enough: they speak MCP as the tests write it, and
a Claude Code that stopped sending `initialize` passed every one of them.

```bash
scripts/live-check.sh
```

It builds this tree and runs real headless Claude Code sessions on haiku
in a sandbox repository: two sessions and a command-line agent at one
board, then a session with two subagents, then Codex and Antigravity
where they are installed (a skipped one is named, and a release that
changes what only it does waits for it). Every line must say PASS. A
FAIL is a release that waits: `--keep` leaves the sessions' stream-json
to look at. Whatever the release changes that the script does not reach
(a new tool, a hook event, a command) is tried by hand in a real session
too, before this step counts as done.

## 4. crates.io

```bash
cargo publish --dry-run
cargo publish
```

A version on crates.io can be yanked but never replaced, so the dry run
comes first.

## 5. The tag

```bash
git tag -a vX.Y.Z -m "codeglance X.Y.Z"
git push origin main vX.Y.Z
```

`origin` pushes to both GitLab and the GitHub mirror. Check both:

```bash
git ls-remote --tags origin vX.Y.Z
git ls-remote --tags https://github.com/Rubilax84/codeglance.git vX.Y.Z
```

## 6. The MCP Registry

The registry finds the crate through the `mcp-name:` line in `README.md`
and the `server.json` here. Its login token lasts five minutes, so log in
only once the crate is on crates.io, and publish right after:

```bash
mcp-publisher login github
mcp-publisher publish
```

`login github` opens a device-code page in the browser for the owner of the
GitHub repository. Check the result:

```bash
curl -s "https://registry.modelcontextprotocol.io/v0/servers?search=io.github.Rubilax84/codeglance"
```

## 7. The binary and Homebrew

The binary is built on a Mac (Core ML and Metal come from the macOS SDK),
from a clean checkout of the tag, as one file for both kinds of Mac:

```bash
scripts/build-binaries.sh vX.Y.Z
scripts/publish-binaries.sh vX.Y.Z
```

The second makes the GitLab release of the tag, its CHANGELOG section for
the notes, with `codeglance-macos` and its `.sha256`. The tap is envai's
repository: its GitHub mirror `Rubilax84/homebrew-tap` is what
`brew install rubilax84/tap/codeglance` reads. Write the formula there and
push it:

```bash
scripts/formula.sh X.Y.Z "$(cut -d' ' -f1 target/dist/codeglance-macos.sha256)" \
  >../envai/Formula/codeglance.rb
```

Commit it in envai as `chore: the Homebrew formula of codeglance X.Y.Z`
and push `main`. Check it from outside once the mirror has it:
`brew upgrade codeglance` (or `brew install rubilax84/tap/codeglance` on a
Mac without it) and `codeglance --version`.

## Traps

- A release that only reached crates.io is still a release: if step 6 or 7
  fails, finish it later, never under a new version.
- Try a brew install on this Mac with `HOMEBREW_NO_AUTOREMOVE=1`: an
  uninstall otherwise removes libraries other formulae still use.
- Nothing personal goes into a commit, a tag or the changelog: no local
  paths, no private addresses. Commits use the GitLab noreply address.
