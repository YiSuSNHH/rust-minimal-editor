#!/bin/sh
# Installs the editor, its menu entry and its icon for the current user.
# Another place: PREFIX=/usr/local sh install.sh
set -eu
name=rust-minimal-editor
prefix=${PREFIX:-$HOME/.local}
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)

install -Dm755 "$here/$name" "$prefix/bin/$name"
install -Dm644 "$here/$name.svg" "$prefix/share/icons/hicolor/scalable/apps/$name.svg"
mkdir -p "$prefix/share/applications"
# The full path works even when the desktop does not have $prefix/bin in PATH.
sed "s|^Exec=$name|Exec=\"$prefix/bin/$name\"|" "$here/$name.desktop" > "$prefix/share/applications/$name.desktop"

echo "Installed $("$prefix/bin/$name" --version) in $prefix/bin"
case ":$PATH:" in
	*":$prefix/bin:"*) ;;
	*) echo "Add $prefix/bin to PATH to start it from a terminal. The application menu works without that." ;;
esac
