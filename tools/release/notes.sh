#!/usr/bin/env bash
set -euo pipefail

version="${1:?version}"
latest="$(git tag --list 'v[0-9]*.[0-9]*.[0-9]*' --sort=-v:refname | head -n 1)"

echo "## Download for Windows"
echo
echo "- **Installer:** \`gitrooter_${version}_x64-setup.exe\`"
echo "- **Without installing:** \`gitrooter_${version}_x64-portable.exe\`"
echo
echo "GitRooter needs Git 2.40 or newer. The app is not signed yet, so Windows warns you the first time you open it."
echo
echo "## Changes"
echo
if [ -z "$latest" ]; then
  echo "First release."
else
  git log --no-merges --format='- %s' "$latest..HEAD"
fi
