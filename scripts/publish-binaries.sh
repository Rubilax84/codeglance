#!/bin/sh
# Publishes what scripts/build-binaries.sh built as the GitLab release of its
# tag, its CHANGELOG section for the notes:
#
#   scripts/publish-binaries.sh v0.3.2
#
# The files go to the project's generic package registry; the release links
# them under /-/releases/<tag>/downloads/, the address the Homebrew formula
# reads. Needs glab signed in as a maintainer of the project.
set -eu

tag=${1:?a release tag such as v0.3.2}
case "$tag" in
  v[0-9]*.[0-9]*.[0-9]*) ;;
  *) echo "'$tag' is not a release tag" >&2 && exit 1 ;;
esac
here=$(cd "$(dirname "$0")/.." && pwd)
dist="$here/target/dist"
project=dryaglin.andrei/codeglance
version=${tag#v}

[ "$("$dist/codeglance-macos" --version)" = "codeglance $version" ] ||
  { echo "target/dist holds no build of $tag: run scripts/build-binaries.sh $tag" >&2 && exit 1; }
(cd "$dist" && shasum -a 256 -c codeglance-macos.sha256 >/dev/null) ||
  { echo "codeglance-macos does not match its .sha256" >&2 && exit 1; }

notes=$(mktemp)
trap 'rm -f "$notes"' EXIT
awk -v head="## $version " 'index($0, head) == 1 { on = 1; next } on && /^## / { exit } on' \
  "$here/CHANGELOG.md" >"$notes"
[ -s "$notes" ] || { echo "CHANGELOG.md has no section for $version" >&2 && exit 1; }

package="projects/$(printf %s "$project" | sed 's|/|%2F|')/packages/generic/codeglance/$tag"
base="https://gitlab.com/api/v4/$package"
links=""
for file in codeglance-macos codeglance-macos.sha256; do
  glab api --method PUT "$package/$file" --input "$dist/$file" >/dev/null
  links="$links${links:+,}{\"name\":\"$file\",\"url\":\"$base/$file\",\"direct_asset_path\":\"/$file\",\"link_type\":\"package\"}"
done
glab release create "$tag" --repo "$project" --name "$tag" --notes-file "$notes" --assets-links "[$links]"
echo "https://gitlab.com/$project/-/releases/$tag/downloads/codeglance-macos"
