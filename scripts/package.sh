#!/bin/sh
# Builds the installer, target/bundle/Diff-Viewer-<version>-arm64.zip with a package of that name in
# it. The package puts the app into /Applications and links `dv` into /usr/local/bin.
#
# Needs cargo-about: cargo install --locked cargo-about --features cli
set -eu
cd "$(dirname "$0")/.."
root=$PWD
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
name="Diff-Viewer-$version-arm64"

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
mv "$app" "$work/root/Applications/"
# Attributes that macOS puts on files made here would be files of their own in the package.
xattr -cr "$work/root"
mkdir "$work/scripts"
cp scripts/installer/postinstall "$work/scripts/"
pkgbuild --quiet --root "$work/root" --component-plist scripts/installer/components.plist --scripts "$work/scripts" \
  --identifier app.diff-viewer --version "$version" --install-location / "$work/app.pkg"

# The app's icon in the installer's window, under the steps, at 2x.
mkdir "$work/resources"
sips -z 220 220 crates/dv-app/assets/AppIcon.png --out "$work/resources/icon.png" >/dev/null
sips -p 300 340 "$work/resources/icon.png" >/dev/null
sips -s dpiWidth 144 -s dpiHeight 144 "$work/resources/icon.png" >/dev/null

pkg="$work/$name.pkg"
productbuild --quiet --distribution scripts/installer/distribution.xml --resources "$work/resources" \
  --package-path "$work" --version "$version" "$pkg"

# The package's own icon is in an attribute of the file, which a download loses and a zip keeps.
osascript -l JavaScript - "$work/root/Applications/Diff Viewer.app/Contents/Resources/AppIcon.icns" "$pkg" >/dev/null <<'JS'
ObjC.import("AppKit");
function run([icon, file]) {
  const image = $.NSImage.alloc.initWithContentsOfFile(icon);
  if (!$.NSWorkspace.sharedWorkspace.setIconForFileOptions(image, file, 0)) throw new Error("no icon set");
}
JS
# The Installer offers to move a package in Downloads to the Trash, which macOS 27 doesn't let it do.
# It doesn't offer it for a read-only one.
chmod 444 "$pkg"
rm -f "target/bundle/$name.zip"
ditto -c -k --sequesterRsrc "$pkg" "target/bundle/$name.zip"
echo "built target/bundle/$name.zip"
