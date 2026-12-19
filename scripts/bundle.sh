#!/bin/sh
# Builds `Diff Viewer.app` (release) into target/bundle/.
#   scripts/bundle.sh            build the bundle
#   scripts/bundle.sh --install  also copy it to /Applications and link `dv` into
#                                the first writable of /opt/homebrew/bin, /usr/local/bin
set -eu
cd "$(dirname "$0")/.."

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

# Ad-hoc signature: enough to run locally.
codesign --force --sign - "$out" >/dev/null 2>&1
echo "built $out"

if [ "${1:-}" = "--install" ]; then
  rm -rf "/Applications/$name.app"
  cp -R "$out" /Applications/
  # Tell Launch Services now, so the Dock and Finder pick up the new icon.
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "/Applications/$name.app" || true
  linked=""
  for d in /opt/homebrew/bin /usr/local/bin; do
    if [ -d "$d" ] && [ -w "$d" ]; then
      ln -sf "/Applications/$name.app/Contents/MacOS/dv" "$d/dv"
      linked="$d/dv"
      break
    fi
  done
  if [ -n "$linked" ]; then
    echo "installed /Applications/$name.app, linked $linked"
  else
    echo "installed /Applications/$name.app (no writable bin directory for the dv link)"
  fi
  # A running app keeps the old build (and `dv` opens tabs in it) until it is restarted.
  if pgrep -x dv >/dev/null 2>&1; then
    echo "$name is still running the previous build: quit it (⌘Q) and open it again"
  fi
fi
