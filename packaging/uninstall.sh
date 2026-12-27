#!/bin/sh
# Removes what install.sh added. Settings in ~/.config/rust-minimal-editor stay.
set -eu
name=rust-minimal-editor
prefix=${PREFIX:-$HOME/.local}
rm -f "$prefix/bin/$name" "$prefix/share/applications/$name.desktop" "$prefix/share/icons/hicolor/scalable/apps/$name.svg"
echo "Removed $name from $prefix"
