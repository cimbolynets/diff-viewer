#!/bin/sh
# Builds the installer, target/bundle/Diff-Viewer-<version>-arm64.pkg. It puts the app into
# /Applications and links `dv` into /usr/local/bin.
#
# Needs cargo-about: cargo install --locked cargo-about --features cli
set -eu
cd "$(dirname "$0")/.."
root=$PWD
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
pkg="target/bundle/Diff-Viewer-$version-arm64.pkg"

# Compilers write the paths of source files into the program: without this machine's folders. The
# one for shaders writes where it put its own files too, so the build is outside the home folder.
export CARGO_TARGET_DIR=/private/tmp/diff-viewer-package
mkdir -p "$CARGO_TARGET_DIR"
export LICENSES="$CARGO_TARGET_DIR/Third-Party Licenses.txt"
scripts/licenses.py "$LICENSES"

cargo_home=${CARGO_HOME:-$HOME/.cargo}
sysroot=$(rustc --print sysroot)
export RUSTFLAGS="--remap-path-prefix=$HOME=/home --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$sysroot=/rust --remap-path-prefix=$root=/diff-viewer -C strip=debuginfo"
export CFLAGS="-ffile-prefix-map=$HOME=/home -ffile-prefix-map=$cargo_home=/cargo -ffile-prefix-map=$root=/diff-viewer"
export CXXFLAGS="$CFLAGS"
scripts/bundle.sh
app="target/bundle/Diff Viewer.app"
if LC_ALL=C grep -rqF "$HOME/" "$app"; then
  echo "the app contains paths of $HOME" >&2
  exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/root/Applications"
cp -R "$app" "$work/root/Applications/"
# Attributes that macOS puts on files made here would be files of their own in the package.
xattr -cr "$work/root"
mkdir "$work/scripts"
cp scripts/installer/postinstall "$work/scripts/"
pkgbuild --quiet --root "$work/root" --component-plist scripts/installer/components.plist --scripts "$work/scripts" \
  --identifier app.diff-viewer --version "$version" --install-location / "$work/app.pkg"
productbuild --quiet --distribution scripts/installer/distribution.xml --package-path "$work" --version "$version" "$pkg"
echo "built $pkg"
