#!/bin/sh
# The macOS binary of a release, one file for both kinds of Mac:
#
#   scripts/build-binaries.sh v0.3.2
#
# leaves target/dist/codeglance-macos and target/dist/codeglance-macos.sha256.
# It builds from a clean checkout of the tag, never from the working tree, so
# what is published is what the tag holds. It runs on a Mac: Core ML and Metal
# are linked from the macOS SDK, which no Linux runner has. Needs Xcode's
# command line tools and the rustup targets aarch64-apple-darwin and
# x86_64-apple-darwin.
set -eu

tag=${1:?a release tag such as v0.3.2}
case "$tag" in
  v[0-9]*.[0-9]*.[0-9]*) ;;
  *) echo "'$tag' is not a release tag" >&2 && exit 1 ;;
esac
[ "$(uname -s)" = Darwin ] || { echo "the binary links Core ML: build it on a Mac" >&2 && exit 1; }
here=$(cd "$(dirname "$0")/.." && pwd)
git -C "$here" rev-parse -q --verify "refs/tags/$tag" >/dev/null || { echo "there is no tag $tag" >&2 && exit 1; }

source=$(mktemp -d)
trap 'git -C "$here" worktree remove --force "$source" 2>/dev/null || rm -rf "$source"' EXIT
git -C "$here" worktree add --quiet --detach "$source" "$tag"

# The oldest macOS the binary starts on, the same for both halves.
export MACOSX_DEPLOYMENT_TARGET=11.0
# The compiler writes source paths into the program (the dependencies'
# under ~/.cargo, the toolchain's): whoever builds a release must not
# publish the name of their home folder with it.
export RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$source=/src --remap-path-prefix=$(rustc --print sysroot)=/rust --remap-path-prefix=$HOME=/home"
export CFLAGS="-ffile-prefix-map=$HOME=/home"
# Kept between runs, so a second release builds only what changed.
export CARGO_TARGET_DIR="$here/target/binaries"
for target in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo build --quiet --locked --release --target "$target" --manifest-path "$source/Cargo.toml"
done

dist="$here/target/dist"
mkdir -p "$dist"
lipo -create -output "$dist/codeglance-macos" \
  "$CARGO_TARGET_DIR/aarch64-apple-darwin/release/codeglance" \
  "$CARGO_TARGET_DIR/x86_64-apple-darwin/release/codeglance"
# An ad-hoc signature on both halves: Apple Silicon starts nothing unsigned,
# and lipo keeps only what the arm64 linker signed.
codesign --force --sign - "$dist/codeglance-macos"
codesign --verify --strict "$dist/codeglance-macos"
said=$("$dist/codeglance-macos" --version)
[ "$said" = "codeglance ${tag#v}" ] || { echo "the binary says '$said', not ${tag#v}" >&2 && exit 1; }
(cd "$dist" && shasum -a 256 codeglance-macos >codeglance-macos.sha256)
echo "$(lipo -archs "$dist/codeglance-macos"): $(cat "$dist/codeglance-macos.sha256")"
