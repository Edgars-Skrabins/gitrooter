#!/usr/bin/env bash
set -euo pipefail

folder="${1:?folder with the installers}"
latest="$(git tag --list 'v[0-9]*.[0-9]*.[0-9]*' --sort=-v:refname | head -n 1)"

offer() {
  local file
  file="$(find "$folder" -name "*$1" -printf '%f\n' | head -n 1)"
  if [ -n "$file" ]; then
    echo "- **$2:** \`$file\`"
  fi
}

echo "## Download"
echo
offer "-setup.exe" "Windows, installer"
offer "-portable.exe" "Windows, runs without installing"
offer ".dmg" "macOS with Apple silicon"
offer ".deb" "Debian and Ubuntu"
offer ".AppImage" "Other Linux, after making it executable"
if ! find "$folder" -name '*.dmg' | grep -q .; then
  echo
  echo "There is no macOS version this time."
fi
echo
echo "GitRooter needs Git 2.40 or newer. The apps are not signed yet, so Windows and macOS warn you the first time you open them."
echo
echo "## Changes"
echo
if [ -z "$latest" ]; then
  echo "First release."
else
  git log --no-merges --format='- %s' "$latest..HEAD"
fi
