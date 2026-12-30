#!/bin/sh
# Downloads V8, which runs the TypeScript compiler on Linux, checks it, and prints the variables with
# which the build uses that copy. Without them, the build downloads it itself and checks nothing.
#   export $(scripts/v8.sh target/v8)
#
# Another version in Cargo.lock needs its checksums here:
#   gh api repos/denoland/rusty_v8/releases/tags/v<version> --jq '.assets[] | .digest + " " + .name'
set -eu
dir=$1
machine=$(uname -m)
case $machine in
  x86_64)
    library=c5182b69b5530da17d086a99deb595509af439cc26cc3612713087ebd75b7894
    binding=b983a214c4ae807bb3cf733ac77f252c2c21f00ec32fd145036dc429db21021f
    ;;
  aarch64)
    library=cba08428385cbcd7f62e0ebd47646a65656372d6e762356f7212cb0d5dfafbe7
    binding=b983a214c4ae807bb3cf733ac77f252c2c21f00ec32fd145036dc429db21021f
    ;;
  *)
    echo "no V8 for $machine" >&2
    exit 1
    ;;
esac
version=$(sed -n '/^name = "v8"$/{n;s/^version = "\(.*\)"$/\1/p;}' "$(dirname "$0")/../Cargo.lock")
target=$machine-unknown-linux-gnu
mkdir -p "$dir"
dir=$(cd "$dir" && pwd)

# get SHA256 NAME: downloads the file unless it is there; none is left that isn't as it should be.
get() {
  if [ ! -e "$dir/$2" ]; then
    curl -fsSL --retry 5 -o "$dir/$2.part" "https://github.com/denoland/rusty_v8/releases/download/v$version/$2"
    mv "$dir/$2.part" "$dir/$2"
  fi
  if ! echo "$1  $dir/$2" | sha256sum --check --quiet >&2; then
    rm -f "$dir/$2"
    exit 1
  fi
}

get "$library" "librusty_v8_release_$target.a.gz"
get "$binding" "src_binding_release_$target.rs"
echo "RUSTY_V8_ARCHIVE=$dir/librusty_v8_release_$target.a.gz"
echo "RUSTY_V8_SRC_BINDING_PATH=$dir/src_binding_release_$target.rs"
