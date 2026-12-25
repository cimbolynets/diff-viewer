#!/bin/sh
# Installs the latest release of Diff Viewer, or updates to it: the app goes into /Applications, and
# `dv` is linked into a directory for commands. It asks for a password only where macOS needs one.
# `dv update` runs it too.
#
#   curl -fsSL https://raw.githubusercontent.com/cimbolynets/diff-viewer/main/scripts/install.sh | sh
set -eu

releases=https://github.com/cimbolynets/diff-viewer/releases
apps=/Applications
name="Diff Viewer.app"
app="$apps/$name"
program="$app/Contents/MacOS/dv"
# Beside it while it is replaced, as scripts/bundle.sh has them.
new="$apps/.$name.new"
old="$apps/.$name.old"
lock="$apps/.$name.lock"
work=

fail() {
  echo "Not installed: $1" >&2
  exit 1
}

# What the app in /Applications has for $1 in its Info.plist; nothing if there is none.
info() {
  if [ -f "$app/Contents/Info.plist" ]; then
    /usr/libexec/PlistBuddy -c "Print :$1" "$app/Contents/Info.plist" 2>/dev/null || true
  fi
}

# Puts the app back that was moved aside, if there is no other in its place.
put_back() {
  if [ ! -e "$app" ] && [ -e "$old" ]; then
    mv "$old" "$app" 2>/dev/null || sudo mv "$old" "$app"
  fi
}

# However it ends, there is an app.
clean_up() {
  put_back || true
  rm -rf "$new" ${work:+"$work"}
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

# One installation at a time.
begin() {
  take_lock || fail "another installation is running (if not, delete $lock)"
  trap clean_up EXIT
  trap 'exit 1' HUP INT TERM
  put_back
}

# Puts the app of release $1 into /Applications. The one there stays until the new one is complete.
install_app() {
  # The installer's copy belongs to root.
  as_owner=
  if [ -e "$app" ] && [ ! -O "$app" ]; then
    as_owner=sudo
    echo "Replacing the version in $apps needs an administrator's password."
    sudo -v || fail "$app can't be replaced"
  fi

  work=$(mktemp -d)
  file="Diff-Viewer-$1-arm64"
  echo "Downloading Diff Viewer $1"
  curl -fL --progress-bar -o "$work/$file.zip" "$releases/download/v$1/$file.zip" || fail "the download failed"
  ditto -x -k "$work/$file.zip" "$work" || fail "the download can't be unpacked"
  pkgutil --expand-full "$work/$file.pkg" "$work/package" || fail "the download can't be unpacked"
  unpacked="$work/package/app.pkg/Payload/Applications/$name"
  codesign --verify --deep --strict "$unpacked" || fail "the download is damaged"

  rm -rf "$new"
  rm -rf "$old" 2>/dev/null || sudo rm -rf "$old"
  mv "$unpacked" "$new"
  if [ -e "$app" ]; then
    $as_owner mv "$app" "$old"
  fi
  mv "$new" "$app" || fail "$app can't be replaced"
  $as_owner rm -rf "$old"
}

# Links `dv`, unless it is linked. Another program called dv is left alone.
link_dv() {
  for dir in /opt/homebrew/bin /usr/local/bin; do
    if [ "$(readlink "$dir/dv" || true)" = "$program" ]; then
      return 0
    fi
  done
  as_owner=sudo
  for dir in /opt/homebrew/bin /usr/local/bin; do
    if [ -d "$dir" ] && [ -w "$dir" ]; then
      as_owner=
      break
    fi
  done
  if [ -e "$dir/dv" ] || [ -L "$dir/dv" ]; then
    case "$(readlink "$dir/dv" || true)" in
      *"/$name/Contents/MacOS/dv") ;;
      *)
        echo "The dv command wasn't added, as $dir/dv is another program. It can be run as '$program'."
        return 1
        ;;
    esac
  fi
  if [ -n "$as_owner" ]; then
    echo "Adding the dv command to $dir needs an administrator's password."
  fi
  if ! $as_owner mkdir -p "$dir" || ! $as_owner ln -sf "$program" "$dir/dv"; then
    echo "The dv command wasn't added. It can be run as '$program'."
    return 1
  fi
}

# All is in functions, so that nothing runs before the whole script has arrived.
main() {
  if [ "$(uname -s)" != Darwin ] || [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" != 1 ]; then
    fail "it needs a Mac with Apple silicon"
  fi
  if [ "$(sw_vers -productVersion | cut -d . -f 1)" -lt 13 ]; then
    fail "it needs macOS 13 or later"
  fi
  if [ ! -w "$apps" ]; then
    fail "$apps can't be changed from this account; use an administrator's"
  fi
  begin
  if [ -e "$app" ] && [ "$(info CFBundleIdentifier)" != app.diff-viewer ]; then
    fail "$app is another app"
  fi

  # The latest release's page leads to that of its tag.
  page=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$releases/latest") || fail "GitHub can't be reached"
  version=${page##*/tag/v}
  case $version in
    "" | *[!0-9.]*) fail "$releases has no release" ;;
  esac

  before=$(info CFBundleShortVersionString)
  if [ -z "$before" ]; then
    install_app "$version"
    echo "Diff Viewer $version is installed."
    if link_dv; then
      echo "Run dv in a repository to open it."
    fi
    return
  fi
  # A build of what isn't released yet stays.
  if [ "$(printf '%s\n' "$before" "$version" | sort -V | tail -n 1)" = "$before" ]; then
    if [ "$before" = "$version" ]; then
      echo "Diff Viewer $before is installed, which is the latest version."
    else
      echo "Diff Viewer $before is installed, which is newer than the latest release, $version."
    fi
    link_dv || true
    return
  fi
  install_app "$version"
  echo "Diff Viewer is updated from $before to $version."
  link_dv || true
  if pgrep -x dv >/dev/null; then
    echo "The app is still running $before: quit it (⌘Q) and open it again."
  fi
}

main
