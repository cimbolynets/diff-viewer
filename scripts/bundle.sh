#!/bin/sh
# Builds the app (release) into target/bundle/: `Diff Viewer.app` on macOS, the folder `diff-viewer` on
# Linux. A pre-release has names of its own (scripts/names.sh).
#   scripts/bundle.sh            build it
#   scripts/bundle.sh --install  put it where scripts/install.sh has it instead, and link `dv`
set -eu
cd "$(dirname "$0")/.."
. scripts/names.sh

# Builds $out from the program $bin.
on_macos() {
  out="target/bundle/$title.app"
  # A new build number every build: macOS caches app icons by bundle id and version, so a
  # changed icon only shows up under a version it hasn't seen.
  build=$(date +%s)

  rm -rf "$out"
  mkdir -p "$out/Contents/MacOS" "$out/Contents/Resources"
  cp "$bin" "$out/Contents/MacOS/dv"
  add_licenses "$out/Contents/Resources"

  # Icon: every size iconutil expects, from the 1024 px master.
  iconset=$(mktemp -d)/AppIcon.iconset
  mkdir -p "$iconset"
  for s in 16 32 128 256 512; do
    sips -z $s $s "$icon" --out "$iconset/icon_${s}x${s}.png" >/dev/null
    d=$((s * 2))
    sips -z $d $d "$icon" --out "$iconset/icon_${s}x${s}@2x.png" >/dev/null
  done
  iconutil -c icns "$iconset" -o "$out/Contents/Resources/AppIcon.icns"
  rm -rf "$(dirname "$iconset")"

  cat > "$out/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$title</string>
  <key>CFBundleDisplayName</key><string>$title</string>
  <key>CFBundleIdentifier</key><string>$bundle_id</string>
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

  # Tells Launch Services, so the Dock and Finder pick up the new icon.
  installed() {
    /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "/Applications/$title.app" || true
  }
}

on_linux() {
  out="target/bundle/$name"
  rm -rf "$out"
  mkdir -p "$out"
  # The debug information is four times as large as all the rest.
  strip -o "$out/$name" "$bin"
  cp "scripts/linux/$name.png" "$out/"
  sed -e "s|TITLE|$title|" -e "s|NAME|$name|g" scripts/linux/app.desktop > "$out/$name.desktop"
  add_licenses "$out"

  installed() {
    :
  }
}

# The licenses of what the app contains, for a copy that is given to others (scripts/package.sh).
add_licenses() {
  if [ -n "${LICENSES:-}" ]; then
    cp LICENSE "$LICENSES" "$1/"
  fi
}

cargo build --release -p dv-app
bin="${CARGO_TARGET_DIR:-target}/release/dv"
case $(uname -s) in
  Darwin) on_macos ;;
  Linux) on_linux ;;
esac
echo "built $out"

if [ "${1:-}" = "--install" ]; then
  scripts/install.sh "$out"
  # On macOS, Spotlight would find it as a second one.
  rm -rf "$out"
  installed
fi
