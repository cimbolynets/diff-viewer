#!/bin/sh
# Builds what releases have, into target/bundle/, for the system and the processor it runs on:
#   macOS  Diff-Viewer-<version>-arm64.tar.gz
#   Linux  Diff-Viewer-<version>-linux-<x64|arm64>.tar.gz with its checksum in a .sha256 file, and
#          diff-viewer_<version>_<amd64|arm64>.deb
# scripts/install.sh installs the .tar.gz files.
#
# Needs cargo-about: cargo install --locked cargo-about --features cli
set -eu
umask 022
cd "$(dirname "$0")/.."
root=$PWD
. scripts/names.sh

# on_macos and on_linux each define what differs:
#   CARGO_TARGET_DIR  where it is built
#   app               what scripts/bundle.sh builds, in target/bundle
#   prepare           gets what the build needs
#   pack              makes the files from the app, and names them in $files

on_macos() {
  export CARGO_TARGET_DIR=/private/tmp/diff-viewer-package
  app="$title.app"

  prepare() {
    :
  }

  # Without the attributes that macOS puts on files made here, and without the name of who made them.
  pack() {
    files="Diff-Viewer-$version-arm64.tar.gz"
    xattr -cr "$app"
    tar --no-mac-metadata --uid 0 --gid 0 --uname "" --gname "" -czf "$files" "$app"
  }
}

on_linux() {
  export CARGO_TARGET_DIR=/var/tmp/diff-viewer-package
  app=$name
  case $(uname -m) in
    x86_64) machine=x64 ;;
    aarch64) machine=arm64 ;;
    *) echo "there are no releases for $(uname -m)" >&2 && exit 1 ;;
  esac

  prepare() {
    v8=$(scripts/v8.sh "$CARGO_TARGET_DIR/v8")
    for variable in $v8; do
      export "${variable?}"
    done
  }

  pack() {
    archive="Diff-Viewer-$version-linux-$machine.tar.gz"
    package="${name}_${version}_$(dpkg --print-architecture).deb"
    files="$archive $archive.sha256 $package"
    tar --owner=0 --group=0 --numeric-owner --sort=name -czf "$archive" "$app"
    sha256sum "$archive" > "$archive.sha256"
    pack_deb
  }

  pack_deb() {
    tree="$CARGO_TARGET_DIR/deb"
    rm -rf "$tree"
    mkdir -p "$tree/DEBIAN" "$tree/debian"
    install -D -m 755 "$app/$name" "$tree/usr/lib/$name/$name"
    install -D -m 644 "$app/$name.desktop" "$tree/usr/share/applications/$name.desktop"
    install -D -m 644 "$app/$name.png" "$tree/usr/share/icons/hicolor/512x512/apps/$name.png"
    mkdir -p "$tree/usr/bin" "$tree/usr/share/doc/$name"
    ln -s "../lib/$name/$name" "$tree/usr/bin/$command"
    cat "$root/LICENSE" "$LICENSES" > "$tree/usr/share/doc/$name/copyright"
    chmod 644 "$tree/usr/share/doc/$name/copyright"

    # The packages of the libraries it is linked with. This reads debian/control, which isn't packed.
    printf 'Source: %s\n\nPackage: %s\nArchitecture: any\n' "$name" "$name" > "$tree/debian/control"
    libraries=$(cd "$tree" && dpkg-shlibdeps -O "usr/lib/$name/$name" | sed -n 's/^shlibs:Depends=//p')
    rm -r "$tree/debian"
    # Those named here are loaded once it runs. A pre-release, 1.2.0-alpha.1, is 1.2.0~alpha.1 here:
    # that comes before 1.2.0.
    cat > "$tree/DEBIAN/control" <<CONTROL
Package: $name
Version: $(echo "$version" | tr - '~')
Architecture: $(dpkg --print-architecture)
Maintainer: cimbolynets <cimbolynets@users.noreply.github.com>
Installed-Size: $(du -sk "$tree/usr" | cut -f 1)
Depends: $libraries, curl, git (>= 1:2.43), libegl1, libvulkan1, libwayland-client0, libwayland-egl1
Recommends: mesa-vulkan-drivers | vulkan-icd, xdg-desktop-portal, xdg-utils
Section: vcs
Priority: optional
Homepage: https://github.com/cimbolynets/diff-viewer
Description: Git diff viewer
 Shows the changes in several repositories and their worktrees, with comments,
 search, Markdown previews, definitions and references. The $command command opens it
 and gives coding agents what they need to answer comments.
CONTROL
    dpkg-deb --root-owner-group -Zxz --build "$tree" "$package" >/dev/null
    rm -rf "$tree"
  }
}

case $(uname -s) in
  Darwin) on_macos ;;
  Linux) on_linux ;;
esac

# Compilers write the paths of source files into the program: without this machine's folders. The
# one for shaders on macOS writes where it put its own files too, so the build is outside the home
# folder.
mkdir -p "$CARGO_TARGET_DIR"
prepare
export LICENSES="$CARGO_TARGET_DIR/Third-Party Licenses.txt"
scripts/licenses.py "$LICENSES"

cargo_home=${CARGO_HOME:-$HOME/.cargo}
sysroot=$(rustc --print sysroot)
export RUSTFLAGS="--remap-path-prefix=$HOME=/home --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$sysroot=/rust --remap-path-prefix=$root=/diff-viewer -C strip=debuginfo"
export CFLAGS="-ffile-prefix-map=$HOME=/home -ffile-prefix-map=$cargo_home=/cargo -ffile-prefix-map=$root=/diff-viewer"
export CXXFLAGS="$CFLAGS"
scripts/bundle.sh
if LC_ALL=C grep -rqF "$HOME/" "target/bundle/$app"; then
  echo "the app contains paths of $HOME" >&2
  exit 1
fi

cd target/bundle
pack
# On macOS, Spotlight would find it as a second one.
rm -rf "$app"
for file in $files; do
  echo "built target/bundle/$file"
done
