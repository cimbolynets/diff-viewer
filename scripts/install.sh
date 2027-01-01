#!/bin/sh
# Installs the latest release of Diff Viewer, or updates to it, and adds the `dv` command. On macOS,
# the app goes into /Applications, and on Linux into the home folder. A password is asked for only where
# the system needs one. `dv update` runs this too.
#
#   curl -fsSL https://raw.githubusercontent.com/cimbolynets/diff-viewer/main/scripts/install.sh | sh
#
# With --pre-release it installs or updates to the newest pre-release (`1.2.0-alpha.1`). That is an app of
# its own beside the normal one, Diff Viewer Alpha, with the command `dv-alpha`. Given the path of an app,
# it installs that one, whatever its version (scripts/bundle.sh does it).
set -eu

repository=https://github.com/cimbolynets/diff-viewer
releases=$repository/releases
all_releases=https://api.github.com/repos/cimbolynets/diff-viewer/releases?per_page=100
# What may delete or move what isn't the user's: sudo, where the app is outside the home folder.
admin=
# The same for the app that is replaced: empty if it is the user's.
as_owner=
work=

fail() {
  echo "Not installed: $1" >&2
  exit 1
}

# The app's names, as in crates/dv-platform/src/names.rs.
call_it() {
  title="Diff Viewer${alpha:+ Alpha}"
  command=dv${alpha:+-alpha}
}

# on_macos and on_linux each define what differs:
#   place, name     the folder the app goes into, and what it is called there
#   program         the program in it
#   quit            the keys that quit it
#   check_system    fails if the app can't run here, or can't be installed
#   is_ours APP     whether it is the app
#   own             finds out how the app there can be replaced
#   version_of APP  its version; nothing if there is no such app
#   download V      gets version V, and leaves the path of the app in $unpacked
#   check_app APP   fails if it is damaged or can't run here
#   link_command    adds the command; false if it can't be used right away
#   finish          the rest

on_macos() {
  place=/Applications
  name="$title.app"
  program="$place/$name/Contents/MacOS/dv"
  quit=⌘Q
  admin=sudo

  check_system() {
    if [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" != 1 ]; then
      fail "it needs a Mac with Apple silicon"
    fi
    if [ "$(sw_vers -productVersion | cut -d . -f 1)" -lt 13 ]; then
      fail "it needs macOS 13 or later"
    fi
    if [ ! -w "$place" ]; then
      fail "$place can't be changed from this account; use an administrator's"
    fi
  }

  # What app $1 has for $2 in its Info.plist.
  info() {
    if [ -f "$1/Contents/Info.plist" ]; then
      /usr/libexec/PlistBuddy -c "Print :$2" "$1/Contents/Info.plist" 2>/dev/null || true
    fi
  }

  is_ours() {
    [ "$(info "$1" CFBundleIdentifier)" = "app.diff-viewer${alpha:+.alpha}" ]
  }

  # It can belong to root, or to another user.
  own() {
    if [ -e "$app" ] && [ ! -O "$app" ]; then
      as_owner=sudo
      echo "Replacing the version in $place needs an administrator's password."
      sudo -v || fail "$app can't be replaced"
    fi
  }

  version_of() {
    info "$1" CFBundleShortVersionString
  }

  download() {
    file="Diff-Viewer-$1-arm64.tar.gz"
    fetch "$1" "$file"
    unpack "$file"
  }

  check_app() {
    codesign --verify --deep --strict "$1" || fail "the app is damaged"
  }

  link_command() {
    for dir in /opt/homebrew/bin /usr/local/bin; do
      if [ "$(readlink "$dir/$command" || true)" = "$program" ]; then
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
    if [ -n "$as_owner" ]; then
      echo "Adding the $command command to $dir needs an administrator's password."
    fi
    link_in "$dir"
  }

  finish() {
    :
  }
}

on_linux() {
  place="$HOME/.local/lib"
  name=diff-viewer${alpha:+-alpha}
  program="$place/$name/$name"
  quit=Ctrl+Q

  check_system() {
    case $(uname -m) in
      x86_64) machine=x64 ;;
      aarch64) machine=arm64 ;;
      *) fail "it needs an x64 or Arm processor, 64-bit" ;;
    esac
    if [ -n "${SUDO_USER:-}" ]; then
      fail "it goes into your home folder, so run this without sudo"
    fi
    if [ ! -e "$app" ] && [ -e "/usr/lib/$name" ]; then
      fail "the app is there from a .deb file; a newer one is at $releases"
    fi
    mkdir -p "$place"
  }

  is_ours() {
    [ -f "$1/$name" ]
  }

  own() {
    :
  }

  version_of() {
    if [ -x "$1/$name" ]; then
      "$1/$name" --version 2>/dev/null | sed -n "s/^$command //p"
    fi
  }

  download() {
    file="Diff-Viewer-$1-linux-$machine.tar.gz"
    fetch "$1" "$file.sha256" --silent
    fetch "$1" "$file"
    (cd "$work" && sha256sum --check --status "$file.sha256") || fail "the download is damaged"
    unpack "$file"
  }

  # Its libraries are the system's, and may be missing or too old.
  check_app() {
    if ! said=$("$1/$name" --version 2>&1); then
      fail "the app doesn't run on this system: ${said#"$1/$name: "}"
    fi
  }

  in_path() {
    case ":$PATH:" in
      *":$1:"*) ;;
      *) return 1 ;;
    esac
  }

  # Whether the command can be added to folder $1, outside the home folder. Sets $as_owner for it.
  can_add_to() {
    in_path "$1" || return 1
    # Another program, or the command of another user, whose app is in their home folder.
    if [ -e "$1/$command" ] || [ -L "$1/$command" ]; then
      return 1
    fi
    if [ -w "$1" ]; then
      return 0
    fi
    as_owner=sudo
    command -v sudo >/dev/null || return 1
    if sudo -n true 2>/dev/null; then
      return 0
    fi
    # Without a terminal, sudo can't ask.
    (: </dev/tty) 2>/dev/null || return 1
    echo "Adding the $command command to $1 needs an administrator's password."
    sudo true
  }

  # Many systems have ~/.local/bin in the PATH only from the next login after it was made. Until then,
  # only a folder like /usr/local/bin gives the command to the terminals that are open.
  link_command() {
    dir="$HOME/.local/bin"
    shared=/usr/local/bin
    if in_path "$shared" && [ "$(readlink "$shared/$command" || true)" = "$program" ]; then
      return 0
    fi
    if ! in_path "$dir" && can_add_to "$shared"; then
      link_in "$shared"
      return
    fi
    as_owner=
    link_in "$dir" || return 1
    if ! in_path "$dir"; then
      echo "To use the $command command in this terminal, run:"
      echo "  export PATH=\"\$HOME/.local/bin:\$PATH\""
      echo "Others find it once you log out and in again. If they don't, add that line to your shell's profile."
      return 1
    fi
  }

  # The entry in the desktop's list of apps.
  finish() {
    entries="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
    mkdir -p "$entries"
    sed -e "s|^Exec=.*|Exec=\"$program\"|" -e "s|^Icon=.*|Icon=$app/$name.png|" "$app/$name.desktop" > "$entries/$name.desktop"
  }
}

# Puts the app back that was moved aside, if there is no other in its place.
put_back() {
  if [ ! -e "$app" ] && [ -e "$old" ]; then
    mv "$old" "$app" 2>/dev/null || $admin mv "$old" "$app"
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
  if { [ -e "$app" ] || [ -L "$app" ]; } && ! is_ours "$app"; then
    fail "$app is something else"
  fi
}

# Downloads file $2 of release $1, and shows how far it is, or $3.
fetch() {
  curl -fL "${3:---progress-bar}" -o "$work/$2" "$releases/download/v$1/$2" || fail "$2 can't be downloaded"
}

unpack() {
  tar -xzf "$work/$1" -C "$work" || fail "the download can't be unpacked"
  unpacked="$work/$name"
}

# The latest of the versions it is given, one in a row. A pre-release comes before its release, which
# `sort` knows of `1.2.0~alpha.1`.
latest_of() {
  tr - '~' | sort -V | tail -n 1 | tr '~' -
}

# The version to install: of an alpha the newest pre-release, else the latest release.
find_version() {
  if [ -n "$alpha" ]; then
    list=$(curl -fsSL "$all_releases") || fail "GitHub can't be reached"
    versions=$(printf '%s\n' "$list" | grep -o '"tag_name": *"v[^"]*"' | sed 's/.*"v\(.*\)"/\1/')
    version=$(printf '%s\n' "$versions" | sed -n '/-/p' | latest_of)
  else
    # The latest release's page leads to that of its tag.
    page=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$releases/latest") || fail "GitHub can't be reached"
    version=${page##*/tag/v}
  fi
  case $version in
    "" | *[!0-9a-z.-]*) fail "$releases has no ${alpha:+pre-}release" ;;
  esac
}

# Puts a copy of app $1 in its place. The one there stays until the copy is complete.
replace_by() {
  own
  rm -rf "$new"
  rm -rf "$old" 2>/dev/null || $admin rm -rf "$old"
  cp -R "$1" "$new" || fail "$1 can't be copied to $place"
  check_app "$new"
  if [ -e "$app" ]; then
    $as_owner mv "$app" "$old"
  fi
  mv "$new" "$app" || fail "$app can't be replaced"
  $as_owner rm -rf "$old"
  finish
}

install_release() {
  work=$(mktemp -d)
  echo "Downloading $title $1"
  download "$1"
  replace_by "$unpacked"
}

# Links the command in folder $1. Another program called that is left alone.
link_in() {
  if [ -e "$1/$command" ] || [ -L "$1/$command" ]; then
    case "$(readlink "$1/$command" || true)" in
      *"${program#"$place"}") ;;
      *)
        echo "The $command command wasn't added, as $1/$command is another program. It can be run as '$program'."
        return 1
        ;;
    esac
  fi
  if ! $as_owner mkdir -p "$1" || ! $as_owner ln -sf "$program" "$1/$command"; then
    echo "The $command command wasn't added. It can be run as '$program'."
    return 1
  fi
}

# A running app goes on with the program it was started from, and the command opens tabs in it. Started
# by that, it is called what the link to it is.
tell_running() {
  if pgrep -u "$(id -u)" -f "^($program|[^ ]*/bin/$command)( |\$)" >/dev/null; then
    echo "The app is still running the previous version: quit it ($quit) and open it again."
  fi
}

# An alpha stays one: the release that came after it is the other app.
tell_released() {
  if [ -n "$alpha" ]; then
    newest=$(printf '%s\n' "$versions" | latest_of)
    case $newest in
      *-*) ;;
      *) echo "Diff Viewer $newest is released, an app of its own beside this one: $repository#install" ;;
    esac
  fi
}

# All is in functions, so that nothing runs before the whole script has arrived.
main() {
  alpha=
  if [ "${1:-}" = --pre-release ]; then
    alpha=yes
    shift
  fi
  given=${1:-}
  given=${given%/}
  case $given in
    *" Alpha.app" | *-alpha) alpha=yes ;;
  esac
  call_it
  case $(uname -s) in
    Darwin) on_macos ;;
    Linux) on_linux ;;
    *) fail "it needs macOS or Linux" ;;
  esac
  app="$place/$name"
  # Beside it while it is replaced.
  new="$place/.$name.new"
  old="$place/.$name.old"
  lock="$place/.$name.lock"
  check_system
  begin

  if [ $# -gt 0 ]; then
    is_ours "$given" || fail "$given isn't $title"
    replace_by "$given"
    echo "$title $(version_of "$app") is installed in $place."
    link_command || true
    tell_running
    return
  fi

  find_version
  before=$(version_of "$app")
  if [ -z "$before" ]; then
    install_release "$version"
    echo "$title $version is installed."
    if link_command; then
      echo "Run $command in a repository to open it."
    fi
    tell_released
    return
  fi
  # A build of what isn't released yet stays.
  if [ "$(printf '%s\n' "$before" "$version" | latest_of)" = "$before" ]; then
    if [ "$before" = "$version" ]; then
      echo "$title $before is installed, which is the latest version."
    else
      echo "$title $before is installed, which is newer than the latest release, $version."
    fi
    link_command || true
    tell_released
    return
  fi
  install_release "$version"
  echo "$title is updated from $before to $version."
  link_command || true
  tell_running
  tell_released
}

main "$@"
