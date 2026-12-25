#!/bin/sh
# Builds `Diff Viewer.app` (release) into target/bundle/.
#   scripts/bundle.sh            build the bundle
#   scripts/bundle.sh --install  put it into /Applications instead, and link `dv` into
#                                the first writable of /opt/homebrew/bin, /usr/local/bin
#                                (another program called dv there is left alone)
set -eu
cd "$(dirname "$0")/.."

# link_dv PROGRAM DIR...: links PROGRAM as dv into the first writable DIR, and says where.
link_dv() {
  program=$1
  shift
  for d in "$@"; do
    if [ ! -d "$d" ] || [ ! -w "$d" ]; then
      continue
    fi
    if [ -e "$d/dv" ] || [ -L "$d/dv" ]; then
      case "$(readlink "$d/dv" || true)" in
        *"/Diff Viewer.app/Contents/MacOS/dv") ;;
        *)
          echo "not linked: $d/dv is another program"
          return
          ;;
      esac
    fi
    ln -sf "$program" "$d/dv"
    echo "linked $d/dv"
    return
  done
  echo "no writable bin directory for the dv link"
}

# Puts the app back that was moved aside, if there is no other in its place.
put_back() {
  if [ ! -e "$to" ] && [ -e "$old" ]; then
    mv "$old" "$to"
  fi
}

# However it ends, there is an app.
clean_up() {
  put_back || true
  rm -rf "${new:?}"
  rm -f "$lock"
}

# Takes the lock, a link to the number of the process that holds it: one that was killed holds none.
take_lock() {
  if ln -sn $$ "$lock" 2>/dev/null; then
    return 0
  fi
  # Only one at a time deletes a lock left behind: another could delete the one that was taken since.
  ln -sn $$ "$lock.check" 2>/dev/null || return 1
  taken=1
  holder=$(readlink "$lock" || true)
  if [ -n "$holder" ] && ! ps -p "$holder" >/dev/null 2>&1; then
    rm -f "$lock"
    if ln -sn $$ "$lock" 2>/dev/null; then
      taken=0
    fi
  fi
  rm -f "$lock.check"
  return $taken
}

# install_app APP DIR: puts APP into DIR in place of the version there, which stays until the
# new one is complete. Another app of that name is left alone. One installation at a time, those
# of scripts/install.sh included.
install_app() {
  to="$2/$(basename "$1")"
  new="$2/.$(basename "$1").new"
  old="$2/.$(basename "$1").old"
  lock="$2/.$(basename "$1").lock"
  if ! take_lock; then
    echo "not installed: another installation is running (if not, delete $lock)" >&2
    return 1
  fi
  trap clean_up EXIT
  trap 'exit 1' HUP INT TERM
  put_back
  if [ -e "$to" ] || [ -L "$to" ]; then
    id=$(/usr/libexec/PlistBuddy -c "Print :CFBundleIdentifier" "$to/Contents/Info.plist" 2>/dev/null || true)
    if [ "$id" != "app.diff-viewer" ]; then
      echo "not installed: $to is another app" >&2
      return 1
    fi
    # The installer's copy belongs to root, and could only be moved aside, not deleted.
    if [ ! -O "$to" ]; then
      echo "not installed: $to belongs to another user; move it to the Trash first" >&2
      return 1
    fi
  fi
  rm -rf "${new:?}" "${old:?}"
  if ! cp -R "$1" "$new" || ! codesign --verify "$new"; then
    echo "not installed: $1 could not be copied to $2" >&2
    return 1
  fi
  if [ -e "$to" ]; then
    mv "$to" "$old"
  fi
  if ! mv "$new" "$to"; then
    echo "not installed: $to could not be replaced" >&2
    return 1
  fi
  rm -rf "${old:?}"
}

name="Diff Viewer"
out="target/bundle/$name.app"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
# A new build number every build: macOS caches app icons by bundle id and version, so a
# changed icon only shows up under a version it hasn't seen.
build=$(date +%s)

cargo build --release -p dv-app
bin="${CARGO_TARGET_DIR:-target}/release/dv"

rm -rf "$out"
mkdir -p "$out/Contents/MacOS" "$out/Contents/Resources"
cp "$bin" "$out/Contents/MacOS/dv"

# Icon: every size iconutil expects, from the 1024 px master.
iconset=$(mktemp -d)/AppIcon.iconset
mkdir -p "$iconset"
for s in 16 32 128 256 512; do
  sips -z $s $s crates/dv-app/assets/AppIcon.png --out "$iconset/icon_${s}x${s}.png" >/dev/null
  d=$((s * 2))
  sips -z $d $d crates/dv-app/assets/AppIcon.png --out "$iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$out/Contents/Resources/AppIcon.icns"
rm -rf "$(dirname "$iconset")"

# The licenses of what the app contains, for a copy that is given to others (scripts/package.sh).
if [ -n "${LICENSES:-}" ]; then
  cp LICENSE "$LICENSES" "$out/Contents/Resources/"
fi

cat > "$out/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleDisplayName</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>app.diff-viewer</string>
  <key>CFBundleExecutable</key><string>dv</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$build</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict>
</plist>
PLIST

# Ad-hoc signature: enough to run locally. macOS compiles the TypeScript worker's JavaScript only
# with the entitlement; without it lookups take about ten times as long.
codesign --force --sign - --entitlements scripts/entitlements.plist "$out" >/dev/null 2>&1
echo "built $out"

if [ "${1:-}" = "--install" ]; then
  install_app "$out" /Applications
  # Spotlight would find it as a second Diff Viewer.
  rm -rf "$out"
  # Tell Launch Services now, so the Dock and Finder pick up the new icon.
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "/Applications/$name.app" || true
  echo "installed /Applications/$name.app"
  link_dv "/Applications/$name.app/Contents/MacOS/dv" /opt/homebrew/bin /usr/local/bin
  # A running app keeps the old build (and `dv` opens tabs in it) until it is restarted.
  if pgrep -x dv >/dev/null 2>&1; then
    echo "$name is still running the previous build: quit it (⌘Q) and open it again"
  fi
fi
