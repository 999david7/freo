#!/bin/sh
# Makes the document icons for the packages from assets/Icons/File-Extensions/<ext>.png (macOS only:
# needs swift and iconutil). Writes, next to the sources and kept in the repository:
#   icns/<ext>.icns        macOS (scripts/bundle.sh)
#   ico/<ext>.ico          Windows (packaging/windows/solidwork.iss)
#   png/<n>x<n>/<ext>.png  Linux hicolor sizes (scripts/package-linux.sh)
set -e
cd "$(dirname "$0")/.."
D=assets/Icons/File-Extensions
TMP=$(mktemp -d); trap 'rm -rf "$TMP"' EXIT
swiftc -O -o "$TMP/file-icons" scripts/file-icons.swift
mkdir -p "$D/icns" "$D/ico"
for src in "$D"/*.png; do
  ext=$(basename "$src" .png)
  "$TMP/file-icons" "$src" "$D/ico/$ext.ico" "$TMP/$ext.iconset" "$TMP/$ext.png"
  iconutil -c icns "$TMP/$ext.iconset" -o "$D/icns/$ext.icns"
  for f in "$TMP/$ext.png"/*.png; do
    s=$(basename "$f" .png); mkdir -p "$D/png/$s"; cp "$f" "$D/png/$s/$ext.png"
  done
done
echo "file icons: $(ls "$D"/icns | wc -l | tr -d ' ') types"
