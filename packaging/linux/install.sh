#!/bin/sh
# Installs Amnis for the user who runs this: the program, its entry in the
# application menu and its icon. Once that is done the desktop offers Amnis
# for torrent files and magnet links.
set -eu
# Paths are compared and rewritten byte by byte, whatever the language of the
# account.
LC_ALL=C
export LC_ALL

usage() {
  cat <<'USAGE'
Usage: install.sh [--default] [--prefix DIR]
       install.sh --uninstall [--prefix DIR]

Without options Amnis is installed for you alone: the program in
~/.local/bin, and its menu entry and icon where your desktop looks for them.

  --default      Also make Amnis the application that opens torrent files and
                 magnet links, for the user who runs this.
  --prefix DIR   Install under DIR, for example /usr/local for every user of
                 this computer, which needs to be run as root.
  --uninstall    Remove what was installed. Settings, the list of torrents and
                 downloads are left alone.
USAGE
}

fail() {
  echo "install.sh: $1" >&2
  exit 1
}

here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
prefix=
action=install
make_default=no

while [ $# -gt 0 ]; do
  case $1 in
    --prefix)
      [ $# -ge 2 ] || fail "--prefix needs a folder"
      prefix=$2
      shift
      ;;
    --prefix=*) prefix=${1#--prefix=} ;;
    --default) make_default=yes ;;
    --uninstall) action=uninstall ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      usage >&2
      fail "unknown option: $1"
      ;;
  esac
  shift
done

if [ -n "$prefix" ]; then
  mkdir -p -- "$prefix"
  # Menu entries name the program by its full path.
  prefix=$(CDPATH='' cd -- "$prefix" && pwd)
  bin=$prefix/bin
  data=$prefix/share
else
  [ -n "${HOME:-}" ] || fail "HOME is not set"
  bin=$HOME/.local/bin
  data=${XDG_DATA_HOME:-$HOME/.local/share}
fi
program=$bin/amnis
entry=$data/applications/amnis.desktop
icon=$data/icons/hicolor/256x256/apps/amnis.png

# Tells the desktop that the menu entries and icons have changed. Desktops
# notice by themselves sooner or later, so a failure here is not one of the
# installation.
refresh() {
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$data/applications" >/dev/null 2>&1 || true
  fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache --quiet --force --ignore-theme-index \
      "$data/icons/hicolor" >/dev/null 2>&1 || true
  fi
}

if [ "$action" = uninstall ]; then
  rm -f "$program" "$entry" "$icon"
  refresh
  echo "Amnis was removed from $bin."
  exit 0
fi

for file in amnis amnis.desktop amnis.png; do
  [ -f "$here/$file" ] || fail "$file is missing next to install.sh"
done
case $program in
  *'
'*) fail "the folder to install to has a line break in its name" ;;
esac

mkdir -p "$bin" "$data/applications" "$data/icons/hicolor/256x256/apps"
# The old program is removed first: one that is running cannot be written to.
rm -f "$program"
cp "$here/amnis" "$program"
chmod 755 "$program"
cp "$here/amnis.png" "$icon"
chmod 644 "$icon"

# The menu entry names the program by its full path, because ~/.local/bin is
# not on the path of every desktop. In a desktop entry a backslash is written
# twice.
plain=$(printf '%s\n' "$program" | sed -e 's/\\/\\\\/g')
case $program in
  *[!A-Za-z0-9/._+:@,-]*)
    # In the command a path with anything else in it, such as a space, has to
    # be put in quotes. Inside them a quote, a backtick, a dollar sign and a
    # backslash each take a backslash in front, and a percent sign is written
    # twice.
    quoted=$(printf '%s\n' "$program" |
      sed -e 's/\\/\\\\\\\\/g' -e 's/["`$]/\\\\&/g' -e 's/%/%%/g')
    launch="\"$quoted\""
    ;;
  # Most paths need no quotes and are written without them, the form that
  # every program which reads menu entries understands.
  *) launch=$program ;;
esac
while IFS= read -r line; do
  case $line in
    Exec=*) printf 'Exec=%s %%U\n' "$launch" ;;
    TryExec=*) printf 'TryExec=%s\n' "$plain" ;;
    *) printf '%s\n' "$line" ;;
  esac
done <"$here/amnis.desktop" >"$entry"
chmod 644 "$entry"
refresh

echo "Amnis is installed in $bin and is in the application menu."
if [ "$make_default" = yes ]; then
  command -v xdg-mime >/dev/null 2>&1 ||
    fail "xdg-mime was not found, so Amnis could not be made the default"
  # Where the choice is written. A new account may not have the folder yet.
  mkdir -p "${XDG_CONFIG_HOME:-$HOME/.config}"
  xdg-mime default amnis.desktop application/x-bittorrent x-scheme-handler/magnet
  echo "It now opens torrent files and magnet links."
else
  echo "The desktop now offers it for torrent files and magnet links. If"
  echo "another application opens them, run this again with --default."
fi
