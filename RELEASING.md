# Releasing codeglance

A release goes to three places: crates.io, the git tag on GitLab and its
GitHub mirror, and the MCP Registry. There is no CI: every step runs on the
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

## 3. crates.io

```bash
cargo publish --dry-run
cargo publish
```

A version on crates.io can be yanked but never replaced, so the dry run
comes first.

## 4. The tag

```bash
git tag -a vX.Y.Z -m "codeglance X.Y.Z"
git push origin main vX.Y.Z
```

`origin` pushes to both GitLab and the GitHub mirror. Check both:

```bash
git ls-remote --tags origin vX.Y.Z
git ls-remote --tags https://github.com/Rubilax84/codeglance.git vX.Y.Z
```

## 5. The MCP Registry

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

## Traps

- A release that only reached crates.io is still a release: if step 5
  fails, publish to the registry later, never under a new version.
- Nothing personal goes into a commit, a tag or the changelog: no local
  paths, no private addresses. Commits use the GitLab noreply address.
