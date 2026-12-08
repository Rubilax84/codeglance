#!/bin/sh
# Builds a grammar codeglance loads at run time as a shared library for this
# machine's platform, from the crate grammars.json names, and writes the
# library's SHA-256 into grammars.json:
#
#   scripts/build-grammars.sh csharp [OUT_DIR]
#
# The crate's source is the one cargo keeps (it is a dev-dependency, so
# Cargo.lock pins its checksum; `cargo fetch` brings it). The library is
# OUT_DIR/tree-sitter-<language>-<version>-<platform>.<dylib|so> (default
# target/grammars), the name its download carries. Only the platform this
# runs on is built; another needs its own machine. Needs cc, python3, rustc.
set -eu

language=${1:?a language of grammars.json, such as csharp}
here=$(cd "$(dirname "$0")/.." && pwd)
out=${2:-"$here/target/grammars"}
manifest="$here/grammars.json"

platform=$(rustc -vV | sed -n 's/^host: //p')
# The library's own name is set, not left to the output path, so the same
# source builds the same bytes (and sum) wherever OUT_DIR is.
case "$platform" in
  *-apple-darwin) ext=dylib name_flag=-install_name ;;
  *-linux-gnu) ext=so name_flag=-soname ;;
  *) echo "no grammar is built for $platform" >&2 && exit 1 ;;
esac

entry() {
  python3 -I -c 'import json, sys
for g in json.load(open(sys.argv[1]))["grammars"]:
    if g["language"] == sys.argv[2]:
        print(g[sys.argv[3]])
        break
else:
    sys.exit("grammars.json has no " + sys.argv[2])' "$manifest" "$language" "$1"
}
crate=$(entry source)
version=$(entry version)
abi=$(entry abi)

registry="${CARGO_HOME:-$HOME/.cargo}/registry/src"
find_source() { find "$registry" -maxdepth 2 -type d -name "$crate-$version" 2>/dev/null | head -n 1; }
source=$(find_source)
if [ -z "$source" ]; then
  (cd "$here" && cargo fetch --quiet)
  source=$(find_source)
fi
[ -n "$source" ] && [ -f "$source/src/parser.c" ] ||
  { echo "no source of $crate $version: add it to [dev-dependencies] and run cargo fetch" >&2 && exit 1; }
grep -q "^#define LANGUAGE_VERSION $abi\$" "$source/src/parser.c" ||
  { echo "$crate $version is not generated for ABI $abi, as grammars.json says" >&2 && exit 1; }

scanner=""
[ -f "$source/src/scanner.c" ] && scanner="$source/src/scanner.c"
mkdir -p "$out"
file="tree-sitter-$language-$version-$platform.$ext"
library="$out/$file"
# shellcheck disable=SC2086 # no scanner is no argument
cc -shared -fPIC -O2 -std=c11 -Wl,"$name_flag,$file" -I "$source/src" \
  -o "$library" "$source/src/parser.c" $scanner

if command -v shasum >/dev/null; then
  sum=$(shasum -a 256 "$library" | cut -d ' ' -f 1)
else
  sum=$(sha256sum "$library" | cut -d ' ' -f 1)
fi

python3 -I -c 'import json, sys
path, language, platform, sum = sys.argv[1:]
manifest = json.load(open(path))
for g in manifest["grammars"]:
    if g["language"] == language:
        if platform not in g["platforms"]:
            sys.exit(platform + " has no download address in grammars.json: add one first")
        g["platforms"][platform]["sha256"] = sum
with open(path, "w") as f:
    json.dump(manifest, f, indent=2, ensure_ascii=False)
    f.write("\n")' "$manifest" "$language" "$platform" "$sum"

echo "$library"
echo "sha256 $sum ($platform), written into grammars.json"
