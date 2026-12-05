#!/bin/sh
# Prints the Homebrew formula of a published version:
#
#   scripts/formula.sh 0.3.2 <sha256 of its codeglance-macos> >~/work/envai/Formula/codeglance.rb
#
# The tap is envai's repository: its GitHub mirror Rubilax84/homebrew-tap is
# what `brew install rubilax84/tap/codeglance` reads (RELEASING.md, step 7).
set -eu

version=${1:?a version such as 0.3.2}
sha256=${2:?the SHA-256 of codeglance-macos}
case "$version" in *[!0-9.]* | "") echo "'$version' is not a version" >&2 && exit 1 ;; esac
case "$sha256" in *[!0-9a-f]*) echo "'$sha256' is not a SHA-256" >&2 && exit 1 ;; esac
[ ${#sha256} -eq 64 ] || { echo "a SHA-256 has 64 characters" >&2 && exit 1; }

cat <<RUBY
class Codeglance < Formula
  desc "Shows an AI coding agent the shape of a repository, and a board agents share"
  homepage "https://gitlab.com/dryaglin.andrei/codeglance"
  url "https://gitlab.com/dryaglin.andrei/codeglance/-/releases/v$version/downloads/codeglance-macos"
  sha256 "$sha256"
  license "MIT"

  depends_on :macos

  def install
    bin.install "codeglance-macos" => "codeglance"
  end

  def caveats
    <<~EOS
      Add it to Claude Code, from inside a repository:
        claude mcp add codeglance -- codeglance serve
      Semantic search (Apple Neural Engine) needs its model once, 252 MB:
        codeglance model
      The hooks, for Claude Code and Codex, are set up as the README says:
        https://gitlab.com/dryaglin.andrei/codeglance#add-it-to-claude-code
    EOS
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/codeglance --version")
  end
end
RUBY
